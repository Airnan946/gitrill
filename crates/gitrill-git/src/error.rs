use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

/// Closed set of presentation-safe diagnoses. Git may echo credentials in
/// arguments, hook output or server responses, even for local operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandFailure {
    Authentication,
    Permission,
    Network,
    Repository,
    AlreadyExists,
    Locked,
    LocalChanges,
    Conflicts,
    StaleLease,
    Rejected,
    Revision,
    Identity,
    Other,
}

impl CommandFailure {
    fn classify(stderr: &str) -> Self {
        // Never copy text from the command, even when the message is unknown
        // or in another language. Bound the work on verbose hook output.
        let end = stderr
            .char_indices()
            .nth(8192)
            .map_or(stderr.len(), |(i, _)| i);
        let text = stderr[..end].to_ascii_lowercase();
        let has = |patterns: &[&str]| patterns.iter().any(|s| text.contains(s));
        if has(&[
            "authentication failed",
            "could not read username",
            "could not read password",
            "permission denied (publickey",
        ]) {
            Self::Authentication
        } else if has(&["permission denied", "access denied", "returned error: 403"]) {
            Self::Permission
        } else if has(&[
            "could not resolve host",
            "could not resolve hostname",
            "failed to connect",
            "connection timed out",
            "unable to access",
        ]) {
            Self::Network
        } else if text.contains("repository") && text.contains("does not exist")
            || has(&[
                "repository not found",
                "could not read from remote repository",
                "does not appear to be a git repository",
            ])
        {
            Self::Repository
        } else if has(&["index.lock", "cannot lock ref", "another git process"]) {
            Self::Locked
        } else if text.contains("already exists") {
            Self::AlreadyExists
        } else if has(&[
            "would be overwritten",
            "local modifications",
            "unstaged changes",
            "contains modified content",
        ]) {
            Self::LocalChanges
        } else if has(&["conflict", "unmerged files", "resolve your current index"]) {
            Self::Conflicts
        } else if text.contains("stale info") {
            Self::StaleLease
        } else if has(&[
            "[rejected]",
            "[remote rejected]",
            "non-fast-forward",
            "failed to push some refs",
        ]) {
            Self::Rejected
        } else if has(&[
            "unknown revision",
            "bad revision",
            "invalid reference",
            "not a valid ref",
            "did not match any file",
        ]) {
            Self::Revision
        } else if has(&["identity unknown", "unable to auto-detect email address"]) {
            Self::Identity
        } else {
            Self::Other
        }
    }
}

impl fmt::Display for CommandFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Authentication => "Authentication failed",
            Self::Permission => "Permission denied",
            Self::Network => "Connection failed",
            Self::Repository => "Repository does not exist or is inaccessible",
            Self::AlreadyExists => "Target already exists",
            Self::Locked => "Index or reference is locked",
            Self::LocalChanges => "Local changes prevent this operation",
            Self::Conflicts => "Check for unresolved conflicts",
            Self::StaleLease => "Remote branch changed. Preview the push again",
            Self::Rejected => "Push rejected",
            Self::Revision => "Unknown revision or path",
            Self::Identity => "Check Git user.name and user.email",
            Self::Other => "Git command failed",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    OperationChanged,
    LinesChanged,
    TargetChanged,
    ConflictChanged,
    PushChanged,
    RemoteChanged,
    StashChanged,
    CheckoutChanged,
    Cancelled,
    NotFound,
    UnsafeDirectory {
        path: PathBuf,
    },
    VersionTooOld {
        found: String,
        minimum: &'static str,
    },
    MergeAutostashUnsupported,
    StashNotCreated,
    MainlineRequired,
    MainlineUnavailable,
    MainlineWorktree,
    MainlineEmpty,
    MainlineChanged,
    MultiplePushDestinations(Vec<String>),
    Io(String),
    Command {
        operation: &'static str,
        code: Option<i32>,
        reason: CommandFailure,
    },
    NotRepository(String),
}

/// GitCommand accepts arbitrary arguments. Only retain known subcommands.
pub(crate) fn operation(args: &[OsString]) -> &'static str {
    const OPERATIONS: &str = "
        add am apply archive bisect blame branch cat-file check-ref-format checkout cherry-pick
        clean clone commit config diff diff-tree fetch for-each-ref format-patch gc hash-object
        init lfs log ls-files ls-remote ls-tree merge merge-base pull push rebase remote reset
        restore rev-list rev-parse revert rm shortlog show show-ref stash status submodule
        symbolic-ref tag update-index update-ref worktree";
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-c" | "-C") => {
                args.next();
            }
            Some("--literal-pathspecs" | "--no-pager") => continue,
            Some(name) => {
                return OPERATIONS
                    .split_ascii_whitespace()
                    .find(|op| *op == name)
                    .unwrap_or("…");
            }
            None => break,
        }
    }
    "…"
}

impl GitError {
    pub(crate) fn command(operation: &'static str, code: Option<i32>, stderr: &str) -> Self {
        Self::Command {
            operation,
            code,
            reason: CommandFailure::classify(stderr),
        }
    }
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::CheckoutChanged => {
                f.write_str("Branch or HEAD changed. Refresh and review the operation again.")
            }
            GitError::StashChanged => f.write_str("Stash list changed. Select the stash again."),
            GitError::RemoteChanged => {
                f.write_str("Remote configuration changed. Review the destination again.")
            }
            GitError::PushChanged => {
                f.write_str("Push destination changed. Review the push again.")
            }
            GitError::ConflictChanged => f.write_str("Conflict changed. Review the file again."),
            GitError::TargetChanged => {
                f.write_str("Target changed or is unavailable. Refresh and select it again.")
            }
            GitError::LinesChanged => f.write_str(
                "Working file or index changed. Refresh the diff and select lines again.",
            ),
            GitError::OperationChanged => {
                f.write_str("Operation changed. Refresh and review again.")
            }
            GitError::Cancelled => write!(f, "Git command cancelled"),
            GitError::NotFound => write!(f, "Git executable was not found in PATH"),
            GitError::UnsafeDirectory { path } => {
                write!(
                    f,
                    "Git refuses to use `{:.512}` because it is not trusted",
                    path.display()
                )
            }
            GitError::VersionTooOld { found, minimum } => {
                write!(f, "Git {found} is too old; {minimum} or newer is required")
            }
            GitError::MergeAutostashUnsupported => write!(
                f,
                "Merge autostash requires Git 2.27 or newer. Commit or stash your changes first."
            ),
            GitError::MainlineRequired => write!(f, "Merge commits require a mainline parent."),
            GitError::MainlineUnavailable => write!(
                f,
                "Cannot verify the merge parents. Check for missing history or replacement objects."
            ),
            GitError::MainlineWorktree => write!(
                f,
                "Finish any ongoing operation, commit or stash changes and move local files that could be overwritten."
            ),
            GitError::MainlineEmpty => {
                write!(f, "There are no changes to apply for this mainline.")
            }
            GitError::MainlineChanged => write!(
                f,
                "The target, mainline or checkout changed. Preview the operation again."
            ),
            GitError::StashNotCreated => write!(f, "Could not confirm a new stash entry."),
            GitError::MultiplePushDestinations(_) => {
                write!(f, "Multiple push destinations are not supported.")
            }
            GitError::Io(message) | GitError::NotRepository(message) => write!(f, "{message:.512}"),
            GitError::Command {
                operation,
                code,
                reason,
            } => {
                write!(f, "git {operation}: {reason}")?;
                match code {
                    Some(code) => write!(f, " (exit code {code})"),
                    None => write!(f, " (terminated)"),
                }
            }
        }
    }
}

impl std::error::Error for GitError {}

#[test]
fn diagnostics_preserve_common_actions_and_drop_unknown_content() {
    let cases = [
        (
            "Permission denied (publickey).",
            CommandFailure::Authentication,
        ),
        ("HTTP returned error: 403", CommandFailure::Permission),
        ("ssh: Could not resolve hostname", CommandFailure::Network),
        (
            "fatal: repository 'TEST_SENTINEL' does not exist",
            CommandFailure::Repository,
        ),
        (
            "error: remote origin already exists.",
            CommandFailure::AlreadyExists,
        ),
        (
            "fatal: Unable to create '/tmp/index.lock': File exists.",
            CommandFailure::Locked,
        ),
        (
            "Your local changes would be overwritten",
            CommandFailure::LocalChanges,
        ),
        ("You have unmerged files.", CommandFailure::Conflicts),
        (
            "! [rejected] HEAD -> main (stale info)",
            CommandFailure::StaleLease,
        ),
        ("! [remote rejected] main -> main", CommandFailure::Rejected),
        (
            "fatal: bad revision 'TEST_SENTINEL'",
            CommandFailure::Revision,
        ),
        ("Author identity unknown", CommandFailure::Identity),
        ("TEST_SENTINEL", CommandFailure::Other),
    ];
    for (message, expected) in cases {
        assert_eq!(CommandFailure::classify(message), expected);
    }
    let raw = "TEST_SENTINEL";
    assert!(!operation(&[raw.into()]).contains(raw));
    assert_eq!(
        CommandFailure::classify(&"汉".repeat(9_000)),
        CommandFailure::Other
    );
}
