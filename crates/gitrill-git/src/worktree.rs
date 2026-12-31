//! Working-copy operations: file diffs, staging/unstaging, discarding and committing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use gitrill_model::{
    BINARY_PREVIEW_LIMIT, Change, ChangeState, FileDiff, FileDiffContent, IMAGE_BYTES_LIMIT,
};

use crate::cancel::CancelToken;
use crate::error::GitError;
use crate::files::worktree_path;
use crate::repo::RepoInfo;
use crate::runner::Git;

const BINARY_SNIFF_BYTES: usize = 8000;

/// Retain the real size when only a prefix is materialized.
#[derive(Default)]
struct PreviewBytes {
    data: Vec<u8>,
    size: usize,
}
impl PreviewBytes {
    fn limit(size: usize) -> usize {
        if size > IMAGE_BYTES_LIMIT {
            BINARY_PREVIEW_LIMIT
        } else {
            size
        }
    }
    fn checked(data: Vec<u8>, size: usize) -> Result<Self, GitError> {
        if data.len() != Self::limit(size) {
            return Err(GitError::Io(
                "File changed while reading. Refresh and retry.".into(),
            ));
        }
        Ok(Self { data, size })
    }
}

/// Which side of a merge conflict to take from the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictSide {
    Ours,
    Theirs,
}

/// Base/ours/theirs blobs for a conflicted path from the index.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConflictStages {
    // Binary and oversized blobs have no text but still exist in the index.
    pub ours_present: bool,
    pub theirs_present: bool,
    pub base: Option<String>,
    pub ours: Option<String>,
    pub theirs: Option<String>,
}

/// Preview of repository maintenance actions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MaintenanceSnapshot {
    pub untracked: Vec<String>,
    pub assumed_unchanged: Vec<String>,
}

impl Git {
    /// Loads old/new content for a working-copy change (staged or unstaged).
    pub fn working_file_diff(
        &self,
        repo: &RepoInfo,
        change: &Change,
        staged: bool,
    ) -> Result<FileDiff, GitError> {
        self.working_file_diff_inner(repo, change, staged, None)
    }

    /// Loads a working-copy diff with cooperative cancellation for large blobs.
    pub fn working_file_diff_cancellable(
        &self,
        repo: &RepoInfo,
        change: &Change,
        staged: bool,
        cancel: CancelToken,
    ) -> Result<FileDiff, GitError> {
        self.working_file_diff_inner(repo, change, staged, Some(cancel))
    }

    fn working_file_diff_inner(
        &self,
        repo: &RepoInfo,
        change: &Change,
        staged: bool,
        cancel: Option<CancelToken>,
    ) -> Result<FileDiff, GitError> {
        let path = change.path.clone();
        let original_path = change.original_path.clone();
        let old_path = original_path.as_deref().unwrap_or(&path).to_owned();
        let (old_bytes, new_bytes, old_label, new_label) = if staged {
            let has_head = self.has_head(repo)?;
            let old = if !has_head || change.index == ChangeState::Added {
                None
            } else {
                self.blob_bytes(repo, &format!("HEAD:{old_path}"), cancel.as_ref())?
            };
            let new = if change.index == ChangeState::Deleted {
                None
            } else {
                self.blob_bytes(repo, &format!(":{}", change.path), cancel.as_ref())?
            };
            (
                old.unwrap_or_default(),
                new.unwrap_or_default(),
                if has_head {
                    "HEAD".to_owned()
                } else {
                    "(empty)".to_owned()
                },
                "Index".to_owned(),
            )
        } else {
            let old = if change.is_conflicted() || change.worktree == ChangeState::Untracked {
                None
            } else {
                self.blob_bytes(repo, &format!(":{path}"), cancel.as_ref())?
            };
            let new = if change.worktree == ChangeState::Deleted {
                None
            } else {
                use std::io::Read;
                let full = worktree_path(repo, &change.path)?;
                let io = |e: std::io::Error| {
                    GitError::Io(format!("Cannot read {}: {e}", full.display()))
                };
                let file = std::fs::File::open(&full).map_err(io)?;
                let size =
                    usize::try_from(file.metadata().map_err(io)?.len()).unwrap_or(usize::MAX);
                let mut data = Vec::with_capacity(PreviewBytes::limit(size));
                let limit = PreviewBytes::limit(size) + usize::from(size <= IMAGE_BYTES_LIMIT);
                file.take(limit as u64).read_to_end(&mut data).map_err(io)?;
                Some(PreviewBytes::checked(data, size)?)
            };
            (
                old.unwrap_or_default(),
                new.unwrap_or_default(),
                "Index".to_owned(),
                "Working Tree".to_owned(),
            )
        };
        if cancel.as_ref().is_some_and(CancelToken::is_cancelled) {
            return Err(cancelled_error());
        }
        Ok(make_file_diff(
            path,
            original_path,
            old_label,
            new_label,
            old_bytes,
            new_bytes,
        ))
    }

    /// Loads old/new content for a file changed by a commit, compared to its first parent.
    pub fn commit_file_diff(
        &self,
        repo: &RepoInfo,
        commit_sha: &str,
        parent: Option<&str>,
        change: &Change,
    ) -> Result<FileDiff, GitError> {
        let old_path = change
            .original_path
            .as_deref()
            .unwrap_or(change.path.as_str());
        let old = match parent {
            Some(parent) if change.index != ChangeState::Added => {
                self.blob_bytes(repo, &format!("{parent}:{old_path}"), None)?
            }
            _ => None,
        };
        let new = if change.index == ChangeState::Deleted {
            None
        } else {
            self.blob_bytes(repo, &format!("{commit_sha}:{}", change.path), None)?
        };
        Ok(make_file_diff(
            change.path.clone(),
            change.original_path.clone(),
            parent
                .map(short_sha)
                .unwrap_or_else(|| "(empty)".to_owned()),
            short_sha(commit_sha),
            old.unwrap_or_default(),
            new.unwrap_or_default(),
        ))
    }

    /// Lists untracked files that `git clean` would remove and assume-unchanged files.
    pub fn maintenance_snapshot(
        &self,
        repo: &RepoInfo,
        include_ignored: bool,
    ) -> Result<MaintenanceSnapshot, GitError> {
        let untracked = self.clean_candidates(repo, include_ignored)?;
        let listed = self
            .command(&repo.root)
            .args(["ls-files", "-v", "-z"])
            .run_bytes()?
            .into_success()?;
        let assumed_unchanged = listed
            .split(|b| *b == 0)
            .filter_map(|field| {
                std::str::from_utf8(field)
                    .ok()?
                    .strip_prefix("h ")
                    .map(str::to_owned)
            })
            .collect();
        Ok(MaintenanceSnapshot {
            untracked,
            assumed_unchanged,
        })
    }

    // Use NUL-delimited paths. Human-readable git clean output quotes filenames
    // and can collapse a whole directory into one entry.
    fn clean_candidates(
        &self,
        repo: &RepoInfo,
        include_ignored: bool,
    ) -> Result<Vec<String>, GitError> {
        let mut cmd = self
            .command(&repo.root)
            .args(["ls-files", "--others", "-z"]);
        if !include_ignored {
            cmd = cmd.arg("--exclude-standard");
        }
        let output = cmd.run_bytes()?.into_success()?;
        Ok(output
            .split(|b| *b == 0)
            .filter_map(|bytes| std::str::from_utf8(bytes).ok())
            .filter(|path| !path.is_empty() && !path.ends_with('/'))
            .map(str::to_owned)
            .collect())
    }

    /// Only clean individual paths that are still listed as untracked.
    pub fn clean_selected(
        &self,
        repo: &RepoInfo,
        include_ignored: bool,
        selected: &[String],
    ) -> Result<(), GitError> {
        if selected.is_empty() {
            return Ok(());
        }
        let candidates: std::collections::BTreeSet<_> = self
            .clean_candidates(repo, include_ignored)?
            .into_iter()
            .collect();
        if selected
            .iter()
            .any(|p| !candidates.contains(p) || repo.root.join(p).is_dir())
        {
            return Err(GitError::Io(
                "Files changed since preview. Reopen repository maintenance.".into(),
            ));
        }
        for paths in selected.chunks(64) {
            let mut cmd = self
                .command(&repo.root)
                .args(["--literal-pathspecs", "clean", "-f"]);
            if include_ignored {
                cmd = cmd.arg("-x");
            }
            cmd.arg("--").args(paths).run()?.into_success()?;
        }
        Ok(())
    }

    /// Removes untracked files/directories.
    pub fn clean_untracked(
        &self,
        repo: &RepoInfo,
        include_ignored: bool,
    ) -> Result<String, GitError> {
        let mut command = self.command(&repo.root);
        command = command.args(["clean", "-f", "-d"]);
        if include_ignored {
            command = command.arg("-x");
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Runs `git gc`, optionally aggressive.
    pub fn gc(&self, repo: &RepoInfo, aggressive: bool) -> Result<String, GitError> {
        let mut command = self.command(&repo.root);
        command = command.arg("gc");
        if aggressive {
            command = command.arg("--aggressive");
        }
        let output = command.run()?.into_success()?;
        Ok(output.trim().to_owned())
    }

    /// Sets or clears the assume-unchanged bit for a tracked path.
    pub fn assume_unchanged(
        &self,
        repo: &RepoInfo,
        path: &str,
        assumed: bool,
    ) -> Result<(), GitError> {
        if path.trim().is_empty() {
            return Err(GitError::Io("path is empty".to_owned()));
        }
        let flag = if assumed {
            "--assume-unchanged"
        } else {
            "--no-assume-unchanged"
        };
        self.command(&repo.root)
            .args(["update-index", flag, "--"])
            .arg(path)
            .run()?
            .into_success()?;
        Ok(())
    }

    pub(crate) fn apply_conflict_side(
        &self,
        repo: &RepoInfo,
        path: &str,
        side: ConflictSide,
        stages: &str,
    ) -> Result<(), GitError> {
        let (flag, stage, other) = match side {
            ConflictSide::Ours => ("--ours", 2, 3),
            ConflictSide::Theirs => ("--theirs", 3, 2),
        };
        // A checkout error is not evidence of a deletion. Only remove the file
        // when the requested index stage is actually absent from an unmerged path.
        let mut present = [false; 4];
        for record in stages.split('\0') {
            if let Some((meta, file)) = record.split_once('\t')
                && file == path
                && let Some(stage) = meta
                    .split_whitespace()
                    .nth(2)
                    .and_then(|s| s.parse::<usize>().ok())
                && let Some(slot) = present.get_mut(stage)
            {
                *slot = true;
            }
        }

        if !present[stage] {
            if !present[other] {
                return Err(GitError::Io(format!("No unmerged entry for {path}")));
            }
            self.command(&repo.root)
                .args(["--literal-pathspecs", "rm", "-f", "--", path])
                .run()?
                .into_success()?;
            return Ok(());
        }
        self.command(&repo.root)
            .args(["--literal-pathspecs", "checkout", flag, "--", path])
            .run()?
            .into_success()?;
        self.stage_paths(repo, &[path.to_owned()])
    }

    /// Stages complete files/directories (including deletions and renames).
    pub fn stage_paths(&self, repo: &RepoInfo, paths: &[String]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        self.command(&repo.root)
            .args(["--literal-pathspecs", "add", "-A", "--"])
            .args(paths)
            .run()?
            .into_success()?;
        Ok(())
    }

    /// Unstages complete files/directories.
    pub fn unstage_paths(&self, repo: &RepoInfo, paths: &[String]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        if self.has_head(repo)? {
            self.command(&repo.root)
                .args(["--literal-pathspecs", "reset", "-q", "HEAD", "--"])
                .args(paths)
                .run()?
                .into_success()?;
        } else {
            self.command(&repo.root)
                .args(["--literal-pathspecs", "rm", "--cached", "-q", "-r", "--"])
                .args(paths)
                .run()?
                .into_success()?;
        }
        Ok(())
    }

    /// Reads `commit.template` (when configured) resolved against the repository root or `~`.
    pub fn commit_template(&self, repo: &RepoInfo) -> Result<Option<String>, GitError> {
        let output = self
            .command(&repo.root)
            .args(["config", "--get", "commit.template"])
            .run()?;
        if !output.success {
            return Ok(None);
        }
        let configured = output.stdout.trim();
        if configured.is_empty() {
            return Ok(None);
        }
        let path = if let Some(rest) = configured.strip_prefix("~/") {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(rest))
                .unwrap_or_else(|| PathBuf::from(configured))
        } else {
            PathBuf::from(configured)
        };
        let path = if path.is_absolute() {
            path
        } else {
            repo.root.join(path)
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(GitError::Io(format!(
                "cannot read commit template `{}`: {error}",
                path.display()
            ))),
        }
    }

    /// Creates a commit from the index using `message`. With `amend`, replaces HEAD and reuses
    /// the existing message when `message` is empty.
    pub fn commit(&self, repo: &RepoInfo, message: &str, amend: bool) -> Result<String, GitError> {
        self.commit_signed(repo, message, amend, false, None)
    }

    /// Change only the subject, without including staged changes in the amended tree.
    pub fn edit_head_subject(
        &self,
        repo: &RepoInfo,
        expected: &str,
        subject: &str,
        sign: bool,
        key: Option<&str>,
    ) -> Result<String, GitError> {
        if subject.trim().is_empty() || subject.contains(['\n', '\r']) {
            return Err(GitError::Io("invalid commit subject".into()));
        }
        let head = self
            .command(&repo.root)
            .args([
                "show",
                "-s",
                "--no-show-signature",
                "--format=%H%x00%B",
                "HEAD",
            ])
            .run()?
            .into_success()?;
        let (sha, message) = head
            .split_once('\0')
            .ok_or_else(|| GitError::Io("invalid HEAD metadata".into()))?;
        if expected != sha {
            return Err(GitError::Io("HEAD changed while editing the commit".into()));
        }
        let rest = message.find('\n').map_or("", |i| &message[i..]);
        let mut command = self
            .command(&repo.root)
            .args(["commit", "--amend", "--only"]);
        if sign {
            command = command.arg(format!("-S{}", key.unwrap_or_default().trim()));
        }
        command
            .arg("-m")
            .arg(format!("{}{rest}", subject.trim()))
            .run()?
            .into_success()
    }

    /// Creates a commit, optionally signing it with `git commit -S[<key>]`.
    pub fn commit_signed(
        &self,
        repo: &RepoInfo,
        message: &str,
        amend: bool,
        sign: bool,
        signing_key: Option<&str>,
    ) -> Result<String, GitError> {
        let mut command = self.command(&repo.root);
        command = command.arg("commit");
        if sign {
            match signing_key.map(str::trim).filter(|key| !key.is_empty()) {
                Some(key) => command = command.arg(format!("-S{key}")),
                None => command = command.arg("-S"),
            }
        }
        let temp_file;
        if amend && message.trim().is_empty() {
            command = command.args(["--amend", "--no-edit"]);
            temp_file = None;
        } else {
            if message.trim().is_empty() {
                return Err(GitError::Io("commit message is empty".to_owned()));
            }
            let file = unique_temp_file("gitrill-commit");
            std::fs::write(&file, message.as_bytes())
                .map_err(|err| GitError::Io(format!("cannot write commit message file: {err}")))?;
            if amend {
                command = command.arg("--amend");
            }
            command = command.arg("--file").arg(&file);
            temp_file = Some(file);
        }
        let output = command.run();
        if let Some(file) = temp_file {
            let _ = std::fs::remove_file(file);
        }
        let output = output?.into_success()?;
        Ok(output.trim().to_owned())
    }

    fn blob_bytes(
        &self,
        repo: &RepoInfo,
        spec: &str,
        cancel: Option<&CancelToken>,
    ) -> Result<Option<PreviewBytes>, GitError> {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(cancelled_error());
        }
        let command = || {
            let cmd = self.command(&repo.root);
            if let Some(token) = cancel {
                cmd.cancel_token(Some(token.clone()))
            } else {
                cmd
            }
        };
        let size = command()
            .args(["cat-file", "-s", spec])
            .run()?
            .into_success()?
            .trim()
            .parse::<usize>()
            .map_err(|_| GitError::Io("Invalid blob size".into()))?;
        let limit = PreviewBytes::limit(size) + usize::from(size <= IMAGE_BYTES_LIMIT);
        let data = command()
            .args(["cat-file", "blob", spec])
            .run_bytes_prefix(limit)?
            .into_success()?;
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(cancelled_error());
        }
        PreviewBytes::checked(data, size).map(Some)
    }
}

fn cancelled_error() -> GitError {
    GitError::Io("cancelled".to_owned())
}

fn make_file_diff(
    path: String,
    original_path: Option<String>,
    old_label: String,
    new_label: String,
    old: PreviewBytes,
    new: PreviewBytes,
) -> FileDiff {
    let PreviewBytes {
        data: old_bytes,
        size: old_size,
    } = old;
    let PreviewBytes {
        data: new_bytes,
        size: new_size,
    } = new;
    let prefix_only = old_size != old_bytes.len() || new_size != new_bytes.len();
    let image_diff = !old_bytes.is_empty() || !new_bytes.is_empty();
    let image_diff = image_diff
        && !prefix_only
        && old_bytes.len() <= IMAGE_BYTES_LIMIT
        && new_bytes.len() <= IMAGE_BYTES_LIMIT
        && (old_bytes.is_empty() || looks_like_image(&old_bytes))
        && (new_bytes.is_empty() || looks_like_image(&new_bytes))
        && (looks_like_image(&old_bytes) || looks_like_image(&new_bytes));
    let binary = prefix_only
        || is_binary(&old_bytes)
        || is_binary(&new_bytes)
        || std::str::from_utf8(&old_bytes).is_err()
        || std::str::from_utf8(&new_bytes).is_err();
    let content = if image_diff {
        FileDiffContent::Image {
            old: (!old_bytes.is_empty()).then_some(old_bytes),
            new: (!new_bytes.is_empty()).then_some(new_bytes),
            old_size,
            new_size,
        }
    } else if binary {
        let truncated = old_size > BINARY_PREVIEW_LIMIT || new_size > BINARY_PREVIEW_LIMIT;
        FileDiffContent::Binary {
            old_size,
            new_size,
            old_preview: old_bytes
                .iter()
                .take(BINARY_PREVIEW_LIMIT)
                .copied()
                .collect(),
            new_preview: new_bytes
                .iter()
                .take(BINARY_PREVIEW_LIMIT)
                .copied()
                .collect(),
            truncated,
        }
    } else {
        let old = String::from_utf8(old_bytes).unwrap_or_default();
        let new = String::from_utf8(new_bytes).unwrap_or_default();
        FileDiffContent::Text { old, new }
    };
    FileDiff {
        path,
        original_path,
        old_label,
        new_label,
        content,
    }
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF_BYTES).any(|&byte| byte == 0)
}

fn looks_like_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xff, 0xd8, 0xff])
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
}

fn short_sha(sha: &str) -> String {
    sha.chars().take(8).collect()
}

fn unique_temp_file(prefix: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("{prefix}-{}-{id}.tmp", std::process::id()))
}

pub(crate) fn worktree_file_mode(full: &Path) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(full)
            && metadata.permissions().mode() & 0o111 != 0
        {
            return "100755".to_owned();
        }
    }
    let _ = full;
    "100644".to_owned()
}
