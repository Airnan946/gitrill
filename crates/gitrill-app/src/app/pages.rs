//! Repository history paging. A cursor refers to Git records, not UI rows.
use super::*;
use std::collections::HashMap;
use std::ops::ControlFlow;

use gitrill_model::CommitRows;
use gitrill_ui::graph::GraphRow;

/// Increase the scan window after an empty page. The number of matches
/// delivered per page stays bounded, even when a dense run follows a gap.
const SPARSE_SCAN: usize = 12_000;

#[derive(Debug)]
pub enum PageResult {
    Loaded(Page),
    Refresh,
}

#[derive(Debug)]
pub struct Page {
    cache: gitrill_git::HistoryCache,
    commits: Arc<CommitRows>,
    graph: Arc<Vec<GraphRow>>,
    cursor: usize,
    append: bool,
    more: bool,
    selected: Option<usize>,
}

struct Request {
    cache: Option<gitrill_git::HistoryCache>,
    source: ViewSource,
    filter: FilterRef,
    skip: usize,
    restore_to: usize,
    max_rows: usize,
    preserve: Option<String>,
    previous: Option<Previous>,
}

struct Previous {
    commits: Arc<CommitRows>,
    graph: Arc<Vec<GraphRow>>,
}

impl Request {
    fn new(repo: &OpenRepo, append: bool) -> Self {
        let all = matches!(repo.view.source, ViewSource::All);
        let restore_to = if append { 0 } else { repo.view.cursor };
        let previous = append.then(|| Previous {
            commits: repo
                .view
                .commits
                .as_ref()
                .unwrap_or(&repo.snapshot.commits)
                .clone(),
            graph: repo
                .view
                .graph
                .as_ref()
                .unwrap_or(&repo.default_graph)
                .clone(),
        });
        Self {
            cache: (((all && append)
                || matches!(repo.view.source, ViewSource::Search { method: None, .. }))
                && repo.filter_ref.is_none()
                && repo.snapshot.commits.len() >= DEFAULT_LOG_LIMIT
                && !repo.working.mutating
                && repo.refresh_error.is_none())
            .then(|| {
                let mut cache = repo.view.search_cache.clone();
                if all
                    && append
                    && repo.snapshot.commits.len() == DEFAULT_LOG_LIMIT
                    && let Some(elapsed) = repo.snapshot.first_history_page
                {
                    cache.observe_page_time(elapsed);
                }
                if all || (!append && restore_to == 0 && repo.snapshot.branches.len() > 1) {
                    cache.offer_search_workers(
                        read_budget::history_capacity,
                        read_budget::offer_history_read,
                    );
                }
                cache
            }),
            source: repo.view.source.clone(),
            filter: repo.filter_ref.clone().unwrap_or_default(),
            skip: if !append {
                0
            } else if all {
                repo.snapshot.commits.len()
            } else {
                repo.view.cursor
            },
            restore_to,
            // A sparse view can have a six-digit cursor and only one result.
            // A refresh must not turn that cursor into a result allocation.
            max_rows: if restore_to > 0 {
                repo.commits().len().max(DEFAULT_LOG_LIMIT)
            } else {
                DEFAULT_LOG_LIMIT
            },
            preserve: (restore_to > 0)
                .then(|| repo.selected_commit().map(|c| c.sha.clone()))
                .flatten(),
            previous,
        }
    }

    fn read(
        mut self,
        git: &Git,
        info: &gitrill_git::RepoInfo,
        token: &CancelToken,
    ) -> Result<PageResult, GitError> {
        let filter = std::mem::take(&mut self.filter);
        let mut options = LogOptions {
            revisions: if filter.full_name.is_empty() {
                vec![]
            } else {
                vec![filter.full_name]
            },
            max_count: DEFAULT_LOG_LIMIT,
            paths: filter.path.into_iter().collect(),
            author: filter.author,
            grep: filter.message,
            since: filter.since,
            until: filter.until,
            exclude_paths: filter.exclude_path.into_iter().collect(),
        };
        let append = self.previous.is_some();
        let mut cursor = self.skip;
        let mut page = Vec::new();
        let mut cache = self.cache.take();
        let mut topology = None;
        let more = if let ViewSource::Search {
            query,
            method: None,
        } = &self.source
        {
            // Logical windows control delivery even when the Git layer
            // fills an empty first window from ordered path batches.
            options.max_count = usize::MAX;
            let mut end = if self.restore_to > 0 {
                self.restore_to
            } else {
                cursor.saturating_add(DEFAULT_LOG_LIMIT)
            };
            let mut full = false;
            let skip = cursor;
            let visit = |row| {
                cursor += 1;
                if let Some(commit) = row {
                    page.push(commit);
                }
                if page.len() >= self.max_rows || (cursor == end && !page.is_empty()) {
                    full = true;
                    return ControlFlow::Break(());
                }
                if cursor == end {
                    end = end.saturating_add(SPARSE_SCAN);
                }
                ControlFlow::Continue(())
            };
            if let Some(cache) = cache.as_mut() {
                match cache.visit_page(git, info, query, skip, DEFAULT_LOG_LIMIT, visit)? {
                    gitrill_git::HistoryVisit::Complete(snapshot) => topology = Some(snapshot),
                    gitrill_git::HistoryVisit::Restart => {
                        // A stale cursor or an unverified group of path reads must
                        // restart from zero. A fresh cache has no worker offer, so
                        // this retry runs the single walk and cannot recurse again.
                        self.previous = None;
                        self.skip = 0;
                        self.cache = Some(Default::default());
                        return self.read(git, info, token);
                    }
                }
            } else {
                git.visit_history(info, &options, query, skip, visit)?;
            }
            full
        } else {
            loop {
                if token.is_cancelled() {
                    return Err(cancelled());
                }
                let restoring = self.restore_to.saturating_sub(cursor);
                let mut limit = DEFAULT_LOG_LIMIT.min(self.max_rows - page.len());
                if restoring > 0 {
                    limit = limit.min(restoring);
                }
                let rows = match &self.source {
                    ViewSource::Search {
                        query,
                        method: Some(method),
                    } => git.search_commits_page_in(
                        info,
                        query,
                        *method,
                        &options,
                        cursor..cursor + limit,
                    )?,
                    ViewSource::All if append && cursor > 0 => {
                        // Overlap the last displayed row so a ref move cannot
                        // turn a full duplicate page into an endless retry.
                        options.max_count = limit + 1;
                        let mut rows = if let Some(cache) = cache.as_mut() {
                            let Some(rows) =
                                cache.overlapping_page(git, info, cursor - 1, limit + 1)?
                            else {
                                return Ok(PageResult::Refresh);
                            };
                            rows
                        } else {
                            git.history_page(info, &options, "", cursor - 1)?.0
                        };
                        let last = self.previous.as_ref().and_then(|p| p.commits.last());
                        // The SHA can stay put while decorations or mapped
                        // identities change before a watcher has fired.
                        if rows.first() != last {
                            return Ok(PageResult::Refresh);
                        }
                        rows.remove(0);
                        rows
                    }
                    _ => {
                        options.max_count = limit;
                        git.history_page(info, &options, "", cursor)?.0
                    }
                };
                let n = rows.len();
                cursor += n;
                page.extend(rows);
                if n < limit || page.len() >= self.max_rows || cursor >= self.restore_to {
                    break n == limit;
                }
            }
        };
        if token.is_cancelled() {
            return Err(cancelled());
        }
        let old = self.previous.as_ref().map(|p| p.commits.as_ref());
        let mut seen = HashSet::new();
        if !page.is_empty() {
            if matches!(self.source, ViewSource::All) {
                // Only the new page needs an index. Do not clone every prior
                // object ID to detect an overlap with an immutable prefix.
                let incoming: HashSet<_> = page.iter().map(|c| c.sha.as_str()).collect();
                if incoming.len() != page.len()
                    || old
                        .is_some_and(|rows| rows.iter().any(|c| incoming.contains(c.sha.as_str())))
                {
                    return Ok(PageResult::Refresh);
                }
            } else {
                seen.reserve(old.map_or(0, CommitRows::len) + page.len());
                if let Some(rows) = old {
                    seen.extend(rows.iter().map(|c| c.sha.clone()));
                }
                page.retain(|commit| seen.insert(commit.sha.clone()));
            }
        }
        if page.is_empty()
            && let Some(previous) = self.previous
        {
            // The last page may be an empty probe or contain only duplicates.
            // Its cursor is new, but the rows and topology are unchanged.
            return Ok(PageResult::Loaded(Page {
                cache: cache.unwrap_or_default(),
                commits: previous.commits,
                graph: previous.graph,
                cursor,
                append: true,
                more,
                selected: None,
            }));
        }
        let mut commits = old.cloned().unwrap_or_default();
        commits.push_page(page);
        // A direct chain has no hidden edges to recover. Restrict this
        // shortcut to walks with original parents in child-before-parent order.
        let direct = matches!(self.source, ViewSource::Search { method: None, .. })
            && options.paths.is_empty()
            && options.exclude_paths.is_empty()
            && direct_parents_visible(commits.iter(), &seen);
        let bridges = if matches!(self.source, ViewSource::All) || direct {
            HashMap::new()
        } else if cache
            .as_ref()
            .is_some_and(gitrill_git::HistoryCache::is_linear)
        {
            commits
                .iter()
                .zip(commits.iter().skip(1))
                .filter(|(child, parent)| !child.parents.contains(&parent.sha))
                .map(|(child, parent)| (child.sha.clone(), vec![parent.sha.clone()]))
                .collect()
        } else if let Some(topology) = topology
            && let Some(links) = topology.bridges(git, info, &seen)?
        {
            links
        } else {
            git.history_bridges(info, &seen)?
        };
        let previous = self
            .previous
            .as_ref()
            .map_or(&[][..], |p| p.graph.as_slice());
        // Only the unfiltered main history has unchanged rows and direct
        // parent edges. A filtered page may replace earlier projected edges.
        let graph = if matches!(self.source, ViewSource::All)
            && cache.is_some()
            && !previous.is_empty()
            && old.is_some_and(|rows| rows.len() == previous.len())
        {
            graph::append_history_until_cancelled(&commits, previous, || token.is_cancelled())
        } else {
            graph::layout_history_until_cancelled(&commits, &bridges, previous, || {
                token.is_cancelled()
            })
        }
        .ok_or_else(cancelled)?;
        let selected = self
            .preserve
            .and_then(|id| commits.iter().position(|c| c.sha == id))
            .or_else(|| (!commits.is_empty()).then_some(0));
        Ok(PageResult::Loaded(Page {
            cache: cache.unwrap_or_default(),
            commits: Arc::new(commits),
            graph: Arc::new(graph),
            cursor,
            append,
            more,
            selected,
        }))
    }
}

fn direct_parents_visible<'a>(
    mut commits: impl DoubleEndedIterator<Item = &'a Commit>,
    seen: &HashSet<String>,
) -> bool {
    // Older ancestors of the last visible commit cannot lead back into this page.
    commits.next_back();
    commits.all(|c| c.parents.iter().all(|p| seen.contains(p)))
}

fn cancelled() -> GitError {
    GitError::Io("History read cancelled".into())
}

fn clear_filtered_results(repo: &mut OpenRepo) {
    // None would expose the unfiltered snapshot under the new query.
    repo.view.commits = Some(Arc::default());
    repo.view.graph = Some(Arc::default());
    repo.view.more = false;
    repo.view.cursor = 0;
    repo.view.trace = None;
    repo.selected_commit = None;
    repo.detail = DetailState::default();
}

impl GitRillApp {
    pub(super) fn start_view(&mut self, waker: &Waker, index: usize) {
        let repo = &mut self.repos[index];
        repo.view.cancel();
        repo.view.error = None;
        repo.pending_history_row = Some(0);
        if matches!(repo.view.source, ViewSource::All) {
            repo.view.cursor = 0;
            repo.view.trace = None;
            repo.view.commits = None;
            repo.view.graph = None;
            repo.selected_commit = (!repo.snapshot.commits.is_empty()).then_some(0);
            repo.detail = DetailState::default();
            self.request_detail_if_needed(waker, index);
        } else {
            clear_filtered_results(repo);
            self.load_page(waker, index, false);
        }
    }

    pub(super) fn load_page(&mut self, waker: &Waker, index: usize, append: bool) {
        let defaults = self.git_defaults();
        let repo = &mut self.repos[index];
        if repo.view.loading {
            return;
        }
        let request = Request::new(repo, append);
        let info = repo.snapshot.info.clone();
        let root = repo.path.clone();
        let token = CancelToken::new();
        let generation = request_id();
        repo.view.generation = generation;
        repo.view.loading = true;
        repo.view.appending = append;
        repo.view.error = None;
        repo.view.token = Some(token.clone());
        let sender = self.task_tx.clone();
        let waker = waker.clone();
        read_budget::read(
            token,
            move |token| {
                discover_git(defaults)
                    .and_then(|git| request.read(&git.with_cancel(token.clone()), &info, &token))
                    .map_err(|e| e.to_string())
            },
            move |result| {
                let _ = sender.send(BackgroundResult::ViewLoaded {
                    root,
                    generation,
                    result,
                });
                waker.wake();
            },
        );
    }

    pub(super) fn finish_page(
        &mut self,
        index: usize,
        result: Result<PageResult, String>,
        waker: &Waker,
    ) {
        let repo = &mut self.repos[index];
        repo.view.loading = false;
        repo.view.token = None;
        let page = match result {
            Ok(PageResult::Loaded(p)) => p,
            Ok(PageResult::Refresh) => {
                if !repo.working.mutating && !self.loading.contains_key(&repo.path) {
                    // Do not let the visible footer launch another copy of the
                    // same request while the snapshot is being replaced.
                    repo.history_more = false;
                    self.start_refresh(waker, index);
                }
                return;
            }
            Err(e) => {
                // A refresh may still have the old rows and cursor. Only a
                // failed append can safely resume from a displayed prefix.
                if !repo.view.appending && !matches!(repo.view.source, ViewSource::All) {
                    clear_filtered_results(repo);
                }
                repo.view.error = Some(e);
                return;
            }
        };
        repo.view.search_cache = page.cache;
        let all = matches!(repo.view.source, ViewSource::All);
        if all {
            repo.history_more = page.more;
            repo.snapshot.commits = page.commits;
            repo.default_graph = page.graph;
        } else {
            repo.view.cursor = page.cursor;
            repo.view.more = page.more;
            repo.view.commits = Some(page.commits);
            repo.view.graph = Some(page.graph);
        }
        if !page.append {
            repo.selected_commit = page.selected;
            repo.detail = DetailState::default();
            self.request_detail_if_needed(waker, index);
        }
    }
}

#[cfg(test)]
mod tests;
