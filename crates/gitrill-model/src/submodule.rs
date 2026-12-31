//! Submodule model.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubmoduleStatus {
    #[default]
    Normal,
    NotInited,
    RevisionChanged,
    Unmerged,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Submodule {
    pub path: String,
    pub sha: String,
    pub url: String,
    pub branch: Option<String>,
    pub status: SubmoduleStatus,
}

impl Submodule {
    pub fn is_dirty(&self) -> bool {
        !matches!(
            self.status,
            SubmoduleStatus::Normal | SubmoduleStatus::NotInited
        )
    }
}
