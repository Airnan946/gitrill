//! Retain date order and a few adjacent headers for slow walks. Rebuild
//! headers with Git to preserve dates, decorations and mailmap identities.
use super::*;

// Reserve at least four of the twelve blocks for adjacent headers,
// even when object IDs have 64 digits.
const WINDOW_BLOCKS: usize = 12;
const ID_BLOCKS: usize = WINDOW_BLOCKS - 4;
// Only the last two blocks are still needed at this point. Reuse the
// other six slots for the next window without expanding the view budget.
const TAIL: usize = 2;
const NEXT: usize = ID_BLOCKS - TAIL;

pub(super) struct Window {
    stamp: Arc<Stamp>,
    start: usize,
    ids: packed::Ids,
    next: Option<preload::Pending>,
}

impl Window {
    pub(super) fn bytes(&self) -> usize {
        self.ids.bytes() + self.next.as_ref().map_or(0, preload::Pending::bytes)
    }

    fn advance(
        &self,
        git: &Git,
        start: usize,
        limit: usize,
        offer: batches::Offer,
    ) -> Option<Self> {
        if !self.ids.limited || self.next.is_some() {
            return None;
        }
        let end = self.start + self.ids.len;
        let remaining = self.ids.remaining_in(TAIL);
        if end - start > remaining {
            return None;
        }
        // Include enough overlap for the request straddling the boundary.
        let next = preload::Pending::begin(git, self.stamp.clone(), end - limit, NEXT, offer)?;
        Some(Self {
            stamp: self.stamp.clone(),
            start: end - remaining,
            ids: self.ids.tail(TAIL),
            next: Some(next),
        })
    }
}

impl HistoryCache {
    /// Start with prefetch enabled for a known slow repository.
    pub fn with_read_ahead() -> Self {
        Self {
            prefetch: true,
            ..Self::default()
        }
    }

    /// A full initial snapshot is also a single page measurement. Do
    /// not enable speculative reads until the user asks for another page.
    pub fn observe_page_time(&mut self, elapsed: Duration) {
        self.prefetch |= elapsed >= Duration::from_millis(120);
    }

    /// Include the previous row so the application can reject a moved boundary.
    /// None asks the caller to reload its snapshot.
    pub fn overlapping_page(
        &mut self,
        git: &Git,
        repo: &RepoInfo,
        start: usize,
        limit: usize,
    ) -> Result<Option<Vec<Commit>>, GitError> {
        let workers = self.workers.take();
        self.cursor_stamp = None;
        if limit == 0 {
            return Ok(Some(Vec::new()));
        }
        let direct = || {
            let options = LogOptions {
                max_count: limit,
                ..Default::default()
            };
            git.history_page(repo, &options, "", start)
                .map(|(rows, _)| Some(rows))
        };
        if limit > packed::capacity(NEXT, 32) {
            return direct();
        }
        if self.index.is_none() && !self.prefetch {
            let started = Instant::now();
            let rows = direct()?;
            if rows.as_ref().is_some_and(|r| r.len() == limit) {
                self.observe_page_time(started.elapsed());
            }
            return Ok(rows);
        }
        let stamp = Stamp::read(git, repo);
        if git.is_cancelled() {
            return Err(GitError::Cancelled);
        }
        if let Some(index) = &self.index {
            if stamp.as_ref() != Some(&index.stamp) {
                self.index = None;
                self.order = None;
                return Ok(None);
            }
            let base = match index.coverage {
                Coverage::MainWindow(start) => start,
                _ => 0,
            };
            let available: usize = index.blocks.iter().map(|b| b.ends.len()).sum();
            if let Some(skip) = start.checked_sub(base)
                && (matches!(index.coverage, Coverage::Full)
                    || skip.saturating_add(limit) <= available)
            {
                let mut result = Vec::new();
                index.replay(git, "", skip, |row| {
                    result.extend(row);
                    if result.len() == limit {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                })?;
                return Ok(Some(result));
            }
            self.index = None;
            if !self.prefetch {
                return direct();
            }
        }
        if let Some(window) = &self.order {
            if stamp.as_ref() != Some(&window.stamp) {
                self.order = None;
                return Ok(None);
            }
            if start < window.start {
                self.order = None;
            } else if window.ids.limited
                && (start - window.start).saturating_add(limit) > window.ids.len
            {
                self.order = if let Some(next) = &window.next
                    && next.start <= start
                {
                    next.take(git)?
                        .filter(|ids| {
                            !ids.limited || (start - next.start).saturating_add(limit) <= ids.len
                        })
                        .map(|ids| {
                            Arc::new(Window {
                                stamp: window.stamp.clone(),
                                start: next.start,
                                ids,
                                next: None,
                            })
                        })
                } else {
                    None
                };
            } else if let Some((available, offer)) = workers
                && available()
                && let Some(advanced) = window.advance(git, start, limit, offer)
            {
                self.order = Some(Arc::new(advanced));
            }
        }
        let Some(stamp) = stamp else {
            return direct();
        };
        if self.order.is_none() {
            let Some(ids) = packed::Ids::read(git, repo, start, ID_BLOCKS)? else {
                return direct();
            };
            self.order = Some(Arc::new(Window {
                stamp: stamp.clone(),
                start,
                ids,
                next: None,
            }));
        }
        let window = self.order.as_ref().unwrap();
        let spare = WINDOW_BLOCKS
            - if window.next.is_some() {
                ID_BLOCKS
            } else {
                window.ids.block_count()
            };
        let extra = spare.min(3) * (limit - 1);
        let input = window.ids.range(start - window.start, limit + extra);
        if input.is_empty() {
            if Stamp::read(git, repo).as_ref() != Some(&stamp) {
                self.order = None;
                return if git.is_cancelled() {
                    Err(GitError::Cancelled)
                } else {
                    Ok(None)
                };
            }
            return Ok(Some(Vec::new()));
        }
        let mut page = Vec::new();
        let mut headers = Index::new(stamp.clone());
        headers.coverage = Coverage::MainWindow(start.saturating_add(limit - 1));
        let mut expected = input.lines();
        let mut valid = true;
        let mut stored = 0;
        let mut stopped = false;
        let output = order::by_id(git, repo, &input).visit_lines(|line| {
            let mut fields = line.split('\0');
            if !matches!(fields.clone().count(), 10 | 11) || fields.next() != expected.next() {
                valid = false;
                return ControlFlow::Break(());
            }
            if page.len() < limit {
                page.extend(parse_log(line));
            }
            // Store only the overlap and the following pages. Do not retain
            // incomplete sets of IDs after a malformed or truncated read.
            if page.len() == limit && extra > 0 {
                if (headers.blocks.len() >= spare && headers.needs_block(line.len()))
                    || !headers.push(line, "")
                {
                    stopped = true;
                    // Out of space. The requested page has already arrived.
                    return ControlFlow::Break(());
                }
                stored += 1;
            }
            ControlFlow::Continue(())
        });
        let output = match output {
            Ok(output) => output,
            Err(GitError::Cancelled) => return Err(GitError::Cancelled),
            Err(_) => {
                self.order = None;
                return direct();
            }
        };
        if Stamp::read(git, repo).as_ref() != Some(&stamp) {
            self.order = None;
            return if git.is_cancelled() {
                Err(GitError::Cancelled)
            } else {
                Ok(None)
            };
        }
        if !output.success || !valid || (!stopped && expected.next().is_some()) {
            self.order = None;
            return direct();
        }
        if stored > 1 {
            self.index = Some(Arc::new(headers));
        }
        Ok(Some(page))
    }
}
