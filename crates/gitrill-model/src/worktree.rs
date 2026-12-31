//! Git worktree model.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Worktree {
    pub path: String,
    pub head: String,
    /// Full branch ref, e.g. `refs/heads/main`, when not detached.
    pub branch: Option<String>,
    pub is_bare: bool,
    pub is_detached: bool,
    pub is_locked: bool,
    pub is_prunable: bool,
}

impl Worktree {
    pub fn branch_name(&self) -> Option<&str> {
        self.branch
            .as_deref()
            .map(|branch| branch.strip_prefix("refs/heads/").unwrap_or(branch))
    }
}
