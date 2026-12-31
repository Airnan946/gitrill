//! In-progress repository operations (merge, rebase, cherry-pick, revert, am).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepoOperation {
    #[default]
    None,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    ApplyMailbox,
}

impl RepoOperation {
    pub fn is_active(self) -> bool {
        self != RepoOperation::None
    }
}
