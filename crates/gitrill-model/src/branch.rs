//! Branch and tracking information parsed from Git refs.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Branch {
    pub name: String,
    pub full_name: String,
    pub is_local: bool,
    pub is_current: bool,
    pub is_detached_head: bool,
    pub head: String,
    pub committer_date: i64,
    /// Full upstream ref, e.g. `refs/remotes/origin/main`.
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub upstream_gone: bool,
    pub remote: Option<String>,
    pub worktree_path: Option<String>,
}

impl Branch {
    pub fn friendly_name(&self) -> String {
        if self.is_detached_head {
            "HEAD".to_owned()
        } else if self.is_local {
            self.name.clone()
        } else {
            format!("{}/{}", self.remote.as_deref().unwrap_or(""), self.name)
        }
    }

    pub fn has_worktree(&self) -> bool {
        !self.is_current && self.worktree_path.is_some()
    }

    pub fn upstream_short(&self) -> Option<&str> {
        self.upstream.as_deref().map(|upstream| {
            upstream
                .strip_prefix("refs/remotes/")
                .or_else(|| upstream.strip_prefix("refs/heads/"))
                .unwrap_or(upstream)
        })
    }

    pub fn track_description(&self) -> String {
        match (self.ahead, self.behind) {
            (ahead, behind) if ahead > 0 && behind > 0 => format!("{ahead}↑ {behind}↓"),
            (ahead, 0) if ahead > 0 => format!("{ahead}↑"),
            (0, behind) if behind > 0 => format!("{behind}↓"),
            _ => String::new(),
        }
    }
}
