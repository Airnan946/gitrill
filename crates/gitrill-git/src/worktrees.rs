//! Worktree listing via `git worktree list --porcelain`.

use gitrill_model::Worktree;

use crate::error::GitError;
use crate::repo::{RepoInfo, path_output};
use crate::runner::Git;

impl Git {
    pub fn worktrees(&self, repo: &RepoInfo) -> Result<Vec<Worktree>, GitError> {
        let output = self
            .command(&repo.root)
            .args(["worktree", "list", "--porcelain", "-z"])
            .run_bytes()?;
        if output.code == Some(129) {
            // Older Git lacks -z. Reject ambiguous, quoted or split path records.
            let legacy = self
                .command(&repo.root)
                .args(["worktree", "list", "--porcelain"])
                .run_bytes()?
                .into_success()?;
            let legacy = path_output(legacy)?;
            if legacy.lines().any(|line| {
                !line.is_empty()
                    && !matches!(
                        line.split(' ').next(),
                        Some(
                            "worktree"
                                | "HEAD"
                                | "branch"
                                | "detached"
                                | "locked"
                                | "prunable"
                                | "bare"
                        )
                    )
                    || line.starts_with("worktree \"")
            }) {
                return Err(GitError::Io(
                    "Cannot safely read worktree paths with this Git version.".into(),
                ));
            }
            let mut entries = parse_worktrees(&legacy);
            // Old porcelain omits locks. The per-worktree admin directory
            // is also available when a linked checkout is temporarily offline.
            if entries.len() > 1 {
                let output = self
                    .command(&repo.root)
                    .args(["rev-parse", "--git-common-dir"])
                    .run_bytes()?
                    .into_success()?;
                let common = path_output(output)?;
                let dir = repo
                    .root
                    .join(common.strip_suffix('\n').unwrap_or(&common))
                    .join("worktrees");
                let io = |e: std::io::Error| GitError::Io(e.to_string());
                for admin in std::fs::read_dir(dir).map_err(io)? {
                    let admin = admin.map_err(io)?.path();
                    if !admin.join("locked").try_exists().map_err(io)? {
                        continue;
                    }
                    let link = path_output(std::fs::read(admin.join("gitdir")).map_err(io)?)?;
                    let target =
                        std::path::Path::new(link.strip_suffix('\n').unwrap_or(&link)).parent();
                    for entry in &mut entries {
                        if Some(std::path::Path::new(&entry.path)) == target {
                            entry.is_locked = true;
                        }
                    }
                }
            }
            return Ok(entries);
        }
        Ok(parse_worktrees(&path_output(output.into_success()?)?))
    }
}

/// Parses `git worktree list --porcelain` blocks.
pub fn parse_worktrees(input: &str) -> Vec<Worktree> {
    let mut worktrees = Vec::new();
    let mut current: Option<Worktree> = None;
    let nul = input.contains('\0');
    for record in input.split(if nul { '\0' } else { '\n' }) {
        let line = if nul {
            record
        } else {
            record.strip_suffix('\r').unwrap_or(record)
        };
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(worktree) = current.take() {
                worktrees.push(worktree);
            }
            current = Some(Worktree {
                path: path.to_owned(),
                ..Worktree::default()
            });
            continue;
        }
        let Some(worktree) = current.as_mut() else {
            continue;
        };
        if line == "bare" {
            worktree.is_bare = true;
        } else if let Some(head) = line.strip_prefix("HEAD ") {
            worktree.head = head.trim().to_owned();
        } else if let Some(branch) = line.strip_prefix("branch ") {
            worktree.branch = Some(branch.trim().to_owned());
        } else if line == "detached" {
            worktree.is_detached = true;
        } else if line == "locked" || line.starts_with("locked ") {
            worktree.is_locked = true;
        } else if line == "prunable" || line.starts_with("prunable ") {
            worktree.is_prunable = true;
        }
    }
    if let Some(worktree) = current {
        worktrees.push(worktree);
    }
    worktrees
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_main_linked_locked_and_bare_worktrees() {
        let input = "\
worktree /tmp/repo
HEAD aaaa
branch refs/heads/main

worktree /tmp/repo-feature
HEAD bbbb
branch refs/heads/feature
locked in use

worktree /tmp/repo-detached
HEAD cccc
detached

worktree /tmp/bare.git
bare

";
        let worktrees = parse_worktrees(input);
        assert_eq!(worktrees.len(), 4);
        assert_eq!(worktrees[0].path, "/tmp/repo");
        assert_eq!(worktrees[0].branch_name(), Some("main"));
        assert!(worktrees[1].is_locked);
        assert_eq!(worktrees[1].branch_name(), Some("feature"));
        assert!(worktrees[2].is_detached);
        assert!(worktrees[3].is_bare);
    }
}
