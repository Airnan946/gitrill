//! A merge replay always binds a one-based parent to the exact object reviewed.
mod paths;

use std::ops::ControlFlow;

use crate::{EditorMode, Git, GitError, RepoInfo};
use gitrill_model::{Change, commit::FileStats};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayKind {
    CherryPick,
    Revert,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayParent {
    pub number: usize,
    pub sha: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Checkout {
    branch: Option<Vec<u8>>,
    head: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainlinePlan {
    repo: RepoInfo,
    checkout: Checkout,
    target: String,
    parent: ReplayParent,
    kind: ReplayKind,
    files: Vec<Change>,
    stats: FileStats,
    head_matches_destination: bool,
}

impl MainlinePlan {
    pub fn kind(&self) -> ReplayKind {
        self.kind
    }

    pub fn parent(&self) -> &ReplayParent {
        &self.parent
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn from(&self) -> &str {
        match self.kind {
            ReplayKind::CherryPick => &self.parent.sha,
            ReplayKind::Revert => &self.target,
        }
    }

    pub fn to(&self) -> &str {
        match self.kind {
            ReplayKind::CherryPick => &self.target,
            ReplayKind::Revert => &self.parent.sha,
        }
    }

    pub fn files(&self) -> &[Change] {
        &self.files
    }

    /// Exact tree equality catches a guaranteed no-op. Other three-way
    /// merges can still produce an empty result or a conflict.
    pub fn head_matches_destination(&self) -> bool {
        self.head_matches_destination
    }

    pub fn stats(&self) -> &FileStats {
        &self.stats
    }
}

fn full_oid(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

// The first record describes Git's effective parents, which grafts or a
// shallow boundary may have changed. Require one commit per raw parent too.
fn verified_parents(
    target: &str,
    raw: &[String],
    log: &str,
) -> Result<Vec<ReplayParent>, GitError> {
    let mut rows = log.lines();
    let mut next_row = || {
        let line = rows.next().ok_or(GitError::MainlineUnavailable)?;
        let (oid, rest) = line.split_once('\0').ok_or(GitError::MainlineUnavailable)?;
        let (parents, subject) = rest.split_once('\0').ok_or(GitError::MainlineUnavailable)?;
        Ok::<_, GitError>((oid, parents, subject))
    };
    let (oid, parents, _) = next_row()?;
    if oid != target || raw.len() < 2 || parents.split(' ').ne(raw) {
        return Err(GitError::MainlineUnavailable);
    }

    let mut result = Vec::with_capacity(raw.len());
    for (index, expected) in raw.iter().enumerate() {
        let (sha, _, subject) = next_row()?;
        if sha != expected {
            return Err(GitError::MainlineUnavailable);
        }
        result.push(ReplayParent {
            number: index + 1,
            sha: sha.to_owned(),
            subject: subject.to_owned(),
        });
    }
    if rows.next().is_some() {
        return Err(GitError::MainlineUnavailable);
    }
    Ok(result)
}

impl Git {
    /// Never use the parent list of a path-filtered walk or a graph row.
    pub fn mainline_parents(
        &self,
        repo: &RepoInfo,
        target: &str,
    ) -> Result<Vec<ReplayParent>, GitError> {
        if !full_oid(target) {
            return Err(GitError::MainlineUnavailable);
        }
        // Even a replaced tree/blob can alter the displayed patch without
        // changing the merge's parent list. Reject replacement namespaces.
        if std::env::var_os("GIT_REPLACE_REF_BASE").is_some()
            || !self
                .command(&repo.root)
                .args([
                    "for-each-ref",
                    "--count=1",
                    "--format=%(refname)",
                    "refs/replace/",
                ])
                .run()?
                .into_success()?
                .is_empty()
        {
            return Err(GitError::MainlineUnavailable);
        }

        let mut raw = Vec::new();
        let mut tree_seen = false;
        let header = self
            .command(&repo.root)
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .args(["cat-file", "commit", target])
            .visit_lines(|line| {
                if !tree_seen {
                    tree_seen = line.strip_prefix("tree ").is_some_and(full_oid);
                    if !tree_seen {
                        return ControlFlow::Break(());
                    }
                } else if let Some(parent) = line.strip_prefix("parent ") {
                    raw.push(parent.to_owned());
                } else {
                    return ControlFlow::Break(());
                }
                ControlFlow::Continue(())
            })?;
        if !header.success
            || !tree_seen
            || raw.len() < 2
            || !raw.iter().all(|p| p.len() == target.len() && full_oid(p))
        {
            return Err(GitError::MainlineUnavailable);
        }
        // stdin avoids a platform-dependent command-line limit for octopus merges.
        let log = self
            .command(&repo.root)
            .args([
                "log",
                "--no-walk=unsorted",
                "--no-show-signature",
                "--format=%H%x00%P%x00%s",
                "--stdin",
                "--",
            ])
            .input(format!("{target}\n{}\n", raw.join("\n")).into_bytes())
            .run()?;
        if !log.success {
            return Err(GitError::MainlineUnavailable);
        }
        verified_parents(target, &raw, &log.stdout)
    }

    fn verify_mainline_parent(
        &self,
        repo: &RepoInfo,
        target: &str,
        parent: &ReplayParent,
    ) -> Result<(), GitError> {
        if !self.mainline_parents(repo, target)?.contains(parent) {
            return Err(GitError::MainlineChanged);
        }
        Ok(())
    }

    pub fn prepare_mainline(
        &self,
        repo: &RepoInfo,
        target: &str,
        kind: ReplayKind,
        parent: &ReplayParent,
    ) -> Result<MainlinePlan, GitError> {
        self.verify_mainline_parent(repo, target, parent)?;
        let mut plan = MainlinePlan {
            checkout: self.mainline_checkout(repo)?,
            repo: repo.clone(),
            target: target.to_owned(),
            parent: parent.clone(),
            kind,
            files: Vec::new(),
            stats: FileStats::new(),
            head_matches_destination: false,
        };
        // An empty cherry-pick can leave CHERRY_PICK_HEAD behind. Compare
        // trees, not just commit IDs, and keep the historical preview available.
        let trees = self
            .command(&repo.root)
            .args([
                "rev-parse",
                &format!("{}^{{tree}}", plan.checkout.head),
                &format!("{}^{{tree}}", plan.to()),
            ])
            .run()?
            .into_success()?;
        let mut ids = trees.lines();
        let (Some(head), Some(destination), None) = (ids.next(), ids.next(), ids.next()) else {
            return Err(GitError::MainlineUnavailable);
        };
        if !full_oid(head) || !full_oid(destination) {
            return Err(GitError::MainlineUnavailable);
        }
        plan.head_matches_destination = head == destination;
        plan.files = self.compare_revisions(repo, plan.from(), plan.to())?;
        plan.stats = self.revision_stats(repo, plan.from(), plan.to())?;
        Ok(plan)
    }

    fn mainline_checkout(&self, repo: &RepoInfo) -> Result<Checkout, GitError> {
        if repo.bare
            || self.operation(repo)?.is_active()
            || repo.git_dir.join("sequencer").exists()
            || repo.git_dir.join("BISECT_START").exists()
        {
            return Err(GitError::MainlineWorktree);
        }
        let tracked = self
            .command(&repo.root)
            .args([
                "--no-optional-locks",
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=no",
                "--ignore-submodules=none",
            ])
            .run_bytes_prefix(1)?
            .into_success()?;
        if !tracked.is_empty() {
            return Err(GitError::MainlineWorktree);
        }

        let branch = self
            .command(&repo.root)
            .args(["symbolic-ref", "--quiet", "HEAD"])
            .run_bytes()?;
        if !branch.success && branch.code != Some(1) {
            return Err(GitError::MainlineChanged);
        }
        let head = self
            .command(&repo.root)
            .args(["rev-parse", "--verify", "HEAD"])
            .run()?
            .into_success()?;
        Ok(Checkout {
            branch: branch.success.then_some(branch.stdout),
            head: head.trim().to_owned(),
        })
    }

    pub fn apply_mainline(&self, repo: &RepoInfo, plan: &MainlinePlan) -> Result<String, GitError> {
        // A linked worktree's .git file may have been repointed since preview.
        if repo != &plan.repo || self.open(&repo.root)? != plan.repo {
            return Err(GitError::MainlineChanged);
        }
        if plan.files.is_empty() || plan.head_matches_destination() {
            return Err(GitError::MainlineEmpty);
        }
        self.verify_mainline_parent(repo, &plan.target, &plan.parent)?;
        self.verify_mainline_files(repo, plan)?;
        if self.mainline_checkout(repo)? != plan.checkout {
            return Err(GitError::MainlineChanged);
        }
        let operation = match plan.kind {
            ReplayKind::CherryPick => "cherry-pick",
            ReplayKind::Revert => "revert",
        };
        let output = self
            .command(&repo.root)
            .editor(EditorMode::None)
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .args([
                operation,
                "--no-edit",
                "-m",
                &plan.parent.number.to_string(),
                &plan.target,
            ])
            .run()?
            .into_success()?;
        Ok(output.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parents_keep_raw_order_numbering_and_subjects() {
        for width in [40, 64] {
            let target = "f".repeat(width);
            let raw = ["a", "c", "b"].map(|s| s.repeat(width));
            let [a, c, b] = &raw;
            let log = format!("{target}\0{a} {c} {b}\0Merge\n{a}\0\0one\n{c}\0{a}\0二\n{b}\0\0\n");
            let parents = verified_parents(&target, &raw, &log).unwrap();
            for (i, parent) in parents.iter().enumerate() {
                assert_eq!(parent.number, i + 1);
                assert_eq!(parent.sha, raw[i]);
                assert_eq!(parent.subject, ["one", "二", ""][i]);
            }
        }
    }

    #[test]
    fn effective_parents_and_object_rows_must_match_exactly() {
        let raw = ["a".to_owned(), "b".to_owned()];
        for log in [
            "m\0\0merge\na\0\0one\nb\0\0two\n",
            "m\0b a\0merge\na\0\0one\nb\0\0two\n",
            "m\0a b\0merge\na\0\0one\n",
            "m\0a b\0merge\nb\0\0two\na\0\0one\n",
            "m\0a b\0merge\na\0\0one\nb\0\0two\nc\0\0extra\n",
            "other\0a b\0merge\na\0\0one\nb\0\0two\n",
        ] {
            assert_eq!(
                verified_parents("m", &raw, log),
                Err(GitError::MainlineUnavailable)
            );
        }
    }
}
