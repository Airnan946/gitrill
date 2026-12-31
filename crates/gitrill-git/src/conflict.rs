//! Conflict inputs stay tied to the exact unmerged index stages and working bytes.
use crate::{ConflictSide, ConflictStages, Git, GitError, RepoInfo, files::worktree_path};
use gitrill_model::{
    Change,
    conflict::{DEFAULT_MARKER_WIDTH, has_unresolved_markers_with_width},
};
use std::path::PathBuf;

const EDIT_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct ConflictReview {
    root: PathBuf,
    path: String,
    stages: String,
    worktree: String,
    width: usize,
}

pub struct ConflictInput {
    pub review: ConflictReview,
    pub stages: ConflictStages,
    pub content: Option<String>,
    pub marker_width: usize,
}

impl Git {
    pub(crate) fn unmerged(&self, repo: &RepoInfo, path: &str) -> Result<String, GitError> {
        let bytes = self
            .command(&repo.root)
            .args(["--literal-pathspecs", "ls-files", "-u", "-z", "--", path])
            .run_bytes()?
            .into_success()?;
        String::from_utf8(bytes)
            .map_err(|_| GitError::Io("Cannot identify conflicting path".into()))
    }

    pub(crate) fn check_line_target(
        &self,
        repo: &RepoInfo,
        change: &Change,
    ) -> Result<(), GitError> {
        worktree_path(repo, &change.path)?;
        if change.is_conflicted() || !self.unmerged(repo, &change.path)?.is_empty() {
            return Err(GitError::Io(
                "Use the conflict editor to resolve unmerged files.".into(),
            ));
        }
        Ok(())
    }

    fn conflict_version(&self, repo: &RepoInfo, path: &str) -> Result<ConflictReview, GitError> {
        worktree_path(repo, path)?;
        let stages = self.unmerged(repo, path)?;
        if stages.is_empty()
            || stages.split_terminator('\0').any(|entry| {
                !entry.split_once('\t').is_some_and(|(meta, name)| {
                    name == path && matches!(meta.split(' ').next(), Some("100644" | "100755"))
                })
            })
        {
            return Err(GitError::Io(format!("No regular unmerged file at {path}")));
        }
        let attr = self
            .command(&repo.root)
            .args(["check-attr", "-z", "conflict-marker-size", "--", path])
            .run()?
            .into_success()?;
        let width = attr
            .split('\0')
            .nth(2)
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(DEFAULT_MARKER_WIDTH);
        let worktree = self
            .command(&repo.root)
            .args(["hash-object", "--no-filters", "--", path])
            .run()?
            .into_success()?;
        Ok(ConflictReview {
            root: repo.root.clone(),
            path: path.into(),
            stages,
            worktree,
            width,
        })
    }

    pub fn read_conflict(&self, repo: &RepoInfo, path: &str) -> Result<ConflictInput, GitError> {
        let review = self.conflict_version(repo, path)?;
        let file = worktree_path(repo, path)?;
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(file)
            .and_then(|f| f.take(EDIT_LIMIT + 1).read_to_end(&mut bytes))
            .map_err(|e| GitError::Io(e.to_string()))?;
        if bytes.len() as u64 > EDIT_LIMIT {
            return Err(GitError::Io(
                "Conflict exceeds the 4 MiB editor limit. Resolve it externally.".into(),
            ));
        }
        let content = String::from_utf8(bytes).ok().filter(|s| !s.contains('\0'));
        let stages = self.conflict_stages(repo, path)?;
        self.verify_conflict(repo, &review)?;
        Ok(ConflictInput {
            marker_width: review.width,
            content,
            stages,
            review,
        })
    }

    pub fn conflict_stages(&self, repo: &RepoInfo, path: &str) -> Result<ConflictStages, GitError> {
        let entries = self.unmerged(repo, path)?;
        if entries.is_empty() {
            return Err(GitError::Io(format!("No unmerged entry for {path}")));
        }
        let mut stages = ConflictStages::default();
        for entry in entries.split_terminator('\0') {
            let invalid = || GitError::Io("Invalid conflict stage".into());
            let (meta, file) = entry.split_once('\t').ok_or_else(invalid)?;
            if file != path {
                return Err(invalid());
            }
            let mut fields = meta.split_whitespace().skip(1);
            let oid = fields.next().ok_or_else(invalid)?;
            let target = match fields.next() {
                Some("1") => &mut stages.base,
                Some("2") => {
                    stages.ours_present = true;
                    &mut stages.ours
                }
                Some("3") => {
                    stages.theirs_present = true;
                    &mut stages.theirs
                }
                _ => return Err(invalid()),
            };
            let size = self
                .command(&repo.root)
                .args(["cat-file", "-s", oid])
                .run()?
                .into_success()?;
            if size.trim().parse::<u64>().map_err(|_| invalid())? > EDIT_LIMIT {
                continue;
            }
            let bytes = self
                .command(&repo.root)
                .args(["cat-file", "blob", oid])
                .run_bytes()?
                .into_success()?;
            *target = String::from_utf8(bytes).ok().filter(|s| !s.contains('\0'));
        }
        Ok(stages)
    }

    fn verify_conflict(&self, repo: &RepoInfo, expected: &ConflictReview) -> Result<(), GitError> {
        if repo.root != expected.root || self.conflict_version(repo, &expected.path)? != *expected {
            return Err(GitError::ConflictChanged);
        }
        Ok(())
    }

    pub fn resolve_reviewed_conflict(
        &self,
        repo: &RepoInfo,
        review: &ConflictReview,
        side: Option<ConflictSide>,
        content: &str,
    ) -> Result<(), GitError> {
        self.verify_conflict(repo, review)?;
        if let Some(side) = side {
            self.apply_conflict_side(repo, &review.path, side, &review.stages)
        } else {
            self.apply_conflict_content(repo, review, content)
        }
    }

    pub fn resolve_conflict_side(
        &self,
        repo: &RepoInfo,
        path: &str,
        side: ConflictSide,
    ) -> Result<(), GitError> {
        let review = self.conflict_version(repo, path)?;
        self.apply_conflict_side(repo, path, side, &review.stages)
    }

    pub fn resolve_conflict_content(
        &self,
        repo: &RepoInfo,
        path: &str,
        content: &str,
    ) -> Result<(), GitError> {
        let review = self.conflict_version(repo, path)?;
        self.apply_conflict_content(repo, &review, content)
    }

    fn apply_conflict_content(
        &self,
        repo: &RepoInfo,
        review: &ConflictReview,
        content: &str,
    ) -> Result<(), GitError> {
        if has_unresolved_markers_with_width(content, review.width) || content.contains('\0') {
            return Err(GitError::Io(
                "Unresolved markers or binary data remain".into(),
            ));
        }
        crate::files::replace_file(repo, &review.path, content.as_bytes())?;
        self.stage_paths(repo, std::slice::from_ref(&review.path))
    }
}
