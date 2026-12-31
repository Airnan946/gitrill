//! Dedicated history searches and their intersection with the active filter.
use super::*;

impl Git {
    /// Searches commits by SHA, author, message, path or changed content.
    pub fn search_commits(
        &self,
        repo: &RepoInfo,
        query: &str,
        method: CommitSearchMethod,
        only_current_branch: bool,
        limit: usize,
    ) -> Result<Vec<Commit>, GitError> {
        self.search_commits_page(repo, query, method, only_current_branch, 0..limit)
    }

    pub fn search_commits_page(
        &self,
        repo: &RepoInfo,
        query: &str,
        method: CommitSearchMethod,
        only_current_branch: bool,
        page: std::ops::Range<usize>,
    ) -> Result<Vec<Commit>, GitError> {
        let mut scope = LogOptions::default();
        if only_current_branch {
            scope.revisions.push("HEAD".to_owned());
        }
        self.search_commits_page_in(repo, query, method, &scope, page)
    }

    /// Apply dedicated search to a history selection. The page is an offset
    /// into the intersection, not into the unfiltered revision walk.
    pub fn search_commits_page_in(
        &self,
        repo: &RepoInfo,
        query: &str,
        method: CommitSearchMethod,
        scope: &LogOptions,
        page: std::ops::Range<usize>,
    ) -> Result<Vec<Commit>, GitError> {
        let query = query.trim();
        if query.is_empty() || page.is_empty() {
            return Ok(Vec::new());
        }
        let advanced = scope.author.is_some()
            || scope.grep.is_some()
            || scope.since.is_some()
            || scope.until.is_some()
            || !scope.paths.is_empty()
            || !scope.exclude_paths.is_empty();
        if method == CommitSearchMethod::BySha {
            if page.start != 0 {
                return Ok(Vec::new());
            }
            let Some(sha) = self.unique_commit_id(repo, query)? else {
                return Ok(Vec::new());
            };
            if advanced || !scope.revisions.is_empty() {
                let mut found = false;
                self.history_command(repo, scope, 0, usize::MAX, HistoryFields::Ids)
                    .visit_lines(|id| {
                        if id == sha {
                            found = true;
                            ControlFlow::Break(())
                        } else {
                            ControlFlow::Continue(())
                        }
                    })?
                    .into_success()?;
                if !found {
                    return Ok(Vec::new());
                }
            }
            let output = self
                .command(&repo.root)
                .args([
                    "show",
                    "-s",
                    "--no-show-signature",
                    "--decorate=full",
                    LOG_FORMAT,
                    &sha,
                    "--",
                ])
                .run()?
                .into_success()?;
            return Ok(parse_log(&output));
        }

        let mut command = self.command(&repo.root).args([
            "log",
            "--no-show-signature",
            "--decorate=full",
            LOG_FORMAT,
        ]);
        if advanced {
            command = command.args(["--no-walk=unsorted", "--stdin"]);
        } else {
            command = command
                .arg("--date-order")
                .arg(format!("--skip={}", page.start))
                .arg(format!("--max-count={}", page.len()));
        }
        match method {
            CommitSearchMethod::ByAuthor => {
                command = command.args(["-i", &format!("--author={query}")]);
            }
            CommitSearchMethod::ByMessage => {
                for word in query.split_whitespace() {
                    command = command.arg(format!("--grep={word}"));
                }
                command = command.args(["--all-match", "-i"]);
            }
            CommitSearchMethod::ByContent => command = command.arg(format!("-G{query}")),
            CommitSearchMethod::ByPath => {}
            CommitSearchMethod::BySha => unreachable!(),
        }
        if !advanced {
            command = if scope.revisions.is_empty() {
                command.args(["--branches", "--remotes"])
            } else {
                with_revisions(command, scope)
            };
        }
        let path = (method == CommitSearchMethod::ByPath).then_some(query);
        if advanced {
            return self.search_filtered_ids(repo, scope, command, path, page);
        }
        Ok(parse_log(
            &command.arg("--").args(path).run()?.into_success()?,
        ))
    }

    /// Feed bounded batches of the original filter's results to a second log.
    /// Combining flags directly would OR author/path criteria or change regex
    /// and case rules for the original message filter.
    fn search_filtered_ids(
        &self,
        repo: &RepoInfo,
        scope: &LogOptions,
        command: crate::runner::GitCommand,
        path: Option<&str>,
        page: std::ops::Range<usize>,
    ) -> Result<Vec<Commit>, GitError> {
        let mut rows = Vec::new();
        let mut skip = page.start;
        let mut batch = Vec::new();
        let mut failure = None;
        let mut saw_ids = false;
        let mut filter = |ids: Vec<u8>| -> Result<bool, GitError> {
            let mut cmd = command.clone();
            if ids.is_empty() {
                // Compile the regex even for an empty scope. Empty stdin
                // otherwise defaults to HEAD and leaks an unrelated commit.
                cmd = cmd.arg("--max-count=0");
            }
            let output = cmd.arg("--").args(path).input(ids).run()?.into_success()?;
            for commit in parse_log(&output) {
                if skip > 0 {
                    skip -= 1;
                } else {
                    rows.push(commit);
                    if rows.len() == page.len() {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        };
        self.history_command(repo, scope, 0, usize::MAX, HistoryFields::Ids)
            .visit_lines(|id| {
                if !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                    failure = Some(GitError::Io("Invalid history object ID".into()));
                    return ControlFlow::Break(());
                }
                saw_ids = true;
                batch.extend_from_slice(id.as_bytes());
                batch.push(b'\n');
                if batch.len() >= 64 * 1024 {
                    match filter(std::mem::take(&mut batch)) {
                        Ok(true) => return ControlFlow::Break(()),
                        Err(err) => {
                            failure = Some(err);
                            return ControlFlow::Break(());
                        }
                        Ok(false) => {}
                    }
                }
                ControlFlow::Continue(())
            })?
            .into_success()?;
        if let Some(err) = failure {
            return Err(err);
        }
        if !batch.is_empty() || !saw_ids {
            filter(batch)?;
        }
        Ok(rows)
    }

    fn unique_commit_id(&self, repo: &RepoInfo, query: &str) -> Result<Option<String>, GitError> {
        if !(4..=64).contains(&query.len()) || !query.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(None);
        }
        // Resolve only an object prefix, never a hex-named branch or a tag
        // peeled to its target. The available ID width belongs to the repo.
        let query = query.to_ascii_lowercase();
        let candidates = self
            .command(&repo.root)
            .args(["rev-parse", &format!("--disambiguate={query}")])
            .run()?
            .into_success()?;
        let mut ids = candidates.lines();
        let Some(id) = ids.next() else {
            return Ok(None);
        };
        if ids.next().is_some() || !id.starts_with(&query) {
            return Ok(None);
        }
        let kind = self
            .command(&repo.root)
            .args(["cat-file", "-t", id])
            .run()?
            .into_success()?;
        Ok((kind.trim() == "commit").then(|| id.to_owned()))
    }
}
