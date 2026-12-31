//! Helpers for Git's `safe.directory` ownership protection.
//!
//! Git 2.35.2+ refuses to use a repository whose top-level directory is owned by another user
//! unless that path is listed in the global `safe.directory` configuration.

use std::path::Path;

use crate::error::GitError;
use crate::runner::Git;

/// Returns whether Git's stderr indicates the `safe.directory` ownership refusal.
pub fn is_untrusted_output(output: &str) -> bool {
    if output.trim().is_empty() {
        return false;
    }
    let lower = output.to_ascii_lowercase();
    lower.contains("detected dubious ownership") || lower.contains("unsafe repository")
}

/// Extracts the path Git suggests in its `--add safe.directory ...` hint.
pub fn parse_suggested_safe_directory(output: &str) -> Option<String> {
    for line in output.lines() {
        if !line.contains("--add") || !line.contains("safe.directory") {
            continue;
        }
        let Some((_, rest)) = line.split_once("safe.directory") else {
            continue;
        };
        let value = rest.trim();
        if value.is_empty() {
            continue;
        }
        let value = dequote(value);
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

/// Builds a `safe.directory` value for `path`, matching Git's normalized form.
pub fn normalize_safe_directory(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = if let Some(unc) = text.strip_prefix("//?/UNC/") {
        format!("//{unc}")
    } else {
        text.strip_prefix("//?/").unwrap_or(&text).to_owned()
    };
    let trimmed = text.trim_end_matches('/');
    let normalized = if trimmed.is_empty() && text.starts_with('/') {
        "/"
    } else {
        trimmed
    };
    if cfg!(windows) && normalized.starts_with("//") {
        format!("%(prefix)/{normalized}")
    } else {
        normalized.to_owned()
    }
}

pub(crate) fn exact_directory(path: &Path) -> Option<String> {
    // A trailing /* in safe.directory would also grant trust to children.
    if !path.is_absolute() || path.file_name().is_some_and(|n| n == "*") {
        return None;
    }
    path.to_str()?;
    #[cfg(unix)]
    return Some(path.display().to_string());
    #[cfg(not(unix))]
    Some(normalize_safe_directory(path))
}

fn dequote(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'') {
        let inner = &value[1..value.len() - 1];
        return inner.replace("'\\''", "'").replace("'\\!'", "!");
    }
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        return value[1..value.len() - 1].to_owned();
    }
    value.to_owned()
}

fn working_directory() -> std::path::PathBuf {
    std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir())
}

impl Git {
    /// Reads the global `safe.directory` entries.
    pub fn safe_directories(&self) -> Result<Vec<String>, GitError> {
        let output = self
            .global_config_command(working_directory())
            .args(["--null", "--get-all", "safe.directory"])
            .run_bytes()?;
        if output.code == Some(1) && output.stdout.is_empty() && output.stderr.is_empty() {
            return Ok(Vec::new());
        }
        let entries = String::from_utf8(output.into_success()?)
            .map_err(|_| GitError::Io("Invalid safe.directory path encoding".into()))?;
        Ok(entries
            .split_terminator('\0')
            .filter(|entry| !entry.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// Adds `path` (or the value Git suggested in `hint`) to global `safe.directory`.
    pub fn add_safe_directory(&self, path: &Path, hint: Option<&str>) -> Result<(), GitError> {
        let suggested = hint
            .and_then(parse_suggested_safe_directory)
            .map(std::path::PathBuf::from);
        let path = suggested
            .unwrap_or_else(|| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()));
        let value = exact_directory(&path)
            .ok_or_else(|| GitError::Io("Expected an exact repository directory".into()))?;
        self.global_config_command(working_directory())
            .args(["--add", "safe.directory", value.as_str()])
            .run()?
            .into_success()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_untrusted_repository_messages() {
        assert!(is_untrusted_output(
            "fatal: detected dubious ownership in repository at '/tmp/repo'"
        ));
        assert!(is_untrusted_output(
            "fatal: unsafe repository ('/tmp/repo')"
        ));
        assert!(!is_untrusted_output("fatal: not a git repository"));
        assert!(!is_untrusted_output(""));
    }

    #[test]
    fn parses_suggested_safe_directory_hint() {
        let output = "\
fatal: detected dubious ownership in repository at '/tmp/my repo'
To add an exception for this directory, call:

\tgit config --global --add safe.directory '/tmp/my repo'
";
        assert_eq!(
            parse_suggested_safe_directory(output).as_deref(),
            Some("/tmp/my repo")
        );

        let quoted = "git config --global --add safe.directory 'it'\\''s here'";
        assert_eq!(
            parse_suggested_safe_directory(quoted).as_deref(),
            Some("it's here")
        );
        assert_eq!(parse_suggested_safe_directory("no hint"), None);
    }

    #[test]
    fn normalizes_safe_directory_values() {
        assert_eq!(
            normalize_safe_directory(Path::new("/tmp/repo/")),
            "/tmp/repo"
        );
        assert_eq!(normalize_safe_directory(Path::new("/")), "/");
        assert_eq!(
            normalize_safe_directory(Path::new("//?/C:/work/repo")),
            "C:/work/repo"
        );
        assert_eq!(
            normalize_safe_directory(Path::new(r"C:\work\repo")),
            "C:/work/repo"
        );
    }
}
