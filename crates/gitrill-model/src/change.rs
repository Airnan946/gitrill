//! Working tree / index change model, matching Git's porcelain v2 status codes.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChangeState {
    #[default]
    None,
    Modified,
    TypeChanged,
    Added,
    Deleted,
    Renamed,
    Copied,
    Untracked,
    Conflicted,
}

impl ChangeState {
    /// Parses the X/Y state character of a porcelain v2 record.
    pub fn from_porcelain_char(ch: char) -> ChangeState {
        match ch {
            'M' => ChangeState::Modified,
            'T' => ChangeState::TypeChanged,
            'A' => ChangeState::Added,
            'D' => ChangeState::Deleted,
            'R' => ChangeState::Renamed,
            'C' => ChangeState::Copied,
            '?' => ChangeState::Untracked,
            _ => ChangeState::None,
        }
    }

    /// Single-character badge used in the change list.
    pub fn badge(self) -> &'static str {
        match self {
            ChangeState::None => "",
            ChangeState::Modified => "M",
            ChangeState::TypeChanged => "T",
            ChangeState::Added => "A",
            ChangeState::Deleted => "D",
            ChangeState::Renamed => "R",
            ChangeState::Copied => "C",
            ChangeState::Untracked => "U",
            ChangeState::Conflicted => "!",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictReason {
    #[default]
    None,
    BothDeleted,
    AddedByUs,
    DeletedByThem,
    AddedByThem,
    DeletedByUs,
    BothAdded,
    BothModified,
}

impl ConflictReason {
    /// Parses the two-character unmerged status from a porcelain v2 `u` record.
    pub fn from_unmerged_status(status: &str) -> ConflictReason {
        match status {
            "DD" => ConflictReason::BothDeleted,
            "AU" => ConflictReason::AddedByUs,
            "UD" => ConflictReason::DeletedByThem,
            "UA" => ConflictReason::AddedByThem,
            "DU" => ConflictReason::DeletedByUs,
            "AA" => ConflictReason::BothAdded,
            "UU" => ConflictReason::BothModified,
            _ => ConflictReason::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub index: ChangeState,
    pub worktree: ChangeState,
    pub path: String,
    pub original_path: Option<String>,
    pub conflict: ConflictReason,
}

impl Change {
    pub fn is_conflicted(&self) -> bool {
        self.worktree == ChangeState::Conflicted
    }
}
