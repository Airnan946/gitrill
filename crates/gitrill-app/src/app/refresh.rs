//! Repository reads keep their watcher for the entire session. A pending
//! event is consumed only when the previous read or write has settled.
use super::*;
use gitrill_state::{RefreshScope, RepoSnapshot};

// A broader request arriving mid-read belongs to that read. Removing the
// reservation on close or after a write also discards its queued upgrade.
pub(super) struct Load {
    pub(super) id: u64,
    pub(super) token: CancelToken,
    required: RefreshScope,
}

pub struct Loaded {
    pub snapshot: RepoSnapshot,
    pub watcher: Option<RepositoryWatcher>,
    pub graph: Vec<graph::GraphRow>,
}
impl std::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loaded")
            .field("watching", &self.watcher.is_some())
            .finish_non_exhaustive()
    }
}

// All working-copy events drained in one pass use the same Git settings.
// Only the executable check is shared. Each read has its own cancellation token.
struct WorkingBatch {
    defaults: GitDefaults,
    git: std::sync::OnceLock<Result<Git, GitError>>,
}

impl GitRillApp {
    pub(super) fn begin_load(&mut self, path: &Path, required: RefreshScope) -> (u64, CancelToken) {
        let id = request_id();
        let token = CancelToken::new();
        self.loading.insert(
            path.to_owned(),
            Load {
                id,
                token: token.clone(),
                required,
            },
        );
        (id, token)
    }

    fn require_full_if_loading(&mut self, path: &Path) -> bool {
        let Some(load) = self.loading.get_mut(path) else {
            return false;
        };
        load.required = RefreshScope::ALL;
        true
    }

    fn take_load(&mut self, path: &Path, request: u64) -> Option<RefreshScope> {
        if self.loading.get(path)?.id != request {
            return None;
        }
        self.loading.remove(path).map(|load| load.required)
    }

    pub(super) fn open_placed(
        &mut self,
        waker: Waker,
        path: PathBuf,
        placement: repo_fields::Placement,
    ) {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        self.home.placements.insert(key, placement);
        self.start_open(waker, path);
    }

    pub(super) fn start_open(&mut self, waker: Waker, path: PathBuf) {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        self.navigation.destination = Some(key.clone());
        self.home.opening.insert(key.clone());
        if self.require_full_if_loading(&key) {
            return;
        }
        self.error = None;
        self.spawn_repo_load(waker, key, path, None);
    }

    pub(super) fn start_refresh(&mut self, waker: &Waker, index: usize) {
        let Some(root) = self.repos.get(index).map(|repo| repo.path.clone()) else {
            return;
        };
        if self.require_full_if_loading(&root) {
            return;
        }
        self.spawn_repo_load(waker.clone(), root.clone(), root, None);
    }

    pub(super) fn apply_snapshot(
        &mut self,
        waker: &Waker,
        request: u64,
        request_path: PathBuf,
        result: Result<Box<Loaded>, GitError>,
    ) {
        if self.take_load(&request_path, request).is_none() {
            return;
        }
        self.finish_write(&request_path, result.is_err());
        let opening = self.home.opening.remove(&request_path);
        let activate = opening && self.navigation.destination.as_ref() == Some(&request_path);
        if activate {
            self.navigation.destination = None;
        }
        match result {
            Ok(loaded) => {
                let Loaded {
                    snapshot,
                    watcher,
                    graph,
                } = *loaded;
                let root = snapshot.info.root.clone();
                if opening {
                    self.home.invalidate_library();
                }
                if opening && !self.home.is_sample(&root) {
                    if let Some(placement) = self.home.placements.remove(&request_path) {
                        placement.apply(&mut self.prefs, &root);
                    }
                    self.remember_open(&root, request);
                    self.save_preferences();
                }
                let existing = self.repos.iter().position(|repo| repo.path == root);
                // A superseded open may contribute to recents, never a hidden session.
                if !activate && existing.is_none() {
                    return;
                }
                if let Some(index) = existing
                    && (root != request_path || request < self.repos[index].session)
                {
                    // An alias request must never publish a snapshot over a live session.
                    if activate {
                        self.show_repo(index);
                    }
                    if !self.repos[index].working.mutating {
                        self.start_refresh(waker, index);
                    }
                    return;
                }
                let index = if let Some(index) = existing {
                    let previous_sha = self.repos[index]
                        .selected_commit()
                        .map(|commit| commit.sha.clone());
                    let previous_change_path = self.repos[index]
                        .selected_change()
                        .map(|change| change.path.clone());
                    let working_mode = self.repos[index].mode == RepoMode::WorkingCopy;
                    let rerun_view;
                    {
                        let repo = &mut self.repos[index];
                        repo.view.cancel();
                        repo.view.search_cache = Default::default();
                        repo.history_more = snapshot.commits.len() >= DEFAULT_LOG_LIMIT;
                        if let Some(draft) = &mut repo.working.amend {
                            draft.refresh(&snapshot);
                        }
                        repo.working.amend_refresh_failed = false;
                        repo.snapshot = snapshot;
                        repo.revisions.invalidate();
                        repo.outline.rows.clear();
                        repo.default_graph = graph.into();
                        if watcher.is_some() {
                            repo.watcher = watcher;
                        }
                        repo.refresh_error = None;
                        if !repo.commit_template_applied
                            && let Some(template) = repo.snapshot.commit_template.clone()
                        {
                            if repo.commit_message.is_empty() {
                                repo.commit_message = template;
                            }
                            repo.commit_template_applied = true;
                        }
                        rerun_view = !matches!(repo.view.source, ViewSource::All);
                        if rerun_view {
                            repo.view.loading = false;
                            repo.view.error = None;
                        } else {
                            repo.view.commits = None;
                            repo.view.graph = None;
                            repo.view.loading = false;
                            repo.view.error = None;
                            repo.selected_commit = previous_sha
                                .and_then(|sha| {
                                    repo.snapshot
                                        .commits
                                        .iter()
                                        .position(|commit| commit.sha == sha)
                                })
                                .or_else(|| (!repo.snapshot.commits.is_empty()).then_some(0));
                            repo.detail = DetailState::default();
                        }
                        reset_working(repo, previous_change_path);
                    }
                    if rerun_view {
                        self.load_page(waker, index, false);
                    }
                    if working_mode {
                        self.request_working_diff(waker, index);
                    }
                    index
                } else {
                    let mut opened = OpenRepo::with_graph(snapshot, watcher, graph);
                    opened.session = request;
                    opened.working.mutating = self.writes.contains_key(&root);
                    if self.home.is_sample(&root) {
                        opened.selected_commit = opened
                            .snapshot
                            .commits
                            .iter()
                            .position(|c| c.subject == "Highlight matches in search results")
                            .or(opened.selected_commit);
                    }
                    self.replace_repository(opened);
                    0
                };
                self.error = None;
                if activate {
                    self.show_repo(index);
                }
                self.request_detail_if_needed(waker, index);
            }
            Err(error) => {
                self.request_recent_check();
                if let Some(repo) = self.repos.iter_mut().find(|r| r.path == request_path) {
                    repo.working.amend_refresh_failed = true;
                    repo.refresh_error =
                        Some(t!("refresh-failed", error = error.to_string()).to_string());
                }
                if activate {
                    self.home.failed(request_path, error);
                } else if opening {
                    self.home.placements.remove(&request_path);
                    self.pending_toast = Some(error.to_string());
                } else if !self.repos.iter().any(|r| r.path == request_path) {
                    self.error = Some(error.to_string());
                }
            }
        }
    }

    pub(super) fn poll_watchers(&mut self, waker: &Waker) {
        let mut working_batch = None;
        for index in 0..self.repos.len() {
            let repo = &self.repos[index];
            if repo.working.mutating || self.loading.contains_key(&repo.path) {
                continue;
            }
            let Some(watcher) = repo.watcher.as_ref() else {
                continue;
            };
            let scope = watcher.drain();
            if scope.is_empty() {
                continue;
            }
            if scope == RefreshScope::WORKING_COPY
                && !repo.snapshot.info.bare
                && repo.snapshot.submodules.is_empty()
                && !repo.snapshot.operation.is_active()
                && repo.refresh_error.is_none()
            {
                let batch = working_batch.get_or_insert_with(|| {
                    Arc::new(WorkingBatch {
                        defaults: self.git_defaults(),
                        git: Default::default(),
                    })
                });
                self.refresh_working(waker, index, batch.clone());
            } else {
                self.start_refresh(waker, index);
            }
        }
    }

    fn refresh_working(&mut self, waker: &Waker, index: usize, batch: Arc<WorkingBatch>) {
        let repo = &self.repos[index];
        let session = repo.session;
        let info = repo.snapshot.info.clone();
        let branch = repo.snapshot.branch.clone();
        let head = repo.snapshot.head.clone();
        let (request, token) = self.begin_load(&info.root, RefreshScope::WORKING_COPY);
        let sender = self.task_tx.clone();
        let waker = waker.clone();
        let root = info.root.clone();
        read_budget::read(
            token,
            move |token| {
                batch
                    .git
                    .get_or_init(|| discover_git(batch.defaults.clone()))
                    .clone()
                    .and_then(|git| {
                        let git = git.with_cancel(token);
                        let changes =
                            git.status_for_refresh(&info, branch.as_deref(), head.as_deref())?;
                        if git.operation(&info)?.is_active() {
                            return Err(GitError::Io("Repository operation changed".into()));
                        }
                        Ok(changes)
                    })
            },
            move |result| {
                let _ = sender.send(BackgroundResult::WorkingLoaded {
                    request,
                    root,
                    session,
                    result,
                });
                waker.wake();
            },
        );
    }

    pub(super) fn apply_working(
        &mut self,
        waker: &Waker,
        request: u64,
        root: PathBuf,
        session: u64,
        result: Result<Vec<Change>, GitError>,
    ) {
        let Some(index) = self
            .repos
            .iter()
            .position(|r| r.path == root && r.session == session)
        else {
            return;
        };
        let Some(required) = self.take_load(&root, request) else {
            return;
        };
        let (RefreshScope::WORKING_COPY, Ok(changes)) = (required, result) else {
            self.start_refresh(waker, index);
            return;
        };
        let repo = &mut self.repos[index];
        let path = repo.selected_change().map(|change| change.path.clone());
        repo.snapshot.changes = changes;
        reset_working(repo, path);
        if repo.mode == RepoMode::WorkingCopy {
            self.request_working_diff(waker, index);
        }
    }

    pub(super) fn spawn_repo_load(
        &mut self,
        waker: Waker,
        request_path: PathBuf,
        path: PathBuf,
        trust: Option<PathBuf>,
    ) {
        let (request, token) = self.begin_load(&request_path, RefreshScope::ALL);
        let current = self.repos.iter().find(|repo| repo.path == request_path);
        // A stale worktree path must never silently open its enclosing repository.
        let expected_root = (current.is_some() || self.prefs.recent_repos.contains(&request_path))
            .then(|| request_path.clone());
        let watch = current.is_none_or(|r| r.watcher.is_none());
        let limit = current.map_or(DEFAULT_LOG_LIMIT, |r| {
            r.snapshot.commits.len().max(DEFAULT_LOG_LIMIT)
        });
        let sender = self.task_tx.clone();
        let defaults = self.git_defaults();
        let persist_trust = trust.is_some();
        let notify = waker.clone();
        let load = move |token: CancelToken| {
            discover_git(defaults).and_then(|git| {
                let git = git.with_cancel(token.clone());
                if let Some(directory) = trust {
                    git.add_safe_directory(&directory, None)?;
                }
                let info = git.open(&path)?;
                if expected_root.is_some_and(|root| root != info.root) {
                    return Err(GitError::NotRepository("not a git repository".into()));
                }
                let watcher = if watch {
                    RepositoryWatcher::with_notify(
                        &info,
                        DEFAULT_DEBOUNCE,
                        Some(Arc::new(move || notify.wake())),
                    )
                    .ok()
                } else {
                    None
                };
                let snapshot = gitrill_state::load_open_snapshot(&git, info, limit)?;
                let graph = graph::layout_history_until_cancelled(
                    &snapshot.commits,
                    &HashMap::new(),
                    &[],
                    || token.is_cancelled(),
                )
                .ok_or(GitError::Cancelled)?;
                Ok(Box::new(Loaded {
                    snapshot,
                    watcher,
                    graph,
                }))
            })
        };
        let reply = move |result| {
            let _ = sender.send(BackgroundResult::RepoLoaded {
                request,
                request_path,
                result,
            });
            waker.wake();
        };
        if persist_trust {
            // Explicit global configuration writes stay outside the read pool.
            thread::spawn(move || reply(load(token)));
        } else {
            read_budget::read(token, load, reply);
        }
    }
}

pub(super) fn reset_working(repo: &mut OpenRepo, previous_change_path: Option<String>) {
    repo.line_stats = Default::default();
    repo.working.changes_updated(&repo.snapshot.changes);

    if let Some(token) = repo.working.diff_cancel.take() {
        token.cancel();
    }
    repo.working.diff_request = request_id();
    let matched = previous_change_path.and_then(|path| {
        repo.snapshot
            .changes
            .iter()
            .position(|change| change.path == path)
    });
    repo.working.selected_change = matched.or_else(|| {
        (!repo.working.awaiting_pick
            && repo.working.change_query.trim().is_empty()
            && !repo.snapshot.changes.is_empty())
        .then_some(0)
    });
    if let Some(selected) = repo.working.selected_change {
        let change = &repo.snapshot.changes[selected];
        if matched.is_none()
            || (repo.working.staged && change.index == ChangeState::None)
            || (!repo.working.staged && change.worktree == ChangeState::None)
        {
            repo.working.staged = default_staged(change);
        }
    } else {
        repo.working.staged = false;
    }
    repo.working.diff = None;
    repo.working.image = None;
    repo.working.diff_key = None;
    repo.working.diff_loading = false;
    repo.working.diff_error = None;
    repo.working.diff_model = None;
    repo.working.diff_blocks.clear();
    repo.working.diff_cancelled = false;
    repo.working.selected_rows.clear();
    repo.working.hunk_index = 0;

    repo.working.pending_scroll_row = None;
}

#[cfg(test)]
mod tests;
