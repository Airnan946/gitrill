//! Bounded, immutable data for an unfiltered search or a main history window.
//! Partial coverage is explicit. Never use an incomplete walk as a full index.
use super::*;
use std::borrow::Cow;
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

mod batches;
mod order;
mod packed;
mod preload;
mod topology;
mod window;
pub use topology::HistoryTopology;

pub(super) const BLOCK_BYTES: usize = 256 * 1024;
const SLOW_SEARCH_PAGE: Duration = Duration::from_millis(250);
const WINDOW_PAGES: usize = 8;
const ROWS: usize = 2048;
const MAX_BLOCKS: usize = 120;
const MAX_REFS: usize = 256 * 1024;
const BLOCK_COST: usize = BLOCK_BYTES + ROWS * size_of::<(u32, u32)>();
const MAX_BYTES: usize = MAX_BLOCKS * BLOCK_COST;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

pub enum HistoryVisit {
    Complete(HistoryTopology),
    /// History changed or a read could not be verified. Discard all visited rows.
    Restart,
}

#[derive(Default, Clone)]
pub struct HistoryCache {
    index: Option<Arc<Index>>,
    order: Option<Arc<window::Window>>,
    // A sparse or fast page may drop all blocks. Its input offset still
    // belongs to one history, even if the last visible match hasn't moved.
    cursor_stamp: Option<Arc<Stamp>>,
    prefetch: bool,
    workers: Option<(fn() -> bool, batches::Offer)>,
}

impl std::fmt::Debug for HistoryCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryCache")
            .field("reserved_bytes", &self.reserved_bytes())
            .finish()
    }
}

impl HistoryCache {
    /// Permit one history request to offer path or order reads to idle workers.
    /// Check capacity before selecting the ordered walk. The offer
    /// must recheck capacity and run accepted jobs independently.
    pub fn offer_search_workers(
        &mut self,
        available: fn() -> bool,
        offer: fn(Box<dyn FnOnce() + Send>) -> bool,
    ) {
        self.workers = Some((available, offer));
    }

    /// Data blocks and row offsets only, excluding reference stamps and allocator overhead.
    pub fn reserved_bytes(&self) -> usize {
        self.index.as_ref().map_or(0, |i| i.bytes) + self.order.as_ref().map_or(0, |w| w.bytes())
    }

    /// True only if the entire walk was one uninterrupted chain ending at a
    /// root. Then the next match in date order is the nearest visible ancestor.
    pub fn is_linear(&self) -> bool {
        self.index.as_ref().is_some_and(|index| {
            matches!(index.coverage, Coverage::Full) && index.expected_parent.as_deref() == Some("")
        })
    }

    /// Ordinary callers publish only complete histories.
    pub fn visit(
        &mut self,
        git: &Git,
        repo: &RepoInfo,
        query: &str,
        skip: usize,
        visit: impl FnMut(Option<Commit>) -> ControlFlow<()> + Send,
    ) -> Result<HistoryVisit, GitError> {
        self.visit_page(git, repo, query, skip, 0, visit)
    }

    /// On a slow first page, keep the exact prefix only for continuation.
    /// Do not delay the first results for speculative path reads. Prefetch
    /// only after an explicit append, and never treat the prefix as EOF.
    pub fn visit_page(
        &mut self,
        git: &Git,
        repo: &RepoInfo,
        query: &str,
        skip: usize,
        page_size: usize,
        mut visit: impl FnMut(Option<Commit>) -> ControlFlow<()> + Send,
    ) -> Result<HistoryVisit, GitError> {
        let workers = self.workers.take().filter(|_| skip == 0 && page_size > 0);
        self.order = None;
        let query = query.trim().to_lowercase();
        let stamp = Stamp::read(git, repo);
        if git.is_cancelled() {
            return Err(GitError::Cancelled);
        }
        let mut start = skip;
        let mut target = 0;
        let previous = self
            .index
            .as_ref()
            .map(|index| &index.stamp)
            .or(self.cursor_stamp.as_ref());
        let current = previous == stamp.as_ref();
        let continuing = skip != 0 && previous.is_some();
        if continuing && !current {
            return Ok(HistoryVisit::Restart);
        }
        if let Some(index) = &self.index
            && current
        {
            match index.coverage {
                Coverage::Full => {
                    index.replay(git, &query, skip, visit)?;
                    return Ok(HistoryVisit::Complete(HistoryTopology(Some(index.clone()))));
                }
                Coverage::SearchPrefix(end) if skip != 0 => {
                    if skip < end && index.replay(git, &query, skip, &mut visit)? {
                        return Ok(HistoryVisit::Complete(HistoryTopology(Some(index.clone()))));
                    }
                    // A sparse logical page may span the prefix boundary.
                    start = end.max(skip);
                    if skip == end && end == page_size {
                        // A single walk from zero keeps all original parents
                        // together without copying or mutating the old blocks.
                        start = 0;
                        target = page_size.saturating_mul(WINDOW_PAGES);
                    }
                }
                Coverage::MainWindow(_) if skip != 0 => return Ok(HistoryVisit::Restart),
                _ => {}
            }
        }
        if skip == 0 {
            self.index = None;
        }
        let options = LogOptions {
            max_count: usize::MAX,
            ..Default::default()
        };
        let mut building = stamp
            .as_ref()
            .filter(|_| start == 0)
            .cloned()
            .map(Index::new);
        let mut scanned = start;
        let mut stopped = false;
        let began = Instant::now();
        let mut accept = |row, retaining: bool| {
            scanned += 1;
            if scanned > skip && !stopped {
                stopped = visit(row).is_break();
            }
            if stopped && (!retaining || scanned >= target) {
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        };
        // A single ordered walk supplies both the first page and any
        // continuation. Saturated pools retain the plain streaming walk.
        let worker = workers.filter(|(available, _)| building.is_some() && available());
        let grouped = worker.is_some();
        let complete = if let Some((_, offer)) = worker {
            match batches::search(
                git,
                repo,
                &query,
                page_size,
                offer,
                &mut building,
                &mut accept,
            )? {
                batches::Outcome::Complete => true,
                batches::Outcome::Stopped => false,
                batches::Outcome::Retry => return Ok(HistoryVisit::Restart),
            }
        } else {
            git.scan_history(repo, &options, &query, start, &mut building, &mut accept)?
        };
        let slow_first = skip == 0
            && page_size > 0
            && scanned == page_size
            && (self.prefetch || began.elapsed() >= SLOW_SEARCH_PAGE);
        let window = slow_first || (target > 0 && scanned == target);
        // A prefix and a live suffix must describe the same history. Even
        // if the budget ran out while extending, do not mix two snapshots.
        let after = if building.is_some() || continuing || grouped {
            Stamp::read(git, repo)
        } else {
            None
        };
        if git.is_cancelled() {
            return Err(GitError::Cancelled);
        }
        if (continuing || grouped) && after != stamp {
            return Ok(HistoryVisit::Restart);
        }
        let mut verified = building
            .filter(|index| !index.blocks.is_empty() && after.as_ref() == Some(&index.stamp));
        if complete && let Some(index) = &mut verified {
            index.finish_compaction(git)?;
        }
        let snapshot = verified.map(|mut index| {
            if !complete {
                index.coverage = Coverage::SearchPrefix(scanned);
            }
            Arc::new(index)
        });
        self.index = if complete || window {
            snapshot.clone()
        } else {
            None
        };
        // Stopping exactly on the last record still leaves the caller
        // with a full page and a pending end-of-history probe.
        self.cursor_stamp = if page_size > 0 && stopped && self.index.is_none() {
            stamp
        } else {
            None
        };
        Ok(HistoryVisit::Complete(HistoryTopology(snapshot)))
    }
}

// Ordinary local checkouts only. Linked worktrees, alternate identity files,
// grafts, shallow boundaries and custom formatting need a fresh walk.
#[derive(PartialEq, Eq)]
struct Stamp {
    repo: RepoInfo,
    program: PathBuf,
    head: Vec<u8>,
    refs: Vec<u8>,
    mailmap: Option<Vec<u8>>,
}

impl Stamp {
    fn read(git: &Git, repo: &RepoInfo) -> Option<Arc<Self>> {
        if repo.bare
            || ["commondir", "worktrees", "shallow", "info/grafts"]
                .iter()
                .any(|path| !absent(&repo.git_dir.join(path)))
        {
            return None;
        }
        // A checkout can change .mailmap without moving any ref. Compare
        // bytes, including missing vs empty, never just length and mtime.
        let map_path = repo.root.join(".mailmap");
        let mailmap = match map_path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Ok(meta) if meta.is_file() && meta.len() <= 65536 => {
                let mut bytes = Vec::new();
                std::fs::File::open(&map_path)
                    .ok()?
                    .take(65537)
                    .read_to_end(&mut bytes)
                    .ok()?;
                if bytes.len() as u64 != meta.len() {
                    return None;
                }
                Some(bytes)
            }
            _ => return None,
        };
        let head_path = repo.git_dir.join("HEAD");
        if !head_path.symlink_metadata().ok()?.is_file() {
            return None;
        }
        let mut head = Vec::new();
        std::fs::File::open(head_path)
            .ok()?
            .take(4097)
            .read_to_end(&mut head)
            .ok()?;
        if head.is_empty() || head.len() > 4096 {
            return None;
        }
        // Query names only. A non-default configuration can change identities,
        // paths or decoration text without a ref changing.
        const CUSTOM_LOG: &str = concat!(
            r"^(mailmap\.|i18n\.|log\.(excludedecoration|showroot|diffmerges)|",
            r"diff\.(renames|renamelimit|orderfile|relative)|core\.(abbrev|usereplacerefs))"
        );
        let settings = git
            .command(&repo.root)
            .args(["config", "--name-only", "--get-regexp", CUSTOM_LOG])
            .run_bytes_prefix(1)
            .ok()?;
        if settings.code != Some(1) || !settings.stdout.is_empty() || !settings.stderr.is_empty() {
            return None;
        }
        let refs = git
            .command(&repo.root)
            .args([
                "for-each-ref",
                "--format=%(refname)%00%(objectname)%00%(symref)",
            ])
            .run_bytes_prefix(MAX_REFS + 1)
            .ok()?;
        if !refs.success || !refs.stderr.is_empty() || refs.stdout.len() > MAX_REFS {
            return None;
        }
        Some(Arc::new(Self {
            repo: repo.clone(),
            program: git.program().to_owned(),
            head,
            refs: refs.stdout,
            mailmap,
        }))
    }
}

fn absent(path: &Path) -> bool {
    matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

#[derive(Clone, Copy)]
enum Coverage {
    Full,
    MainWindow(usize),   // start, headers only
    SearchPrefix(usize), // exclusive end, includes paths
}

pub(super) struct Index {
    stamp: Arc<Stamp>,
    coverage: Coverage,
    blocks: Vec<Block>,
    bytes: usize,
    next_compact: usize,
    // While building, compare the preceding %P with the next %H. A merge,
    // second tip, or missing parent permanently rules out the linear shortcut.
    expected_parent: Option<String>,
}

impl Index {
    fn new(stamp: Arc<Stamp>) -> Self {
        Self {
            stamp,
            coverage: Coverage::Full,
            blocks: Vec::new(),
            bytes: 0,
            next_compact: 0,
            expected_parent: Some(String::new()),
        }
    }

    fn compact_next(&mut self) -> bool {
        let Some(block) = self.blocks.get_mut(self.next_compact) else {
            return false;
        };
        self.next_compact += 1;
        self.bytes -= block.compact();
        true
    }

    fn reserve_next(&mut self) -> Option<Block> {
        // Either limit can bind first. Attempt at most four sealed blocks
        // per allocation even for poorly compressible content.
        for attempt in 0..=4 {
            if self.bytes + BLOCK_COST <= MAX_BYTES
                && let Some(block) = Block::reserve()
            {
                return Some(block);
            }
            if attempt == 4 || !self.compact_next() {
                break;
            }
        }
        None
    }

    fn finish_compaction(&mut self, git: &Git) -> Result<(), GitError> {
        // A walk that already needed compression can otherwise monopolize
        // half the process budget for the lifetime of the tab. Leave short
        // walks on the fast uncompressed path.
        if self.next_compact == 0 {
            return Ok(());
        }
        while self.bytes > MAX_BYTES / 2 {
            if git.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            if !self.compact_next() {
                break;
            }
        }
        Ok(())
    }

    fn needs_block(&self, len: usize) -> bool {
        self.blocks
            .last()
            .is_none_or(|b| b.ends.len() == ROWS || b.data.len() + len > BLOCK_BYTES)
    }

    pub(super) fn push(&mut self, header: &str, keys: &str) -> bool {
        if let Some(expected) = &mut self.expected_parent {
            let mut fields = header.split('\0');
            let sha = fields.next().unwrap_or_default();
            if let Some(parent) = fields.next()
                && (self.blocks.is_empty() || sha == expected)
                && !parent.contains(' ')
            {
                expected.clear();
                expected.push_str(parent);
            } else {
                self.expected_parent = None;
            }
        }
        let len = header.len() + keys.len();
        if len > BLOCK_BYTES {
            return false;
        }
        if self.needs_block(len) {
            let Some(block) = self.reserve_next() else {
                return false;
            };
            self.bytes += BLOCK_COST;
            self.blocks.push(block);
        }
        let block = self.blocks.last_mut().unwrap();
        block.data.push_str(header);
        let split = block.data.len() as u32;
        block.data.push_str(keys);
        block.ends.push((split, block.data.len() as u32));
        true
    }

    // True if the visitor stopped, false if it needs more records.
    fn replay(
        &self,
        git: &Git,
        query: &str,
        mut skip: usize,
        mut visit: impl FnMut(Option<Commit>) -> ControlFlow<()>,
    ) -> Result<bool, GitError> {
        let eligible = !query.contains('\0');
        for block in &self.blocks {
            if git.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            if skip >= block.ends.len() {
                skip -= block.ends.len();
                continue;
            }
            let data = block.text()?;
            let mut start = if skip == 0 {
                0
            } else {
                block.ends[skip - 1].1 as usize
            };
            for &(split, end) in &block.ends[skip..] {
                let row = if eligible && data[split as usize..end as usize].contains(query) {
                    parse_log(&data[start..split as usize]).pop()
                } else {
                    None
                };
                let decision = visit(row);
                if git.is_cancelled() {
                    return Err(GitError::Cancelled);
                }
                if decision.is_break() {
                    return Ok(true);
                }
                start = end as usize;
            }
            skip = 0;
        }
        Ok(false)
    }
}

struct Block {
    // Concatenate each original log header and its NUL-separated folded keys.
    data: String,
    packed: Option<Box<[u8]>>,
    ends: Vec<(u32, u32)>,
}

fn reserve_bytes(bytes: usize) -> Option<()> {
    // Shared by in-flight builders and live sessions. Arc clones do not reserve twice.
    let mut n = LIVE_BYTES.load(Ordering::Relaxed);
    loop {
        if n + bytes > MAX_BYTES * 2 {
            return None;
        }
        match LIVE_BYTES.compare_exchange_weak(n, n + bytes, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(current) => n = current,
        }
    }
    Some(())
}

impl Block {
    fn reserve() -> Option<Self> {
        reserve_bytes(BLOCK_COST)?;
        Some(Self {
            data: String::with_capacity(BLOCK_BYTES),
            packed: None,
            ends: Vec::with_capacity(ROWS),
        })
    }

    fn bytes(&self) -> usize {
        self.data.capacity()
            + self.packed.as_ref().map_or(0, |b| b.len())
            + self.ends.capacity() * size_of::<(u32, u32)>()
    }

    fn compact(&mut self) -> usize {
        let before = self.bytes();
        let packed = miniz_oxide::deflate::compress_to_vec(self.data.as_bytes(), 1);
        if packed.len() < self.data.capacity() {
            self.packed = Some(packed.into_boxed_slice());
            self.data = String::new();
        }
        self.ends.shrink_to_fit();
        let saved = before - self.bytes();
        LIVE_BYTES.fetch_sub(saved, Ordering::Relaxed);
        saved
    }

    fn text(&self) -> Result<Cow<'_, str>, GitError> {
        let Some(compressed) = &self.packed else {
            return Ok(Cow::Borrowed(&self.data));
        };
        let invalid = || GitError::Io("Invalid history cache block".into());
        let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(compressed, BLOCK_BYTES)
            .map_err(|_| invalid())?;
        if raw.len() != self.ends.last().map_or(0, |&(_, end)| end as usize) {
            return Err(invalid());
        }
        String::from_utf8(raw)
            .map(Cow::Owned)
            .map_err(|_| invalid())
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        LIVE_BYTES.fetch_sub(self.bytes(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_sealed_block_round_trips_and_releases_only_retained_bytes() {
        let _guard = SERIAL.lock().unwrap();
        let mut block = Block::reserve().unwrap();
        let input = "歷史".repeat(BLOCK_BYTES / 6);
        block.data.push_str(&input);
        block.ends.push((0, input.len() as u32));
        let saved = block.compact();
        assert!(saved > BLOCK_COST / 2);
        assert_eq!(block.text().unwrap(), input);
        assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), BLOCK_COST - saved);
        block.ends[0].1 -= 1;
        assert!(block.text().is_err());
        drop(block);
        assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn replay_crosses_compressed_blocks_at_exact_capacity_and_obeys_skip() {
        let _guard = SERIAL.lock().unwrap();
        let git = Git::discover().unwrap();
        let mut index = Index::new(Arc::new(Stamp {
            repo: RepoInfo {
                root: PathBuf::new(),
                git_dir: PathBuf::new(),
                bare: false,
            },
            program: git.program().to_owned(),
            head: vec![],
            refs: vec![],
            mailmap: None,
        }));
        let rows = (MAX_BLOCKS + 3) * 2;
        for i in 0..rows {
            let header = format!("{i}\0\0\0author\0mail\0a\0name\0email\0b\0needle");
            let keys = format!("needle\0{}", "x".repeat(BLOCK_BYTES / 2 - header.len() - 7));
            assert!(index.push(&header, &keys));
        }
        assert!(index.bytes <= MAX_BYTES);
        assert!(index.blocks[0].packed.is_some());
        let token = crate::CancelToken::new();
        token.cancel();
        assert!(matches!(
            index.finish_compaction(&git.clone().with_cancel(token)),
            Err(GitError::Cancelled)
        ));
        index.finish_compaction(&git).unwrap();
        assert!(index.bytes <= MAX_BYTES / 2);
        assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), index.bytes);
        let mut next = 1;
        index
            .replay(&git, "needle", next, |row| {
                assert_eq!(row.unwrap().sha, next.to_string());
                next += 1;
                ControlFlow::Continue(())
            })
            .unwrap();
        assert_eq!(next, rows);
        drop(index);
        assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn builders_and_clones_share_one_block_budget_until_last_release() {
        let _guard = SERIAL.lock().unwrap();
        let mut blocks: Vec<_> = (0..MAX_BLOCKS * 2)
            .map(|_| Block::reserve().unwrap())
            .collect();
        assert!(Block::reserve().is_none());
        let held = Arc::new(blocks.pop().unwrap());
        let clone = held.clone();
        drop(held);
        assert!(Block::reserve().is_none());
        drop(clone);
        assert!(Block::reserve().is_some());
        drop(blocks);
        assert_eq!(LIVE_BYTES.load(Ordering::Relaxed), 0);
    }
}
