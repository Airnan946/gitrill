//! A reviewed history target keeps its namespace and the exact selected object.
use crate::{Git, GitError, RepoInfo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevisionTarget {
    Local {
        name: String,
        oid: String,
    },
    Remote {
        remote: String,
        name: String,
        oid: String,
    },
    Tag {
        name: String,
        object: String,
        commit: String,
    },
    Commit(String),
}

fn changed() -> GitError {
    GitError::TargetChanged
}

impl RevisionTarget {
    pub fn commit(&self) -> &str {
        match self {
            Self::Local { oid, .. } | Self::Remote { oid, .. } => oid,
            Self::Tag { commit, .. } | Self::Commit(commit) => commit,
        }
    }

    pub fn verify(&self, git: &Git, repo: &RepoInfo) -> Result<(), GitError> {
        let commit = self.commit();
        if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(changed());
        }
        let reference = match self {
            Self::Local { name, oid } => Some((format!("refs/heads/{name}"), oid)),
            Self::Remote { remote, name, oid } => {
                Some((format!("refs/remotes/{remote}/{name}"), oid))
            }
            Self::Tag { name, object, .. } => Some((format!("refs/tags/{name}"), object)),
            Self::Commit(_) => None,
        };
        let mut target = commit;
        if let Some((full, expected)) = reference {
            let actual = git
                .command(&repo.root)
                .args(["show-ref", "--verify", "--hash", &full])
                .run()?;
            if !actual.success || actual.stdout.trim() != expected {
                return Err(changed());
            }
            target = expected;
        }
        let peeled = git
            .command(&repo.root)
            .args(["rev-parse", "--verify", &format!("{target}^{{commit}}")])
            .run()?;
        if !peeled.success || peeled.stdout.trim() != commit {
            return Err(changed());
        }
        Ok(())
    }
}

impl Git {
    pub fn checkout_reviewed(
        &self,
        repo: &RepoInfo,
        target: &RevisionTarget,
    ) -> Result<String, GitError> {
        target.verify(self, repo)?;
        match target {
            RevisionTarget::Local { name, .. } => self.switch_local(repo, name),
            RevisionTarget::Remote { remote, name, .. } => self.checkout_remote(repo, remote, name),
            RevisionTarget::Tag { .. } | RevisionTarget::Commit(_) => self
                .command(&repo.root)
                .args(["switch", "--detach", "--", target.commit()])
                .run()?
                .into_success(),
        }
    }

    fn switch_local(&self, repo: &RepoInfo, name: &str) -> Result<String, GitError> {
        self.command(&repo.root)
            .args(["switch", "--no-guess", "--", name])
            .run()?
            .into_success()
    }

    /// Non-interactive convenience. No path interpretation or remote guessing.
    pub fn checkout(&self, repo: &RepoInfo, target: &str) -> Result<String, GitError> {
        if target.is_empty() || target.starts_with('-') {
            return Err(changed());
        }
        let branch = self
            .command(&repo.root)
            .args([
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{target}"),
            ])
            .run()?;
        if branch.success {
            return self.switch_local(repo, target);
        }
        let tag = self
            .command(&repo.root)
            .args([
                "show-ref",
                "--verify",
                "--hash",
                &format!("refs/tags/{target}"),
            ])
            .run()?;
        let target = if tag.success {
            tag.stdout.trim()
        } else {
            target
        };
        if !matches!(target.len(), 40 | 64) || !target.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(changed());
        }
        self.command(&repo.root)
            .args(["switch", "--detach", "--", target])
            .run()?
            .into_success()
    }
}
