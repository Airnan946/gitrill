//! `git blame --porcelain` parsing.

use std::collections::HashMap;

use crate::{Git, GitError, RepoInfo};

/// One line of blame output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLine {
    pub sha: String,
    pub author: String,
    pub author_time: i64,
    pub line: usize,
    pub text: String,
}

impl Git {
    /// Runs `git blame --porcelain` for `path`, optionally at `revision`.
    pub fn blame(
        &self,
        repo: &RepoInfo,
        path: &str,
        revision: Option<&str>,
    ) -> Result<Vec<BlameLine>, GitError> {
        if path.trim().is_empty() {
            return Err(GitError::Io("path is empty".to_owned()));
        }
        let mut command = self.command(&repo.root);
        command = command.args(["--literal-pathspecs", "blame", "--porcelain"]);
        if let Some(revision) = revision.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.arg(revision);
        }
        let output = command.args(["--", path]).run()?.into_success()?;
        Ok(parse_blame(&output))
    }
}

/// Parses porcelain blame output into line records.
pub fn parse_blame(output: &str) -> Vec<BlameLine> {
    let mut meta: HashMap<String, (String, i64)> = HashMap::new();
    let mut lines = Vec::new();
    let mut current_sha = String::new();
    let mut current_line = 0usize;
    let mut current_author = String::new();
    let mut current_time = 0i64;

    for raw in output.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(text) = line.strip_prefix('\t') {
            if current_sha.is_empty() {
                continue;
            }
            if current_author.is_empty()
                && let Some((author, time)) = meta.get(&current_sha)
            {
                current_author = author.clone();
                current_time = *time;
            }
            if !current_author.is_empty() {
                meta.insert(current_sha.clone(), (current_author.clone(), current_time));
            }
            lines.push(BlameLine {
                sha: current_sha.clone(),
                author: current_author.clone(),
                author_time: current_time,
                line: current_line,
                text: text.to_owned(),
            });
            continue;
        }
        if let Some(author) = line.strip_prefix("author ") {
            current_author = author.to_owned();
            continue;
        }
        if let Some(time) = line.strip_prefix("author-time ") {
            current_time = time.trim().parse().unwrap_or(0);
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() >= 3
            && tokens[0].len() >= 7
            && tokens[0]
                .trim_start_matches('^')
                .chars()
                .all(|ch| ch.is_ascii_hexdigit())
            && let Ok(line_number) = tokens[2].parse::<usize>()
        {
            let sha = tokens[0].trim_start_matches('^').to_owned();
            current_sha = sha.clone();
            current_line = line_number;
            if let Some((author, time)) = meta.get(&sha) {
                current_author = author.clone();
                current_time = *time;
            } else {
                current_author.clear();
                current_time = 0;
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_blame_and_reuses_commit_metadata() {
        let output = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa 1 1 2\n\
author Alice\nauthor-mail <alice@example.com>\nauthor-time 100\nauthor-tz +0000\n\
committer Alice\ncommitter-mail <alice@example.com>\ncommitter-time 100\ncommitter-tz +0000\n\
summary First\nfilename file.txt\n\tfirst line\n\
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb 2 2\n\
author Bob\nauthor-mail <bob@example.com>\nauthor-time 200\nauthor-tz +0000\n\
committer Bob\ncommitter-mail <bob@example.com>\ncommitter-time 200\ncommitter-tz +0000\n\
summary Second\nfilename file.txt\n\tsecond line\n\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa 1 3\n\tthird line\n";
        let lines = parse_blame(output);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].sha, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(lines[0].author, "Alice");
        assert_eq!(lines[0].line, 1);
        assert_eq!(lines[0].text, "first line");
        assert_eq!(lines[1].author, "Bob");
        assert_eq!(lines[1].author_time, 200);
        assert_eq!(lines[1].line, 2);
        assert_eq!(lines[2].author, "Alice");
        assert_eq!(lines[2].line, 3);
        assert_eq!(lines[2].text, "third line");
    }

    #[test]
    fn handles_uncommitted_zeros() {
        let output = "0000000000000000000000000000000000000000 1 1 1\n\
author Not Committed Yet\nauthor-time 0\n\tlocal\n";
        let lines = parse_blame(output);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].author, "Not Committed Yet");
        assert_eq!(lines[0].text, "local");
    }
}
