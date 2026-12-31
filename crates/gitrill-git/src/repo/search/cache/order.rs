//! Immutable date order. Only validated, full object IDs go to log --stdin.
//! Keep the strings in the same process-wide budget as search data.
use super::*;

#[derive(Default)]
pub(super) struct Order {
    blocks: Vec<Block>,
    stride: usize,
    pub(super) len: usize,
}

impl Order {
    pub(super) fn push(&mut self, id: &str) -> bool {
        if !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        if self.stride == 0 {
            self.stride = id.len() + 1;
        } else if self.stride != id.len() + 1 {
            return false;
        }
        if self.len.is_multiple_of(BLOCK_BYTES / self.stride) {
            let Some(block) = Block::reserve() else {
                return false;
            };
            self.blocks.push(block);
        }
        let data = &mut self.blocks.last_mut().unwrap().data;
        data.push_str(id);
        data.push('\n');
        self.len += 1;
        true
    }

    // Consume blocks in order so their reservations become available to
    // the growing search index. A worker owns at most one block of IDs.
    pub(super) fn into_inputs(self) -> impl Iterator<Item = Block> {
        self.blocks.into_iter()
    }

    pub(super) fn range(&self, start: usize, limit: usize) -> String {
        let end = self.len.min(start.saturating_add(limit));
        if start >= end {
            return String::new();
        }
        let rows = BLOCK_BYTES / self.stride;
        let mut input = String::with_capacity((end - start) * self.stride);
        let mut pos = start;
        while pos < end {
            let offset = pos % rows;
            let n = (rows - offset).min(end - pos);
            let block = &self.blocks[pos / rows].data;
            input.push_str(&block[offset * self.stride..(offset + n) * self.stride]);
            pos += n;
        }
        input
    }
}

pub(super) fn walk(
    git: &Git,
    repo: &RepoInfo,
    start: usize,
    max: usize,
) -> crate::runner::GitCommand {
    git.command(&repo.root)
        .args(["rev-list", "--date-order"])
        .arg(format!("--skip={start}"))
        .arg(format!("--max-count={max}"))
        .args(["--exclude=refs/stash", "--all"])
}

pub(super) fn by_id(git: &Git, repo: &RepoInfo, ids: &str) -> crate::runner::GitCommand {
    git.command(&repo.root)
        .args([
            "-c",
            "core.quotePath=false",
            "log",
            "--no-walk=unsorted",
            "--no-show-signature",
            "--decorate=full",
            "--stdin",
            LOG_FORMAT,
        ])
        .input(ids.as_bytes().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_preserves_full_ids_across_blocks_and_rejects_other_input() {
        let _guard = super::super::tests::SERIAL.lock().unwrap();
        for width in [40, 64] {
            let mut order = Order::default();
            assert!(!order.push("--all"));
            assert!(!order.push(&"z".repeat(width)));
            let end = BLOCK_BYTES / (width + 1);
            for n in 0..end + 1 {
                assert!(order.push(&format!("{n:0width$x}")));
            }
            assert_eq!(order.blocks.len(), 2);
            assert_eq!(
                order.range(end - 1, 10),
                format!("{:0width$x}\n{end:0width$x}\n", end - 1)
            );
            assert!(order.range(end + 1, 1).is_empty());
            assert!(!order.push(&"0".repeat(104 - width)));
        }
        assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), 0);
    }
}
