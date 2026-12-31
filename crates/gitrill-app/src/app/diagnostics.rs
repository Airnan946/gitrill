//! Only structured summaries cross the boundary into write notifications.
use cpui::t;
use gitrill_git::{CommandFailure, GitError};

pub(super) fn exit_status(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("{} {code}", t!("command-exit-code")),
        None => t!("command-terminated").to_string(),
    }
}

pub(super) fn git_error(error: GitError) -> String {
    let (operation, code, reason) = match error {
        GitError::CheckoutChanged => return t!("stale-checkout").to_string(),
        GitError::StashChanged => return t!("stale-stash").to_string(),
        GitError::RemoteChanged => return t!("stale-remote").to_string(),
        GitError::PushChanged => return t!("stale-push").to_string(),
        GitError::ConflictChanged => return t!("stale-conflict").to_string(),
        GitError::TargetChanged => return t!("stale-target").to_string(),
        GitError::LinesChanged => return t!("stale-lines").to_string(),
        GitError::OperationChanged => return t!("stale-operation").to_string(),
        GitError::MainlineRequired => return t!("commit-mainline-required").to_string(),
        GitError::MainlineUnavailable => return t!("mainline-unavailable").to_string(),
        GitError::MainlineEmpty => return t!("mainline-no-changes").to_string(),
        GitError::MainlineWorktree => return t!("mainline-worktree").to_string(),
        GitError::MainlineChanged => return t!("mainline-changed").to_string(),
        GitError::StashNotCreated => return t!("stash-not-created").to_string(),
        GitError::MergeAutostashUnsupported => return t!("git-error-merge-autostash").to_string(),
        GitError::Command {
            operation,
            code,
            reason,
        } => (operation, code, reason),
        _ => return error.to_string(),
    };
    let key = match reason {
        CommandFailure::Authentication => "git-error-authentication",
        CommandFailure::Permission => "git-error-permission",
        CommandFailure::Network => "git-error-network",
        CommandFailure::Repository => "git-error-repository",
        CommandFailure::AlreadyExists => "git-error-exists",
        CommandFailure::Locked => "git-error-locked",
        CommandFailure::LocalChanges => "git-error-local-changes",
        CommandFailure::Conflicts => "git-error-conflicts",
        CommandFailure::StaleLease => "git-error-lease",
        CommandFailure::Rejected => "git-error-rejected",
        CommandFailure::Revision => "git-error-revision",
        CommandFailure::Identity => "git-error-identity",
        CommandFailure::Other => "git-error-other",
    };
    t!(
        "git-command-error",
        operation = operation,
        reason = t!(key).to_string(),
        status = exit_status(code)
    )
    .to_string()
}
