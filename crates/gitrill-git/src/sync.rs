//! Explicit remote destinations. A push preview uses local refs only.
use crate::{Git, GitError, RepoInfo};
use gitrill_model::Remote;

pub struct PushPlan {
    destination: String,
    label: String,
    remote: Remote,
    local: String,
    head: String,
    target: String,
    expected: Option<String>,
    pub outgoing: usize,
}

impl PushPlan {
    pub fn destination_label(&self) -> &str {
        &self.label
    }

    pub fn expected(&self) -> Option<&str> {
        self.expected.as_deref()
    }
}

impl std::fmt::Debug for PushPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PushPlan")
            .field("remote", &self.remote.name)
            .field("target", &self.target)
            .field("outgoing", &self.outgoing)
            .finish_non_exhaustive()
    }
}

impl Git {
    pub fn verify_remote(&self, repo: &RepoInfo, remote: &Remote) -> Result<(), GitError> {
        if !self.remotes(repo)?.contains(remote) {
            return Err(GitError::RemoteChanged);
        }
        Ok(())
    }

    pub fn prepare_push(
        &self,
        repo: &RepoInfo,
        remote: &Remote,
        local: &str,
        head: &str,
        target: &str,
    ) -> Result<PushPlan, GitError> {
        let destination = format!("refs/heads/{target}");
        if target.starts_with('-')
            || target == "HEAD"
            || !self
                .command(&repo.root)
                .args(["check-ref-format", &destination])
                .run()?
                .success
        {
            return Err(GitError::Io("Invalid target branch name.".into()));
        }
        self.verify_remote(repo, remote)?;
        let push_url = self.push_destination(repo, &remote.name)?;
        let tracking = format!("refs/remotes/{}/{target}", remote.name);
        let tip = self
            .command(&repo.root)
            .args(["rev-parse", "--verify", "--quiet", &tracking])
            .run()?;
        let expected = if tip.success {
            Some(tip.stdout.trim().to_owned())
        } else if tip.code == Some(1) {
            None
        } else {
            return Err(GitError::Io(
                "Cannot read the remote-tracking branch.".into(),
            ));
        };
        let mut count = self.command(&repo.root).args(["rev-list", "--count", head]);
        if let Some(sha) = &expected {
            count = count.arg(format!("^{sha}"));
        } else {
            count = count.args(["--not", &format!("--remotes={}", remote.name)]);
        }
        let outgoing = count
            .arg("--")
            .run()?
            .into_success()?
            .trim()
            .parse()
            .map_err(|_| GitError::Io("Cannot count outgoing commits.".into()))?;
        Ok(PushPlan {
            label: crate::remote_label(&push_url),
            destination: push_url,
            remote: remote.clone(),
            local: local.into(),
            head: head.into(),
            target: destination,
            expected,
            outgoing,
        })
    }

    /// Keep the reviewed lease even if another Git client fetches after preview.
    pub fn push_plan(
        &self,
        repo: &RepoInfo,
        plan: &PushPlan,
        set_upstream: bool,
        force: bool,
    ) -> Result<(), GitError> {
        self.verify_remote(repo, &plan.remote)?;
        let mut cmd = self.command(&repo.root);
        if let Some(key) = self.remote_ssh_key(repo, &plan.remote.name) {
            cmd = cmd.ssh_key(Some(key));
        }
        // The review only covers the branch, even if push.followTags changes later.
        cmd = cmd.args(["push", "--no-follow-tags"]);
        if set_upstream {
            cmd = cmd.arg("--set-upstream");
        }
        if force {
            cmd = cmd.arg(format!(
                "--force-with-lease={}:{}",
                plan.target,
                plan.expected.as_deref().unwrap_or("")
            ));
        }
        self.verify_checkout(repo, Some(&plan.local), Some(&plan.head))?;
        if self.push_destination(repo, &plan.remote.name)? != plan.destination {
            return Err(GitError::PushChanged);
        }
        cmd.args([
            "--",
            &plan.remote.name,
            &format!("refs/heads/{}:{}", plan.local, plan.target),
        ])
        .run()?
        .into_success()?;
        Ok(())
    }
}
