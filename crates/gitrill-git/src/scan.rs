//! Scanning a directory tree for Git repositories.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::error::GitError;
use crate::runner::Git;

/// Matches SourceGit's default recursive scan limit (depth 0 through 5 below the root).
pub const DEFAULT_SCAN_DEPTH: usize = 5;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanOutcome {
    pub repositories: Vec<PathBuf>,
    /// Repositories skipped because Git reported them as untrusted.
    pub untrusted: Vec<PathBuf>,
}

/// Scans directories below `root` (up to `max_depth` nesting) for working-tree and bare repos.
pub fn scan_repositories(git: &Git, root: &Path, max_depth: usize) -> ScanOutcome {
    let mut repositories = BTreeSet::new();
    let mut untrusted = BTreeSet::new();
    let Ok(root) = std::fs::canonicalize(root) else {
        return ScanOutcome::default();
    };
    scan_children(git, &root, 0, max_depth, &mut repositories, &mut untrusted);
    ScanOutcome {
        repositories: repositories.into_iter().collect(),
        untrusted: untrusted.into_iter().collect(),
    }
}

fn scan_children(
    git: &Git,
    dir: &Path,
    depth: usize,
    max_depth: usize,
    repositories: &mut BTreeSet<PathBuf>,
    untrusted: &mut BTreeSet<PathBuf>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut subdirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name == "node_modules" {
                return None;
            }
            let file_type = entry.file_type().ok()?;
            // Do not follow symlinks, avoiding loops and duplicate trees.
            if !file_type.is_dir() {
                return None;
            }
            Some(entry.path())
        })
        .collect();
    subdirs.sort();

    for candidate in subdirs {
        if candidate.join(".git").exists() || looks_like_bare_repository(&candidate) {
            match git.open(&candidate) {
                Ok(info) => {
                    repositories.insert(info.root);
                }
                Err(GitError::UnsafeDirectory { .. }) => {
                    if let Ok(path) = std::fs::canonicalize(&candidate) {
                        untrusted.insert(path);
                    }
                }
                Err(_) => {}
            }
            // Never descend into a repository working tree.
            continue;
        }
        if depth < max_depth {
            scan_children(
                git,
                &candidate,
                depth + 1,
                max_depth,
                repositories,
                untrusted,
            );
        }
    }
}

fn looks_like_bare_repository(dir: &Path) -> bool {
    dir.join("HEAD").is_file()
        && dir.join("objects").is_dir()
        && (dir.join("refs").is_dir() || dir.join("reftable").is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn init_repo(path: &Path) {
        std::fs::create_dir_all(path).unwrap();
        let output = Command::new("git")
            .arg("init")
            .arg(path)
            .output()
            .expect("git must be installed");
        assert!(output.status.success());
    }

    #[test]
    fn scans_nested_and_bare_repositories_with_depth_limit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        init_repo(&root.join("direct"));
        init_repo(&root.join("group/nested"));
        init_repo(&root.join(".hidden/ignored"));
        init_repo(&root.join("node_modules/ignored"));
        init_repo(&root.join("direct/inside-working-tree"));
        let bare = root.join("group/bare.git");
        assert!(
            Command::new("git")
                .args(["init", "--bare"])
                .arg(&bare)
                .output()
                .unwrap()
                .status
                .success()
        );

        let git = Git::discover().unwrap();
        let outcome = scan_repositories(&git, root, DEFAULT_SCAN_DEPTH);
        let repos = outcome.repositories;
        assert!(repos.contains(&std::fs::canonicalize(root.join("direct")).unwrap()));
        assert!(repos.contains(&std::fs::canonicalize(root.join("group/nested")).unwrap()));
        assert!(repos.contains(&std::fs::canonicalize(&bare).unwrap()));
        assert!(!repos.iter().any(|p| p.ends_with("ignored")));
        assert!(!repos.iter().any(|p| p.ends_with("inside-working-tree")));

        let shallow = scan_repositories(&git, root, 0);
        assert!(
            shallow
                .repositories
                .contains(&std::fs::canonicalize(root.join("direct")).unwrap())
        );
        assert!(
            !shallow
                .repositories
                .contains(&std::fs::canonicalize(root.join("group/nested")).unwrap())
        );
    }
}
