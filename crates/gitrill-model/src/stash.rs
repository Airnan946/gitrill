//! Stash entry model.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stash {
    /// Selector such as `stash@{0}`.
    pub name: String,
    pub sha: String,
    pub parents: Vec<String>,
    pub time: i64,
    pub message: String,
}

impl Stash {
    pub fn subject(&self) -> &str {
        self.message.lines().next().unwrap_or("").trim()
    }
}
