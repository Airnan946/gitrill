//! Submodule status via `git submodule status` and `.gitmodules`.

use std::collections::HashMap;

use gitrill_model::{Submodule, SubmoduleStatus};

use crate::error::GitError;
use crate::repo::RepoInfo;
use crate::runner::Git;

impl Git {
    // A literal directory pathspec can still match every module below it. Check
    // the exact stage-zero gitlink before using a path for a single-item action.
    pub(crate) fn submodule_targets(
        &self,
        repo: &RepoInfo,
        selected: Option<&str>,
        inspect_checkout: bool,
    ) -> Result<Vec<(String, String)>, GitError> {
        let invalid = || GitError::Io("Expected a registered submodule path".into());
        let mut cmd = self.command(&repo.root).args([
            "--literal-pathspecs",
            "ls-files",
            "--stage",
            "-v",
            "-z",
            "--",
        ]);
        if let Some(path) = selected {
            if path.is_empty() {
                return Err(invalid());
            }
            cmd = cmd.arg(path);
        }
        let records = cmd.run_bytes()?.into_success()?;
        let mut targets = Vec::new();
        for entry in records.split(|b| *b == 0).filter(|entry| !entry.is_empty()) {
            // status can hide edits to assume-unchanged and skip-worktree files.
            // Refuse to remove a checkout whose contents cannot be verified.
            if inspect_checkout && (entry[0].is_ascii_lowercase() || entry[0] == b'S') {
                return Err(GitError::Io(
                    "Review assume-unchanged and skip-worktree files before deinitializing".into(),
                ));
            }
            let entry = entry.get(2..).ok_or_else(invalid)?;
            if !entry.starts_with(b"160000 ") {
                continue;
            }
            let entry = std::str::from_utf8(entry).map_err(|_| invalid())?;
            let (meta, path) = entry.split_once('\t').ok_or_else(invalid)?;
            if selected.is_some_and(|s| s != path) {
                continue;
            }
            let oid = meta
                .strip_prefix("160000 ")
                .and_then(|m| m.strip_suffix(" 0"))
                .ok_or_else(invalid)?;
            targets.push((path.to_owned(), oid.to_owned()));
        }
        if selected.is_some() && targets.len() != 1 {
            return Err(invalid());
        }
        Ok(targets)
    }

    // The parent can hide submodule changes via submodule.*.ignore. Check each
    // checkout directly, including ignored files that deinit would also remove.
    pub(crate) fn check_submodule_removal(
        &self,
        repo: &RepoInfo,
        path: &str,
        expected: &str,
    ) -> Result<(), GitError> {
        let root = repo.root.join(path);
        let dirty = || {
            GitError::Io(format!(
                "Submodule has local data or an operation in progress: {path}"
            ))
        };
        let io = |e: std::io::Error| GitError::Io(e.to_string());
        let metadata = match root.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(io(e)),
        };
        if !metadata.is_dir() || root.canonicalize().map_err(io)? != root {
            return Err(dirty());
        }
        if !root.join(".git").try_exists().map_err(io)? {
            // An unpopulated submodule can have no directory or an empty one.
            return match root.read_dir().map_err(io)?.next() {
                None => Ok(()),
                Some(_) => Err(dirty()),
            };
        }
        let child = self.open(&root)?;
        if child.root != root
            || child.bare
            || self.operation(&child)?.is_active()
            || child
                .git_dir
                .join("BISECT_START")
                .try_exists()
                .map_err(io)?
            || child.git_dir.join("sequencer").try_exists().map_err(io)?
        {
            return Err(dirty());
        }
        let head = self
            .command(&root)
            .args(["rev-parse", "--verify", "HEAD"])
            .run()?
            .into_success()?;
        let changes = self
            .command(&root)
            .args([
                "--no-optional-locks",
                "status",
                "--porcelain=v2",
                "-z",
                "--untracked-files=normal",
                "--ignored=matching",
                "--ignore-submodules=none",
            ])
            .run_bytes()?
            .into_success()?;
        if head.trim() != expected || !changes.is_empty() {
            return Err(dirty());
        }
        for (nested, oid) in self.submodule_targets(&child, None, true)? {
            self.check_submodule_removal(&child, &nested, &oid)?;
        }
        Ok(())
    }

    /// Lists submodules, fills URL/branch from `.gitmodules`, and flags dirty normal ones.
    pub fn submodules(&self, repo: &RepoInfo) -> Result<Vec<Submodule>, GitError> {
        if repo.bare {
            return Ok(Vec::new());
        }
        let output = self
            .command(&repo.root)
            .args(["submodule", "status"])
            .run()?;
        let mut submodules = parse_submodule_status(&output.into_success()?);
        if submodules.is_empty() {
            return Ok(submodules);
        }

        if let Ok(config) = self
            .command(&repo.root)
            .args(["config", "--file", ".gitmodules", "--list"])
            .run()
            && config.success
        {
            fill_module_info(&mut submodules, &config.stdout);
        }

        let normal_paths: Vec<&str> = submodules
            .iter()
            .filter(|submodule| submodule.status == SubmoduleStatus::Normal)
            .map(|submodule| submodule.path.as_str())
            .collect();
        if !normal_paths.is_empty() {
            let mut command = self.command(&repo.root);
            command = command
                .args([
                    "--literal-pathspecs",
                    "--no-optional-locks",
                    "status",
                    "--porcelain",
                    "-z",
                    "--",
                ])
                .args(normal_paths);
            if let Ok(status) = command.run()
                && status.success
            {
                mark_dirty(&mut submodules, &status.stdout);
            }
        }
        Ok(submodules)
    }
}

#[derive(Default)]
struct ModuleInfo {
    path: String,
    url: String,
    branch: Option<String>,
}

/// Parses `git submodule status` lines.
pub fn parse_submodule_status(input: &str) -> Vec<Submodule> {
    let mut submodules = Vec::new();
    for line in input.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        let mut chars = line.chars();
        let status_char = chars.next().unwrap_or(' ');
        let status = match status_char {
            '-' => SubmoduleStatus::NotInited,
            '+' => SubmoduleStatus::RevisionChanged,
            'U' => SubmoduleStatus::Unmerged,
            ' ' => SubmoduleStatus::Normal,
            _ => continue,
        };
        let rest = chars.as_str().trim_start_matches(' ');
        let Some((sha, rest)) = rest.split_once(' ') else {
            continue;
        };
        let path = match rest.rfind(" (") {
            Some(index) if rest.ends_with(')') => &rest[..index],
            _ => rest,
        };
        if path.is_empty() {
            continue;
        }
        submodules.push(Submodule {
            path: path.to_owned(),
            sha: sha.to_owned(),
            status,
            ..Submodule::default()
        });
    }
    submodules
}

fn fill_module_info(submodules: &mut [Submodule], config: &str) {
    let mut modules: HashMap<String, ModuleInfo> = HashMap::new();
    for line in config.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some(rest) = key.strip_prefix("submodule.") else {
            continue;
        };
        let Some((name, field)) = rest.rsplit_once('.') else {
            continue;
        };
        let entry = modules.entry(name.to_owned()).or_default();
        match field {
            "path" => entry.path = value.to_owned(),
            "url" => entry.url = value.to_owned(),
            "branch" => entry.branch = Some(value.to_owned()),
            _ => {}
        }
    }

    for submodule in submodules.iter_mut() {
        let info = modules
            .values()
            .find(|info| info.path == submodule.path)
            .or_else(|| modules.get(&submodule.path));
        if let Some(info) = info {
            submodule.url = info.url.clone();
            submodule.branch = info.branch.clone();
        }
    }
}

fn mark_dirty(submodules: &mut [Submodule], status_output: &str) {
    let mut dirty_paths: Vec<&str> = Vec::new();
    for token in status_output.split('\0').filter(|token| !token.is_empty()) {
        if token.len() < 4 {
            continue;
        }
        let path = &token[3..];
        dirty_paths.push(path);
    }
    for submodule in submodules.iter_mut() {
        if dirty_paths.iter().any(|path| {
            *path == submodule.path
                || path
                    .strip_prefix(&submodule.path)
                    .is_some_and(|rest| rest.starts_with('/'))
        }) {
            submodule.status = SubmoduleStatus::Modified;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_prefixes_and_paths_with_spaces() {
        let input = concat!(
            " aaaa111 libs/clean (v1.0)\n",
            "-bbbb222 libs/not-inited\n",
            "+cccc333 libs/with space (v2)\n",
            "Udddd444 libs/conflict\n",
        );
        let submodules = parse_submodule_status(input);
        assert_eq!(submodules.len(), 4);
        assert_eq!(submodules[0].status, SubmoduleStatus::Normal);
        assert_eq!(submodules[0].path, "libs/clean");
        assert_eq!(submodules[1].status, SubmoduleStatus::NotInited);
        assert_eq!(submodules[2].status, SubmoduleStatus::RevisionChanged);
        assert_eq!(submodules[2].path, "libs/with space");
        assert_eq!(submodules[3].status, SubmoduleStatus::Unmerged);
    }

    #[test]
    fn fills_module_info_and_marks_dirty() {
        let mut submodules =
            parse_submodule_status(" aaaa111 libs/a\n bbbb222 libs/b\n-cccc333 libs/c\n");
        let config = "\
submodule.libs/a.path=libs/a
submodule.libs/a.url=https://example.com/a.git
submodule.libs/a.branch=main
submodule.alias.path=libs/b
submodule.alias.url=https://example.com/b.git
";
        fill_module_info(&mut submodules, config);
        assert_eq!(submodules[0].url, "https://example.com/a.git");
        assert_eq!(submodules[0].branch.as_deref(), Some("main"));
        assert_eq!(submodules[1].url, "https://example.com/b.git");
        assert_eq!(submodules[2].url, "");

        mark_dirty(&mut submodules, " M libs/a\0?? libs/b\0");
        assert_eq!(submodules[0].status, SubmoduleStatus::Modified);
        assert_eq!(submodules[1].status, SubmoduleStatus::Modified);
        assert_eq!(submodules[2].status, SubmoduleStatus::NotInited);
        assert!(submodules[0].is_dirty());
        assert!(!submodules[2].is_dirty());
    }
}
