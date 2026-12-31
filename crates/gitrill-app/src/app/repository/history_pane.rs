use super::*;

pub(super) struct HistoryPane {
    pub(super) jump: Option<usize>,
    pub(super) inspector: inspector::Inspector,
    pub(super) revisions: revisions::Revisions,
    pub(super) search_query: String,
    pub(super) search_method: Option<CommitSearchMethod>,
    pub(super) search: chrome::Search,
    pub(super) tag_create_target: Option<String>,
    pub(super) commit_checkout: Option<String>,
    pub(super) copy_short_sha: Option<String>,
    pub(super) reset_target: Option<String>,
    pub(super) new_selected: Option<usize>,
    pub(super) next_page: bool,
    pub(super) cancel_detail: bool,
    pub(super) retry_detail: bool,
    pub(super) trace: Option<usize>,
    pub(super) copy_subject: Option<String>,
    pub(super) search_author: Option<String>,
    pub(super) compare_pair: Option<(String, String)>,
    pub(super) open_file: Option<inspector::OpenFile>,
}

impl HistoryPane {
    pub(super) fn take(repo: &mut OpenRepo) -> Self {
        Self {
            jump: repo.pending_history_row.take(),
            inspector: std::mem::take(&mut repo.inspector),
            revisions: std::mem::take(&mut repo.revisions),
            search_query: std::mem::take(&mut repo.search_query),
            search_method: repo.search_method,
            search: chrome::Search::default(),
            tag_create_target: None,
            commit_checkout: None,
            copy_short_sha: None,
            reset_target: None,
            new_selected: None,
            next_page: false,
            cancel_detail: false,
            retry_detail: false,
            trace: None,
            copy_subject: None,
            search_author: None,
            compare_pair: None,
            open_file: None,
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        repo: &OpenRepo,
        controls: &mut Controls,
        cx: HistoryContext<'_>,
    ) {
        let theme = ui.theme();
        let commits = repo.commits();
        let graph_rows = repo.graph();
        let selected_commit = repo.selected_commit;
        let selected_commit_data = selected_commit.and_then(|selected| commits.get(selected));
        let bare = repo.snapshot.info.bare;
        let HistoryContext {
            focus_search,
            waker,
            defaults,
            detail_height,
            customize,
            shortcuts,
        } = cx;
        if matches!(controls.mode, RepoMode::Compare | RepoMode::Stashes) {
            self.open_file = self.revisions.show(
                ui,
                repo,
                controls.mode,
                &mut controls.events,
                &mut controls.single_column,
                &mut controls.wrap,
                defaults,
            );
        } else if controls.mode == RepoMode::History && commits.is_empty() {
            self.search = chrome::search(
                ui,
                repo,
                &mut self.search_query,
                &mut self.search_method,
                focus_search,
                &mut controls.events,
            );
            ui.separator();
            ui.column()
                .fill()
                .justify_center()
                .items_center()
                .gap(10)
                .children(|ui| {
                    if repo.view.loading {
                        ui.spinner();
                    } else if matches!(repo.view.source, ViewSource::All) {
                        ui.icon(I::FileGit)
                            .size(28)
                            .text_color(theme.muted_foreground);
                        ui.heading(t!("repo-empty"));
                        if !bare
                            && ui
                                .button(t!("repo-mode-working"))
                                .icon(I::FileDiff)
                                .aria_label(t!("nav-changes"))
                                .ghost()
                                .clicked()
                        {
                            controls.mode = RepoMode::WorkingCopy;
                        }
                    } else {
                        ui.icon(I::Search)
                            .size(28)
                            .text_color(theme.muted_foreground);
                        if repo.view.error.is_some() {
                            ui.heading(t!("repo-search-failed"));
                            self.next_page |= ui.button(t!("diff-retry")).clicked();
                        } else {
                            ui.heading(t!("repo-no-matches"));
                            if let Some(method) = self.search_method {
                                ui.text(t!(chrome::search_label(method))).muted();
                            }
                        }
                        if ui.button(t!("history-filter-reset")).ghost().clicked() {
                            self.search.clear = true;
                        }
                    }
                });
        } else if controls.mode == RepoMode::History {
            ui.resizable(detail_height)
                .vertical()
                .size_second()
                .min(130)
                .max(560)
                .min_rest(180)
                .first(|ui| {
                    // Center: self.search + commit history.
                    ui.column().fill().bg(theme.surface).children(|ui| {
                        let width = ui.available_width();
                        self.search = chrome::search(
                            ui,
                            repo,
                            &mut self.search_query,
                            &mut self.search_method,
                            focus_search,
                            &mut controls.events,
                        );

                        {
                            if !self.search.focused
                                && !ui.is_dialog_open("command-palette")
                                && shortcuts
                            {
                                let cursor = selected_commit.unwrap_or_default();
                                let next = if ui.shortcut_pressed(Shortcut::new(Key::Up)) {
                                    cursor.checked_sub(1)
                                } else if ui.shortcut_pressed(Shortcut::new(Key::Down)) {
                                    Some(cursor + 1)
                                } else {
                                    None
                                };
                                if let Some(next) = next.filter(|n| *n < commits.len()) {
                                    self.new_selected = Some(next);
                                    self.jump = Some(next);
                                }
                            }
                            history::header(ui, width);
                            let more = if matches!(repo.view.source, ViewSource::All) {
                                repo.history_more
                            } else {
                                repo.view.more
                            };
                            let list = ui
                                .list(commits.len() + 1)
                                .row_height(history::ROW_HEIGHT)
                                .fill()
                                .row_key(|i| {
                                    commits.get(i).map_or("history-footer", |c| c.sha.as_str())
                                })
                                .show(|ui, commit_index| {
                                    if commit_index == commits.len() {
                                        ui.row().fill().items_center().justify_center().children(
                                            |ui| {
                                                if repo.view.error.is_some() {
                                                    self.next_page |= ui
                                                        .button(t!("diff-retry"))
                                                        .small()
                                                        .clicked();
                                                } else if more || repo.view.loading {
                                                    ui.spinner();
                                                    self.next_page |= !repo.view.loading;
                                                } else {
                                                    ui.text(if commits.is_empty() {
                                                        t!("repo-list-empty")
                                                    } else {
                                                        t!("history-end")
                                                    })
                                                    .muted()
                                                    .text_sm();
                                                }
                                            },
                                        );
                                        return;
                                    }
                                    let commit = &commits[commit_index];
                                    if history::row(
                                        ui,
                                        commit,
                                        &graph_rows[commit_index],
                                        width,
                                        selected_commit == Some(commit_index),
                                        repo.view.trace,
                                        &mut self.trace,
                                        customize
                                            .picture(&commit.author.email, &commit.author.name),
                                    ) {
                                        if (ui.input().command || ui.input().shift)
                                            && let Some(base) = selected_commit_data
                                            && base.sha != commit.sha
                                        {
                                            self.compare_pair =
                                                Some((base.sha.clone(), commit.sha.clone()));
                                        } else {
                                            self.new_selected = Some(commit_index);
                                        }
                                    }
                                });
                            if let Some(row) = self.jump.take() {
                                ui.scroll_to_row(&list, row);
                            }
                            ui.context_menu(&list).children(|ui| {
                                // The bottom-right toast stack can cover the last actions
                                // of a tall commit menu on compact windows.
                                ui.set_toast_position(cpui::ToastPosition::TopLeft);
                                let has_commit = selected_commit_data.is_some();
                                if let Some(commit) = selected_commit_data {
                                    let pinned =
                                        self.revisions.anchor.as_deref() == Some(&commit.sha);
                                    if let Some(base) = &self.revisions.anchor
                                        && !pinned
                                        && ui
                                            .menu_item(format!(
                                                "{} {}",
                                                t!("compare-with"),
                                                &base[..8]
                                            ))
                                            .icon(I::GitCompare)
                                            .clicked()
                                    {
                                        self.compare_pair =
                                            Some((base.clone(), commit.sha.clone()));
                                    }
                                    if ui
                                        .menu_item(if pinned {
                                            t!("compare-unpin")
                                        } else {
                                            t!("compare-pin")
                                        })
                                        .icon(I::Pin)
                                        .clicked()
                                    {
                                        self.revisions.anchor =
                                            (!pinned).then(|| commit.sha.clone());
                                    }
                                    ui.menu_separator();
                                }
                                if ui
                                    .menu_item(t!("commit-copy-sha"))
                                    .icon(I::Copy)
                                    .disabled(!has_commit)
                                    .clicked()
                                    && let Some(commit) = selected_commit_data
                                {
                                    controls.events.copy_sha = Some(commit.sha.clone());
                                }
                                if ui
                                    .menu_item(t!("commit-copy-short-sha"))
                                    .icon(I::Copy)
                                    .disabled(!has_commit)
                                    .clicked()
                                    && let Some(commit) = selected_commit_data
                                {
                                    self.copy_short_sha = Some(commit.short_sha().to_owned());
                                }
                                if ui
                                    .menu_item(t!("commit-copy-subject"))
                                    .icon(I::Copy)
                                    .disabled(!has_commit)
                                    .clicked()
                                    && let Some(commit) = selected_commit_data
                                {
                                    self.copy_subject = Some(commit.subject.clone());
                                }
                                ui.menu_separator();
                                if ui
                                    .menu_item(t!("commit-search-author"))
                                    .icon(I::User)
                                    .disabled(!has_commit)
                                    .clicked()
                                    && let Some(commit) = selected_commit_data
                                {
                                    self.search_author = Some(commit.author.name.clone());
                                }
                                ui.menu_separator();
                                if ui
                                    .menu_item(t!("commit-checkout"))
                                    .icon(I::Locate)
                                    .disabled(!has_commit)
                                    .clicked()
                                    && let Some(commit) = selected_commit_data
                                {
                                    self.commit_checkout = Some(commit.sha.clone());
                                }
                                if ui
                                    .menu_item(t!("commit-create-branch"))
                                    .icon(I::GitBranch)
                                    .disabled(!has_commit)
                                    .clicked()
                                    && let Some(commit) = selected_commit_data
                                {
                                    controls.events.branch_create_start = Some(commit.sha.clone());
                                    controls.events.open_branch_create = true;
                                }
                                if ui
                                    .menu_item(t!("commit-create-tag"))
                                    .icon(I::Tag)
                                    .disabled(!has_commit)
                                    .clicked()
                                    && let Some(commit) = selected_commit_data
                                {
                                    self.tag_create_target = Some(commit.sha.clone());
                                    controls.events.open_tag_create = true;
                                }
                                ui.menu_separator();
                                if let Some(commit) = selected_commit_data
                                    && repo
                                        .snapshot
                                        .branches
                                        .iter()
                                        .any(|b| b.is_current && b.head == commit.sha)
                                    && ui
                                        .menu_item(t!("edit-subject"))
                                        .icon(I::Edit)
                                        .disabled(bare || repo.snapshot.operation.is_active())
                                        .clicked()
                                {
                                    controls.commit_op = Some((commit.sha.clone(), CommitOp::Edit));
                                }
                                let replay = selected_commit_data
                                    .map(|commit| replay_status(ui, repo, commit, defaults, waker));
                                // Keep both descriptions in the layout while the parent
                                // check completes. Otherwise Reset moves under the pointer.
                                for (kind, icon) in [
                                    (ReplayKind::CherryPick, I::GitCommit),
                                    (ReplayKind::Revert, I::Undo),
                                ] {
                                    let (label, hint, _) = replay_labels(kind);
                                    if ui
                                        .menu_item(t!(label))
                                        .icon(icon)
                                        .description(t!(match replay {
                                            Some(ReplayStatus::Merge) => "commit-mainline-required",
                                            Some(ReplayStatus::Blocked(key)) => key,
                                            _ => hint,
                                        }))
                                        .disabled(
                                            bare || repo.working.mutating
                                                || repo.snapshot.operation.is_active()
                                                || !matches!(
                                                    replay,
                                                    Some(ReplayStatus::Ready | ReplayStatus::Merge)
                                                ),
                                        )
                                        .clicked()
                                        && let Some(commit) = selected_commit_data
                                    {
                                        if matches!(replay, Some(ReplayStatus::Merge)) {
                                            controls.mainline = Some((
                                                commit.sha.clone(),
                                                commit.subject.clone(),
                                                kind,
                                            ));
                                        } else {
                                            controls.commit_op =
                                                Some((commit.sha.clone(), CommitOp::Replay(kind)));
                                        }
                                    }
                                }
                                ui.menu_separator();
                                if ui
                                    .menu_item(t!("commit-reset"))
                                    .icon(I::RotateCcw)
                                    .disabled(!has_commit)
                                    .clicked()
                                    && let Some(commit) = selected_commit_data
                                {
                                    self.reset_target = Some(commit.sha.clone());
                                }
                            });
                        }
                    });
                })
                .second(|ui| {
                    let result = self.inspector.show(
                        ui,
                        repo,
                        waker,
                        defaults,
                        &mut controls.single_column,
                        &mut controls.wrap,
                    );
                    if let Some(n) = result.parent {
                        self.new_selected = Some(n);
                        self.jump = Some(n);
                    }
                    if result.copy {
                        controls.events.copy_sha = selected_commit_data.map(|c| c.sha.clone());
                    }
                    self.cancel_detail = result.cancel;
                    self.retry_detail = result.retry;
                    self.open_file = result.open;
                });
        }
    }
}

enum ReplayStatus {
    Checking,
    Ready,
    Merge,
    Blocked(&'static str),
}

// Keep this cancellable read local to the open menu. Never infer a single
// parent from a path-limited history, or apply a reply to a different row.
fn replay_status(
    ui: &mut Ui<'_>,
    repo: &OpenRepo,
    commit: &Commit,
    defaults: &GitDefaults,
    waker: &Waker,
) -> ReplayStatus {
    use inspector::Read;
    ui.local_mut(
        ("commit-parents", repo.session, &commit.sha),
        Read::<bool>::default,
        |read| {
            if matches!(read, Read::Idle) {
                let defaults = defaults.clone();
                let info = repo.snapshot.info.clone();
                let sha = commit.sha.clone();
                read.cancellable(waker, move |token| {
                    discover_git(defaults)
                        .and_then(|git| git.with_cancel(token).is_merge_commit(&info, &sha))
                        .map_err(diagnostics::git_error)
                });
            }
            read.poll();
            match read {
                Read::Ready(false) => ReplayStatus::Ready,
                Read::Ready(true) => ReplayStatus::Merge,
                Read::Failed(_) => ReplayStatus::Blocked("commit-parents-unavailable"),
                _ => ReplayStatus::Checking,
            }
        },
    )
}
