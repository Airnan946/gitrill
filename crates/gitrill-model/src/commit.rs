//! Commit, signature and ref decoration types.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Signature {
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefKind {
    Head,
    CurrentBranch,
    LocalBranch,
    RemoteBranch,
    Tag,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitRef {
    pub kind: RefKind,
    pub name: String,
}

impl CommitRef {
    pub fn label(&self) -> String {
        match self.kind {
            RefKind::Head | RefKind::CurrentBranch => self.name.clone(),
            RefKind::LocalBranch => self.name.clone(),
            RefKind::RemoteBranch => self.name.clone(),
            RefKind::Tag => format!("tag: {}", self.name),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub refs: Vec<CommitRef>,
    pub author: Signature,
    pub author_time: i64,
    pub committer: Signature,
    pub committer_time: i64,
    /// Git %ci, including the committer’s UTC offset.
    pub commit_date: String,
    pub subject: String,
}

impl Commit {
    pub fn short_sha(&self) -> &str {
        let end = self.sha.len().min(8);
        &self.sha[..end]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommitSearchMethod {
    BySha,
    ByAuthor,
    #[default]
    ByMessage,
    ByPath,
    ByContent,
}

impl CommitSearchMethod {
    pub const ALL: [CommitSearchMethod; 5] = [
        CommitSearchMethod::ByMessage,
        CommitSearchMethod::ByAuthor,
        CommitSearchMethod::BySha,
        CommitSearchMethod::ByPath,
        CommitSearchMethod::ByContent,
    ];
}

/// Added and deleted lines keyed by destination path. Binary files have no entry.
pub type FileStats = std::collections::HashMap<String, (usize, usize)>;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommitDetail {
    pub file_stats: FileStats,
    /// Whole-commit line counts relative to the first parent, excluding binary files.
    pub additions: usize,
    pub deletions: usize,
    /// Full commit message (`%B`), without trailing whitespace.
    pub message: String,
    /// Files changed compared to the first parent (or the empty tree for a root commit).
    pub files: Vec<crate::Change>,
}

/// Parses `%D` from `git log --decorate=full` into normalized refs.
pub fn parse_decorations(raw: &str) -> Vec<CommitRef> {
    let mut refs = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if part.ends_with("/HEAD") {
            continue;
        }
        let parsed = if let Some(name) = part.strip_prefix("tag: refs/tags/") {
            Some(CommitRef {
                kind: RefKind::Tag,
                name: name.to_owned(),
            })
        } else if let Some(name) = part.strip_prefix("tag: ") {
            Some(CommitRef {
                kind: RefKind::Tag,
                name: name.to_owned(),
            })
        } else if let Some(name) = part.strip_prefix("HEAD -> refs/heads/") {
            Some(CommitRef {
                kind: RefKind::CurrentBranch,
                name: name.to_owned(),
            })
        } else if let Some(name) = part.strip_prefix("refs/heads/") {
            Some(CommitRef {
                kind: RefKind::LocalBranch,
                name: name.to_owned(),
            })
        } else if let Some(name) = part.strip_prefix("refs/remotes/") {
            Some(CommitRef {
                kind: RefKind::RemoteBranch,
                name: name.to_owned(),
            })
        } else if part == "HEAD" {
            Some(CommitRef {
                kind: RefKind::Head,
                name: "HEAD".to_owned(),
            })
        } else {
            None
        };
        if let Some(parsed) = parsed {
            refs.push(parsed);
        }
    }
    refs.sort_by(|l, r| l.kind.cmp(&r.kind).then_with(|| l.name.cmp(&r.name)));
    refs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorations_are_normalized_and_sorted() {
        let refs = parse_decorations(
            "HEAD -> refs/heads/feature, tag: refs/tags/v1.0, refs/remotes/origin/main, refs/remotes/origin/HEAD",
        );
        assert_eq!(
            refs,
            vec![
                CommitRef {
                    kind: RefKind::CurrentBranch,
                    name: "feature".into()
                },
                CommitRef {
                    kind: RefKind::RemoteBranch,
                    name: "origin/main".into()
                },
                CommitRef {
                    kind: RefKind::Tag,
                    name: "v1.0".into()
                },
            ]
        );
    }

    #[test]
    fn detached_head_and_empty_decorations() {
        assert_eq!(
            parse_decorations("HEAD"),
            vec![CommitRef {
                kind: RefKind::Head,
                name: "HEAD".into()
            }]
        );
        assert!(parse_decorations("").is_empty());
    }
}
