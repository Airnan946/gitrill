//! Git CLI discovery, execution and read-only repository queries.
//!
//! The execution model follows SourceGit: Git's own command line interface is the source of
//! truth, with a fixed locale, NUL-delimited output and hidden askpass/editor modes provided by
//! the application binary.

mod bisect;
mod blame;
mod branches;
mod cancel;
mod conflict;
mod discard;
mod error;
mod files;
mod gitflow;
#[cfg(windows)]
mod job;
mod lfs;
mod lines;
mod mainline;
mod ops;
mod progress;
mod remotes;
pub use progress::{CloneMonitor, CloneProgress, CloneStage};
mod repo;
mod runner;
mod safe;
mod scan;
mod stashes;
mod stats;
mod submodules;
mod sync;
mod tags;
mod target;
mod topology;
mod worktree;
mod worktrees;

pub use bisect::BisectStatus;
pub use blame::{BlameLine, parse_blame};
pub use branches::{parse_branches, parse_track_status};
pub use cancel::CancelToken;
pub use conflict::{ConflictInput, ConflictReview};
pub use discard::DiscardPlan;
pub use error::{CommandFailure, GitError};
pub use gitflow::{GitFlowConfig, GitFlowKind};
pub use lfs::{parse_lfs_patterns, read_lfs_patterns};
pub use lines::{LineAction, WorkingPreview};
pub use mainline::{MainlinePlan, ReplayKind, ReplayParent};
pub use ops::{ArchiveFormat, OperationState, ResetMode};
pub use remotes::{parse_remotes, remote_label};
pub use repo::{
    CloneOptions, HistoryCache, HistoryTopology, HistoryVisit, LogOptions, RepoInfo, parse_log,
    parse_name_status, parse_status,
};
pub use runner::{
    EditorMode, Git, GitBytesOutput, GitCommand, GitOutput, GitVersion, MIN_GIT_VERSION,
    background_command, editor_config, quote_for_shell,
};
pub use safe::{is_untrusted_output, normalize_safe_directory, parse_suggested_safe_directory};
pub use scan::{DEFAULT_SCAN_DEPTH, ScanOutcome, scan_repositories};
pub use stashes::parse_stashes;
pub use stats::{ContributorStat, RepoStatistics, parse_shortlog};
pub use submodules::parse_submodule_status;
pub use sync::PushPlan;
pub use tags::parse_tags;
pub use target::RevisionTarget;
pub use worktree::{ConflictSide, ConflictStages, MaintenanceSnapshot};
pub use worktrees::parse_worktrees;
