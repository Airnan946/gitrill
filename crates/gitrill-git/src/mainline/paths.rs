//! Protect local files even where Git would treat ignored paths as disposable.
use std::collections::{BTreeSet, HashMap};

use super::MainlinePlan;
use crate::{
    Git, GitError, RepoInfo,
    files::{batches, valid_worktree_path},
};
use gitrill_model::{Change, ChangeState};

fn is_added(file: &Change) -> bool {
    matches!(
        file.index,
        ChangeState::Added | ChangeState::Copied | ChangeState::Renamed
    )
}

fn directories(path: &str) -> impl DoubleEndedIterator<Item = &str> {
    path.match_indices('/').map(|(i, _)| &path[..=i])
}

// Check all candidate destinations without deciding which rename Git will
// favor. A move of a/b/file to x/b/file may also relocate a/new to x/new.
fn redirected_paths(additions: &[Change], moves: &[Change], paths: &mut BTreeSet<String>) {
    let mut destinations: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for file in moves {
        let Some(old) = &file.original_path else {
            continue;
        };
        let new_dirs = directories(&file.path).rev().chain([""]);
        for (src, dst) in directories(old).rev().zip(new_dirs) {
            if src == dst {
                break;
            }
            destinations.entry(src).or_default().insert(dst);
            if dst.is_empty() || src.rsplit('/').nth(1) != dst.rsplit('/').nth(1) {
                break;
            }
        }
    }
    for file in additions.iter().filter(|f| is_added(f)) {
        for src in directories(&file.path) {
            if let Some(dirs) = destinations.get(src) {
                for dst in dirs {
                    paths.insert(format!("{dst}{}", &file.path[src.len()..]));
                }
            }
        }
    }
}

impl Git {
    // Git can silently overwrite ignored files, including a file blocking an
    // ancestor directory. Check on disk first so case and Unicode aliases count.
    pub(super) fn verify_mainline_files(
        &self,
        repo: &RepoInfo,
        plan: &MainlinePlan,
    ) -> Result<(), GitError> {
        // Git may redirect additions on *either* side when a directory
        // moved on the other side. Preserve normal merge and conflict behavior.
        let mut redirected = BTreeSet::new();
        let files = plan.files();
        if plan.from() != plan.checkout.head
            && files.iter().any(|f| {
                (is_added(f) && f.path.contains('/'))
                    || f.original_path.as_ref().is_some_and(|p| p.contains('/'))
            })
        {
            let local = self.compare_revisions(repo, plan.from(), &plan.checkout.head)?;
            redirected_paths(files, &local, &mut redirected);
            redirected_paths(&local, files, &mut redirected);
        }
        let mut occupied = Vec::new();
        let mut directories = Vec::new();
        for path in files
            .iter()
            .flat_map(|file| std::iter::once(&file.path).chain(&file.original_path))
            .chain(&redirected)
        {
            if !valid_worktree_path(path) {
                return Err(GitError::MainlineWorktree);
            }
            for prefix in path
                .match_indices('/')
                .map(|(i, _)| &path[..i])
                .chain([path.as_str()])
            {
                match repo.root.join(prefix).symlink_metadata() {
                    Ok(meta) if meta.is_dir() && prefix != path => continue,
                    Ok(meta) => {
                        if meta.is_dir() {
                            directories.push(prefix.to_owned());
                        }
                        occupied.push(prefix.to_owned());
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Err(_) => return Err(GitError::MainlineWorktree),
                }
            }
        }
        for batch in batches(&occupied) {
            if !self
                .command(&repo.root)
                .args([
                    "--literal-pathspecs",
                    "ls-files",
                    "--error-unmatch",
                    "-z",
                    "--",
                ])
                .args(batch)
                .run_bytes_prefix(0)?
                .success
            {
                return Err(GitError::MainlineWorktree);
            }
        }
        // A tracked directory can also contain ignored children.
        for batch in batches(&directories) {
            if !self
                .command(&repo.root)
                .args(["--literal-pathspecs", "ls-files", "--others", "-z", "--"])
                .args(batch)
                .run_bytes_prefix(1)?
                .into_success()?
                .is_empty()
            {
                return Err(GitError::MainlineWorktree);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_name_status;

    #[test]
    fn moved_subtrees_check_nested_files_and_moves_to_root() {
        let additions =
            parse_name_status("A\0a/new\0A\0a/b/sub/file\0A\0ab/similar\0M\0a/changed\0");
        let moves = parse_name_status("R100\0a/b/base\0x/b/base\0R100\0a/other\0other\0");
        let mut paths = BTreeSet::new();
        redirected_paths(&additions, &moves, &mut paths);
        assert_eq!(
            paths,
            ["new", "x/new", "b/sub/file", "x/b/sub/file"]
                .map(String::from)
                .into()
        );
    }
}
