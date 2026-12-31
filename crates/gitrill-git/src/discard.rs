//! Two-phase discard. Only exact files reviewed in this worktree can be restored.
use crate::{
    Git, GitError, RepoInfo,
    files::{batches, worktree_path},
};
use gitrill_model::{Change, ChangeState};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::PathBuf,
};

#[derive(Debug, PartialEq, Eq)]
pub struct DiscardPlan {
    root: PathBuf,
    all: bool,
    expected: Vec<Change>,
    head: Option<String>,
    index: Vec<u8>,
    files: BTreeMap<String, Option<FileVersion>>,
    restore: Vec<String>,
    remove: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct FileVersion {
    permissions: fs::Permissions,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    inode: u64,
    oid: String,
}

fn changed() -> GitError {
    GitError::Io("File, index or repository state changed. Refresh and review the files.".into())
}

impl Git {
    pub fn prepare_discard(
        &self,
        repo: &RepoInfo,
        expected: &[Change],
        all: bool,
    ) -> Result<DiscardPlan, GitError> {
        if repo.bare || (all && self.operation(repo)?.is_active()) {
            return Err(changed());
        }
        let current = self.status(repo)?;
        if all && current != expected {
            return Err(changed());
        }
        let mut live = HashMap::new();
        for c in &current {
            if live.insert(&c.path, Some(c)).is_some() {
                live.insert(&c.path, None);
            }
        }
        let head = if all {
            Some(
                self.command(&repo.root)
                    .args(["rev-parse", "--verify", "HEAD"])
                    .run()?
                    .into_success()?,
            )
        } else {
            None
        };
        let mut files = BTreeMap::new();
        let mut restore = Vec::new();
        let mut remove = Vec::new();
        for c in expected {
            if c.is_conflicted()
                || live.get(&c.path) != Some(&Some(c))
                || (!all && c.worktree == ChangeState::None)
            {
                return Err(changed());
            }
            if c.worktree == ChangeState::Untracked {
                remove.push(c.path.clone());
            } else {
                restore.push(c.path.clone());
                if all && c.index == ChangeState::Renamed {
                    restore.push(c.original_path.clone().ok_or_else(changed)?);
                }
            }
        }
        let mut present = Vec::new();
        for name in restore.iter().chain(&remove) {
            let full = worktree_path(repo, name)?;
            let meta = match fs::symlink_metadata(full) {
                Ok(meta) if meta.is_file() => {
                    // A staged deletion or rename must not overwrite an ignored replacement.
                    if !live.contains_key(name)
                        || live
                            .get(name)
                            .is_some_and(|c| c.is_some_and(|c| c.index == ChangeState::Deleted))
                    {
                        return Err(changed());
                    }
                    present.push(name.clone());
                    Some(FileVersion {
                        permissions: meta.permissions(),
                        modified: meta.modified().ok(),
                        #[cfg(unix)]
                        inode: std::os::unix::fs::MetadataExt::ino(&meta),
                        oid: String::new(),
                    })
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                _ => return Err(changed()),
            };
            if files.insert(name.clone(), meta).is_some() {
                return Err(changed());
            }
        }
        let mut index = Vec::new();
        for batch in batches(&restore) {
            let entries = self
                .command(&repo.root)
                .args(["--literal-pathspecs", "ls-files", "--stage", "-z", "--"])
                .args(batch)
                .run_bytes()?
                .into_success()?;
            check_entries(&entries, batch)?;
            index.extend_from_slice(&entries);
            if all {
                let tree = self
                    .command(&repo.root)
                    .args(["--literal-pathspecs", "ls-tree", "-z", "HEAD", "--"])
                    .args(batch)
                    .run_bytes()?
                    .into_success()?;
                check_entries(&tree, batch)?;
            }
        }
        for batch in batches(&present) {
            let hashes = self
                .command(&repo.root)
                .args(["hash-object", "--no-filters", "--"])
                .args(batch)
                .run()?
                .into_success()?;
            let mut hashes = hashes.lines();
            for name in batch {
                let file = files
                    .get_mut(name)
                    .and_then(Option::as_mut)
                    .ok_or_else(changed)?;
                file.oid = hashes.next().ok_or_else(changed)?.to_owned();
            }
            if hashes.next().is_some() {
                return Err(changed());
            }
        }
        Ok(DiscardPlan {
            root: repo.root.clone(),
            all,
            expected: expected.to_vec(),
            head,
            index,
            files,
            restore,
            remove,
        })
    }

    pub fn discard_reviewed(&self, repo: &RepoInfo, plan: &DiscardPlan) -> Result<(), GitError> {
        if repo.root != plan.root || self.prepare_discard(repo, &plan.expected, plan.all)? != *plan
        {
            return Err(changed());
        }
        let mut done = 0;
        let total = plan.restore.len() + plan.remove.len();
        let partial = |done: usize, batch: &[String], err: GitError| {
            GitError::Io(format!(
                "Completed {done}/{total} paths. Check {batch:?}. {} paths not attempted. {err}",
                total - done - batch.len()
            ))
        };
        for batch in batches(&plan.restore) {
            let mut cmd = self
                .command(&repo.root)
                .args(["--literal-pathspecs", "restore"]);
            if let Some(head) = &plan.head {
                cmd = cmd.arg(format!("--source={}", head.trim())).arg("--staged");
            }
            cmd.args(["--worktree", "--"])
                .args(batch)
                .run()
                .and_then(|o| o.into_success())
                .map_err(|e| partial(done, batch, e))?;
            done += batch.len();
        }
        for name in &plan.remove {
            worktree_path(repo, name)
                .and_then(|file| fs::remove_file(file).map_err(|e| GitError::Io(e.to_string())))
                .map_err(|e| partial(done, std::slice::from_ref(name), e))?;
            done += 1;
        }
        Ok(())
    }

    pub fn discard_all_changes(
        &self,
        repo: &RepoInfo,
        expected: &[Change],
    ) -> Result<(), GitError> {
        self.discard_reviewed(repo, &self.prepare_discard(repo, expected, true)?)
    }

    pub fn discard_paths(&self, repo: &RepoInfo, changes: &[Change]) -> Result<(), GitError> {
        self.discard_reviewed(repo, &self.prepare_discard(repo, changes, false)?)
    }
}

fn check_entries(data: &[u8], batch: &[String]) -> Result<(), GitError> {
    for entry in std::str::from_utf8(data)
        .map_err(|_| changed())?
        .split_terminator('\0')
    {
        let (meta, path) = entry.split_once('\t').ok_or_else(changed)?;
        if !matches!(meta.split(' ').next(), Some("100644" | "100755"))
            || !batch.iter().any(|p| p == path)
        {
            return Err(GitError::Io(format!(
                "Unsupported file type or path: {path}"
            )));
        }
    }
    Ok(())
}
