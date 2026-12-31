//! Git LFS pattern tracking via `.gitattributes`.

use crate::{CancelToken, Git, GitError, RepoInfo};
use std::io::{BufRead, BufReader};
use std::path::Path;

/// Stream the rule list independently of git-lfs availability. Only an
/// absent file means an empty rule set. Refuse special files and links.
pub fn read_lfs_patterns(root: &Path, token: &CancelToken) -> Result<Vec<String>, GitError> {
    let path = root.join(".gitattributes");
    let failure = |_| GitError::Io("Cannot read .gitattributes".into());
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(failure(e)),
        Ok(m) if !m.is_file() => {
            return Err(GitError::Io(
                "Expected a regular .gitattributes file".into(),
            ));
        }
        Ok(_) => {}
    }
    let mut input = BufReader::new(std::fs::File::open(path).map_err(failure)?);
    let mut patterns = Vec::new();
    let mut line = String::new();
    loop {
        if token.is_cancelled() {
            return Err(GitError::Io("Read cancelled".into()));
        }
        line.clear();
        if input.read_line(&mut line).map_err(failure)? == 0 {
            break;
        }
        if let Some(pattern) = lfs_pattern(&line) {
            patterns.push(pattern.to_owned());
        }
    }
    Ok(patterns)
}

impl Git {
    /// Lists patterns marked `filter=lfs` in the repository `.gitattributes`.
    pub fn lfs_patterns(&self, repo: &RepoInfo) -> Result<Vec<String>, GitError> {
        read_lfs_patterns(&repo.root, &CancelToken::new())
    }

    /// Adds a `filter=lfs` pattern to `.gitattributes` (idempotent).
    pub fn lfs_track(&self, repo: &RepoInfo, pattern: &str) -> Result<String, GitError> {
        let pattern = validate_pattern(pattern)?;
        let path = repo.root.join(".gitattributes");
        if path.is_symlink() {
            return Err(GitError::Io(
                "Expected a regular .gitattributes file".into(),
            ));
        }
        let mut text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(GitError::Io(format!(
                    "cannot read `{}`: {error}",
                    path.display()
                )));
            }
        };
        if parse_lfs_patterns(&text)
            .iter()
            .any(|existing| existing == pattern)
        {
            return Ok(String::new());
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("{pattern} filter=lfs diff=lfs merge=lfs -text\n"));
        std::fs::write(&path, text)
            .map_err(|error| GitError::Io(format!("cannot write `{}`: {error}", path.display())))?;
        Ok(String::new())
    }

    /// Removes a `filter=lfs` pattern from `.gitattributes`.
    pub fn lfs_untrack(&self, repo: &RepoInfo, pattern: &str) -> Result<String, GitError> {
        let pattern = validate_pattern(pattern)?;
        let path = repo.root.join(".gitattributes");
        if path.is_symlink() {
            return Err(GitError::Io(
                "Expected a regular .gitattributes file".into(),
            ));
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
            Err(error) => {
                return Err(GitError::Io(format!(
                    "cannot read `{}`: {error}",
                    path.display()
                )));
            }
        };
        let kept: Vec<&str> = text
            .lines()
            .filter(|line| {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    return true;
                }
                let is_match = trimmed
                    .split_whitespace()
                    .next()
                    .is_some_and(|first| first == pattern)
                    && trimmed
                        .split_whitespace()
                        .any(|token| token.eq_ignore_ascii_case("filter=lfs"));
                !is_match
            })
            .collect();
        let mut output = kept.join("\n");
        if !output.is_empty() {
            output.push('\n');
        }
        std::fs::write(&path, output)
            .map_err(|error| GitError::Io(format!("cannot write `{}`: {error}", path.display())))?;
        Ok(String::new())
    }
}

/// Parses patterns marked `filter=lfs` from `.gitattributes` content.
pub fn parse_lfs_patterns(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(lfs_pattern)
        .map(str::to_owned)
        .collect()
}

fn lfs_pattern(line: &str) -> Option<&str> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let mut tokens = line.split_whitespace();
    let pattern = tokens.next()?;
    tokens
        .any(|token| token.eq_ignore_ascii_case("filter=lfs"))
        .then_some(pattern)
}

fn validate_pattern(pattern: &str) -> Result<&str, GitError> {
    let pattern = pattern.trim();
    if pattern.is_empty() || pattern.contains('\n') || pattern.contains('\r') {
        return Err(GitError::Io("LFS pattern is invalid".to_owned()));
    }
    Ok(pattern)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamed_rules_match_the_parser_and_honor_cancellation() {
        let tmp = tempfile::tempdir().unwrap();
        let token = CancelToken::new();
        assert!(read_lfs_patterns(tmp.path(), &token).unwrap().is_empty());
        let path = tmp.path().join(".gitattributes");
        let text = "# ignore\r\n*.bin filter=lfs\r\n*.txt text\r\n*.png FILTER=LFS";
        std::fs::write(&path, text).unwrap();
        assert_eq!(
            read_lfs_patterns(tmp.path(), &token).unwrap(),
            parse_lfs_patterns(text)
        );
        token.cancel();
        assert!(read_lfs_patterns(tmp.path(), &token).is_err());
        std::fs::write(&path, [0xff]).unwrap();
        assert!(read_lfs_patterns(tmp.path(), &CancelToken::new()).is_err());
    }

    #[test]
    fn parses_lfs_patterns_ignoring_other_attributes() {
        let text = "# comment\n*.bin filter=lfs diff=lfs merge=lfs -text\n*.png binary\nassets/** filter=lfs\n";
        assert_eq!(parse_lfs_patterns(text), vec!["*.bin", "assets/**"]);
    }
}
