//! A selection is meaningful only against the exact pair of inputs shown to the user.
use crate::{
    Git, GitError, RepoInfo,
    files::{replace_file, worktree_path},
    worktree::worktree_file_mode,
};
use gitrill_model::{
    Change, ChangeState, FileDiff, try_apply_selected_forward, try_revert_selected,
};
use std::{fs, io::Write, path::PathBuf, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineAction {
    Stage,
    Unstage,
    Discard,
}

#[derive(Debug, PartialEq, Eq)]
enum LinePolicy {
    Raw,
    NormalizedLf,
    Blocked,
}

#[derive(Debug, PartialEq, Eq)]
pub struct WorkingPreview {
    root: PathBuf,
    change: Change,
    staged: bool,
    index: String,
    mode: String,
    disk_mode: Option<String>,
    head: Option<String>,
    policy: LinePolicy,
    diff: Arc<FileDiff>,
}

impl WorkingPreview {
    pub fn diff(&self) -> &Arc<FileDiff> {
        &self.diff
    }
    pub fn line_editable(&self) -> bool {
        self.policy != LinePolicy::Blocked
    }
}

fn stale() -> GitError {
    GitError::LinesChanged
}

impl Git {
    fn line_policy(
        &self,
        repo: &RepoInfo,
        path: &str,
        diff: &FileDiff,
    ) -> Result<LinePolicy, GitError> {
        let attrs = self
            .command(&repo.root)
            .args([
                "check-attr",
                "-z",
                "filter",
                "working-tree-encoding",
                "text",
                "eol",
                "ident",
                "crlf",
                "--",
                path,
            ])
            .run()?
            .into_success()?;
        let fields = attrs.split_terminator('\0').collect::<Vec<_>>();
        let mut normalize = false;
        if fields.len() != 18 {
            return Ok(LinePolicy::Blocked);
        }
        for [actual, attribute, value] in fields.as_chunks::<3>().0 {
            if *actual != path {
                return Ok(LinePolicy::Blocked);
            }
            match (*attribute, *value) {
                (_, "unspecified" | "unset") => {}
                ("text", "set" | "auto") | ("eol", "lf") => normalize = true,
                _ => return Ok(LinePolicy::Blocked),
            }
        }
        // The writer bypasses filters. Only splice lines already in canonical
        // form on BOTH sides, including an optional unterminated final line.
        let normalized = || {
            if diff
                .text()
                .is_some_and(|(a, b)| !a.contains('\r') && !b.contains('\r'))
            {
                LinePolicy::NormalizedLf
            } else {
                LinePolicy::Blocked
            }
        };
        if normalize {
            return Ok(normalized());
        }
        let auto = self
            .command(&repo.root)
            .args(["config", "--get", "core.autocrlf"])
            .run()?;
        match auto.code {
            Some(1) => Ok(LinePolicy::Raw),
            Some(0) => Ok(match auto.stdout.trim().to_ascii_lowercase().as_str() {
                "false" | "no" | "0" | "off" => LinePolicy::Raw,
                "true" | "yes" | "1" | "on" | "input" => normalized(),
                _ => LinePolicy::Blocked,
            }),
            _ => Err(stale()),
        }
    }

    pub fn review_working_file(
        &self,
        repo: &RepoInfo,
        change: &Change,
        staged: bool,
    ) -> Result<WorkingPreview, GitError> {
        let path = &change.path;
        let index = self
            .command(&repo.root)
            .args([
                "--literal-pathspecs",
                "ls-files",
                "--stage",
                "-z",
                "--",
                path,
            ])
            .run_bytes()?
            .into_success()?;
        let index = String::from_utf8(index).map_err(|_| stale())?;
        let head = if staged {
            let out = self
                .command(&repo.root)
                .args(["rev-parse", "--verify", "--quiet", "HEAD"])
                .run()?;
            match out.code {
                Some(0) => Some(out.stdout),
                Some(1) => None,
                _ => return Err(stale()),
            }
        } else {
            None
        };
        let diff = self.working_file_diff(repo, change, staged)?;
        let mut editable = !change.is_conflicted()
            && diff.text().is_some()
            && (staged || change.worktree != ChangeState::Deleted);
        let mode = if index.is_empty() {
            if !staged && change.worktree == ChangeState::Untracked {
                worktree_file_mode(&worktree_path(repo, path)?)
            } else if staged && change.index == ChangeState::Deleted {
                let tree = self
                    .command(&repo.root)
                    .args(["--literal-pathspecs", "ls-tree", "-z", "HEAD", "--", path])
                    .run()?
                    .into_success()?;
                tree.split(' ').next().unwrap_or_default().to_owned()
            } else {
                editable = false;
                String::new()
            }
        } else {
            let (meta, actual) = index.split_once('\t').ok_or_else(stale)?;
            editable &= actual.strip_suffix('\0') == Some(path) && meta.ends_with(" 0");
            meta.split(' ').next().unwrap_or_default().to_owned()
        };
        editable &= matches!(mode.as_str(), "100644" | "100755");
        let policy = if editable {
            self.line_policy(repo, path, &diff)?
        } else {
            LinePolicy::Blocked
        };
        let disk_mode = if !staged && policy != LinePolicy::Blocked {
            Some(worktree_file_mode(&worktree_path(repo, path)?))
        } else {
            None
        };
        Ok(WorkingPreview {
            disk_mode,
            root: repo.root.clone(),
            change: change.clone(),
            staged,
            index,
            mode,
            head,
            policy,
            diff: Arc::new(diff),
        })
    }

    pub fn apply_reviewed_lines(
        &self,
        repo: &RepoInfo,
        preview: &WorkingPreview,
        action: LineAction,
        rows: &[usize],
    ) -> Result<(), GitError> {
        if rows.is_empty() {
            return Ok(());
        }
        if !preview.line_editable()
            || preview.root != repo.root
            || preview.staged != (action == LineAction::Unstage)
        {
            return Err(GitError::Io(
                "Line edits unavailable for this file. Review the entire file.".into(),
            ));
        }
        let change = &preview.change;
        let path = &change.path;
        let (old, new) = preview.diff.text().ok_or_else(stale)?;
        if old.contains('\0') || new.contains('\0') {
            return Err(stale());
        }
        let content = match action {
            LineAction::Stage => try_apply_selected_forward(old, new, rows),
            _ => try_revert_selected(old, new, rows),
        }
        .map_err(|e| GitError::Io(e.to_string()))?;
        // Re-read after the CPU work. A matching path and porcelain status alone are insufficient.
        self.check_line_target(repo, change)?;
        let current = self.status(repo)?;
        let mut matches = current.iter().filter(|c| c.path == *path);
        if matches.next() != Some(change)
            || matches.next().is_some()
            || self.review_working_file(repo, change, preview.staged)? != *preview
        {
            return Err(stale());
        }
        match action {
            LineAction::Discard
                if change.worktree == ChangeState::Untracked && content.is_empty() =>
            {
                fs::remove_file(worktree_path(repo, path)?).map_err(|e| GitError::Io(e.to_string()))
            }
            LineAction::Discard => replace_file(repo, path, content.as_bytes()),
            LineAction::Unstage if change.index == ChangeState::Added && content.is_empty() => {
                self.unstage_paths(repo, std::slice::from_ref(path))
            }
            _ => {
                let mut file =
                    tempfile::NamedTempFile::new().map_err(|e| GitError::Io(e.to_string()))?;
                file.write_all(content.as_bytes())
                    .map_err(|e| GitError::Io(e.to_string()))?;
                let oid = self
                    .command(&repo.root)
                    .args(["hash-object", "-w", "--no-filters", "--"])
                    .arg(file.path())
                    .run()?
                    .into_success()?;
                self.command(&repo.root)
                    .args([
                        "update-index",
                        "--add",
                        "--cacheinfo",
                        &preview.mode,
                        oid.trim(),
                        path,
                    ])
                    .run()?
                    .into_success()?;
                Ok(())
            }
        }
    }

    fn edit_current_lines(
        &self,
        repo: &RepoInfo,
        change: &Change,
        rows: &[usize],
        action: LineAction,
    ) -> Result<(), GitError> {
        if rows.is_empty() {
            return Ok(());
        }
        self.check_line_target(repo, change)?;
        let preview = self.review_working_file(repo, change, action == LineAction::Unstage)?;
        self.apply_reviewed_lines(repo, &preview, action, rows)
    }

    /// Immediate operation. Interactive clients should retain and pass a WorkingPreview.
    pub fn stage_lines(
        &self,
        repo: &RepoInfo,
        change: &Change,
        rows: &[usize],
    ) -> Result<(), GitError> {
        self.edit_current_lines(repo, change, rows, LineAction::Stage)
    }
    pub fn unstage_lines(
        &self,
        repo: &RepoInfo,
        change: &Change,
        rows: &[usize],
    ) -> Result<(), GitError> {
        self.edit_current_lines(repo, change, rows, LineAction::Unstage)
    }
    pub fn discard_lines(
        &self,
        repo: &RepoInfo,
        change: &Change,
        rows: &[usize],
    ) -> Result<(), GitError> {
        self.edit_current_lines(repo, change, rows, LineAction::Discard)
    }
}
