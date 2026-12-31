//! Ordered path batches for deep, unfiltered searches. The caller reads
//! one part, and may borrow at most two idle slots in the same read pool.
use super::*;
use std::sync::mpsc;

pub(super) type Offer = fn(Box<dyn FnOnce() + Send>) -> bool;
const MAX_IDS: usize = 256 * 1024;
const OUTPUT_LIMIT: usize = 4 * 1024 * 1024;

fn read(git: &Git, repo: &RepoInfo, ids: &str) -> Option<Vec<u8>> {
    let output = order::by_id(git, repo, ids)
        .arg("--name-only")
        .run_bytes_prefix(OUTPUT_LIMIT)
        .ok()?;
    (output.success && output.stdout.len() < OUTPUT_LIMIT).then_some(output.stdout)
}

pub(super) enum Outcome {
    Complete,
    Stopped,
    // The caller must discard all unverified results and retry serially.
    Retry,
}

pub(super) fn search(
    git: &Git,
    repo: &RepoInfo,
    query: &str,
    page_size: usize,
    offer: Offer,
    building: &mut Option<Index>,
    visit: &mut (impl FnMut(Option<Commit>, bool) -> ControlFlow<()> + Send),
) -> Result<Outcome, GitError> {
    // Read only the first screen's paths while rev-list is still
    // producing IDs. A hit can end both commands without building a
    // second date order. The first ID beyond the screen starts the suffix.
    if page_size > BLOCK_BYTES / 65 {
        return Ok(Outcome::Retry);
    }
    let mut order = order::Order::default();
    let mut first = true;
    let mut width = None;
    let mut status = Ok(Outcome::Complete);
    let walk = order::walk(git, repo, 0, page_size + MAX_IDS + 1).visit_lines(|id| {
        if *width.get_or_insert(id.len()) != id.len() {
            status = Ok(Outcome::Retry);
            return ControlFlow::Break(());
        }
        if first && order.len == page_size {
            let ids = order.range(0, page_size);
            order = order::Order::default();
            first = false;
            status = match read(git, repo, &ids) {
                Some(bytes) => consume(git, &ids, &bytes, query, building, visit),
                None => Ok(Outcome::Retry),
            };
            if !matches!(status, Ok(Outcome::Complete)) {
                return ControlFlow::Break(());
            }
        }
        if order.len == MAX_IDS || !order.push(id) {
            status = Ok(Outcome::Retry);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    if git.is_cancelled() {
        return Err(GitError::Cancelled);
    }
    if !matches!(walk, Ok(output) if output.success) {
        return Ok(Outcome::Retry);
    }
    if !matches!(status, Ok(Outcome::Complete)) {
        return status;
    }
    let mut inputs = order.into_inputs().peekable();
    while let Some(first) = inputs.next() {
        if git.is_cancelled() {
            return Err(GitError::Cancelled);
        }
        let mut pending = Vec::new();
        for _ in 0..2 {
            let Some(ids) = inputs.peek() else {
                break;
            };
            let (tx, rx) = mpsc::channel();
            let worker = git.clone();
            let info = repo.clone();
            let input = ids.data.clone();
            if !offer(Box::new(move || {
                let _ = tx.send(read(&worker, &info, &input));
            })) {
                break;
            }
            pending.push((inputs.next().unwrap(), rx));
        }
        let local = read(git, repo, &first.data);
        let mut output = vec![(first, local)];
        // Join every accepted read on errors, early page completion and
        // cancellation. A faster later range never advances the cursor.
        for (ids, rx) in pending {
            output.push((ids, rx.recv().ok().flatten()));
        }
        for (ids, bytes) in output {
            if git.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            let Some(bytes) = bytes else {
                return Ok(Outcome::Retry);
            };
            match consume(git, &ids.data, &bytes, query, building, visit)? {
                Outcome::Complete => {}
                other => return Ok(other),
            }
        }
    }
    Ok(Outcome::Complete)
}

fn consume(
    git: &Git,
    ids: &str,
    bytes: &[u8],
    query: &str,
    building: &mut Option<Index>,
    visit: &mut impl FnMut(Option<Commit>, bool) -> ControlFlow<()>,
) -> Result<Outcome, GitError> {
    let mut expected = ids.lines();
    let mut record = Record::default();
    for line in String::from_utf8_lossy(bytes).lines() {
        if git.is_cancelled() {
            return Err(GitError::Cancelled);
        }
        if line.contains('\0') {
            let mut fields = line.split('\0');
            if !matches!(fields.clone().count(), 10 | 11) || fields.next() != expected.next() {
                return Ok(Outcome::Retry);
            }
            if !record.header.is_empty()
                && visit(record.finish(building), building.is_some()).is_break()
            {
                return Ok(Outcome::Stopped);
            }
        }
        record.inspect_line(line, query, building);
    }
    if expected.next().is_some() || record.header.is_empty() {
        return Ok(Outcome::Retry);
    }
    Ok(
        if visit(record.finish(building), building.is_some()).is_continue() {
            Outcome::Complete
        } else {
            Outcome::Stopped
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_each_batch_before_advancing_over_missing_or_reordered_rows() {
        let git = Git::discover().unwrap();
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let ids = format!("{a}\n{b}\n");
        let header = |id: &str| format!("{id}{}subject\n", "\0".repeat(9));
        let first = header(&a);
        let second = header(&b);
        for invalid in [
            String::new(),
            format!("{a}\0broken\n"),
            first.clone(),
            format!("{second}{first}"),
            format!("{first}{first}"),
            format!("{first}{second}{first}"),
        ] {
            let state = consume(
                &git,
                &ids,
                invalid.as_bytes(),
                "doc",
                &mut None,
                &mut |_, _| ControlFlow::Continue(()),
            )
            .unwrap();
            assert!(matches!(state, Outcome::Retry));
        }
        let valid = format!("{first}\nDoc/guide\nDoc/readme\n{second}\n");
        let mut hits = Vec::new();
        let state = consume(
            &git,
            &ids,
            valid.as_bytes(),
            "doc",
            &mut None,
            &mut |row, _| {
                hits.push(row.unwrap().sha);
                ControlFlow::Break(())
            },
        )
        .unwrap();
        assert!(matches!(state, Outcome::Stopped));
        assert_eq!(hits, [a]);
    }
}
