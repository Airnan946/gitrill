//! Repository discovery and read-only queries.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

mod search;
pub use search::{HistoryCache, HistoryTopology, HistoryVisit};

use gitrill_model::{
    Change, ChangeState, Commit, CommitDetail, CommitSearchMethod, ConflictReason,
};

use crate::error::GitError;
use crate::runner::Git;
use gitrill_model::commit::FileStats;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    /// Working tree root, or the Git directory for a bare repository.
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub bare: bool,
}

// Windows canonicalization returns verbatim paths that Git for Windows cannot
// use as command arguments. Leave other path forms and non-UTF-8 paths intact.
pub(crate) fn git_path(path: &Path) -> &Path {
    if cfg!(windows)
        && let Some(s) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
        && Path::new(s).is_absolute()
    {
        return Path::new(s);
    }
    path
}

/// Transfer options only. The application owns the source, staging path and checkout.
#[derive(Default)]
pub struct CloneOptions {
    args: Vec<String>,
}

impl CloneOptions {
    pub fn parse(extra: &str, recursive: bool) -> Result<Self, GitError> {
        let invalid = || GitError::Io("Invalid or unsupported clone options".into());
        let mut args = Vec::new();
        let mut words = shlex::split(extra).ok_or_else(invalid)?.into_iter();
        while let Some(word) = words.next() {
            let (key, value) = word
                .split_once('=')
                .map_or((word.as_str(), None), |(k, v)| (k, Some(v)));
            match key {
                "--single-branch"
                | "--no-single-branch"
                | "--no-tags"
                | "--no-local"
                | "--no-hardlinks"
                | "--sparse"
                | "--no-checkout"
                | "-n"
                | "--shallow-submodules"
                | "--remote-submodules"
                | "--also-filter-submodules"
                | "--ipv4"
                | "--ipv6"
                    if value.is_none() =>
                {
                    args.push(word)
                }
                "--depth" | "--filter" | "--shallow-since" | "--shallow-exclude" | "--origin"
                | "--branch" | "-b" | "-o" | "--jobs" | "-j" => {
                    let value = value
                        .map(str::to_owned)
                        .or_else(|| words.next())
                        .ok_or_else(invalid)?;
                    if value.is_empty() || value.starts_with('-') {
                        return Err(invalid());
                    }
                    args.push(key.to_owned());
                    args.push(value);
                }
                _ => return Err(invalid()),
            }
        }
        if recursive {
            args.push("--recurse-submodules".into());
        }
        Ok(Self { args })
    }
}

pub(crate) fn path_output(bytes: Vec<u8>) -> Result<String, GitError> {
    String::from_utf8(bytes).map_err(|_| {
        GitError::Io("Git returned a path that cannot be represented as UTF-8.".into())
    })
}

fn root_path(bytes: Vec<u8>) -> Result<PathBuf, GitError> {
    let mut text = path_output(bytes)?;
    if text.ends_with('\n') {
        text.pop();
    }
    let root = PathBuf::from(text);
    if !root.is_absolute() {
        return Err(GitError::Io("Missing absolute repository path".into()));
    }
    Ok(root)
}

impl Git {
    /// Initialize a new working tree, or clone into an empty destination.
    pub fn create_repository(
        &self,
        path: &Path,
        source: Option<&str>,
        branch: &str,
        token: crate::CancelToken,
    ) -> Result<(), GitError> {
        self.create_monitored(path, source, branch, token, crate::CloneMonitor::default())
    }

    pub fn create_monitored(
        &self,
        path: &Path,
        source: Option<&str>,
        branch: &str,
        token: crate::CancelToken,
        monitor: crate::CloneMonitor,
    ) -> Result<(), GitError> {
        self.create_with_options(
            path,
            source,
            branch,
            token,
            monitor,
            CloneOptions::default(),
        )
    }

    pub fn create_with_options(
        &self,
        path: &Path,
        source: Option<&str>,
        branch: &str,
        token: crate::CancelToken,
        monitor: crate::CloneMonitor,
        options: CloneOptions,
    ) -> Result<(), GitError> {
        if !path.is_absolute()
            || path.join(".git").exists()
            || (path.join("HEAD").is_file() && path.join("objects").is_dir())
        {
            return Err(GitError::Io(format!(
                "Invalid destination or existing repository: {}",
                path.display()
            )));
        }
        let cwd = std::env::current_dir().map_err(|e| GitError::Io(e.to_string()))?;
        let mut command = self.command(cwd).cancel_token(Some(token.clone()));
        let io = |err: std::io::Error| GitError::Io(err.to_string());
        let mut staging = None;
        if let Some(url) = source {
            if url.trim().is_empty() {
                return Err(GitError::Io("Missing repository URL".into()));
            }
            if token.is_cancelled() {
                return Err(GitError::Io("Clone cancelled".into()));
            }
            let parent = path
                .parent()
                .ok_or_else(|| GitError::Io("Invalid destination".into()))?;
            if path.is_symlink()
                || (path.try_exists().map_err(io)?
                    && std::fs::read_dir(path).map_err(io)?.next().is_some())
            {
                return Err(GitError::Io(format!(
                    "Destination must be empty: {}",
                    path.display()
                )));
            }
            std::fs::create_dir_all(parent).map_err(io)?;
            // Only clean up our own staging tree. A failed transfer never owns the destination.
            staging = Some(
                tempfile::Builder::new()
                    .prefix(".gitrill-clone-")
                    .tempdir_in(parent)
                    .map_err(io)?,
            );
            command.monitor = Some(monitor);
            command = command.args(["clone", "--progress"]).args(options.args);
            if !branch.is_empty() {
                command = command.args(["--branch", branch]);
            }
            command = command.arg("--").arg(git_path(Path::new(url)));
        } else {
            if !branch.is_empty() {
                self.command(std::env::current_dir().map_err(|e| GitError::Io(e.to_string()))?)
                    .args(["check-ref-format", "--branch", branch])
                    .run()?
                    .into_success()?;
            }
            command = command.args(["init", "--"]);
        }
        let checkout = staging.as_ref().map(|dir| dir.path().join("checkout"));
        command
            .arg(git_path(checkout.as_deref().unwrap_or(path)))
            .run()?
            .into_success()?;
        if let Some(checkout) = checkout {
            if token.is_cancelled() {
                return Err(GitError::Io("Clone cancelled".into()));
            }
            // POSIX rename refuses to replace a directory that acquired files during the transfer.
            let existing = path.is_dir();
            if existing {
                let permissions = std::fs::metadata(path).map_err(io)?.permissions();
                std::fs::set_permissions(&checkout, permissions).map_err(io)?;
            }
            #[cfg(windows)]
            if existing {
                std::fs::remove_dir(path).map_err(io)?;
            }
            if let Err(err) = std::fs::rename(checkout, path) {
                #[cfg(windows)]
                if existing {
                    let _ = std::fs::create_dir(path);
                }
                return Err(io(err));
            }
        } else if !branch.is_empty() {
            self.command(path)
                .args(["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])
                .run()?
                .into_success()?;
        }
        Ok(())
    }

    /// Opens the repository containing `path` (a working tree, subdirectory, or bare repo).
    pub fn open(&self, path: &Path) -> Result<RepoInfo, GitError> {
        let start = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let start = std::fs::canonicalize(start).map_err(|err| {
            GitError::NotRepository(format!("cannot open `{}`: {err}", start.display()))
        })?;

        let git_dir_output = self
            .command(&start)
            .args(["rev-parse", "--absolute-git-dir"])
            .run_bytes()?;
        if !git_dir_output.success {
            let reason = git_dir_output.stderr.trim();
            if crate::safe::is_untrusted_output(reason) {
                return Err(GitError::UnsafeDirectory {
                    path: crate::safe::parse_suggested_safe_directory(reason)
                        .map(PathBuf::from)
                        .filter(|p| p.is_absolute())
                        .and_then(|p| p.canonicalize().ok())
                        .filter(|p| start.starts_with(p))
                        .unwrap_or(start),
                });
            }
            if reason.is_empty() || reason.contains("not a git repository") {
                return Err(GitError::NotRepository("not a git repository".into()));
            }
            return Err(GitError::command("rev-parse", git_dir_output.code, reason));
        }
        let git_dir = root_path(git_dir_output.stdout)?;
        let git_dir = std::fs::canonicalize(&git_dir).unwrap_or(git_dir);

        let bare_output = self
            .command(&start)
            .args(["rev-parse", "--is-bare-repository"])
            .run()?;
        let bare = bare_output.success && bare_output.stdout.trim() == "true";

        let root = if bare {
            git_dir.clone()
        } else {
            let top = self
                .command(&start)
                .args(["rev-parse", "--show-toplevel"])
                .run_bytes()?
                .into_success()?;
            let root = root_path(top)?;
            std::fs::canonicalize(&root).unwrap_or(root)
        };

        Ok(RepoInfo {
            root,
            git_dir,
            bare,
        })
    }

    /// Returns the checked-out branch, or `None` for a detached HEAD.
    pub fn current_branch(&self, repo: &RepoInfo) -> Result<Option<String>, GitError> {
        let output = self
            .command(&repo.root)
            .args(["symbolic-ref", "--short", "-q", "HEAD"])
            .run()?;
        if output.success {
            let branch = output.stdout.trim();
            if branch.is_empty() {
                Ok(None)
            } else {
                Ok(Some(branch.to_owned()))
            }
        } else {
            Ok(None)
        }
    }

    pub fn has_head(&self, repo: &RepoInfo) -> Result<bool, GitError> {
        let output = self
            .command(&repo.root)
            .args(["rev-parse", "--verify", "--quiet", "HEAD"])
            .run()?;
        Ok(output.success)
    }

    /// Reads `git status --porcelain=v2 -z`.
    pub fn status(&self, repo: &RepoInfo) -> Result<Vec<Change>, GitError> {
        if repo.bare {
            return Ok(Vec::new());
        }
        let bytes = self.status_command(repo).run_bytes()?.into_success()?;
        parse_changes(&bytes)
    }

    /// Only for refreshing the working-copy view. Write guards must still
    /// verify the checkout separately immediately before a mutation.
    pub fn status_for_refresh(
        &self,
        repo: &RepoInfo,
        branch: Option<&str>,
        head: Option<&str>,
    ) -> Result<Vec<Change>, GitError> {
        let Some((branch, head)) = branch.zip(head).filter(|(name, _)| {
            // symbolic-ref --short can qualify an ambiguous branch, and
            // status uses parenthesized placeholders for detached HEAD.
            !repo.bare
                && !name.starts_with('(')
                && !name.starts_with("heads/")
                && !name.starts_with("refs/")
        }) else {
            let changes = self.status(repo)?;
            self.verify_checkout(repo, branch, head)?;
            return Ok(changes);
        };
        let bytes = self
            .status_command(repo)
            .args(["--branch", "--no-ahead-behind"])
            .run_bytes()?
            .into_success()?;
        if !checkout_matches(&bytes, branch, head) {
            return Err(GitError::Io("Branch or HEAD changed during refresh".into()));
        }
        parse_changes(&bytes)
    }

    fn status_command(&self, repo: &RepoInfo) -> crate::runner::GitCommand {
        self.command(&repo.root).args([
            "--no-optional-locks",
            "-c",
            "core.untrackedCache=true",
            "-c",
            "status.showUntrackedFiles=all",
            "status",
            "-uall",
            "--ignore-submodules=dirty",
            "--porcelain=v2",
            "-z",
        ])
    }

    /// Reads commits reachable from any ref, newest first, capped at `limit`.
    pub fn log(&self, repo: &RepoInfo, limit: usize) -> Result<Vec<Commit>, GitError> {
        self.history(
            repo,
            &LogOptions {
                max_count: limit,
                ..Default::default()
            },
        )
    }

    /// Reads commits for the given revisions/path filter.
    ///
    /// An empty `revisions` list shows all refs except the stash.
    pub fn history(&self, repo: &RepoInfo, options: &LogOptions) -> Result<Vec<Commit>, GitError> {
        self.search_history(repo, options, "")
    }

    /// Match subjects, author identities, object IDs and changed paths in the
    /// same bounded revision walk used by the history table.
    pub fn search_history(
        &self,
        repo: &RepoInfo,
        options: &LogOptions,
        query: &str,
    ) -> Result<Vec<Commit>, GitError> {
        self.history_page(repo, options, query, 0)
            .map(|(commits, _)| commits)
    }

    /// The cursor advances by scanned records, including nonmatching paths/messages.
    pub fn history_page(
        &self,
        repo: &RepoInfo,
        options: &LogOptions,
        query: &str,
        skip: usize,
    ) -> Result<(Vec<Commit>, usize), GitError> {
        self.history_page_limited(repo, options, query, skip, options.max_count)
    }

    /// Read at most max_count records but consume only through the last
    /// requested match. The returned cursor delta includes skipped records.
    pub fn history_page_limited(
        &self,
        repo: &RepoInfo,
        options: &LogOptions,
        query: &str,
        skip: usize,
        matches: usize,
    ) -> Result<(Vec<Commit>, usize), GitError> {
        if matches == 0 {
            return Ok((Vec::new(), 0));
        }
        if query.trim().is_empty() {
            let output = self
                .history_command(
                    repo,
                    options,
                    skip,
                    options.max_count.min(matches),
                    HistoryFields::Commits,
                )
                .run()?
                .into_success()?;
            let rows = parse_log(&output);
            let len = rows.len();
            return Ok((rows, len));
        }
        let mut found = Vec::new();
        let mut scanned = 0;
        self.visit_history(repo, options, query, skip, |row| {
            scanned += 1;
            if let Some(commit) = row {
                found.push(commit);
            }
            if found.len() == matches {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })?;
        Ok((found, scanned))
    }

    fn history_command(
        &self,
        repo: &RepoInfo,
        options: &LogOptions,
        skip: usize,
        limit: usize,
        fields: HistoryFields,
    ) -> crate::runner::GitCommand {
        let mut command = self
            .command(&repo.root)
            .args(["-c", "core.quotePath=false"]);
        command = command.args([
            "log",
            "--date-order",
            "--no-show-signature",
            "--decorate=full",
        ]);
        if matches!(fields, HistoryFields::WithPaths) {
            command = command.arg("--name-only");
        }
        if limit != usize::MAX {
            command = command.arg(format!("--max-count={limit}"));
        }
        let format = match fields {
            HistoryFields::Ids => "--format=%H",
            _ => LOG_FORMAT,
        };
        command = command.arg(format!("--skip={skip}")).arg(format);
        if let Some(author) = options.author.as_deref().filter(|value| !value.is_empty()) {
            command = command.arg(format!("--author={author}"));
        }
        if let Some(message) = options.grep.as_deref().filter(|value| !value.is_empty()) {
            command = command.arg("--fixed-strings");
            command = command.arg(format!("--grep={message}"));
        }
        if let Some(since) = options.since.as_deref().filter(|value| !value.is_empty()) {
            command = command.arg(format!("--since={since}"));
        }
        if let Some(until) = options.until.as_deref().filter(|value| !value.is_empty()) {
            command = command.arg(format!("--until={until}"));
        }
        command = with_revisions(command, options);
        let include_paths: Vec<&str> = options
            .paths
            .iter()
            .map(String::as_str)
            .filter(|path| !path.is_empty())
            .collect();
        let exclude_paths: Vec<String> = options
            .exclude_paths
            .iter()
            .filter(|path| !path.is_empty())
            .map(|path| format!(":(exclude){path}"))
            .collect();
        // Without the separator Git may interpret an unknown revision as a
        // same-named file. An unborn repo already succeeds with --all.
        command = command.arg("--");
        if !include_paths.is_empty() || !exclude_paths.is_empty() {
            command = command.args(include_paths);
            if options.paths.iter().all(|path| path.is_empty()) {
                command = command.arg(".");
            }
            command = command.args(exclude_paths);
        }
        command
    }

    /// Commits Git will replay for a non-merge-preserving interactive rebase.
    /// The visible graph includes unrelated refs and may be filtered or truncated.
    pub fn rebase_commits(&self, repo: &RepoInfo, first: &Commit) -> Result<Vec<Commit>, GitError> {
        if !self
            .command(&repo.root)
            .args(["merge-base", "--is-ancestor", &first.sha, "HEAD"])
            .run()?
            .success
        {
            return Err(GitError::Io(
                "Select a commit reachable from the current HEAD.".into(),
            ));
        }
        let mut cmd = self.command(&repo.root).args([
            "log",
            "--reverse",
            "--topo-order",
            "--no-merges",
            "--decorate=full",
            "--no-show-signature",
            LOG_FORMAT,
            "HEAD",
        ]);
        if let Some(parent) = first.parents.first() {
            cmd = cmd.arg(format!("^{parent}"));
        }
        let output = cmd.arg("--").run()?.into_success()?;
        Ok(parse_log(&output))
    }

    /// Lists commits touching `path`, with rename following and optional revision.
    pub fn file_history(
        &self,
        repo: &RepoInfo,
        path: &str,
        revision: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Commit>, GitError> {
        self.file_history_page(repo, path, revision, 0..limit)
    }

    pub fn file_history_page(
        &self,
        repo: &RepoInfo,
        path: &str,
        revision: Option<&str>,
        page: std::ops::Range<usize>,
    ) -> Result<Vec<Commit>, GitError> {
        let limit = page.len();
        if path.trim().is_empty() {
            return Err(GitError::Io("path is empty".to_owned()));
        }
        let mut command = self.command(&repo.root);
        command = command.args([
            "--literal-pathspecs",
            "log",
            "--follow",
            "--date-order",
            "--no-show-signature",
            "--decorate=full",
        ]);
        command = command.arg(format!("--skip={}", page.start));
        command = command.arg(format!("--max-count={limit}"));
        command = command.arg(LOG_FORMAT);
        if let Some(revision) = revision.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.arg(revision);
        }
        let output = command.arg("--").arg(path).run()?;
        if !output.success {
            let stderr = output.stderr.trim();
            if stderr.contains("does not have any commits yet")
                || stderr.contains("unknown revision")
                || stderr.contains("does not exist")
            {
                return Ok(Vec::new());
            }
            return Err(output.failure());
        }
        Ok(parse_log(&output.stdout))
    }

    /// Pin a comparison to one object, peeling annotated tags.
    pub fn resolve_revision(&self, repo: &RepoInfo, rev: &str) -> Result<String, GitError> {
        let output = self
            .command(&repo.root)
            .args([
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{rev}^{{}}"),
            ])
            .run()?
            .into_success()?;
        let oid = output.trim();
        if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(GitError::TargetChanged);
        }
        Ok(oid.to_owned())
    }

    /// Lists files changed between two revisions.
    pub fn compare_revisions(
        &self,
        repo: &RepoInfo,
        base: &str,
        head: &str,
    ) -> Result<Vec<Change>, GitError> {
        let base = base.trim();
        let head = head.trim();
        if base.is_empty() || head.is_empty() {
            return Err(GitError::Io("compare revisions are incomplete".to_owned()));
        }
        let output = self
            .command(&repo.root)
            .args([
                "diff",
                "--name-status",
                "-z",
                "--find-renames",
                "--end-of-options",
            ])
            .arg(base)
            .arg(head)
            .arg("--")
            .run_bytes()?
            .into_success()?;
        Ok(parse_name_status(&path_output(output)?))
    }

    /// Lists commits that changed lines `start..=end` of `path` via `git log -L`.
    pub fn line_history(
        &self,
        repo: &RepoInfo,
        path: &str,
        start: usize,
        end: usize,
        revision: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Commit>, GitError> {
        self.line_history_page(repo, path, start, end, revision, 0..limit)
    }

    pub fn line_history_page(
        &self,
        repo: &RepoInfo,
        path: &str,
        start: usize,
        end: usize,
        revision: Option<&str>,
        page: std::ops::Range<usize>,
    ) -> Result<Vec<Commit>, GitError> {
        let limit = page.len();
        if path.trim().is_empty() {
            return Err(GitError::Io("path is empty".to_owned()));
        }
        if start == 0 || end < start {
            return Err(GitError::Io(
                "invalid line range for line history".to_owned(),
            ));
        }
        let mut command = self.command(&repo.root);
        command = command.args([
            "log",
            "--date-order",
            "--no-show-signature",
            "--decorate=full",
            "--no-patch",
        ]);
        command = command.arg(format!("--skip={}", page.start));
        command = command.arg(format!("--max-count={limit}"));
        command = command.arg(LOG_FORMAT);
        command = command.arg("-L").arg(format!("{start},{end}:{path}"));
        if let Some(revision) = revision.map(str::trim).filter(|value| !value.is_empty()) {
            command = command.arg(revision);
        }
        let output = command.run()?;
        if !output.success {
            let stderr = output.stderr.trim();
            if stderr.contains("does not have any commits yet")
                || stderr.contains("unknown revision")
                || stderr.contains("does not exist")
                || stderr.contains("no such path")
            {
                return Ok(Vec::new());
            }
            return Err(output.failure());
        }
        Ok(parse_log(&output.stdout))
    }

    /// Lists tracked paths in a commit, including files untouched by that commit.
    pub fn commit_paths(&self, repo: &RepoInfo, sha: &str) -> Result<Vec<String>, GitError> {
        if sha.is_empty() || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(GitError::Io("expected a commit ID".into()));
        }
        let output = self
            .command(&repo.root)
            .args(["ls-tree", "-r", "-z", "--name-only", sha, "--"])
            .run_bytes()?
            .into_success()?;
        Ok(path_output(output)?
            .split_terminator('\0')
            .map(str::to_owned)
            .collect())
    }

    pub fn revision_stats(
        &self,
        repo: &RepoInfo,
        base: &str,
        head: &str,
    ) -> Result<FileStats, GitError> {
        self.line_stats(
            repo,
            &[
                "--find-renames",
                "--end-of-options",
                base.trim(),
                head.trim(),
            ],
        )
    }

    pub fn local_stats(&self, repo: &RepoInfo, staged: bool) -> Result<FileStats, GitError> {
        self.line_stats(repo, if staged { &["--cached"] } else { &[] })
    }

    fn line_stats(&self, repo: &RepoInfo, args: &[&str]) -> Result<FileStats, GitError> {
        let output = self
            .command(&repo.root)
            .args(["diff", "--numstat", "-z", "--no-ext-diff"])
            .args(args.iter().copied())
            .arg("--")
            .run_bytes()?
            .into_success()?;
        Ok(parse_numstat(&path_output(output)?))
    }

    /// Reads the full message and changed files of one commit.
    pub fn commit_detail(&self, repo: &RepoInfo, sha: &str) -> Result<CommitDetail, GitError> {
        let metadata = self
            .command(&repo.root)
            .args([
                "show",
                "--no-show-signature",
                "--format=%P%x00%B",
                "-s",
                sha,
            ])
            .run()?
            .into_success()?;
        let (parents, message) = metadata
            .split_once('\0')
            .ok_or_else(|| GitError::Io("invalid commit metadata".into()))?;
        let parent = parents.split_whitespace().next();
        let read = |format: &str| -> Result<String, GitError> {
            let mut cmd = self.command(&repo.root);
            cmd = if let Some(base) = parent {
                cmd.args([
                    "diff",
                    format,
                    "-z",
                    "--no-ext-diff",
                    "--find-renames",
                    base,
                    sha,
                    "--",
                ])
            } else {
                cmd.args([
                    "diff-tree",
                    "--root",
                    "--no-commit-id",
                    "-r",
                    format,
                    "-z",
                    "--no-ext-diff",
                    sha,
                    "--",
                ])
            };
            path_output(cmd.run_bytes()?.into_success()?)
        };
        let changed = read("--name-status")?;
        let file_stats = parse_numstat(&read("--numstat")?);
        let (additions, deletions) = file_stats
            .values()
            .fold((0, 0), |(a, d), (added, deleted)| (a + added, d + deleted));
        Ok(CommitDetail {
            file_stats,
            message: message.trim_end().to_owned(),
            additions,
            deletions,
            files: parse_name_status(&changed),
        })
    }
}

/// Options for [`Git::history`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogOptions {
    /// Full refs, branch/tag names, or SHAs. Empty means `--all`.
    pub revisions: Vec<String>,
    pub max_count: usize,
    pub paths: Vec<String>,
    pub author: Option<String>,
    pub grep: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub exclude_paths: Vec<String>,
}

enum HistoryFields {
    Commits,
    WithPaths,
    Ids,
}

fn with_revisions(
    command: crate::runner::GitCommand,
    options: &LogOptions,
) -> crate::runner::GitCommand {
    if options.revisions.is_empty() {
        command.args(["--exclude=refs/stash", "--all"])
    } else {
        command
            .arg("--end-of-options")
            .args(options.revisions.iter())
    }
}

const LOG_FORMAT: &str =
    "--format=%H%x00%P%x00%D%x00%aN%x00%aE%x00%at%x00%cN%x00%cE%x00%ct%x00%s%x00%ci";

// In -z mode renames have an empty path followed by two separate fields.
// Consume both paths even for binary files so the next record stays aligned.
fn parse_numstat(output: &str) -> FileStats {
    let mut stats = FileStats::new();
    let mut records = output.split_terminator('\0');
    while let Some(record) = records.next() {
        let mut fields = record.splitn(3, '\t');
        let (Some(plus), Some(minus), Some(path)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            let (Some(_old), Some(new)) = (records.next(), records.next()) else {
                break;
            };
            new
        } else {
            path
        };
        if let (Ok(a), Ok(d)) = (plus.parse(), minus.parse()) {
            stats.insert(path.to_owned(), (a, d));
        }
    }
    stats
}

/// Parses `git diff --name-status -z` output into changed files.
pub fn parse_name_status(input: &str) -> Vec<Change> {
    let tokens: Vec<&str> = input.split('\0').collect();
    let mut files = Vec::new();
    let mut index = 0usize;
    while index < tokens.len() {
        let status = tokens[index];
        if status.is_empty() {
            index += 1;
            continue;
        }
        let Some(first) = status.chars().next() else {
            index += 1;
            continue;
        };
        match first {
            'M' | 'A' | 'D' | 'T' => {
                let Some(path) = tokens.get(index + 1) else {
                    break;
                };
                if path.is_empty() {
                    index += 2;
                    continue;
                }
                files.push(Change {
                    index: ChangeState::from_porcelain_char(first),
                    worktree: ChangeState::None,
                    path: (*path).to_owned(),
                    original_path: None,
                    conflict: ConflictReason::None,
                });
                index += 2;
            }
            'R' | 'C' => {
                let (Some(original), Some(path)) = (tokens.get(index + 1), tokens.get(index + 2))
                else {
                    break;
                };
                files.push(Change {
                    index: ChangeState::from_porcelain_char(first),
                    worktree: ChangeState::None,
                    path: (*path).to_owned(),
                    original_path: Some((*original).to_owned()),
                    conflict: ConflictReason::None,
                });
                index += 3;
            }
            _ => {
                index += 1;
            }
        }
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    files
}

fn parse_changes(bytes: &[u8]) -> Result<Vec<Change>, GitError> {
    let status = std::str::from_utf8(bytes).map_err(|_| {
        GitError::Io(
            "Working copy contains a non-UTF-8 path. Cannot safely identify the files.".into(),
        )
    })?;
    Ok(parse_status(status))
}

// Only the initial header section is metadata. A rename's source is a
// separate token and may itself be named "# branch.head ...".
fn checkout_matches(bytes: &[u8], branch: &str, head: &str) -> bool {
    let mut name = None;
    let mut oid = None;
    for header in bytes
        .split(|&c| c == 0)
        .take_while(|r| r.starts_with(b"# "))
    {
        if let Some(value) = header.strip_prefix(b"# branch.oid ")
            && oid.replace(value).is_some()
        {
            return false;
        }
        if let Some(value) = header.strip_prefix(b"# branch.head ")
            && name.replace(value).is_some()
        {
            return false;
        }
    }
    name == Some(branch.as_bytes()) && oid == Some(head.as_bytes())
}

/// Parses NUL-terminated `git status --porcelain=v2 -z` output.
pub fn parse_status(input: &str) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut tokens = input.split('\0');
    while let Some(token) = tokens.next() {
        if token.is_empty() {
            continue;
        }
        match token.as_bytes()[0] {
            b'?' => {
                if let Some(path) = token.strip_prefix("? ") {
                    changes.push(Change {
                        index: ChangeState::None,
                        worktree: ChangeState::Untracked,
                        path: path.to_owned(),
                        original_path: None,
                        conflict: ConflictReason::None,
                    });
                }
            }
            b'1' => {
                let fields: Vec<&str> = token.splitn(9, ' ').collect();
                if fields.len() != 9 {
                    continue;
                }
                let (index, worktree) = parse_xy(fields[1]);
                if index == ChangeState::None && worktree == ChangeState::None {
                    continue;
                }
                changes.push(Change {
                    index,
                    worktree,
                    path: fields[8].to_owned(),
                    original_path: None,
                    conflict: ConflictReason::None,
                });
            }
            b'2' => {
                let fields: Vec<&str> = token.splitn(10, ' ').collect();
                if !matches!(fields.len(), 10 | 11) {
                    continue;
                }
                let (index, worktree) = parse_xy(fields[1]);
                let original_path = tokens.next().map(str::to_owned);
                changes.push(Change {
                    index,
                    worktree,
                    path: fields[9].to_owned(),
                    original_path,
                    conflict: ConflictReason::None,
                });
            }
            b'u' => {
                let fields: Vec<&str> = token.splitn(11, ' ').collect();
                if fields.len() != 11 {
                    continue;
                }
                changes.push(Change {
                    index: ChangeState::None,
                    worktree: ChangeState::Conflicted,
                    path: fields[10].to_owned(),
                    original_path: None,
                    conflict: ConflictReason::from_unmerged_status(fields[1]),
                });
            }
            _ => {}
        }
    }
    changes
}

fn parse_xy(xy: &str) -> (ChangeState, ChangeState) {
    let mut chars = xy.chars();
    let index = chars
        .next()
        .map(ChangeState::from_porcelain_char)
        .unwrap_or_default();
    let worktree = chars
        .next()
        .map(ChangeState::from_porcelain_char)
        .unwrap_or_default();
    (index, worktree)
}

/// Parses the NUL-separated lines produced by [`Git::history`]/[`Git::log`].
pub fn parse_log(input: &str) -> Vec<Commit> {
    let mut commits = Vec::new();
    for line in input.lines() {
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\0').collect();
        if !matches!(fields.len(), 10 | 11) {
            continue;
        }
        commits.push(Commit {
            sha: fields[0].to_owned(),
            parents: fields[1].split_whitespace().map(str::to_owned).collect(),
            refs: gitrill_model::commit::parse_decorations(fields[2]),
            author: gitrill_model::Signature {
                name: fields[3].to_owned(),
                email: fields[4].to_owned(),
            },
            author_time: fields[5].parse().unwrap_or(0),
            committer: gitrill_model::Signature {
                name: fields[6].to_owned(),
                email: fields[7].to_owned(),
            },
            committer_time: fields[8].parse().unwrap_or(0),
            subject: fields[9].to_owned(),
            commit_date: fields.get(10).copied().unwrap_or_default().to_owned(),
        });
    }
    commits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkout_headers_never_use_rename_operands_as_metadata() {
        let ok = b"# branch.head main\0# branch.oid abc\0# branch.ab +2 -1\x002 rename\0# branch.head wrong\0";
        assert!(checkout_matches(ok, "main", "abc"));
        assert!(!checkout_matches(ok, "wrong", "abc"));
        assert!(!checkout_matches(
            b"# branch.oid abc\x002 rename\0# branch.head main\0",
            "main",
            "abc"
        ));
        assert!(!checkout_matches(
            b"# branch.oid abc\0# branch.head main\0# branch.head main\0",
            "main",
            "abc"
        ));
    }

    #[test]
    fn clone_options_keep_the_source_and_destination_separate() {
        let parsed =
            CloneOptions::parse("--depth=1 --shallow-since '2 weeks ago' --no-tags", true).unwrap();
        assert_eq!(
            parsed.args,
            [
                "--depth",
                "1",
                "--shallow-since",
                "2 weeks ago",
                "--no-tags",
                "--recurse-submodules"
            ]
        );
        assert!(CloneOptions::parse("", false).unwrap().args.is_empty());
        for invalid in [
            "--depth",
            "--depth --no-tags",
            "--",
            "some/path",
            "--filter 'oops",
            "--separate-git-dir=outside",
            "--config=x=y",
        ] {
            assert!(CloneOptions::parse(invalid, false).is_err());
        }
    }

    #[test]
    fn numstat_preserves_destination_paths_and_skips_binary_renames() {
        let stats = parse_numstat("-\t-\t\0old\0new\x003\t2\t\0src/a\0src/b\tc\x001\t0\t文\n件\0");
        assert_eq!(stats.len(), 2);
        assert_eq!(stats["src/b\tc"], (3, 2));
        assert_eq!(stats["文\n件"], (1, 0));
    }

    #[test]
    fn parses_name_status_with_rename_and_simple_changes() {
        let files =
            parse_name_status("M\0src/a.rs\0A\0src/b.rs\0R100\0old.rs\0new.rs\0D\0gone.rs\0");
        assert_eq!(files.len(), 4);
        assert_eq!(files[0].path, "gone.rs");
        assert_eq!(files[0].index, ChangeState::Deleted);
        assert_eq!(files[1].path, "new.rs");
        assert_eq!(files[1].index, ChangeState::Renamed);
        assert_eq!(files[1].original_path.as_deref(), Some("old.rs"));
        assert_eq!(files[2].path, "src/a.rs");
        assert_eq!(files[2].index, ChangeState::Modified);
        assert_eq!(files[3].path, "src/b.rs");
        assert_eq!(files[3].index, ChangeState::Added);
    }

    #[test]
    fn parses_porcelain_v2_records() {
        let input = concat!(
            "1 .M N... 100644 100644 100644 abc abc src/main.rs\0",
            "1 A. N... 000000 100644 100644 000 abc docs/new file.md\0",
            "2 R. N... 100644 100644 100644 abc abc R100 new.rs\0old.rs\0",
            "? untracked.txt\0",
            "u UU N... 100644 100644 100644 100644 a b c conflict.rs\0",
            "! ignored.txt\0"
        );
        let changes = parse_status(input);
        assert_eq!(changes.len(), 5);

        assert_eq!(changes[0].worktree, ChangeState::Modified);
        assert_eq!(changes[0].path, "src/main.rs");

        assert_eq!(changes[1].index, ChangeState::Added);
        assert_eq!(changes[1].path, "docs/new file.md");

        assert_eq!(changes[2].index, ChangeState::Renamed);
        assert_eq!(changes[2].path, "new.rs");
        assert_eq!(changes[2].original_path.as_deref(), Some("old.rs"));

        assert_eq!(changes[3].worktree, ChangeState::Untracked);

        assert!(changes[4].is_conflicted());
        assert_eq!(changes[4].conflict, ConflictReason::BothModified);
        assert_eq!(changes[4].path, "conflict.rs");
    }

    #[test]
    fn parses_log_records() {
        let input = "aaaa\x00bbbb cccc\x00HEAD -> refs/heads/main, tag: refs/tags/v1\x00Alice\x00a@example.com\x001700000000\x00Bob\x00b@example.com\x001700000001\x00Initial commit";
        let commits = parse_log(input);
        assert_eq!(commits.len(), 1);
        let commit = &commits[0];
        assert_eq!(commit.sha, "aaaa");
        assert_eq!(commit.parents, ["bbbb", "cccc"]);
        assert_eq!(commit.author.name, "Alice");
        assert_eq!(commit.author_time, 1_700_000_000);
        assert_eq!(commit.subject, "Initial commit");
        assert_eq!(commit.refs.len(), 2);
    }
}
