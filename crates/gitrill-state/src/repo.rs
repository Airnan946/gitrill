//! Read-only repository snapshot loading.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gitrill_git::{Git, GitError, RepoInfo};
use gitrill_model::{
    Branch, Change, CommitRows, Remote, RepoOperation, Stash, Submodule, Tag, Worktree,
};

pub const DEFAULT_LOG_LIMIT: usize = 1000;

#[derive(Debug, Clone)]
pub struct RepoSnapshot {
    pub info: RepoInfo,
    pub branch: Option<String>,
    pub changes: Vec<Change>,
    pub commits: Arc<CommitRows>,
    /// Time spent on Git history alone. A larger refresh is not a page sample.
    pub first_history_page: Option<Duration>,
    pub branches: Vec<Branch>,
    pub tags: Vec<Tag>,
    pub remotes: Vec<Remote>,
    pub stashes: Vec<Stash>,
    pub worktrees: Vec<Worktree>,
    pub submodules: Vec<Submodule>,
    pub commit_template: Option<String>,
    pub operation: RepoOperation,
    pub operation_state: gitrill_git::OperationState,
    pub head: Option<String>,
    pub head_subject: String,
}

/// Loads repository metadata, refs, working tree changes and recent commits.
///
/// This performs blocking Git calls and must run off the UI thread.
pub fn load_snapshot(git: &Git, path: &Path) -> Result<RepoSnapshot, GitError> {
    load_snapshot_with_limit(git, path, DEFAULT_LOG_LIMIT)
}

pub fn load_snapshot_with_limit(
    git: &Git,
    path: &Path,
    limit: usize,
) -> Result<RepoSnapshot, GitError> {
    load_open_snapshot(git, git.open(path)?, limit)
}

/// Called after the session watcher has been installed, so events during
/// this read will schedule another pass.
pub fn load_open_snapshot(
    git: &Git,
    info: RepoInfo,
    limit: usize,
) -> Result<RepoSnapshot, GitError> {
    let branch = git.current_branch(&info)?;
    let changes = git.status(&info)?;
    let started = Instant::now();
    let commits = git.log(&info, limit)?;
    let first_history_page =
        (limit == DEFAULT_LOG_LIMIT && commits.len() == limit).then(|| started.elapsed());
    let branches = git.branches(&info)?;
    let tags = git.tags(&info)?;
    let remotes = git.remotes(&info)?;
    let stashes = git.stashes(&info)?;
    let worktrees = git.worktrees(&info)?;
    let submodules = git.submodules(&info)?;
    let commit_template = git.commit_template(&info).ok().flatten();
    let operation_state = git.operation_state(&info)?;
    let operation = operation_state.kind;
    let head = branches
        .iter()
        .find(|b| b.is_current)
        .map(|b| b.head.clone());
    let head_subject = match head.as_ref() {
        Some(id) => match commits.iter().find(|c| c.sha == *id) {
            Some(c) => c.subject.clone(),
            None => git
                .command(&info.root)
                .args(["show", "-s", "--no-show-signature", "--format=%s", id])
                .run()?
                .into_success()?
                .trim()
                .to_owned(),
        },
        None => String::new(),
    };
    Ok(RepoSnapshot {
        info,
        branch,
        changes,
        commits: Arc::new(commits.into()),
        first_history_page,
        branches,
        tags,
        remotes,
        stashes,
        worktrees,
        submodules,
        commit_template,
        operation,
        operation_state,
        head,
        head_subject,
    })
}
