//! Write operations for branches, tags, remotes, stashes and history rewriting.

use std::path::{Path, PathBuf};

use crate::{EditorMode, Git, GitError, RepoInfo};
use gitrill_model::RepoOperation;

/// Archive container format for `git archive`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    TarGz,
}

impl ArchiveFormat {
    fn flag(self) -> &'static str {
        match self {
            ArchiveFormat::Zip => "zip",
            ArchiveFormat::TarGz => "tar.gz",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

impl ResetMode {
    fn flag(self) -> &'static str {
        match self {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Hard => "--hard",
        }
    }
}

/// Identifies the exact in-progress operation, including a stopped rebase step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationState {
    pub kind: RepoOperation,
    markers: Vec<(String, Vec<u8>, Option<std::time::SystemTime>)>,
}

impl Git {
    pub fn verify_checkout(
        &self,
        repo: &RepoInfo,
        branch: Option<&str>,
        head: Option<&str>,
    ) -> Result<(), GitError> {
        let actual = self
            .command(&repo.root)
            .args(["rev-parse", "--verify", "--quiet", "HEAD"])
            .run()?;
        if self.current_branch(repo)?.as_deref() != branch
            || actual.success.then(|| actual.stdout.trim()) != head
            || (!actual.success && head.is_none() && actual.code != Some(1))
        {
            return Err(GitError::CheckoutChanged);
        }
        Ok(())
    }

    pub fn operation_state(&self, repo: &RepoInfo) -> Result<OperationState, GitError> {
        let kind = self.operation(repo)?;
        let files: &[&str] = match kind {
            RepoOperation::Merge => &["MERGE_HEAD"],
            RepoOperation::CherryPick => &["CHERRY_PICK_HEAD"],
            RepoOperation::Revert => &["REVERT_HEAD"],
            RepoOperation::Rebase | RepoOperation::ApplyMailbox => &[
                "rebase-merge/orig-head",
                "rebase-merge/onto",
                "rebase-merge/stopped-sha",
                "rebase-merge/msgnum",
                "rebase-apply/orig-head",
                "rebase-apply/onto",
                "rebase-apply/next",
                "rebase-apply/original-commit",
                "REBASE_HEAD",
            ],
            RepoOperation::None => &[],
        };
        let mut markers = Vec::new();
        for name in files {
            let path = repo.git_dir.join(name);
            match std::fs::read(&path) {
                Ok(contents) => markers.push((
                    name.to_string(),
                    contents,
                    path.metadata().and_then(|m| m.modified()).ok(),
                )),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(GitError::Io(e.to_string())),
            }
        }
        Ok(OperationState { kind, markers })
    }

    /// Reflog indices change when other clients push, pop or drop entries.
    pub fn verify_stash(&self, repo: &RepoInfo, selector: &str, sha: &str) -> Result<(), GitError> {
        let out = self
            .command(&repo.root)
            .args(["rev-parse", "--verify", "--quiet", selector])
            .run()?;
        if !out.success || out.stdout.trim() != sha {
            return Err(GitError::StashChanged);
        }
        Ok(())
    }

    /// Renames an existing branch.
    pub fn rename_branch(&self, repo: &RepoInfo, old: &str, new: &str) -> Result<String, GitError> {
        let old = old.trim();
        let new = new.trim();
        if old.is_empty() || new.is_empty() {
            return Err(GitError::Io("branch name is empty".to_owned()));
        }
        if old == new {
            return Err(GitError::Io("branch name is unchanged".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args(["branch", "-m", old, new])
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Creates a local tracking branch from a remote-tracking branch and checks it out.
    pub fn checkout_remote(
        &self,
        repo: &RepoInfo,
        remote: &str,
        branch: &str,
    ) -> Result<String, GitError> {
        let remote = remote.trim();
        let branch = branch.trim();
        if remote.is_empty() || branch.is_empty() {
            return Err(GitError::Io("remote branch is empty".to_owned()));
        }
        let upstream = format!("refs/remotes/{remote}/{branch}");
        let output = self
            .command(&repo.root)
            .args(["switch", "-c", branch, "--track"])
            .arg(upstream)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Creates a branch, optionally checking it out and starting from `start_point`.
    pub fn create_branch(
        &self,
        repo: &RepoInfo,
        name: &str,
        start_point: Option<&str>,
        checkout: bool,
    ) -> Result<String, GitError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(GitError::Io("branch name is empty".to_owned()));
        }
        let mut command = self.command(&repo.root);
        if checkout {
            command = command.args(["checkout", "-b"]).arg(name);
        } else {
            command = command.arg("branch").arg(name);
        }
        if let Some(start) = start_point.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.arg(start);
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Deletes a branch. `-d` refuses unmerged branches; `force` uses `-D`.
    pub fn delete_branch(
        &self,
        repo: &RepoInfo,
        name: &str,
        force: bool,
    ) -> Result<String, GitError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(GitError::Io("branch name is empty".to_owned()));
        }
        let flag = if force { "-D" } else { "-d" };
        let output = self
            .command(&repo.root)
            .args(["branch", flag])
            .arg(name)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Creates a lightweight tag when `message` is empty, otherwise an annotated tag.
    pub fn create_tag(
        &self,
        repo: &RepoInfo,
        name: &str,
        message: Option<&str>,
        target: Option<&str>,
    ) -> Result<String, GitError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(GitError::Io("tag name is empty".to_owned()));
        }
        let mut command = self.command(&repo.root).arg("tag");
        if let Some(message) = message.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.args(["-a", "-m", message]);
        }
        command = command.arg(name);
        if let Some(target) = target.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.arg(target);
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Recheck the local opt-out before contacting any remote.
    pub fn auto_fetch(&self, repo: &RepoInfo) -> Result<(), GitError> {
        let mut failure = None;
        for remote in self
            .remotes(repo)?
            .into_iter()
            .filter(|r| !r.disable_auto_fetch)
        {
            let mut command = self.command(&repo.root);
            if let Some(key) = remote.private_ssh_key {
                command = command.ssh_key(Some(key.into()));
            }
            if let Err(e) = command
                .unattended()
                .args([
                    "fetch",
                    "--quiet",
                    "--no-recurse-submodules",
                    "--",
                    &remote.name,
                ])
                .run()
                .and_then(|out| out.into_success())
            {
                failure = Some(e);
            }
        }
        failure.map_or(Ok(()), Err)
    }

    /// Fetches a remote, optionally pruning deleted refs and fetching all tags.
    pub fn fetch(
        &self,
        repo: &RepoInfo,
        remote: &str,
        prune: bool,
        tags: bool,
    ) -> Result<String, GitError> {
        let remote = remote.trim();
        if remote.is_empty() {
            return Err(GitError::Io("remote name is empty".to_owned()));
        }
        let mut command = self.command(&repo.root);
        if let Some(key) = self.remote_ssh_key(repo, remote) {
            command = command.ssh_key(Some(key));
        }
        let mut command = command.arg("fetch");
        if prune {
            command = command.arg("--prune");
        }
        if tags {
            command = command.arg("--tags");
        }
        let output = command.args(["--", remote]).run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Pulls the current branch from its configured upstream without opening an editor.
    pub fn pull(&self, repo: &RepoInfo, rebase: bool, autostash: bool) -> Result<String, GitError> {
        self.pull_from(repo, None, rebase, autostash)
    }

    /// Respect the selected remote. Use its tracked branch if configured,
    /// otherwise fetch the branch with the same name as the local checkout.
    pub fn pull_from(
        &self,
        repo: &RepoInfo,
        remote: Option<&str>,
        rebase: bool,
        autostash: bool,
    ) -> Result<String, GitError> {
        let Some(remote) = remote else {
            return self.pull_branch(repo, None, rebase, autostash);
        };
        let branch = self
            .branches(repo)?
            .into_iter()
            .find(|b| b.is_current && !b.is_detached_head)
            .ok_or_else(|| GitError::Io("No current branch to pull into".into()))?;
        let prefix = format!("refs/remotes/{remote}/");
        let source = branch
            .upstream
            .as_deref()
            .and_then(|s| s.strip_prefix(&prefix))
            .unwrap_or(&branch.name);
        self.pull_branch(repo, Some((remote, source)), rebase, autostash)
    }

    /// Explicitly request the selected remote branch, never a tag with the same name.
    pub fn pull_branch(
        &self,
        repo: &RepoInfo,
        source: Option<(&str, &str)>,
        rebase: bool,
        autostash: bool,
    ) -> Result<String, GitError> {
        let mut command = self.command(&repo.root).args([
            "pull",
            "--no-edit",
            if rebase { "--rebase" } else { "--no-rebase" },
        ]);
        let version = self.version();
        if rebase || (version.major, version.minor) >= (2, 27) {
            command = command.arg(if autostash {
                "--autostash"
            } else {
                "--no-autostash"
            });
        } else if autostash {
            // Before Git 2.27 both flag forms are rejected on merge pulls.
            // A clean index and working tree do not need an automatic stash.
            let tracked = self
                .command(&repo.root)
                .args([
                    "status",
                    "--porcelain=v1",
                    "-z",
                    "--untracked-files=no",
                    "--ignore-submodules=none",
                ])
                .run_bytes()?
                .into_success()?;
            if !tracked.is_empty() {
                return Err(GitError::MergeAutostashUnsupported);
            }
        }
        if let Some((remote, branch)) = source {
            let full = format!("refs/heads/{branch}");
            self.command(&repo.root)
                .args(["check-ref-format", &full])
                .run()?
                .into_success()?;
            if let Some(key) = self.remote_ssh_key(repo, remote) {
                command = command.ssh_key(Some(key));
            }
            command = command.args(["--", remote, &full]);
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Compatibility entry point for non-forced pushes of the current branch only.
    pub fn push(
        &self,
        repo: &RepoInfo,
        remote: Option<&str>,
        branch: Option<&str>,
        set_upstream: bool,
        force_with_lease: bool,
    ) -> Result<String, GitError> {
        let invalid = || GitError::Io("Push requires a reviewed destination and branch.".into());
        let (Some(name), Some(local), false) = (remote, branch, force_with_lease) else {
            return Err(invalid());
        };
        let remote = self
            .remotes(repo)?
            .into_iter()
            .find(|r| r.name == name)
            .ok_or_else(invalid)?;
        let head = self
            .command(&repo.root)
            .args(["rev-parse", "--verify", "HEAD"])
            .run()?
            .into_success()?;
        let plan = self.prepare_push(repo, &remote, local, head.trim(), local)?;
        self.push_plan(repo, &plan, set_upstream, false)?;
        Ok(String::new())
    }

    /// Adds a remote, validating name and URL.
    pub fn remote_add(&self, repo: &RepoInfo, name: &str, url: &str) -> Result<String, GitError> {
        let name = validate_non_empty(name, "remote name is empty")?;
        let url = validate_non_empty(url, "remote url is empty")?;
        let output = self
            .command(&repo.root)
            .args(["remote", "add"])
            .arg(name)
            .arg(url)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Removes a remote and its tracking configuration.
    pub fn remote_remove(&self, repo: &RepoInfo, name: &str) -> Result<String, GitError> {
        let name = validate_non_empty(name, "remote name is empty")?;
        let output = self
            .command(&repo.root)
            .args(["remote", "remove"])
            .arg(name)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Renames a remote and updates its tracking branches.
    pub fn remote_rename(
        &self,
        repo: &RepoInfo,
        old_name: &str,
        new_name: &str,
    ) -> Result<String, GitError> {
        let old_name = validate_non_empty(old_name, "remote name is empty")?;
        let new_name = validate_non_empty(new_name, "new remote name is empty")?;
        let output = self
            .command(&repo.root)
            .args(["remote", "rename"])
            .arg(old_name)
            .arg(new_name)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Updates optional remote configuration: push URL, SSH key and auto-fetch switch.
    pub fn remote_update(
        &self,
        repo: &RepoInfo,
        name: &str,
        push_url: Option<&str>,
        ssh_key: Option<&str>,
        disable_auto_fetch: bool,
    ) -> Result<String, GitError> {
        let name = validate_non_empty(name, "remote name is empty")?;
        if !self.remotes(repo)?.iter().any(|remote| remote.name == name) {
            return Err(GitError::Io(format!("remote `{name}` does not exist")));
        }
        for (suffix, value) in [("pushurl", push_url), ("sshkey", ssh_key)] {
            let key = format!("remote.{name}.{suffix}");
            match value.map(str::trim).filter(|value| !value.is_empty()) {
                Some(value) => {
                    self.command(&repo.root)
                        .args(["config", &key, value])
                        .run()?
                        .into_success()?;
                }
                None => {
                    let _ = self
                        .command(&repo.root)
                        .args(["config", "--unset-all", &key])
                        .run()?;
                }
            }
        }
        let key = format!("remote.{name}.disableautofetch");
        if disable_auto_fetch {
            self.command(&repo.root)
                .args(["config", &key, "true"])
                .run()?
                .into_success()?;
        } else {
            let _ = self
                .command(&repo.root)
                .args(["config", "--unset-all", &key])
                .run()?;
        }
        Ok(String::new())
    }

    /// Changes the fetch/push URL of an existing remote.
    pub fn remote_set_url(
        &self,
        repo: &RepoInfo,
        name: &str,
        url: &str,
    ) -> Result<String, GitError> {
        let name = validate_non_empty(name, "remote name is empty")?;
        let url = validate_non_empty(url, "remote url is empty")?;
        let output = self
            .command(&repo.root)
            .args(["remote", "set-url"])
            .arg(name)
            .arg(url)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Saves working-copy changes into a stash entry.
    pub fn stash_push(
        &self,
        repo: &RepoInfo,
        message: Option<&str>,
        include_untracked: bool,
    ) -> Result<String, GitError> {
        // A successful exit also means "no local changes". Compare reflog
        // entries rather than translated output or just the tip: two entries
        // created in the same second may have identical object IDs.
        let records = || {
            self.command(&repo.root)
                .args(["stash", "list", "--no-show-signature", "--format=%H", "-z"])
                .run()?
                .into_success()
        };
        let before = records()?;
        let mut command = self.command(&repo.root).args(["stash", "push"]);
        if include_untracked {
            command = command.arg("-u");
        }
        if let Some(message) = message.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.args(["-m", message]);
        }
        let output = command.run()?.into_success()?;
        let after = records()?;
        if !one_stash_added(&before, &after) {
            return Err(GitError::StashNotCreated);
        }
        Ok(output.trim().to_owned())
    }

    /// Applies a stash entry without removing it.
    pub fn stash_apply(&self, repo: &RepoInfo, selector: &str) -> Result<String, GitError> {
        let selector = selector.trim();
        if selector.is_empty() {
            return Err(GitError::Io("stash selector is empty".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args(["stash", "apply"])
            .arg(selector)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Applies and removes a stash entry.
    pub fn stash_pop(&self, repo: &RepoInfo, selector: &str) -> Result<String, GitError> {
        let selector = selector.trim();
        if selector.is_empty() {
            return Err(GitError::Io("stash selector is empty".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args(["stash", "pop"])
            .arg(selector)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Drops a stash entry without applying it.
    pub fn stash_drop(&self, repo: &RepoInfo, selector: &str) -> Result<String, GitError> {
        let selector = selector.trim();
        if selector.is_empty() {
            return Err(GitError::Io("stash selector is empty".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args(["stash", "drop"])
            .arg(selector)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Deletes all stash entries.
    pub fn stash_clear(&self, repo: &RepoInfo) -> Result<String, GitError> {
        let output = self
            .command(&repo.root)
            .args(["stash", "clear"])
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Merges `target` into the current branch without opening an editor.
    pub fn merge(&self, repo: &RepoInfo, target: &str, no_ff: bool) -> Result<String, GitError> {
        let target = target.trim();
        if target.is_empty() {
            return Err(GitError::Io("merge target is empty".to_owned()));
        }
        let mut command = self
            .command(&repo.root)
            .editor(EditorMode::None)
            .args(["merge", "--no-edit"]);
        if no_ff {
            command = command.arg("--no-ff");
        }
        let output = command.arg(target).run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Rebases the current branch onto `target` without opening an editor.
    pub fn rebase(&self, repo: &RepoInfo, target: &str) -> Result<String, GitError> {
        let target = target.trim();
        if target.is_empty() {
            return Err(GitError::Io("rebase target is empty".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .editor(EditorMode::None)
            .arg("rebase")
            .arg(target)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Runs an interactive rebase with a prebuilt todo sequence.
    ///
    /// Git's sequence editor is overridden to copy `todo` into the generated todo file; the
    /// regular editor stays active so `reword`/`squash` can prompt for a message.
    pub fn interactive_rebase(
        &self,
        repo: &RepoInfo,
        upstream: Option<&str>,
        todo: &str,
    ) -> Result<String, GitError> {
        if todo.trim().is_empty() {
            return Err(GitError::Io("rebase todo is empty".to_owned()));
        }
        let todo_path = repo
            .git_dir
            .join(format!("gitrill-rebase-todo-{}", std::process::id()));
        std::fs::write(&todo_path, todo)
            .map_err(|err| GitError::Io(format!("cannot write rebase todo: {err}")))?;
        // Git for Windows also invokes sequence editors through its POSIX shell.
        // The generated todo path is the first positional argument, not a cmd batch variable.
        let sequence_editor = r#"sh -c 'cat "$GITRILL_REBASE_TODO" > "$1"' sh"#;
        let mut command = self
            .command(&repo.root)
            .editor(EditorMode::Core)
            .env("GIT_SEQUENCE_EDITOR", sequence_editor)
            .env("GITRILL_REBASE_TODO", crate::repo::git_path(&todo_path))
            .args(["rebase", "-i"]);
        command = match upstream.map(str::trim).filter(|value| !value.is_empty()) {
            Some(upstream) => command.arg(upstream),
            None => command.arg("--root"),
        };
        let result = command.run();
        let _ = std::fs::remove_file(&todo_path);
        let output = result?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Read the actual commit header. A filtered walk or shallow boundary
    /// can omit parents even when the commit is a merge.
    pub fn is_merge_commit(&self, repo: &RepoInfo, sha: &str) -> Result<bool, GitError> {
        if sha.is_empty() || sha.starts_with('-') {
            return Err(GitError::Io("Invalid commit ID".into()));
        }
        // The tree line and first two parent lines fit even with SHA-256 IDs.
        let header = self
            .command(&repo.root)
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .args(["cat-file", "commit", sha])
            .run_bytes_prefix(256)?
            .into_success()?;
        Ok(has_multiple_parents(&header))
    }

    /// Cherry-picks a commit into the current branch.
    pub fn cherry_pick(
        &self,
        repo: &RepoInfo,
        sha: &str,
        no_commit: bool,
    ) -> Result<String, GitError> {
        self.replay_commit(repo, "cherry-pick", sha, no_commit)
    }

    /// Reverts a commit.
    pub fn revert(&self, repo: &RepoInfo, sha: &str, no_commit: bool) -> Result<String, GitError> {
        self.replay_commit(repo, "revert", sha, no_commit)
    }

    fn replay_commit(
        &self,
        repo: &RepoInfo,
        operation: &str,
        sha: &str,
        no_commit: bool,
    ) -> Result<String, GitError> {
        let sha = sha.trim();
        if self.is_merge_commit(repo, sha)? {
            return Err(GitError::MainlineRequired);
        }
        let mut command = self
            .command(&repo.root)
            .editor(EditorMode::None)
            .arg(operation);
        if no_commit {
            command = command.arg("--no-commit");
        }
        let output = command.arg(sha).run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Resets the current branch/index/worktree to `target`.
    pub fn reset(
        &self,
        repo: &RepoInfo,
        mode: ResetMode,
        target: &str,
    ) -> Result<String, GitError> {
        let target = target.trim();
        if target.is_empty() {
            return Err(GitError::Io("reset target is empty".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args(["reset", mode.flag()])
            .arg(target)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Removes the current `HEAD` commit while keeping its changes staged.
    pub fn undo_last_commit(&self, repo: &RepoInfo) -> Result<String, GitError> {
        let head = self
            .command(&repo.root)
            .args(["rev-parse", "--verify", "HEAD"])
            .run()?
            .into_success()?;
        self.undo_commit(repo, head.trim())
    }

    pub fn undo_commit(&self, repo: &RepoInfo, expected: &str) -> Result<String, GitError> {
        if self.operation(repo)?.is_active() || self.current_branch(repo)?.is_none() {
            return Err(GitError::Io(
                "Undo requires a checked-out branch with no operation in progress.".into(),
            ));
        }
        // Inspect the actual object. A missing parent in a shallow clone is not a root.
        let object = self
            .command(&repo.root)
            .args(["cat-file", "commit", expected])
            .run()?
            .into_success()?;
        let parent = object
            .lines()
            .take_while(|s| !s.is_empty())
            .find_map(|s| s.strip_prefix("parent "));
        let mut update = self
            .command(&repo.root)
            .args(["update-ref", "-m", "undo last commit"]);
        if let Some(parent) = parent {
            self.command(&repo.root)
                .args(["cat-file", "-e", parent])
                .run()?
                .into_success()?;
            update = update.args(["HEAD", parent, expected]);
        } else {
            update = update.args(["-d", "HEAD", expected]);
        }
        // Compare-and-swap leaves the index and working files intact.
        update.run()?.into_success()
    }

    /// Writes a tree archive (`zip` or `tar.gz`) for `target`.
    pub fn archive(
        &self,
        repo: &RepoInfo,
        target: &str,
        output: &Path,
        format: ArchiveFormat,
    ) -> Result<String, GitError> {
        let target = validate_non_empty(target, "archive target is empty")?;
        if output.as_os_str().is_empty() {
            return Err(GitError::Io("archive output path is empty".to_owned()));
        }
        let output_path = if output.is_relative() {
            repo.root.join(output)
        } else {
            output.to_path_buf()
        };
        if let Some(parent) = output_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| {
                GitError::Io(format!("cannot create `{}`: {err}", parent.display()))
            })?;
        }
        let output = self
            .command(&repo.root)
            .args(["archive", "--format", format.flag(), "--output"])
            .arg(&output_path)
            .arg(target)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Writes a single-commit patch file (`git format-patch -1`) to `output`.
    pub fn format_patch(
        &self,
        repo: &RepoInfo,
        target: &str,
        output: &Path,
    ) -> Result<String, GitError> {
        let target = validate_non_empty(target, "patch target is empty")?;
        if output.as_os_str().is_empty() {
            return Err(GitError::Io("patch output path is empty".to_owned()));
        }
        let output_path = if output.is_relative() {
            repo.root.join(output)
        } else {
            output.to_path_buf()
        };
        let bytes = self
            .command(&repo.root)
            .args(["format-patch", "-1", "--stdout"])
            .arg(target)
            .run_bytes()?
            .into_success()?;
        if let Some(parent) = output_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| {
                GitError::Io(format!("cannot create `{}`: {err}", parent.display()))
            })?;
        }
        std::fs::write(&output_path, &bytes).map_err(|err| {
            GitError::Io(format!("cannot write `{}`: {err}", output_path.display()))
        })?;
        Ok(output_path.to_string_lossy().into_owned())
    }

    /// Applies mailbox patches with `git am`, optionally using a 3-way merge.
    pub fn am(
        &self,
        repo: &RepoInfo,
        patches: &[PathBuf],
        three_way: bool,
    ) -> Result<String, GitError> {
        if patches.is_empty() {
            return Err(GitError::Io("patch file is empty".to_owned()));
        }
        let mut command = self.command(&repo.root).editor(EditorMode::None).arg("am");
        if three_way {
            command = command.arg("--3way");
        }
        for patch in patches {
            if patch.as_os_str().is_empty() {
                return Err(GitError::Io("patch file is empty".to_owned()));
            }
            command = command.arg(patch);
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Applies a plain diff file with `git apply`.
    pub fn apply_patch(&self, repo: &RepoInfo, patch: &Path) -> Result<String, GitError> {
        if patch.as_os_str().is_empty() {
            return Err(GitError::Io("patch file is empty".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args(["apply"])
            .arg(patch)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Detects an in-progress merge/rebase/cherry-pick/revert/am operation.
    pub fn operation(&self, repo: &RepoInfo) -> Result<RepoOperation, GitError> {
        let git_dir = &repo.git_dir;
        if git_dir.join("rebase-merge").is_dir() || git_dir.join("rebase-apply").is_dir() {
            if git_dir.join("rebase-apply").is_dir()
                && git_dir.join("rebase-apply/applying").exists()
            {
                return Ok(RepoOperation::ApplyMailbox);
            }
            return Ok(RepoOperation::Rebase);
        }
        if git_dir.join("CHERRY_PICK_HEAD").exists() {
            return Ok(RepoOperation::CherryPick);
        }
        if git_dir.join("REVERT_HEAD").exists() {
            return Ok(RepoOperation::Revert);
        }
        if git_dir.join("MERGE_HEAD").exists() {
            return Ok(RepoOperation::Merge);
        }
        Ok(RepoOperation::None)
    }

    /// Continues an in-progress operation after conflicts were resolved.
    pub fn continue_operation(
        &self,
        repo: &RepoInfo,
        operation: RepoOperation,
    ) -> Result<String, GitError> {
        let mut command = self.command(&repo.root).editor(EditorMode::None);
        command = match operation {
            RepoOperation::Merge => command.args(["commit", "--no-edit"]),
            RepoOperation::Rebase => command.args(["rebase", "--continue"]),
            RepoOperation::CherryPick => command.args(["cherry-pick", "--continue"]),
            RepoOperation::Revert => command.args(["revert", "--continue"]),
            RepoOperation::ApplyMailbox => command.args(["am", "--continue"]),
            RepoOperation::None => {
                return Err(GitError::Io("no operation is in progress".to_owned()));
            }
        };
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Aborts an in-progress operation.
    pub fn abort_operation(
        &self,
        repo: &RepoInfo,
        operation: RepoOperation,
    ) -> Result<String, GitError> {
        let command = self.command(&repo.root);
        let command = match operation {
            RepoOperation::Merge => command.args(["merge", "--abort"]),
            RepoOperation::Rebase => command.args(["rebase", "--abort"]),
            RepoOperation::CherryPick => command.args(["cherry-pick", "--abort"]),
            RepoOperation::Revert => command.args(["revert", "--abort"]),
            RepoOperation::ApplyMailbox => command.args(["am", "--abort"]),
            RepoOperation::None => {
                return Err(GitError::Io("no operation is in progress".to_owned()));
            }
        };
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Adds a linked worktree, optionally creating a new branch for it.
    pub fn worktree_add(
        &self,
        repo: &RepoInfo,
        path: &Path,
        branch: Option<&str>,
        new_branch: bool,
    ) -> Result<String, GitError> {
        if path.as_os_str().is_empty() {
            return Err(GitError::Io("worktree path is empty".to_owned()));
        }
        let mut command = self.command(&repo.root).args(["worktree", "add"]);
        if new_branch {
            let branch = branch
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| GitError::Io("branch name is empty".to_owned()))?;
            command = command.args(["-b", branch]).arg(path);
        } else {
            command = command.arg(path);
            if let Some(branch) = branch.map(str::trim).filter(|value| !value.is_empty()) {
                command = command.arg(branch);
            }
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Removes a linked worktree.
    pub fn worktree_remove(
        &self,
        repo: &RepoInfo,
        path: &Path,
        force: bool,
    ) -> Result<String, GitError> {
        if path.as_os_str().is_empty() {
            return Err(GitError::Io("worktree path is empty".to_owned()));
        }
        let mut command = self.command(&repo.root).args(["worktree", "remove"]);
        if force {
            command = command.arg("--force");
        }
        let output = command.arg(path).run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Locks a linked worktree, optionally recording a reason.
    pub fn worktree_lock(
        &self,
        repo: &RepoInfo,
        path: &Path,
        reason: Option<&str>,
    ) -> Result<String, GitError> {
        if path.as_os_str().is_empty() {
            return Err(GitError::Io("worktree path is empty".to_owned()));
        }
        let mut command = self.command(&repo.root).args(["worktree", "lock"]);
        if let Some(reason) = reason.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.args(["--reason", reason]);
        }
        let output = command.arg(path).run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Unlocks a linked worktree.
    pub fn worktree_unlock(&self, repo: &RepoInfo, path: &Path) -> Result<String, GitError> {
        if path.as_os_str().is_empty() {
            return Err(GitError::Io("worktree path is empty".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args(["worktree", "unlock"])
            .arg(path)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Prunes stale worktree metadata.
    pub fn worktree_prune(&self, repo: &RepoInfo) -> Result<String, GitError> {
        let output = self
            .command(&repo.root)
            .args(["worktree", "prune"])
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Adds a submodule, optionally on a specific branch and at a chosen path.
    pub fn submodule_add(
        &self,
        repo: &RepoInfo,
        url: &str,
        path: Option<&str>,
        branch: Option<&str>,
    ) -> Result<String, GitError> {
        let url = url.trim();
        if url.is_empty() {
            return Err(GitError::Io("submodule url is empty".to_owned()));
        }
        let mut command = self.command(&repo.root).args(["submodule", "add"]);
        if let Some(branch) = branch.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.args(["-b", branch]);
        }
        command = command.arg(url);
        if let Some(path) = path.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.arg(path);
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Update and initialize one selected submodule, optionally including its descendants.
    pub fn submodule_update_path(
        &self,
        repo: &RepoInfo,
        path: &str,
        recursive: bool,
    ) -> Result<String, GitError> {
        self.update_submodules(repo, Some(path), true, recursive)
    }

    /// Update all configured submodules.
    pub fn submodule_update(
        &self,
        repo: &RepoInfo,
        init: bool,
        recursive: bool,
    ) -> Result<String, GitError> {
        self.update_submodules(repo, None, init, recursive)
    }

    fn update_submodules(
        &self,
        repo: &RepoInfo,
        path: Option<&str>,
        init: bool,
        recursive: bool,
    ) -> Result<String, GitError> {
        let mut command = self.command(&repo.root).args(["submodule", "update"]);
        if init {
            command = command.arg("--init");
        }
        if recursive {
            command = command.arg("--recursive");
        }
        if let Some(path) = path {
            self.submodule_targets(repo, Some(path), false)?;
            command = command.arg("--").arg(format!(":(literal){path}"));
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Initialize only the selected submodule.
    pub fn submodule_init_path(&self, repo: &RepoInfo, path: &str) -> Result<String, GitError> {
        self.submodule_targets(repo, Some(path), false)?;
        let output = self
            .command(&repo.root)
            .args(["submodule", "init", "--"])
            .arg(format!(":(literal){path}"))
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Initialize all submodule configuration in `.git/config`.
    pub fn submodule_init(&self, repo: &RepoInfo) -> Result<String, GitError> {
        let output = self
            .command(&repo.root)
            .args(["submodule", "init"])
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Synchronizes submodule URLs from `.gitmodules` into `.git/config`.
    pub fn submodule_sync(
        &self,
        repo: &RepoInfo,
        path: Option<&str>,
        recursive: bool,
    ) -> Result<String, GitError> {
        let mut command = self.command(&repo.root).args(["submodule", "sync"]);
        if recursive {
            command = command.arg("--recursive");
        }
        if let Some(path) = path {
            self.submodule_targets(repo, Some(path), false)?;
            command = command.arg("--").arg(format!(":(literal){path}"));
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Check the entire requested set before removing any submodule worktrees.
    pub fn submodule_deinit(
        &self,
        repo: &RepoInfo,
        path: Option<&str>,
    ) -> Result<String, GitError> {
        let targets = self.submodule_targets(repo, path, false)?;
        if targets.is_empty() {
            return Ok(String::new());
        }
        for (path, oid) in &targets {
            self.check_submodule_removal(repo, path, oid)?;
        }
        let output = self
            .command(&repo.root)
            .args(["submodule", "deinit", "--"])
            .args(
                targets
                    .into_iter()
                    .map(|(path, _)| format!(":(literal){path}")),
            )
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Deletes a tag.
    pub fn delete_tag(&self, repo: &RepoInfo, name: &str) -> Result<String, GitError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(GitError::Io("tag name is empty".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args(["tag", "-d"])
            .arg(name)
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }

    pub(crate) fn remote_ssh_key(&self, repo: &RepoInfo, remote: &str) -> Option<PathBuf> {
        let remote = remote.trim();
        if remote.is_empty() {
            return None;
        }
        let key = format!("remote.{remote}.sshkey");
        let output = self
            .command(&repo.root)
            .args(["config", "--get", &key])
            .run()
            .ok()?;
        if !output.success {
            return None;
        }
        let value = output.stdout.trim();
        (!value.is_empty()).then(|| PathBuf::from(value))
    }
}

fn validate_non_empty<'a>(value: &'a str, message: &str) -> Result<&'a str, GitError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(GitError::Io(message.to_owned()));
    }
    Ok(value)
}

fn one_stash_added(before: &str, after: &str) -> bool {
    matches!(after.split_once('\0'), Some((tip, rest)) if !tip.is_empty() && rest == before)
}

#[test]
fn stash_verification_requires_one_new_reflog_entry() {
    assert!(one_stash_added("", "abc\0"));
    assert!(one_stash_added("abc\0", "abc\0abc\0"));
    assert!(!one_stash_added("abc\0", "abc\0"));
    assert!(!one_stash_added("abc\0", "def\0"));
    assert!(!one_stash_added("abc\0", "def\0ghi\0abc\0"));
}

fn has_multiple_parents(header: &[u8]) -> bool {
    header
        .split(|&b| b == b'\n')
        .skip(1)
        .take_while(|line| line.starts_with(b"parent "))
        .nth(1)
        .is_some()
}

#[test]
fn merge_detection_checks_only_parent_lines_at_the_start_of_the_object() {
    for width in [40, 64] {
        let id = "a".repeat(width);
        for parents in 0..=3 {
            let header = format!(
                "tree {id}\n{}author A\n\nparent fake\nparent fake\n",
                format!("parent {id}\n").repeat(parents)
            );
            assert_eq!(
                has_multiple_parents(&header.as_bytes()[..header.len().min(256)]),
                parents > 1
            );
        }
    }
}
