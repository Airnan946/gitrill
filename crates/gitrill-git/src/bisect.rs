//! Git bisect state and commands.

use crate::{Git, GitError, RepoInfo};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BisectStatus {
    pub active: bool,
    pub current: Option<String>,
    pub log: String,
}

impl Git {
    /// Starts a bisect session, optionally seeding bad and good revisions.
    pub fn bisect_start(
        &self,
        repo: &RepoInfo,
        bad: Option<&str>,
        good: Option<&str>,
    ) -> Result<String, GitError> {
        if repo.git_dir.join("BISECT_START").exists() {
            return Err(GitError::Io("Reset the active bisect session first".into()));
        }
        for value in [bad, good]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if value.starts_with('-') {
                return Err(GitError::Io("Invalid bisect revision".into()));
            }
            self.command(&repo.root)
                .args(["rev-parse", "--verify", &format!("{value}^{{commit}}")])
                .run()?
                .into_success()?;
        }
        let mut command = self.command(&repo.root).args(["bisect", "start"]);
        if let Some(bad) = bad.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.arg(bad);
            if let Some(good) = good.map(str::trim).filter(|value| !value.is_empty()) {
                command = command.arg(good);
            }
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Marks the current commit (or `rev`) as good.
    pub fn bisect_good(&self, repo: &RepoInfo, rev: Option<&str>) -> Result<String, GitError> {
        self.bisect_mark(repo, "good", rev)
    }

    /// Marks the current commit (or `rev`) as bad.
    pub fn bisect_bad(&self, repo: &RepoInfo, rev: Option<&str>) -> Result<String, GitError> {
        self.bisect_mark(repo, "bad", rev)
    }

    fn bisect_mark(
        &self,
        repo: &RepoInfo,
        side: &str,
        rev: Option<&str>,
    ) -> Result<String, GitError> {
        let mut command = self.command(&repo.root).args(["bisect", side]);
        if let Some(rev) = rev.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.arg(rev);
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Ends the bisect session and returns to the original branch.
    pub fn bisect_reset(&self, repo: &RepoInfo) -> Result<String, GitError> {
        let output = self
            .command(&repo.root)
            .args(["bisect", "reset"])
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Reads whether bisect is active, its current commit and its step log.
    pub fn bisect_status(&self, repo: &RepoInfo) -> Result<BisectStatus, GitError> {
        let active = repo.git_dir.join("BISECT_START").exists();
        if !active {
            return Ok(BisectStatus::default());
        }
        let current = self
            .command(&repo.root)
            .args(["rev-parse", "--short", "HEAD"])
            .run()
            .ok()
            .filter(|output| output.success)
            .map(|output| output.stdout.trim().to_owned())
            .filter(|value| !value.is_empty());
        let log = self
            .command(&repo.root)
            .args(["bisect", "log"])
            .run()
            .ok()
            .filter(|output| output.success)
            .map(|output| output.stdout.trim().to_owned())
            .unwrap_or_default();
        Ok(BisectStatus {
            active: true,
            current,
            log,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_status_is_inactive() {
        assert_eq!(
            BisectStatus::default(),
            BisectStatus {
                active: false,
                current: None,
                log: String::new()
            }
        );
    }
}
