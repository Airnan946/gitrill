//! Repository statistics from rev-list, shortlog and ls-files.

use crate::{Git, GitError, RepoInfo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContributorStat {
    pub name: String,
    pub commits: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoStatistics {
    pub total_commits: usize,
    pub tracked_files: usize,
    pub contributors: Vec<ContributorStat>,
}

impl Git {
    /// Computes basic repository statistics.
    pub fn statistics(&self, repo: &RepoInfo) -> Result<RepoStatistics, GitError> {
        let count = self
            .command(&repo.root)
            .args(["rev-list", "--count", "--exclude=refs/stash", "--all"])
            .run()?;
        let total_commits = if count.success {
            count.stdout.trim().parse().unwrap_or(0)
        } else {
            0
        };
        let shortlog = self
            .command(&repo.root)
            .args(["shortlog", "-s", "-n", "--exclude=refs/stash", "--all"])
            .run()?;
        let contributors = if shortlog.success {
            parse_shortlog(&shortlog.stdout)
        } else {
            Vec::new()
        };
        let files = self
            .command(&repo.root)
            .args(["ls-files", "-z"])
            .run_bytes()?;
        let tracked_files = if files.success {
            files
                .stdout
                .split(|byte| *byte == 0)
                .filter(|entry| !entry.is_empty())
                .count()
        } else {
            0
        };
        Ok(RepoStatistics {
            total_commits,
            tracked_files,
            contributors,
        })
    }
}

/// Parses `git shortlog -s -n` lines (`count<TAB>name`).
pub fn parse_shortlog(output: &str) -> Vec<ContributorStat> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let (count, name) = line.split_once('\t')?;
            let commits = count.trim().parse().ok()?;
            let name = name.trim();
            (!name.is_empty()).then(|| ContributorStat {
                name: name.to_owned(),
                commits,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortlog_lines() {
        let stats = parse_shortlog("   3\tAlice\n  1\tBob\n");
        assert_eq!(
            stats,
            vec![
                ContributorStat {
                    name: "Alice".to_owned(),
                    commits: 3
                },
                ContributorStat {
                    name: "Bob".to_owned(),
                    commits: 1
                }
            ]
        );
    }
}
