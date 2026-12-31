//! Files that can be read or replaced by ordinary working-copy actions.
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

use crate::{GitError, RepoInfo};

// Leave space for quoting, separators and the executable on Windows too.
pub(crate) fn batches(paths: &[String]) -> impl Iterator<Item = &[String]> {
    let mut rest = paths;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut size = 0;
        let count = rest
            .iter()
            .take_while(|p| {
                size += p.len() + 3;
                size <= 12000
            })
            .count()
            .max(1);
        let (batch, next) = rest.split_at(count);
        rest = next;
        Some(batch)
    })
}

pub(crate) fn valid_worktree_path(path: &str) -> bool {
    !path.split('/').any(|part| {
        part.is_empty()
            || matches!(part, "." | "..")
            || part.eq_ignore_ascii_case(".git")
            || !matches!(
                Path::new(part).components().collect::<Vec<_>>().as_slice(),
                [Component::Normal(_)]
            )
            || (cfg!(windows) && part.contains(['\\', ':']))
    })
}

pub(crate) fn worktree_path(repo: &RepoInfo, path: &str) -> Result<PathBuf, GitError> {
    let invalid = || GitError::Io(format!("Expected a regular repository file: {path}"));
    if repo.bare || !valid_worktree_path(path) {
        return Err(invalid());
    }
    let mut full = repo.root.clone();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        full.push(part);
        match fs::symlink_metadata(&full) {
            Ok(meta) => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 {
                        return Err(invalid());
                    }
                }
                if if parts.peek().is_some() {
                    !meta.is_dir()
                } else {
                    !meta.is_file()
                } {
                    return Err(invalid());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(GitError::Io(format!("{path}: {e}"))),
        }
    }
    Ok(full)
}

/// Never truncate a link target or leave a half-written working file.
pub(crate) fn replace_file(repo: &RepoInfo, path: &str, bytes: &[u8]) -> Result<(), GitError> {
    let full = worktree_path(repo, path)?;
    let io = |e| GitError::Io(format!("Cannot replace {path}: {e}"));
    let mode = match fs::symlink_metadata(&full) {
        Ok(m) if m.is_file() && !m.permissions().readonly() => Some(m.permissions()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        _ => return Err(GitError::Io(format!("Cannot write {path}"))),
    };
    let mut tmp = tempfile::NamedTempFile::new_in(full.parent().unwrap()).map_err(io)?;
    tmp.write_all(bytes).map_err(io)?;
    if let Some(mode) = mode {
        tmp.as_file().set_permissions(mode).map_err(io)?;
    }
    tmp.as_file().sync_all().map_err(io)?;
    worktree_path(repo, path)?;
    tmp.persist(full).map_err(|e| io(e.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_preserve_order_and_fit_budget() {
        let names = (0..1000)
            .map(|i| format!("a long file name {i}"))
            .collect::<Vec<_>>();
        assert!(batches(&names).count() > 1);
        assert!(batches(&names).flatten().eq(&names));
        assert!(batches(&names).all(|b| b.iter().map(|s| s.len() + 3).sum::<usize>() <= 12000));
    }

    #[test]
    fn only_normal_relative_paths() {
        let root = tempfile::tempdir().unwrap();
        let repo = RepoInfo {
            root: root.path().into(),
            git_dir: root.path().join(".git"),
            bare: false,
        };
        for path in [
            "",
            "../x",
            "a/../x",
            "./a",
            "x/",
            "a//b",
            "/x",
            ".git/config",
            "a/.GIT/x",
        ] {
            assert!(worktree_path(&repo, path).is_err(), "{path}");
        }
        assert_eq!(
            worktree_path(&repo, " file ").unwrap(),
            repo.root.join(" file ")
        );
    }

    #[cfg(unix)]
    #[test]
    fn replacement_preserves_mode_and_rejects_links() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile::tempdir().unwrap();
        let repo = RepoInfo {
            root: root.path().into(),
            git_dir: root.path().join(".git"),
            bare: false,
        };
        let file = root.path().join("file");
        fs::write(&file, "a").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o751)).unwrap();
        replace_file(&repo, "file", b"b").unwrap();
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o751);
        symlink(&file, root.path().join("link")).unwrap();
        symlink(root.path(), root.path().join("dir")).unwrap();
        for name in ["link", "dir/file"] {
            assert!(replace_file(&repo, name, b"c").is_err());
        }
        assert_eq!(fs::read(&file).unwrap(), b"b");
    }
}
