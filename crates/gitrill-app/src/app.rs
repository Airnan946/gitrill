//! CPUI application shell: workspace tabs, repository browser, history search/detail,
//! command palette and repository management.

pub(crate) mod amend;
mod chrome;
mod commands;
mod confirm;
mod create;
mod customize;
mod diagnostics;
mod dialogs;
mod discard;
pub(crate) mod file_rows;
mod forms;
mod git_program;
mod guard;
mod highlight;
mod home;
mod links;
#[cfg(target_os = "macos")]
mod macos;
mod mainline;
mod navigation;
mod repository;
use guard::Review;
pub(crate) mod inspector;
pub(crate) mod pages;
mod persistence;
mod preferences;
mod read_budget;
pub(crate) mod refresh;
mod refs;
mod repo_fields;
pub(crate) mod revisions;
mod sample;
pub(crate) mod selection;
mod sync;
mod tools;
mod updates;
mod viewer;
mod writes;
use writes::request_id;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::process::Command;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use cpui::{
    App, AppControl, Appearance, Bitmap, FileDialog, Key, Shortcut, Sizing, TitleBarInsets, Ui,
    Waker, t,
};
use cpui_desktop::SingleInstance;
use gitrill_git::{
    ArchiveFormat, BlameLine, CancelToken, ConflictSide, Git, GitError, GitFlowKind, LineAction,
    LogOptions, ReplayKind, ResetMode, WorkingPreview, read_lfs_patterns,
};
use gitrill_model::conflict::{self, ConflictChoice};
use gitrill_model::{
    Change, ChangeState, Commit, CommitRef, CommitSearchMethod, FileDiff, FileDiffContent,
    RepoOperation, SubmoduleStatus, change_blocks,
};
use gitrill_state::preferences::GitProgram;
use gitrill_state::{
    AppearancePreference, CustomAction, DEFAULT_DEBOUNCE, DEFAULT_LOG_LIMIT, Preferences,
    RepositoryWatcher,
};
use gitrill_ui::image::{self, ImageDiffMode};
use gitrill_ui::{diff, graph, hex};

use crate::sidebar::Row;
use crate::workspace::{
    Action, BackgroundResult, ChangeRow, ChangeViewMode, DetailState, FilterRef, HistoryFilter,
    ImagePair, MutationKind, OpenRepo, PreparedDiff, RepoMode, SidebarSection, ViewSource,
    filtered_change_rows,
};
use crate::{history, sidebar};
use cpui::IconName as I;

pub const APP_NAME: &str = "GitRill";
pub const SINGLE_INSTANCE_ID: &str = "cn.airnan.gitrill";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Welcome,
    Repository,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageChoice {
    System,
    English,
    Chinese,
    Traditional,
}

impl LanguageChoice {
    fn tag(self) -> &'static str {
        match self {
            LanguageChoice::System => crate::translations::system_tag(&cpui::preferred_languages()),
            LanguageChoice::English => "en-US",
            LanguageChoice::Chinese => "zh-CN",
            LanguageChoice::Traditional => "zh-TW",
        }
    }

    fn from_tag(tag: Option<&str>) -> LanguageChoice {
        match tag.and_then(crate::translations::supported_tag) {
            Some("zh-CN") => Self::Chinese,
            Some("zh-TW") => Self::Traditional,
            Some(_) => Self::English,
            None => Self::System,
        }
    }
}

struct PaletteEntry {
    action: Action,
    label: String,
    shortcut: Option<String>,
}

#[derive(Clone, Default)]
struct GitDefaults {
    program: GitProgram,
    trusted: BTreeSet<PathBuf>,
    ssh_key: Option<PathBuf>,
    credential_helper: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SidebarAction {
    Filter(FilterRef),
    ClearFilter,
}

enum WorkingAction {
    Bulk {
        changes: Vec<Change>,
        staged: bool,
    },
    Rows {
        preview: Arc<WorkingPreview>,
        staged: bool,
        rows: Vec<usize>,
    },
    Commit {
        message: String,
        amend: bool,
    },
}

struct WorkingMenuOutput<'a> {
    working_action: &'a mut Option<WorkingAction>,
    pending_discard: &'a mut Option<DiscardTarget>,
    copy_path: &'a mut Option<String>,
    open_conflict: &'a mut Option<String>,
    assume_path: &'a mut Option<String>,
}

enum DiscardTarget {
    All {
        changes: Vec<Change>,
    },
    File {
        change: Change,
    },
    Lines {
        preview: Arc<WorkingPreview>,
        rows: Vec<usize>,
    },
}

struct BranchCreateDraft {
    name: String,
    start_point: String,
    checkout: bool,
}

impl Default for BranchCreateDraft {
    fn default() -> BranchCreateDraft {
        BranchCreateDraft {
            name: String::new(),
            start_point: String::new(),
            checkout: true,
        }
    }
}

#[derive(Default)]
struct TagCreateDraft {
    name: String,
    message: String,
    target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RemoteOp {
    Fetch,
    Pull,
    Push,
    PushForce,
}

#[derive(Default)]
struct BranchRenameDraft {
    old_name: String,
    new_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorktreeOp {
    Lock,
    Unlock,
    Remove,
}

struct WorktreeCreateDraft {
    check: forms::PathCheck,
    path: String,
    branch: String,
    new_branch: bool,
}

#[derive(Default)]
struct SubmoduleAddDraft {
    url: String,
    path: String,
    branch: String,
}

#[derive(Default)]
struct RemoteRenameDraft {
    old_name: String,
    new_name: String,
}

#[derive(Default)]
struct RemoteUrlDraft {
    name: String,
    url: String,
}

#[derive(Default)]
struct RemoteSettingsDraft {
    original: String,
    original_url: String,
    url: String,
    name: String,
    push_url: String,
    ssh_key: String,
    disable_auto_fetch: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubmoduleOp {
    Update,
    UpdateRecursive,
    Init,
}

impl Default for WorktreeCreateDraft {
    fn default() -> WorktreeCreateDraft {
        WorktreeCreateDraft {
            check: Default::default(),
            path: String::new(),
            branch: String::new(),
            new_branch: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StashOp {
    Apply,
    Pop,
    Drop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BranchOp {
    Merge,
    MergeNoFF,
    Rebase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommitOp {
    Edit,
    Replay(ReplayKind),
}

fn replay_labels(kind: ReplayKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        ReplayKind::CherryPick => ("commit-cherry-pick", "pick-notice", "toast-cherry-picked"),
        ReplayKind::Revert => ("commit-revert", "revert-notice", "toast-reverted"),
    }
}

struct ResetDraft {
    sha: String,
    mode: ResetMode,
}

impl Default for ResetDraft {
    fn default() -> ResetDraft {
        ResetDraft {
            sha: String::new(),
            mode: ResetMode::Mixed,
        }
    }
}

#[derive(Default)]
struct StashCreateDraft {
    message: String,
    include_untracked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RebaseAction {
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

impl RebaseAction {
    fn keyword(self) -> &'static str {
        match self {
            RebaseAction::Pick => "pick",
            RebaseAction::Reword => "reword",
            RebaseAction::Edit => "edit",
            RebaseAction::Squash => "squash",
            RebaseAction::Fixup => "fixup",
            RebaseAction::Drop => "drop",
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            RebaseAction::Pick => "rebase-action-pick",
            RebaseAction::Reword => "rebase-action-reword",
            RebaseAction::Edit => "rebase-action-edit",
            RebaseAction::Squash => "rebase-action-squash",
            RebaseAction::Fixup => "rebase-action-fixup",
            RebaseAction::Drop => "rebase-action-drop",
        }
    }
}

struct RebaseTodoItem {
    sha: String,
    subject: String,
    action: RebaseAction,
}

struct InteractiveRebaseDraft {
    first: Commit,
    branch: Option<String>,
    head: String,
    items: Vec<RebaseTodoItem>,
}

#[derive(Default)]
struct ConflictPreview {
    text: String,
    pending: Vec<std::ops::Range<usize>>,
}

struct ConflictUndo {
    index: usize,
    replacement: std::ops::Range<usize>,
    original: String,
}

#[derive(Default)]
struct ConflictEditorDraft {
    input: inspector::Read<gitrill_git::ConflictInput>,
    marker_width: usize,
    current: usize,
    show_base: bool,
    undo: Vec<ConflictUndo>,
    preview: Option<ConflictPreview>,
    manual: bool,
    reveal: Option<usize>,
    side: Option<ConflictSide>,
    path: String,
    content: String,
    choose_side: bool,
    can_edit: bool,
    hunks: Vec<conflict::ConflictHunk>,
    unresolved: bool,
}

struct ArchiveDraft {
    check: forms::PathCheck,
    overwrite: bool,
    target: String,
    output: String,
    zip: bool,
}

impl Default for ArchiveDraft {
    fn default() -> ArchiveDraft {
        ArchiveDraft {
            check: Default::default(),
            overwrite: false,
            target: String::new(),
            output: String::new(),
            zip: true,
        }
    }
}

#[derive(Default)]
struct FormatPatchDraft {
    check: forms::PathCheck,
    overwrite: bool,
    target: String,
    output: String,
}

#[derive(Default)]
struct GitCredentialsDraft {
    ssh_key: String,
    credential_helper: String,
    signing_key: String,
    sign_commits: bool,
}

struct MaintenanceDraft {
    request: u64,
    selected: BTreeSet<String>,
    root: PathBuf,
    include_ignored: bool,
    loading: bool,
    error: Option<String>,
    snapshot: Option<gitrill_git::MaintenanceSnapshot>,
}

struct StatisticsView {
    request: u64,
    loading: bool,
    error: Option<String>,
    stats: Option<gitrill_git::RepoStatistics>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BisectCommand {
    Retry,
    Start,
    Good,
    Bad,
    Reset,
}

struct BisectView {
    good: String,
    bad: String,
    request: u64,
    loading: bool,
    error: Option<String>,
    status: Option<gitrill_git::BisectStatus>,
}

struct LfsDraft {
    dependency: inspector::Read<()>,
    root: PathBuf,
    patterns: inspector::Read<Vec<String>>,
    duplicate: bool,
    pattern: String,
}

#[derive(Default)]
struct CompareView {
    base: String,
    head: String,
    dirty: bool,
    result: inspector::Read<(String, String, Vec<Change>)>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum FlowStep {
    #[default]
    Start,
    Finish,
    Init,
}

struct GitFlowDraft {
    step: FlowStep,
    kind: GitFlowKind,
    name: String,
    tag: String,
}

#[derive(Default)]
struct LinksDraft {
    issue: String,
    pr: String,
}

#[derive(Default)]
struct CustomActionsDraft {
    actions: Vec<CustomAction>,
    name: String,
    command: String,
}

#[derive(Default)]
struct WorkspaceDraft {
    name: String,
    picking_folder: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GitFlowAction {
    Init,
    Start(GitFlowKind),
    Finish(GitFlowKind),
}

struct ApplyPatchDraft {
    check: forms::PathCheck,
    path: String,
    mailbox: bool,
    three_way: bool,
}

impl Default for ApplyPatchDraft {
    fn default() -> ApplyPatchDraft {
        ApplyPatchDraft {
            check: Default::default(),
            path: String::new(),
            mailbox: true,
            three_way: false,
        }
    }
}

fn default_staged(change: &Change) -> bool {
    change.worktree == ChangeState::None && change.index != ChangeState::None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommitType {
    None,
    Feat,
    Fix,
    Docs,
    Style,
    Refactor,
    Perf,
    Test,
    Build,
    Ci,
    Chore,
    Revert,
}

impl CommitType {
    fn prefix(self) -> Option<&'static str> {
        match self {
            CommitType::None => None,
            CommitType::Feat => Some("feat"),
            CommitType::Fix => Some("fix"),
            CommitType::Docs => Some("docs"),
            CommitType::Style => Some("style"),
            CommitType::Refactor => Some("refactor"),
            CommitType::Perf => Some("perf"),
            CommitType::Test => Some("test"),
            CommitType::Build => Some("build"),
            CommitType::Ci => Some("ci"),
            CommitType::Chore => Some("chore"),
            CommitType::Revert => Some("revert"),
        }
    }

    fn from_message(message: &str) -> CommitType {
        let Some((head, _)) = message.trim_start().split_once(':') else {
            return CommitType::None;
        };
        let head = head.trim();
        let base = head.split('(').next().unwrap_or(head).trim();
        match base {
            "feat" => CommitType::Feat,
            "fix" => CommitType::Fix,
            "docs" => CommitType::Docs,
            "style" => CommitType::Style,
            "refactor" => CommitType::Refactor,
            "perf" => CommitType::Perf,
            "test" => CommitType::Test,
            "build" => CommitType::Build,
            "ci" => CommitType::Ci,
            "chore" => CommitType::Chore,
            "revert" => CommitType::Revert,
            _ => CommitType::None,
        }
    }
}

fn apply_commit_type(message: &str, kind: CommitType) -> String {
    let old_kind = CommitType::from_message(message);
    let (scope, rest) = if old_kind != CommitType::None {
        let trimmed = message.trim_start();
        let (head, rest) = trimmed.split_once(':').unwrap_or((trimmed, ""));
        let head = head.trim();
        let scope = head
            .find('(')
            .map(|index| head[index..].trim().to_owned())
            .filter(|scope| scope.ends_with(')'));
        (scope, rest.trim_start().to_owned())
    } else {
        (None, message.to_owned())
    };
    match kind.prefix() {
        None => rest,
        Some(prefix) => match scope {
            Some(scope) => format!("{prefix}{scope}: {rest}"),
            None => format!("{prefix}: {rest}"),
        },
    }
}

fn prepare_file_diff(
    diff: impl Into<Arc<FileDiff>>,
    cancel: &CancelToken,
    waker: &Waker,
    source_only: bool,
) -> Result<PreparedDiff, String> {
    let diff = diff.into();
    let check = || {
        if cancel.is_cancelled() {
            Err(t!("read-cancelled").to_string())
        } else {
            Ok(())
        }
    };
    check()?;
    let image = match &diff.content {
        FileDiffContent::Image { old, new, .. } => {
            match ImagePair::decode(old.as_deref(), new.as_deref(), || cancel.is_cancelled()) {
                Ok(pair) => Some(pair),
                Err(image::ImageError::Cancelled) => return Err(t!("read-cancelled").to_string()),
                Err(image::ImageError::Invalid) => return Err(t!("image-invalid").to_string()),
                Err(image::ImageError::Limit) => None,
            }
        }
        _ => None,
    };
    let (model, blocks) = match &diff.content {
        FileDiffContent::Text { old, new } => {
            let original = if source_only { "" } else { old };
            gitrill_model::check_diff_budget(original, new).map_err(|limit| match limit {
                gitrill_model::DiffLimit::TooLarge => t!("text-too-large").to_string(),
                gitrill_model::DiffLimit::LineTooLong => t!("line-too-long").to_string(),
            })?;
            check()?;
            let model = Arc::new(gitrill_model::build_line_diff(
                if source_only { new } else { old },
                new,
            ));
            check()?;
            let blocks = change_blocks(&model);
            highlight::schedule(&model, &diff.path, waker);
            (Some(model), blocks)
        }
        _ => (None, Vec::new()),
    };
    Ok(PreparedDiff {
        folds: Default::default(),
        diff,
        image,
        model,
        blocks,
    })
}

pub struct GitRillApp {
    customize: customize::Customization,
    updates: updates::Updates,
    next_fetch: Option<std::time::Duration>,
    home: home::Home,
    create: create::CreateRepo,
    changes_width: f32,
    confirmation: Option<confirm::Confirmation>,
    mainline: Option<mainline::Dialog>,
    pending_review: Option<(Review, guard::Action)>,
    pending_removal: Option<(Review, guard::Removal)>,
    nav_width: f32,
    detail_height: f32,
    sync: Option<sync::Sync>,
    prefs: Preferences,
    appearance: AppearancePreference,
    language: LanguageChoice,
    page: Page,
    navigation: navigation::Navigation,
    repos: Vec<OpenRepo>,
    active_repo: Option<usize>,
    loading: HashMap<PathBuf, refresh::Load>,
    writes: HashMap<PathBuf, writes::Write>,
    write_notices: writes::Notices,
    pending_open: Vec<PathBuf>,
    instance: Option<SingleInstance>,
    persistence: persistence::Persistence,
    task_tx: Sender<BackgroundResult>,
    task_rx: Receiver<BackgroundResult>,
    error: Option<String>,
    palette_query: String,
    palette_selected: Option<commands::Selection>,
    focus_search: bool,
    pending_discard: Option<discard::PendingDiscard>,
    commit_file: Option<viewer::Viewer>,
    history_filter_draft: HistoryFilter,
    history_filter_repo: Option<PathBuf>,
    branch_create_draft: BranchCreateDraft,
    branch_create_repo: Option<PathBuf>,
    branch_rename_draft: BranchRenameDraft,
    branch_rename_repo: Option<PathBuf>,
    tag_create_draft: TagCreateDraft,
    tag_create_repo: Option<PathBuf>,
    stash_create_draft: StashCreateDraft,
    stash_create_repo: Option<PathBuf>,
    reset_draft: ResetDraft,
    reset_repo: Option<Review>,
    worktree_create_draft: WorktreeCreateDraft,
    worktree_create_repo: Option<PathBuf>,
    submodule_add_draft: SubmoduleAddDraft,
    submodule_add_repo: Option<PathBuf>,
    remote_add_draft: RemoteSettingsDraft,
    remote_add_repo: Option<PathBuf>,
    remote_rename_draft: RemoteRenameDraft,
    remote_rename_repo: Option<PathBuf>,
    remote_url_draft: RemoteUrlDraft,
    remote_url_repo: Option<PathBuf>,
    remote_settings_draft: RemoteSettingsDraft,
    remote_settings_repo: Option<PathBuf>,
    goto_line_draft: String,
    goto_line_repo: Option<PathBuf>,
    goto_line_commit: bool,
    goto_line_error: Option<String>,
    apply_patch_draft: ApplyPatchDraft,
    apply_patch_repo: Option<PathBuf>,
    interactive_rebase_draft: inspector::Read<InteractiveRebaseDraft>,
    interactive_rebase_repo: Option<PathBuf>,
    conflict_editor: Option<ConflictEditorDraft>,
    conflict_editor_repo: Option<Review>,
    archive_draft: ArchiveDraft,
    archive_repo: Option<PathBuf>,
    format_patch_draft: FormatPatchDraft,
    format_patch_repo: Option<PathBuf>,
    git_credentials_draft: GitCredentialsDraft,
    maintenance: Option<MaintenanceDraft>,
    statistics: Option<StatisticsView>,
    bisect: Option<BisectView>,
    lfs_draft: Option<LfsDraft>,
    compare: Option<CompareView>,
    gitflow_draft: Option<GitFlowDraft>,
    links_draft: Option<LinksDraft>,
    custom_actions_draft: Option<CustomActionsDraft>,
    workspace_draft: Option<WorkspaceDraft>,
    pending_toast: Option<String>,
    diff_single_column: bool,
    image_mode: ImageDiffMode,
    image_position: f32,
}

impl GitRillApp {
    pub fn new(instance: Option<SingleInstance>, initial_path: Option<PathBuf>) -> GitRillApp {
        Self::with_preferences_dir(instance, initial_path, gitrill_state::config_dir())
    }

    /// Constructor used by tests; never reads or writes the user's preferences.
    pub fn for_test() -> GitRillApp {
        Self::with_state(Preferences::default(), None, Vec::new())
    }

    /// Test constructor that starts opening `path` immediately.
    pub fn for_test_open(path: PathBuf) -> GitRillApp {
        Self::with_state(Preferences::default(), None, vec![path])
    }

    /// Test constructor that opens several paths, for workspace tab tests.
    pub fn for_test_open_many(paths: Vec<PathBuf>) -> GitRillApp {
        Self::with_state(Preferences::default(), None, paths)
    }

    fn with_state(
        prefs: Preferences,
        instance: Option<SingleInstance>,
        pending_open: Vec<PathBuf>,
    ) -> GitRillApp {
        let language = LanguageChoice::from_tag(prefs.language.as_deref());
        let (task_tx, task_rx) = mpsc::channel();
        GitRillApp {
            customize: Default::default(),
            updates: Default::default(),
            next_fetch: None,
            home: home::Home::new(),
            create: Default::default(),
            changes_width: 0.0,
            confirmation: None,
            mainline: None,
            pending_review: None,
            pending_removal: None,
            nav_width: chrome::MIN_NAV,
            detail_height: 0.0,
            sync: None,
            diff_single_column: !prefs.split_diff,
            appearance: prefs.appearance,
            prefs,
            language,
            page: Page::Welcome,
            navigation: Default::default(),
            repos: Vec::new(),
            active_repo: None,
            loading: HashMap::new(),
            writes: HashMap::new(),
            write_notices: Default::default(),
            pending_open,
            instance,
            persistence: Default::default(),
            task_tx,
            task_rx,
            error: None,
            palette_query: String::new(),
            palette_selected: None,
            focus_search: false,
            pending_discard: None,
            commit_file: None,
            history_filter_draft: HistoryFilter::default(),
            history_filter_repo: None,
            branch_create_draft: BranchCreateDraft::default(),
            branch_create_repo: None,
            branch_rename_draft: BranchRenameDraft::default(),
            branch_rename_repo: None,
            tag_create_draft: TagCreateDraft::default(),
            tag_create_repo: None,
            stash_create_draft: StashCreateDraft::default(),
            stash_create_repo: None,
            reset_draft: ResetDraft::default(),
            reset_repo: None,
            worktree_create_draft: WorktreeCreateDraft::default(),
            worktree_create_repo: None,
            submodule_add_draft: SubmoduleAddDraft::default(),
            submodule_add_repo: None,
            remote_add_draft: RemoteSettingsDraft::default(),
            remote_add_repo: None,
            remote_rename_draft: RemoteRenameDraft::default(),
            remote_rename_repo: None,
            remote_url_draft: RemoteUrlDraft::default(),
            remote_url_repo: None,
            remote_settings_draft: RemoteSettingsDraft::default(),
            remote_settings_repo: None,
            goto_line_draft: String::new(),
            goto_line_repo: None,
            goto_line_commit: false,
            goto_line_error: None,
            apply_patch_draft: ApplyPatchDraft::default(),
            apply_patch_repo: None,
            interactive_rebase_draft: inspector::Read::Idle,
            interactive_rebase_repo: None,
            conflict_editor: None,
            conflict_editor_repo: None,
            archive_draft: ArchiveDraft::default(),
            archive_repo: None,
            format_patch_draft: FormatPatchDraft::default(),
            format_patch_repo: None,
            git_credentials_draft: GitCredentialsDraft::default(),
            maintenance: None,
            statistics: None,
            bisect: None,
            lfs_draft: None,
            compare: None,
            gitflow_draft: None,
            links_draft: None,
            custom_actions_draft: None,
            workspace_draft: None,
            pending_toast: None,

            image_mode: ImageDiffMode::SideBySide,
            image_position: 0.5,
        }
    }

    fn git_defaults(&self) -> GitDefaults {
        GitDefaults {
            program: self.prefs.git_program.clone(),
            trusted: self.home.trusted.clone(),
            ssh_key: self.prefs.ssh_key.as_deref().map(PathBuf::from),
            credential_helper: self.prefs.credential_helper.clone(),
        }
    }

    fn active_repo(&self) -> Option<&OpenRepo> {
        self.active_repo.and_then(|index| self.repos.get(index))
    }

    fn selected_commit(&self) -> Option<&Commit> {
        self.active_repo().and_then(OpenRepo::selected_commit)
    }

    fn poll_background(&mut self, waker: &Waker) {
        let start = std::time::Instant::now();
        while let Ok(message) = self.task_rx.try_recv() {
            self.handle_background(message, waker);
            if start.elapsed() >= std::time::Duration::from_millis(4) {
                waker.wake();
                break;
            }
        }
    }

    fn handle_background(&mut self, message: BackgroundResult, waker: &Waker) {
        match message {
            BackgroundResult::RepoCreated(result) => self.create_result(result, waker),
            BackgroundResult::WorkingLoaded {
                request,
                root,
                session,
                result,
            } => self.apply_working(waker, request, root, session, result),
            BackgroundResult::RepoLoaded {
                request,
                request_path,
                result,
            } => self.apply_snapshot(waker, request, request_path, result),
            BackgroundResult::ViewLoaded {
                root,
                generation,
                result,
            } => {
                let Some(index) = self.repos.iter().position(|repo| repo.path == root) else {
                    return;
                };
                if self.repos[index].view.generation == generation && self.repos[index].view.loading
                {
                    self.finish_page(index, result, waker);
                }
            }
            BackgroundResult::DetailLoaded {
                root,
                request,
                sha,
                result,
            } => {
                let Some(index) = self.repos.iter().position(|repo| repo.path == root) else {
                    return;
                };
                let repo = &mut self.repos[index];
                if repo.detail.request != request
                    || repo.detail.sha.as_deref() != Some(sha.as_str())
                {
                    return;
                }
                repo.detail.loading = false;
                repo.detail.token = None;
                match result {
                    Ok(detail) => {
                        repo.detail.detail = Some(detail);
                        repo.detail.error = None;
                    }
                    Err(error) => {
                        repo.detail.error = Some(error);
                    }
                }
            }
            BackgroundResult::FileDiffLoaded {
                root,
                request,
                result,
            } => {
                let Some(index) = self.repos.iter().position(|repo| repo.path == root) else {
                    return;
                };
                let repo = &mut self.repos[index];
                if repo.working.diff_request != request {
                    return;
                }
                repo.working.diff_loading = false;
                repo.working.diff_cancel = None;
                match result {
                    Ok((prepared, preview)) => {
                        repo.working.diff = Some(preview);
                        repo.working.image = prepared.image;
                        repo.working.diff_folds = Default::default();
                        repo.working.diff_model = prepared.model;
                        repo.working.diff_blocks = prepared.blocks;
                        repo.working.diff_cancelled = false;
                        repo.working.diff_error = None;
                        repo.working.selected_rows.clear();
                        repo.working.hunk_index = 0;
                    }
                    Err(error) => {
                        repo.working.diff = None;
                        repo.working.image = None;
                        repo.working.diff_model = None;
                        repo.working.diff_blocks.clear();
                        repo.working.diff_error = Some(error);
                    }
                }
            }
            BackgroundResult::BisectStatusLoaded { request, result } => {
                if let Some(view) = self.bisect.as_mut()
                    && view.request == request
                {
                    view.loading = false;
                    match result {
                        Ok(status) => {
                            view.status = Some(status);
                            view.error = None;
                        }
                        Err(error) => {
                            view.error = Some(error);
                        }
                    }
                }
            }
            BackgroundResult::StatisticsLoaded { request, result } => {
                if let Some(view) = self.statistics.as_mut()
                    && view.request == request
                {
                    view.loading = false;
                    match result {
                        Ok(stats) => {
                            view.stats = Some(stats);
                            view.error = None;
                        }
                        Err(error) => {
                            view.error = Some(error);
                        }
                    }
                }
            }
            BackgroundResult::MaintenanceLoaded {
                request,
                root,
                include_ignored,
                result,
            } => {
                if let Some(draft) = self.maintenance.as_mut()
                    && draft.root == root
                    && draft.request == request
                    && draft.include_ignored == include_ignored
                {
                    draft.loading = false;
                    match result {
                        Ok(snapshot) => {
                            draft.snapshot = Some(snapshot);
                            draft.error = None;
                        }
                        Err(error) => {
                            draft.error = Some(error);
                        }
                    }
                }
            }
            BackgroundResult::WriteDone { root, id, result } => {
                self.write_done(waker, root, id, result)
            }
        }
    }

    fn request_working_diff(&mut self, waker: &Waker, index: usize) {
        let defaults = self.git_defaults();
        let spawn = {
            let Some(repo) = self.repos.get_mut(index) else {
                return;
            };
            let Some(change_index) = repo.working.selected_change else {
                repo.working.selected_change = None;
                repo.working.diff_request = request_id();
                if let Some(token) = repo.working.diff_cancel.take() {
                    token.cancel();
                }
                repo.working.diff_key = None;
                repo.working.diff_loading = false;
                repo.working.diff_error = None;
                repo.working.diff = None;
                repo.working.image = None;
                repo.working.diff_model = None;
                repo.working.diff_blocks.clear();
                repo.working.diff_cancelled = false;
                repo.working.selected_rows.clear();
                repo.working.hunk_index = 0;
                return;
            };
            let Some(change) = repo.snapshot.changes.get(change_index).cloned() else {
                repo.working.selected_change = None;
                repo.working.diff_request = request_id();
                if let Some(token) = repo.working.diff_cancel.take() {
                    token.cancel();
                }
                repo.working.diff_key = None;
                repo.working.diff_loading = false;
                repo.working.diff_error = None;
                repo.working.diff = None;
                repo.working.image = None;
                repo.working.diff_model = None;
                repo.working.diff_blocks.clear();
                repo.working.diff_cancelled = false;
                return;
            };
            let staged = repo.working.staged;
            let key = (change.path.clone(), staged);
            if repo.working.diff_key.as_ref() == Some(&key)
                && (repo.working.diff.is_some() || repo.working.diff_loading)
            {
                return;
            }
            if let Some(token) = repo.working.diff_cancel.take() {
                token.cancel();
            }
            let cancel = CancelToken::new();
            repo.working.diff_cancel = Some(cancel.clone());
            repo.working.diff_request = request_id();
            let request = repo.working.diff_request;
            repo.working.diff_key = Some(key);
            repo.working.diff_loading = true;
            repo.working.diff_error = None;
            repo.working.diff = None;
            repo.working.image = None;
            repo.working.diff_model = None;
            repo.working.diff_blocks.clear();
            repo.working.diff_cancelled = false;
            repo.working.selected_rows.clear();
            repo.working.hunk_index = 0;
            Some((
                repo.path.clone(),
                repo.snapshot.info.clone(),
                change,
                staged,
                request,
                cancel,
            ))
        };
        if let Some((root, info, change, staged, request, cancel)) = spawn {
            let sender = self.task_tx.clone();
            let waker = waker.clone();
            let redraw = waker.clone();
            read_budget::file(
                cancel,
                move |token| {
                    discover_git(defaults)
                        .and_then(|git| {
                            git.with_cancel(token)
                                .review_working_file(&info, &change, staged)
                        })
                        .map_err(|error| error.to_string())
                },
                move |diff, token| {
                    prepare_file_diff(diff.diff().clone(), token, &redraw, false)
                        .map(|prepared| (prepared, Arc::new(diff)))
                },
                move |result| {
                    let _ = sender.send(BackgroundResult::FileDiffLoaded {
                        root,
                        request,
                        result,
                    });
                    waker.wake();
                },
            );
        }
    }

    fn request_detail_if_needed(&mut self, waker: &Waker, index: usize) {
        let Some(repo) = self.repos.get_mut(index) else {
            return;
        };
        let Some(sha) = repo
            .selected_commit
            .and_then(|selected| repo.commits().get(selected))
            .map(|commit| commit.sha.clone())
        else {
            repo.detail = DetailState::default();
            return;
        };
        if repo.detail.sha.as_deref() == Some(sha.as_str())
            && (repo.detail.detail.is_some() || repo.detail.loading)
        {
            return;
        }
        let token = CancelToken::new();
        let request = request_id();
        repo.detail = DetailState {
            token: Some(token.clone()),
            request,
            sha: Some(sha.clone()),
            loading: true,
            detail: None,
            error: None,
        };
        let root = repo.path.clone();
        let info = repo.snapshot.info.clone();
        let sender = self.task_tx.clone();
        let waker = waker.clone();
        let defaults = self.git_defaults();
        let revision = sha.clone();
        read_budget::read(
            token,
            move |token| {
                discover_git(defaults)
                    .and_then(|git| git.with_cancel(token).commit_detail(&info, &revision))
                    .map_err(|error| error.to_string())
            },
            move |result| {
                let _ = sender.send(BackgroundResult::DetailLoaded {
                    root,
                    request,
                    sha,
                    result,
                });
                waker.wake();
            },
        );
    }

    fn apply_filter(&mut self, waker: &Waker, index: usize, filter: Option<FilterRef>) {
        if let Some(repo) = self.repos.get_mut(index) {
            repo.search_query.clear();
            repo.search_due = None;
            repo.filter_ref = filter.clone();
            repo.view.source = match filter {
                Some(filter) => ViewSource::Filter(filter),
                None => ViewSource::All,
            };
        }
        self.start_view(waker, index);
    }

    fn apply_search(&mut self, waker: &Waker, index: usize) {
        if let Some(repo) = self.repos.get_mut(index) {
            let query = repo.search_query.trim().to_owned();
            repo.search_due = None;
            if query.is_empty() {
                repo.view.source = repo
                    .filter_ref
                    .clone()
                    .map_or(ViewSource::All, ViewSource::Filter);
            } else {
                repo.view.source = ViewSource::Search {
                    query,
                    method: repo.search_method,
                };
            }
        }
        self.start_view(waker, index);
    }

    fn clear_view(&mut self, waker: &Waker, index: usize) {
        if let Some(repo) = self.repos.get_mut(index) {
            repo.search_query.clear();
            repo.search_due = None;
            repo.search_method = None;
            repo.filter_ref = None;
            repo.view.source = ViewSource::All;
        }
        self.start_view(waker, index);
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.repos.len() {
            return;
        }
        self.navigation.destination = None;
        self.home.invalidate_library();
        let removed = self.repos.remove(index);
        if !self.loading.is_empty() {
            self.navigation
                .closed
                .insert(removed.path.clone(), request_id());
        }
        if let Some(load) = self.loading.remove(&removed.path) {
            load.token.cancel();
        }
        self.detach_write(&removed.path);
        self.home.opening.remove(&removed.path);
        match self.active_repo {
            Some(active) if active == index => {
                if self.repos.is_empty() {
                    self.active_repo = None;
                    if self.page == Page::Repository {
                        self.page = Page::Welcome;
                    }
                } else {
                    self.active_repo = Some(active.min(self.repos.len() - 1));
                }
            }
            Some(active) if active > index => self.active_repo = Some(active - 1),
            _ => {}
        }
    }
}

fn locate_diff_line(model: &diff::Diff, line: usize, single_column: bool) -> Option<usize> {
    let row_index = model
        .rows
        .iter()
        .position(|row| row.old_line == Some(line) || row.new_line == Some(line))?;
    if single_column {
        (0..model.unified_len()).find(|display| {
            model
                .unified_row(*display)
                .is_some_and(|(row, _)| row == row_index)
        })
    } else {
        Some(row_index)
    }
}

fn working_change_menu(
    selection: &selection::Selection,
    ui: &mut Ui<'_>,
    repo: &OpenRepo,
    selected: Option<usize>,
    output: &mut WorkingMenuOutput<'_>,
) {
    let Some(change) = selected.and_then(|index| repo.snapshot.changes.get(index)) else {
        return;
    };
    let busy = repo.working.mutating;
    if ui
        .menu_item(selection.label(false, change))
        .icon(I::Plus)
        .disabled(busy || change.is_conflicted() || change.worktree == ChangeState::None)
        .clicked()
    {
        *output.working_action = Some(selection.action(repo, false, change));
    }
    if ui
        .menu_item(selection.label(true, change))
        .icon(I::Minus)
        .disabled(busy || change.is_conflicted() || change.index == ChangeState::None)
        .clicked()
    {
        *output.working_action = Some(selection.action(repo, true, change));
    }
    if ui
        .menu_item(t!("diff-discard-file"))
        .icon(I::Trash)
        .disabled(busy || change.is_conflicted() || change.worktree == ChangeState::None)
        .clicked()
    {
        *output.pending_discard = Some(DiscardTarget::File {
            change: change.clone(),
        });
    }
    ui.menu_separator();
    if ui
        .menu_item(t!("conflict-resolve"))
        .icon(I::Warning)
        .disabled(busy || !change.is_conflicted())
        .clicked()
    {
        *output.open_conflict = Some(change.path.clone());
    }
    if ui
        .menu_item(t!("maintenance-assume-unchanged"))
        .icon(I::Minus)
        .disabled(
            busy || change.is_conflicted()
                || (change.index == ChangeState::None && change.worktree == ChangeState::Untracked),
        )
        .clicked()
    {
        *output.assume_path = Some(change.path.clone());
    }
    if ui
        .menu_item(t!("working-copy-path"))
        .icon(I::Copy)
        .clicked()
    {
        *output.copy_path = Some(change.path.clone());
    }
}

fn render_link_template(template: &str, branch: &str, sha: &str) -> String {
    let short: String = sha.chars().take(8).collect();
    template
        .replace("{branch}", &links::encoded(branch))
        .replace("{sha}", sha)
        .replace("{short_sha}", &short)
}

fn discover_git(defaults: GitDefaults) -> Result<Git, GitError> {
    let mut git = defaults
        .program
        .resolve()?
        .with_trusted_directories(defaults.trusted);
    if let Some(key) = defaults.ssh_key {
        git = git.with_ssh_key(Some(key));
    }
    if let Some(helper) = defaults.credential_helper {
        git = git.with_credential_helper(Some(helper));
    }
    Ok(git)
}

fn image_mode_buttons(ui: &mut Ui<'_>, mode: &mut ImageDiffMode) {
    ui.segmented(mode)
        .small()
        .aria_label(t!("diff-image-mode"))
        .children(|group| {
            group.item(ImageDiffMode::SideBySide, t!("diff-image-side-by-side"));
            group.item(ImageDiffMode::Swipe, t!("diff-image-swipe"));
            group.item(ImageDiffMode::Overlay, t!("diff-image-overlay"));
            group.item(ImageDiffMode::Difference, t!("diff-image-difference"));
        });
}

fn context_button(ui: &mut Ui<'_>, model: &diff::Diff, folds: &mut diff::FoldState) {
    if !model.has_hidden_context() {
        return;
    }
    let (label, icon) = if folds.is_full() {
        ("diff-collapse", I::CollapseAll)
    } else {
        ("diff-expand", I::ExpandAll)
    };
    if tool_button(ui, label, icon, false, false) {
        folds.toggle_all();
    }
}

pub(crate) fn wrap_button(ui: &mut Ui<'_>, wrap: &mut bool) {
    let label = if *wrap {
        t!("code-nowrap")
    } else {
        t!("code-wrap")
    };
    let button = ui
        .button(&label)
        .icon(I::ReturnKey)
        .icon_only()
        .small()
        .tooltip(&label);
    if (if *wrap {
        button.primary()
    } else {
        button.ghost()
    })
    .clicked()
    {
        *wrap = !*wrap;
    }
}

fn tool_button(
    ui: &mut Ui<'_>,
    key: &'static str,
    icon: I,
    with_text: bool,
    disabled: bool,
) -> bool {
    let button = ui
        .button(t!(key))
        .icon(icon)
        .small()
        .ghost()
        .disabled(disabled)
        .tooltip(t!(key));
    if with_text {
        button.clicked()
    } else {
        button.icon_only().clicked()
    }
}

fn ref_badge(ui: &mut Ui<'_>, reference: &CommitRef) {
    let label = reference.label();
    ui.badge(label);
}

fn submodule_status_key(status: SubmoduleStatus) -> &'static str {
    match status {
        SubmoduleStatus::Normal => "submodule-normal",
        SubmoduleStatus::NotInited => "submodule-not-inited",
        SubmoduleStatus::RevisionChanged => "submodule-revision-changed",
        SubmoduleStatus::Unmerged => "submodule-unmerged",
        SubmoduleStatus::Modified => "submodule-modified",
    }
}

fn action_shortcut(action: Action, prefs: &Preferences) -> Option<String> {
    match action {
        Action::Settings => Some(customize::key(prefs, 3).to_string()),
        Action::OpenRepository => Some(customize::key(prefs, 0).to_string()),
        Action::RefreshRepository => Some(customize::key(prefs, 4).to_string()),
        _ => None,
    }
}

impl App for GitRillApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        #[cfg(windows)]
        crate::windows_icon::install(ui);
        let waker = ui.waker();
        // Leave both the ref context menus and the commit controls clickable.
        ui.set_toast_position(cpui::ToastPosition::BottomRight);
        self.poll_background(&waker);
        self.poll_watchers(&waker);
        if self.poll_updates(ui) {
            return;
        }
        self.poll_auto_fetch(ui);
        let pending = std::mem::take(&mut self.pending_open);
        for path in pending {
            self.start_open(waker.clone(), path);
        }
        if self.changes_width == 0. {
            self.changes_width = (ui.window_size().0 * 0.21).clamp(230., 340.);
        }
        if self.customize.poll(ui, &mut self.prefs) {
            self.save_preferences();
        }
        self.poll_home(ui);
        if self.page == Page::Welcome && !ui.is_dialog_open("preferences") {
            for path in ui.dropped_files().to_vec() {
                self.start_open(waker.clone(), path);
            }
        }
        self.handle_shortcuts(ui, &waker);

        let sidebar =
            (self.page == Page::Repository || self.has_library()).then_some(self.nav_width);
        let frame = gitrill_ui::theme::window_frame(&ui.theme());
        ui.column().fill().bg(frame).children(|ui| {
            chrome::workspace(ui, sidebar, |ui| match self.page {
                Page::Welcome => self.welcome(ui, sidebar),
                Page::Repository => self.repo_page(ui, &waker),
            });
            self.write_notices.show(ui);
            self.status_bar(ui);
        });
        self.write_progress(ui);
        self.home_dialogs(ui);
        self.create_progress(ui);
        self.create_dialog(ui, &waker);
        self.check_dialog_owners(ui);
        self.mainline_dialog(ui, &waker);
        self.command_palette(ui, &waker);
        self.settings_dialog(ui);
        self.commit_file_dialog(ui, &waker);
        self.statistics_dialog(ui);
        self.bisect_dialog(ui, &waker);
        self.lfs_dialog(ui, &waker);
        self.compare_dialog(ui, &waker);
        self.gitflow_dialog(ui, &waker);
        self.links_dialog(ui);
        self.custom_actions_dialog(ui, &waker);
        self.workspaces_dialog(ui, &waker);
        self.history_filter_dialog(ui, &waker);
        self.goto_line_dialog(ui);
        self.apply_patch_dialog(ui, &waker);
        self.interactive_rebase_dialog(ui, &waker);
        self.conflict_editor_dialog(ui, &waker);
        self.archive_dialog(ui, &waker);
        self.format_patch_dialog(ui, &waker);
        self.git_credentials_dialog(ui);
        self.maintenance_dialog(ui, &waker);
        self.branch_create_dialog(ui, &waker);
        self.branch_rename_dialog(ui, &waker);
        self.worktree_create_dialog(ui, &waker);
        self.submodule_add_dialog(ui, &waker);
        self.remote_add_dialog(ui, &waker);
        self.remote_rename_dialog(ui, &waker);
        self.remote_url_dialog(ui, &waker);
        self.remote_settings_dialog(ui, &waker);
        self.sync_dialog(ui, &waker);
        self.tag_create_dialog(ui, &waker);
        self.stash_create_dialog(ui, &waker);
        self.reset_commit_dialog(ui, &waker);
        self.review_dialog(ui, &waker);
        self.removal_dialog(ui, &waker);
        self.discard_dialog(ui, &waker);
        self.poll_preferences(ui);
        if let Some(toast) = self.pending_toast.take() {
            ui.toast(toast);
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if let Some(instance) = &self.instance {
            instance.wake_with(app.waker());
            for activation in instance.activations() {
                if let Some(path) = crate::cli::activation_path(activation.args(), activation.cwd())
                {
                    self.pending_open.push(path);
                }
            }
        }
        if app.windows().is_empty() {
            self.flush_preferences();
            app.quit();
        }
    }
}

pub fn appearance_to_cpui(preference: AppearancePreference) -> Appearance {
    match preference {
        AppearancePreference::System => Appearance::System,
        AppearancePreference::Light => Appearance::Light,
        AppearancePreference::Dark => Appearance::Dark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) use crate::translations::install_for_tests as install_translations;

    #[test]
    fn conventional_type_replaces_prefix_and_preserves_scope() {
        assert_eq!(
            CommitType::from_message("feat(ui): add diff"),
            CommitType::Feat
        );
        assert_eq!(CommitType::from_message("plain subject"), CommitType::None);
        assert_eq!(
            apply_commit_type("add diff", CommitType::Fix),
            "fix: add diff"
        );
        assert_eq!(
            apply_commit_type("feat(ui): add diff", CommitType::Fix),
            "fix(ui): add diff"
        );
        assert_eq!(
            apply_commit_type("feat(ui): add diff", CommitType::None),
            "add diff"
        );
        assert_eq!(
            apply_commit_type("plain: subject", CommitType::Docs),
            "docs: plain: subject"
        );
    }
}
