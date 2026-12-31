//! Stash listing via `git stash list -z`.

use gitrill_model::Stash;

use crate::error::GitError;
use crate::repo::RepoInfo;
use crate::runner::Git;

impl Git {
    pub fn stashes(&self, repo: &RepoInfo) -> Result<Vec<Stash>, GitError> {
        if repo.bare {
            return Ok(Vec::new());
        }
        let output = self
            .command(&repo.root)
            .args([
                "stash",
                "list",
                "-z",
                "--no-show-signature",
                "--format=%H%n%P%n%ct%n%gd%n%B",
            ])
            .run()?;
        Ok(parse_stashes(&output.into_success()?))
    }
}

/// Parses NUL-separated `git stash list -z` entries.
pub fn parse_stashes(input: &str) -> Vec<Stash> {
    let mut stashes = Vec::new();
    for item in input.split('\0').filter(|item| !item.is_empty()) {
        let mut lines = item.splitn(5, '\n');
        let sha = lines.next().unwrap_or("").trim().to_owned();
        let parents = lines
            .next()
            .unwrap_or("")
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let time = lines.next().unwrap_or("").trim().parse().unwrap_or(0);
        let name = lines.next().unwrap_or("").trim().to_owned();
        let message = lines.next().unwrap_or("").trim_end_matches('\n').to_owned();
        if sha.is_empty() && name.is_empty() {
            continue;
        }
        stashes.push(Stash {
            name,
            sha,
            parents,
            time,
            message,
        });
    }
    stashes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stashes_with_multiline_messages() {
        let input = concat!(
            "aaaa\nbbbb cccc\n1700000000\nstash@{0}\nWIP on main: 1234567 subject\nsecond line\n\0",
            "dddd\neeee\n1700000001\nstash@{1}\nOn feature: message\0",
        );
        let stashes = parse_stashes(input);
        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[0].name, "stash@{0}");
        assert_eq!(stashes[0].sha, "aaaa");
        assert_eq!(stashes[0].parents, vec!["bbbb", "cccc"]);
        assert_eq!(stashes[0].subject(), "WIP on main: 1234567 subject");
        assert_eq!(
            stashes[0].message,
            "WIP on main: 1234567 subject\nsecond line"
        );
        assert_eq!(stashes[1].time, 1_700_000_001);
    }
}
