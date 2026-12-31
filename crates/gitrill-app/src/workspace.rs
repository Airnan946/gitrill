//! Per-repository view state and background task messages for M2/M3.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use gitrill_git::{BisectStatus, CancelToken, MaintenanceSnapshot, RepoStatistics};
use gitrill_model::{Change, Commit, CommitDetail, CommitRows, CommitSearchMethod, Diff, FileDiff};
use gitrill_state::{RepoSnapshot, RepositoryWatcher};
use gitrill_ui::graph::GraphRow;
pub use gitrill_ui::image::ImagePair;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarSection {
    #[default]
    Changes,
    Pinned,
    Branches,
    Tags,
    Remotes,
    Stashes,
    Worktrees,
    Submodules,
}

impl SidebarSection {
    pub const ALL: [SidebarSection; 7] = [
        SidebarSection::Changes,
        SidebarSection::Branches,
        SidebarSection::Tags,
        SidebarSection::Remotes,
        SidebarSection::Stashes,
        SidebarSection::Worktrees,
        SidebarSection::Submodules,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            SidebarSection::Changes => "repo-changes",
            SidebarSection::Pinned => "repo-pinned",
            SidebarSection::Branches => "repo-branches",
            SidebarSection::Tags => "repo-tags",
            SidebarSection::Remotes => "repo-remotes",
            SidebarSection::Stashes => "repo-stashes",
            SidebarSection::Worktrees => "repo-worktrees",
            SidebarSection::Submodules => "repo-submodules",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterRef {
    pub label: String,
    /// Revision passed to `git log` (full ref, tag ref, or detached HEAD SHA).
    pub full_name: String,
    pub author: Option<String>,
    pub message: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub path: Option<String>,
    pub exclude_path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryFilter {
    pub revision: String,
    pub author: String,
    pub message: String,
    pub since: String,
    pub until: String,
    pub path: String,
    pub exclude_path: String,
}

impl HistoryFilter {
    pub fn from_ref(filter: &FilterRef) -> HistoryFilter {
        HistoryFilter {
            revision: filter.full_name.clone(),
            author: filter.author.clone().unwrap_or_default(),
            message: filter.message.clone().unwrap_or_default(),
            since: filter.since.clone().unwrap_or_default(),
            until: filter.until.clone().unwrap_or_default(),
            path: filter.path.clone().unwrap_or_default(),
            exclude_path: filter.exclude_path.clone().unwrap_or_default(),
        }
    }

    pub fn to_filter_ref(&self) -> Option<FilterRef> {
        let non_empty = |value: &str| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        let revision = self.revision.trim();
        let author = non_empty(&self.author);
        let message = non_empty(&self.message);
        let since = non_empty(&self.since);
        let until = non_empty(&self.until);
        let path = non_empty(&self.path);
        let exclude_path = non_empty(&self.exclude_path);
        if revision.is_empty()
            && author.is_none()
            && message.is_none()
            && since.is_none()
            && until.is_none()
            && path.is_none()
            && exclude_path.is_none()
        {
            return None;
        }
        let mut parts = Vec::new();
        if !revision.is_empty() {
            parts.push(revision.to_owned());
        }
        for value in [&author, &message, &since, &until, &path, &exclude_path]
            .into_iter()
            .flatten()
        {
            parts.push(value.clone());
        }
        Some(FilterRef {
            label: parts.join(", "),
            full_name: revision.to_owned(),
            author,
            message,
            since,
            until,
            path,
            exclude_path,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ViewSource {
    #[default]
    All,
    Filter(FilterRef),
    Search {
        query: String,
        method: Option<CommitSearchMethod>,
    },
}

#[derive(Debug, Default)]
pub struct ViewState {
    pub(crate) search_cache: gitrill_git::HistoryCache,
    pub cursor: usize,
    pub more: bool,
    pub appending: bool,
    pub trace: Option<usize>,
    pub token: Option<CancelToken>,
    /// Filtered/search results; `None` shows the snapshot's default history.
    pub commits: Option<Arc<CommitRows>>,
    pub graph: Option<Arc<Vec<GraphRow>>>,
    pub source: ViewSource,
    pub generation: u64,
    pub loading: bool,
    pub error: Option<String>,
}

impl ViewState {
    pub fn cancel(&mut self) {
        if let Some(token) = self.token.take() {
            token.cancel()
        }
        self.loading = false;
        self.appending = false;
    }
}
impl Drop for ViewState {
    fn drop(&mut self) {
        self.cancel()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChangeViewMode {
    #[default]
    List,
    Tree,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeRow {
    Directory {
        depth: usize,
        path: String,
        name: String,
        count: usize,
    },
    File {
        depth: usize,
        change_index: usize,
    },
}

#[derive(Debug, Default)]
struct TreeDir {
    dirs: BTreeMap<String, TreeDir>,
    files: Vec<usize>,
    count: usize,
}

pub fn change_rows(
    changes: &[Change],
    mode: ChangeViewMode,
    collapsed: &BTreeSet<String>,
) -> Vec<ChangeRow> {
    filtered_change_rows(changes, mode, collapsed, |_| true)
}

pub fn filtered_change_rows(
    changes: &[Change],
    mode: ChangeViewMode,
    collapsed: &BTreeSet<String>,
    include: impl Fn(&Change) -> bool,
) -> Vec<ChangeRow> {
    let items = changes
        .iter()
        .enumerate()
        .filter(|(_, change)| include(change));
    if mode == ChangeViewMode::List {
        return items
            .map(|(change_index, _)| ChangeRow::File {
                depth: 0,
                change_index,
            })
            .collect();
    }
    let mut root = TreeDir::default();
    for (index, change) in items {
        let parts: Vec<&str> = change
            .path
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        match parts.as_slice() {
            [] => {
                root.files.push(index);
                root.count += 1;
            }
            [file] => {
                let _ = file;
                root.files.push(index);
                root.count += 1;
            }
            [dir, rest @ ..] => {
                let child = root.dirs.entry((*dir).to_owned()).or_default();
                insert_tree_parts(child, rest, index);
            }
        }
    }
    let mut rows = Vec::with_capacity(changes.len());
    flatten_tree(&root, "", 0, collapsed, &mut rows);
    rows
}

fn insert_tree_parts(dir: &mut TreeDir, parts: &[&str], index: usize) {
    dir.count += 1;
    match parts {
        [] => dir.files.push(index),
        [file] => {
            let _ = file;
            dir.files.push(index);
        }
        [dir_name, rest @ ..] => {
            let child = dir.dirs.entry((*dir_name).to_owned()).or_default();
            insert_tree_parts(child, rest, index);
        }
    }
}

fn flatten_tree(
    dir: &TreeDir,
    prefix: &str,
    depth: usize,
    collapsed: &BTreeSet<String>,
    out: &mut Vec<ChangeRow>,
) {
    for (name, child) in &dir.dirs {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        out.push(ChangeRow::Directory {
            depth,
            path: path.clone(),
            name: name.clone(),
            count: child.count,
        });
        if !collapsed.contains(&path) {
            flatten_tree(child, &path, depth + 1, collapsed, out);
        }
    }
    for &change_index in &dir.files {
        out.push(ChangeRow::File {
            depth,
            change_index,
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepoMode {
    #[default]
    History,
    Stashes,
    Compare,
    WorkingCopy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationKind {
    Stage,
    Unstage,
    Discard,
    Commit,
}

#[derive(Debug, Default)]
pub struct WorkingState {
    pub tools: bool,
    pub(crate) amend: Option<crate::app::amend::Draft>,
    pub(crate) amend_refresh_failed: bool,
    pub collapsed: [bool; 2],
    pub(crate) awaiting_pick: bool,
    pub selected_change: Option<usize>,
    pub staged: bool,
    pub change_view: ChangeViewMode,
    pub collapsed_dirs: BTreeSet<String>,
    pub(crate) selection: crate::app::selection::Selection,
    pub(crate) counts: crate::app::selection::Counts,
    pub(crate) change_sections: Option<[crate::app::selection::Rows; 2]>,
    pub change_query: String,
    pub diff_request: u64,
    pub diff_key: Option<(String, bool)>,
    pub diff_loading: bool,
    pub diff_error: Option<String>,
    pub diff: Option<std::sync::Arc<gitrill_git::WorkingPreview>>,
    pub image: Option<ImagePair>,
    pub diff_folds: gitrill_model::diff::FoldState,
    pub diff_model: Option<std::sync::Arc<Diff>>,
    pub diff_blocks: Vec<Vec<usize>>,
    pub diff_cancel: Option<CancelToken>,
    pub diff_cancelled: bool,
    pub selected_rows: BTreeSet<usize>,
    pub hunk_index: usize,
    pub pending_scroll_row: Option<usize>,
    pub mutating: bool,
    pub mutation_error: Option<String>,
}

#[derive(Debug, Default)]
pub struct DetailState {
    pub token: Option<CancelToken>,
    pub sha: Option<String>,
    pub detail: Option<CommitDetail>,
    pub loading: bool,
    pub error: Option<String>,
    pub request: u64,
}

impl Drop for DetailState {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            token.cancel();
        }
    }
}

impl WorkingState {
    pub(crate) fn changes_updated(&mut self, changes: &[Change]) {
        self.counts = crate::app::selection::Counts::new(changes);
        self.change_sections = None;
    }
}

impl Drop for WorkingState {
    fn drop(&mut self) {
        if let Some(token) = self.diff_cancel.take() {
            token.cancel();
        }
    }
}

#[derive(Debug)]
pub struct PreparedDiff {
    pub folds: gitrill_model::diff::FoldState,
    pub diff: std::sync::Arc<FileDiff>,
    pub image: Option<ImagePair>,
    pub model: Option<std::sync::Arc<Diff>>,
    pub blocks: Vec<Vec<usize>>,
}

pub struct OpenRepo {
    pub session: u64,
    pub name: String,
    pub path: PathBuf,
    pub snapshot: RepoSnapshot,
    pub mode: RepoMode,
    pub working: WorkingState,
    pub commit_message: String,
    pub commit_template_applied: bool,
    pub default_graph: Arc<Vec<GraphRow>>,
    pub watcher: Option<RepositoryWatcher>,
    pub refresh_error: Option<String>,
    pub selected_commit: Option<usize>,
    pub outline: crate::sidebar::Outline,
    pub(crate) line_stats: crate::app::file_rows::LocalStats,
    pub(crate) revisions: crate::app::revisions::Revisions,
    pub inspector: crate::app::inspector::Inspector,
    pub history_more: bool,
    pub pending_history_row: Option<usize>,
    pub view: ViewState,
    pub detail: DetailState,
    pub search_query: String,
    pub search_method: Option<CommitSearchMethod>,
    pub search_due: Option<std::time::Duration>,
    pub filter_ref: Option<FilterRef>,
}

impl OpenRepo {
    pub fn new(snapshot: RepoSnapshot, watcher: Option<RepositoryWatcher>) -> OpenRepo {
        let default_graph = gitrill_ui::graph::layout_history(&snapshot.commits);
        Self::with_graph(snapshot, watcher, default_graph)
    }

    pub(crate) fn with_graph(
        snapshot: RepoSnapshot,
        watcher: Option<RepositoryWatcher>,
        default_graph: Vec<GraphRow>,
    ) -> Self {
        let path = snapshot.info.root.clone();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("repository")
            .to_owned();
        let selected_commit = (!snapshot.commits.is_empty()).then_some(0);
        let commit_template_applied = snapshot.commit_template.is_some();
        let commit_message = snapshot.commit_template.clone().unwrap_or_default();
        let mut working = WorkingState::default();
        working.changes_updated(&snapshot.changes);
        OpenRepo {
            session: 0,
            name,
            path,
            history_more: snapshot.commits.len() >= gitrill_state::DEFAULT_LOG_LIMIT,
            snapshot,
            mode: RepoMode::History,
            working,
            commit_message,
            commit_template_applied,
            default_graph: Arc::new(default_graph),
            watcher,
            refresh_error: None,
            selected_commit,
            outline: Default::default(),
            line_stats: Default::default(),
            revisions: Default::default(),
            inspector: Default::default(),
            pending_history_row: None,
            view: ViewState::default(),
            detail: DetailState::default(),
            search_query: String::new(),
            search_method: None,
            search_due: None,
            filter_ref: None,
        }
    }

    pub fn commits(&self) -> &CommitRows {
        self.view.commits.as_ref().unwrap_or(&self.snapshot.commits)
    }

    pub fn graph(&self) -> &[GraphRow] {
        self.view.graph.as_ref().unwrap_or(&self.default_graph)
    }

    pub fn selected_commit(&self) -> Option<&Commit> {
        self.selected_commit
            .and_then(|index| self.commits().get(index))
    }

    pub fn selected_change(&self) -> Option<&Change> {
        self.working
            .selected_change
            .and_then(|index| self.snapshot.changes.get(index))
    }
}

#[derive(Debug)]
pub enum BackgroundResult {
    RepoCreated(Result<(PathBuf, Option<String>), String>),
    RepoLoaded {
        request: u64,
        request_path: PathBuf,
        result: Result<Box<crate::app::refresh::Loaded>, gitrill_git::GitError>,
    },
    WorkingLoaded {
        request: u64,
        root: PathBuf,
        session: u64,
        result: Result<Vec<Change>, gitrill_git::GitError>,
    },
    ViewLoaded {
        root: PathBuf,
        generation: u64,
        result: Result<crate::app::pages::PageResult, String>,
    },
    DetailLoaded {
        root: PathBuf,
        request: u64,
        sha: String,
        result: Result<CommitDetail, String>,
    },
    FileDiffLoaded {
        root: PathBuf,
        request: u64,
        result: Result<(PreparedDiff, std::sync::Arc<gitrill_git::WorkingPreview>), String>,
    },
    WriteDone {
        root: PathBuf,
        id: u64,
        result: Result<(), gitrill_git::GitError>,
    },
    MaintenanceLoaded {
        request: u64,
        root: PathBuf,
        include_ignored: bool,
        result: Result<MaintenanceSnapshot, String>,
    },
    StatisticsLoaded {
        request: u64,
        result: Result<RepoStatistics, String>,
    },
    BisectStatusLoaded {
        request: u64,
        result: Result<BisectStatus, String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Shortcuts,
    Settings,
    OpenRepository,
    RefreshRepository,
    Welcome,
    Sample,
    CloneRepository,
    InitRepository,
    Sidebar(SidebarSection),
    ClearView,
    CopySelectedSha,
    CopySelectedSubject,
    SearchByAuthor,
    AppearanceSystem,
    AppearanceLight,
    AppearanceDark,
    LanguageEnglish,
    LanguageChinese,
    LanguageTraditional,
    ApplyPatch,
    InteractiveRebase,
    CreateArchive,
    FormatPatch,
    GitCredentials,
    GitMaintenance,
    GitGc,
    UndoLastCommit,
    RepositoryStatistics,
    GitBisect,
    GitLfs,
    CompareRevisions,
    GitFlow,
    RepoLinks,
    CustomActions,
    Workspaces,
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitrill_model::{Change, ChangeState, ConflictReason};

    fn change(path: &str) -> Change {
        Change {
            index: ChangeState::Modified,
            worktree: ChangeState::None,
            path: path.to_owned(),
            original_path: None,
            conflict: ConflictReason::None,
        }
    }

    #[test]
    fn builds_tree_rows_with_counts_and_collapse() {
        let changes = vec![
            change("README.md"),
            change("src/app.rs"),
            change("src/ui/button.rs"),
            change("src/ui.rs"),
        ];
        let mut collapsed = BTreeSet::new();
        let rows = change_rows(&changes, ChangeViewMode::Tree, &collapsed);
        assert_eq!(
            rows,
            vec![
                ChangeRow::Directory {
                    depth: 0,
                    path: "src".to_owned(),
                    name: "src".to_owned(),
                    count: 3,
                },
                ChangeRow::Directory {
                    depth: 1,
                    path: "src/ui".to_owned(),
                    name: "ui".to_owned(),
                    count: 1,
                },
                ChangeRow::File {
                    depth: 2,
                    change_index: 2,
                },
                ChangeRow::File {
                    depth: 1,
                    change_index: 1,
                },
                ChangeRow::File {
                    depth: 1,
                    change_index: 3,
                },
                ChangeRow::File {
                    depth: 0,
                    change_index: 0,
                },
            ]
        );
        collapsed.insert("src/ui".to_owned());
        let rows = change_rows(&changes, ChangeViewMode::Tree, &collapsed);
        assert!(!rows.iter().any(|row| matches!(
            row,
            ChangeRow::File {
                change_index: 2,
                ..
            }
        )));
        assert!(rows.iter().any(|row| matches!(
            row,
            ChangeRow::Directory { path, count: 3, .. } if path == "src"
        )));
        collapsed.insert("src".to_owned());
        let rows = change_rows(&changes, ChangeViewMode::Tree, &collapsed);
        assert_eq!(
            rows,
            vec![
                ChangeRow::Directory {
                    depth: 0,
                    path: "src".to_owned(),
                    name: "src".to_owned(),
                    count: 3,
                },
                ChangeRow::File {
                    depth: 0,
                    change_index: 0,
                },
            ]
        );
    }

    #[test]
    fn history_filter_roundtrips_fields_and_builds_label() {
        let filter = HistoryFilter {
            revision: "main".to_owned(),
            author: "Alice".to_owned(),
            message: "fix".to_owned(),
            since: "2026-01-01".to_owned(),
            until: "2026-12-31".to_owned(),
            path: "src".to_owned(),
            exclude_path: "target".to_owned(),
        };
        let reference = filter.to_filter_ref().unwrap();
        assert_eq!(reference.full_name, "main");
        assert_eq!(
            reference.label,
            "main, Alice, fix, 2026-01-01, 2026-12-31, src, target"
        );
        assert_eq!(HistoryFilter::from_ref(&reference), filter);
        assert!(HistoryFilter::default().to_filter_ref().is_none());
    }

    #[test]
    fn list_mode_keeps_flat_change_order() {
        let changes = vec![change("b.txt"), change("a/c.txt")];
        let rows = change_rows(&changes, ChangeViewMode::List, &BTreeSet::new());
        assert_eq!(
            rows,
            vec![
                ChangeRow::File {
                    depth: 0,
                    change_index: 0,
                },
                ChangeRow::File {
                    depth: 0,
                    change_index: 1,
                },
            ]
        );
    }
}
