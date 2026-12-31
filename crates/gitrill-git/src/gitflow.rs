//! Basic GitFlow branch workflow on top of regular Git commands.

use crate::{EditorMode, Git, GitError, RepoInfo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFlowConfig {
    pub master: String,
    pub develop: String,
    pub feature_prefix: String,
    pub release_prefix: String,
    pub hotfix_prefix: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitFlowKind {
    Feature,
    Release,
    Hotfix,
}

impl GitFlowConfig {
    fn prefix(&self, kind: GitFlowKind) -> &str {
        match kind {
            GitFlowKind::Feature => &self.feature_prefix,
            GitFlowKind::Release => &self.release_prefix,
            GitFlowKind::Hotfix => &self.hotfix_prefix,
        }
    }
}

impl Git {
    fn config_get(&self, repo: &RepoInfo, key: &str) -> Option<String> {
        let output = self
            .command(&repo.root)
            .args(["config", "--get", key])
            .run()
            .ok()?;
        if !output.success {
            return None;
        }
        let value = output.stdout.trim();
        (!value.is_empty()).then(|| value.to_owned())
    }

    fn config_set(&self, repo: &RepoInfo, key: &str, value: &str) -> Result<(), GitError> {
        self.command(&repo.root)
            .args(["config", key, value])
            .run()?
            .into_success()?;
        Ok(())
    }

    fn local_branch_exists(&self, repo: &RepoInfo, branch: &str) -> Result<bool, GitError> {
        let output = self
            .command(&repo.root)
            .args([
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}"),
            ])
            .run()?;
        Ok(output.success)
    }

    /// Reads GitFlow branch/prefix configuration with standard defaults.
    pub fn gitflow_config(&self, repo: &RepoInfo) -> Result<GitFlowConfig, GitError> {
        Ok(GitFlowConfig {
            master: self
                .config_get(repo, "gitflow.branch.master")
                .unwrap_or_else(|| "main".to_owned()),
            develop: self
                .config_get(repo, "gitflow.branch.develop")
                .unwrap_or_else(|| "develop".to_owned()),
            feature_prefix: self
                .config_get(repo, "gitflow.prefix.feature")
                .unwrap_or_else(|| "feature/".to_owned()),
            release_prefix: self
                .config_get(repo, "gitflow.prefix.release")
                .unwrap_or_else(|| "release/".to_owned()),
            hotfix_prefix: self
                .config_get(repo, "gitflow.prefix.hotfix")
                .unwrap_or_else(|| "hotfix/".to_owned()),
        })
    }

    /// Initializes GitFlow: ensures the develop branch exists and writes config keys.
    pub fn gitflow_init(&self, repo: &RepoInfo) -> Result<String, GitError> {
        if !self.has_head(repo)? {
            return Err(GitError::Io(
                "cannot initialize GitFlow without commits".to_owned(),
            ));
        }
        let current = self.current_branch(repo)?;
        let master = match self.config_get(repo, "gitflow.branch.master") {
            Some(master) => master,
            None => current
                .filter(|branch| branch != "develop")
                .unwrap_or_else(|| "main".to_owned()),
        };
        if !self.local_branch_exists(repo, &master)? {
            return Err(GitError::Io(format!(
                "master branch `{master}` does not exist"
            )));
        }
        let develop = self
            .config_get(repo, "gitflow.branch.develop")
            .unwrap_or_else(|| "develop".to_owned());
        if !self.local_branch_exists(repo, &develop)? {
            self.command(&repo.root)
                .args(["branch", &develop, &master])
                .run()?
                .into_success()?;
        }
        let config = self.gitflow_config(repo)?;
        self.config_set(repo, "gitflow.branch.master", &master)?;
        self.config_set(repo, "gitflow.branch.develop", &develop)?;
        self.config_set(repo, "gitflow.prefix.feature", &config.feature_prefix)?;
        self.config_set(repo, "gitflow.prefix.release", &config.release_prefix)?;
        self.config_set(repo, "gitflow.prefix.hotfix", &config.hotfix_prefix)?;
        Ok(String::new())
    }

    /// Starts a feature/release/hotfix branch from the configured base branch.
    pub fn gitflow_start(
        &self,
        repo: &RepoInfo,
        kind: GitFlowKind,
        name: &str,
    ) -> Result<String, GitError> {
        let name = validate_name(name)?;
        let config = self.gitflow_config(repo)?;
        let base = match kind {
            GitFlowKind::Feature | GitFlowKind::Release => config.develop.as_str(),
            GitFlowKind::Hotfix => config.master.as_str(),
        };
        if !self.local_branch_exists(repo, base)? {
            return Err(GitError::Io(format!(
                "base branch `{base}` does not exist; initialize GitFlow first"
            )));
        }
        let target = format!("{}{name}", config.prefix(kind));
        let output = self
            .command(&repo.root)
            .editor(EditorMode::None)
            .args(["checkout", "-b", &target, base])
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Finishes a feature/release/hotfix branch by merging it and deleting it.
    pub fn gitflow_finish(
        &self,
        repo: &RepoInfo,
        kind: GitFlowKind,
        name: &str,
        tag: Option<&str>,
    ) -> Result<String, GitError> {
        let name = validate_name(name)?;
        let config = self.gitflow_config(repo)?;
        let target = format!("{}{name}", config.prefix(kind));
        if !self.local_branch_exists(repo, &target)? {
            return Err(GitError::Io(format!("branch `{target}` does not exist")));
        }
        // Validate before the first checkout. A rejected release must not advance master.
        for branch in [&config.develop, &config.master] {
            if !self.local_branch_exists(repo, branch)? {
                return Err(GitError::Io(format!("missing GitFlow branch: {branch}")));
            }
        }
        if kind != GitFlowKind::Feature
            && let Some(tag) = tag.map(str::trim).filter(|s| !s.is_empty())
        {
            let reference = format!("refs/tags/{tag}");
            self.command(&repo.root)
                .args(["check-ref-format", &reference])
                .run()?
                .into_success()?;
            let existing = self
                .command(&repo.root)
                .args(["show-ref", "--verify", "--quiet", &reference])
                .run()?;
            if existing.success || tag.starts_with('-') {
                return Err(GitError::Io(format!("cannot create tag: {tag}")));
            }
            if existing.code != Some(1) {
                existing.into_success()?;
            }
        }
        match kind {
            GitFlowKind::Feature => {
                self.merge_branch(repo, &config.develop, &target)?;
            }
            GitFlowKind::Release | GitFlowKind::Hotfix => {
                self.merge_branch(repo, &config.master, &target)?;
                if let Some(tag) = tag.map(str::trim).filter(|value| !value.is_empty()) {
                    self.create_tag(repo, tag, None, None)?;
                }
                self.merge_branch(repo, &config.develop, &target)?;
            }
        }
        self.command(&repo.root)
            .args(["branch", "-d", &target])
            .run()?
            .into_success()?;
        Ok(String::new())
    }

    fn merge_branch(&self, repo: &RepoInfo, target: &str, source: &str) -> Result<(), GitError> {
        self.command(&repo.root)
            .editor(EditorMode::None)
            .args(["checkout", target])
            .run()?
            .into_success()?;
        self.command(&repo.root)
            .editor(EditorMode::None)
            .args(["merge", "--no-ff", "--no-edit", source])
            .run()?
            .into_success()?;
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<&str, GitError> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_whitespace) {
        return Err(GitError::Io("branch name is invalid".to_owned()));
    }
    Ok(name)
}
