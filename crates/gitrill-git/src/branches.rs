//! Branch listing via `git branch --format`.

use gitrill_model::Branch;

use crate::error::GitError;
use crate::repo::RepoInfo;
use crate::runner::Git;

const FORMAT: &str = "%(refname)%00%(committerdate:unix)%00%(objectname)%00%(HEAD)%00%(upstream)%00%(upstream:track)%00%(worktreepath)";

impl Git {
    /// Lists local, remote and detached-HEAD entries.
    pub fn branches(&self, repo: &RepoInfo) -> Result<Vec<Branch>, GitError> {
        let output = self
            .command(&repo.root)
            .args(["branch", "-l", "--all", "-v", &format!("--format={FORMAT}")])
            .run()?;
        Ok(parse_branches(&output.into_success()?))
    }
}

/// Parses `git branch -l --all -v --format=...` output.
pub fn parse_branches(input: &str) -> Vec<Branch> {
    let mut branches = Vec::new();
    for line in input.lines() {
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\0').collect();
        if parts.len() != 7 {
            continue;
        }
        let refname = parts[0];
        if refname.is_empty() || refname.ends_with("/HEAD") {
            continue;
        }

        let mut branch = Branch {
            full_name: refname.to_owned(),
            committer_date: parts[1].parse().unwrap_or(0),
            head: parts[2].to_owned(),
            is_current: parts[3] == "*",
            upstream: non_empty(parts[4]),
            worktree_path: non_empty(parts[6]),
            ..Branch::default()
        };

        if let Some(name) = refname.strip_prefix("refs/heads/") {
            branch.name = name.to_owned();
            branch.is_local = true;
        } else if let Some(rest) = refname.strip_prefix("refs/remotes/") {
            let Some((remote, name)) = rest.split_once('/') else {
                continue;
            };
            branch.remote = Some(remote.to_owned());
            branch.name = name.to_owned();
            branch.is_local = false;
        } else {
            // `git branch` reports detached HEAD as `(HEAD detached at ...)`.
            branch.name = "HEAD".to_owned();
            branch.is_local = true;
            branch.is_detached_head = true;
        }

        let (ahead, behind, gone) = parse_track_status(parts[5]);
        branch.ahead = ahead;
        branch.behind = behind;
        branch.upstream_gone = branch.upstream.is_some() && gone;
        branches.push(branch);
    }
    branches
}

fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

/// Parses `%(upstream:track)` values such as `[ahead 1, behind 2]` or `[gone]`.
pub fn parse_track_status(text: &str) -> (usize, usize, bool) {
    let mut ahead = 0;
    let mut behind = 0;
    let mut gone = false;
    let trimmed = text.trim().trim_start_matches('[').trim_end_matches(']');
    for token in trimmed.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        if token == "gone" {
            gone = true;
        } else if let Some(value) = token.strip_prefix("ahead ") {
            ahead = value.trim().parse().unwrap_or(0);
        } else if let Some(value) = token.strip_prefix("behind ") {
            behind = value.trim().parse().unwrap_or(0);
        }
    }
    (ahead, behind, gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_local_remote_detached_and_tracking() {
        let lines = [
            [
                "refs/heads/main",
                "",
                "abc",
                "*",
                "refs/remotes/origin/main",
                "[ahead 1, behind 2]",
                "",
            ]
            .join("\0"),
            ["refs/heads/feature", "", "def", " ", "", "", ""].join("\0"),
            ["refs/remotes/origin/main", "", "abc", " ", "", "", ""].join("\0"),
            ["refs/remotes/origin/HEAD", "", "abc", " ", "", "", ""].join("\0"),
            ["(HEAD detached at abc)", "", "abc", "*", "", "", ""].join("\0"),
            [
                "refs/heads/gone",
                "",
                "abc",
                " ",
                "refs/remotes/origin/gone",
                "[gone]",
                "",
            ]
            .join("\0"),
        ]
        .join("\n");
        let input = lines.as_str();
        let branches = parse_branches(input);
        assert_eq!(branches.len(), 5);

        let main = branches
            .iter()
            .find(|b| b.full_name == "refs/heads/main")
            .unwrap();
        assert!(main.is_local);
        assert!(main.is_current);
        assert_eq!(main.name, "main");
        assert_eq!(main.ahead, 1);
        assert_eq!(main.behind, 2);
        assert_eq!(main.upstream.as_deref(), Some("refs/remotes/origin/main"));
        assert_eq!(main.upstream_short(), Some("origin/main"));
        assert!(!main.upstream_gone);

        let remote = branches
            .iter()
            .find(|b| b.full_name == "refs/remotes/origin/main")
            .unwrap();
        assert!(!remote.is_local);
        assert_eq!(remote.remote.as_deref(), Some("origin"));
        assert_eq!(remote.name, "main");
        assert_eq!(remote.friendly_name(), "origin/main");

        let detached = branches.iter().find(|b| b.is_detached_head).unwrap();
        assert_eq!(detached.name, "HEAD");
        assert!(detached.is_current);

        let gone = branches.iter().find(|b| b.name == "gone").unwrap();
        assert!(gone.upstream_gone);
    }

    #[test]
    fn parses_track_status_variants() {
        assert_eq!(parse_track_status(""), (0, 0, false));
        assert_eq!(parse_track_status("="), (0, 0, false));
        assert_eq!(parse_track_status("[ahead 3]"), (3, 0, false));
        assert_eq!(parse_track_status("[behind 4]"), (0, 4, false));
        assert_eq!(parse_track_status("[ahead 1, behind 2]"), (1, 2, false));
        assert_eq!(parse_track_status("[gone]"), (0, 0, true));
    }
}
