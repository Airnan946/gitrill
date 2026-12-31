//! Domain types shared by the Git layer, state and UI.

pub mod branch;
pub mod change;
pub mod commit;
pub mod conflict;
pub mod diff;
pub mod operation;
pub mod remote;
mod rows;
pub mod stash;
pub mod submodule;
pub mod tag;
pub mod worktree;

pub use branch::Branch;
pub use change::{Change, ChangeState, ConflictReason};
pub use commit::{Commit, CommitDetail, CommitRef, CommitSearchMethod, RefKind, Signature};
pub use diff::{
    BINARY_PREVIEW_LIMIT, Diff, DiffLimit, DiffRow, DiffRowKind, FileDiff, FileDiffContent,
    IMAGE_BYTES_LIMIT, SelectionError, annotate_word_ranges, apply_selected_forward, build_diff,
    build_line_diff, change_blocks, change_rows, check_diff_budget, revert_selected,
    try_apply_selected_forward, try_revert_selected, word_ranges,
};
pub use operation::RepoOperation;
pub use remote::Remote;
pub use rows::CommitRows;
pub use stash::Stash;
pub use submodule::{Submodule, SubmoduleStatus};
pub use tag::Tag;
pub use worktree::Worktree;
