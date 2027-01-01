//! Active repository layout and event dispatch.
use super::*;

mod changes;
mod history_pane;
mod preview;
mod working_pane;
use history_pane::HistoryPane;
use working_pane::WorkingPane;

// Cross-pane controls and user requests are consumed after layout.
struct Controls {
    events: refs::Actions,
    tool: Option<Action>,
    commit_op: Option<(String, CommitOp)>,
    mainline: Option<(String, String, ReplayKind)>,
    mode: RepoMode,
    single_column: bool,
    wrap: bool,
    dates: Dates,
}

struct HistoryContext<'a> {
    focus_search: bool,
    waker: &'a Waker,
    defaults: &'a GitDefaults,
    detail_height: &'a mut f32,
    customize: &'a customize::Customization,
    shortcuts: bool,
}

impl GitRillApp {
    pub(super) fn repo_page(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let Some(index) = self.active_repo else {
            self.page = Page::Welcome;
            return;
        };
        if index >= self.repos.len() {
            self.active_repo = None;
            self.page = Page::Welcome;
            return;
        }

        let loading = self.loading.contains_key(&self.repos[index].path);
        if let Some(error) = self.repos[index].refresh_error.as_deref() {
            ui.alert(error).warning();
        }
        if self.repos[index].watcher.is_none() && !loading {
            ui.alert(t!("watcher-failed")).warning();
        }
        let focus_search = std::mem::take(&mut self.focus_search);
        let mut events = refs::Actions::default();
        let mut outline = std::mem::take(&mut self.repos[index].outline);
        if self.detail_height == 0.0 {
            self.detail_height = (ui.window_size().1 - 82.) * 0.40;
        }
        let header = chrome::header(
            ui,
            self.nav_width,
            &self.repos[index],
            &self.prefs.recent_repos,
            loading,
            &mut events,
        );
        let defaults = self.git_defaults();
        let sync_op = header.sync;
        let mode = header.mode.unwrap_or(self.repos[index].mode);
        if header.mode.is_some()
            && matches!(
                outline.focus,
                Some(SidebarSection::Stashes | SidebarSection::Changes)
            )
        {
            outline.reveal(SidebarSection::Branches);
        }
        if mode == RepoMode::WorkingCopy {
            let repo = &mut self.repos[index];
            repo.line_stats.poll(ui, &repo.snapshot, &defaults);
        }
        let mut history = HistoryPane::take(&mut self.repos[index]);
        let mut working =
            WorkingPane::take(&mut self.repos[index], self.image_mode, self.image_position);
        let mut controls = Controls {
            events,
            tool: header.tool,
            commit_op: None,
            mainline: None,
            mode,
            single_column: self.diff_single_column,
            wrap: self.prefs.wrap_code,
            dates: Dates::new(&self.prefs),
        };
        let mut operation_action = None;
        let refresh = header.refresh;
        {
            let repo = &self.repos[index];
            let theme = ui.theme();
            let pins = self.prefs.pinned_branches.get(&repo.path);
            // Let the gutter act as the splitter, retaining its hover and keyboard feedback.
            let split_theme = cpui::Theme {
                border: gitrill_ui::theme::window_frame(&theme),
                ..theme
            };
            ui.with_theme(split_theme, |ui| {
                ui.row().fill().px(chrome::EDGE).children(|ui| {
                    ui.resizable(&mut self.nav_width)
                        .min(chrome::MIN_NAV)
                        .max(400.)
                        .min_rest(400)
                        .first(|ui| {
                            ui.with_theme(theme, |ui| {
                                refs::show(
                                    ui,
                                    repo,
                                    &mut outline,
                                    pins,
                                    &mut controls.events,
                                    &mut controls.mode,
                                    controls.dates,
                                );
                            });
                        })
                        .second(|ui| {
                            ui.with_theme(theme, |ui| {
                                if repo.snapshot.operation.is_active() {
                                    operation_action =
                                        chrome::operation_banner(ui, repo, &mut controls.mode);
                                }

                                if controls.mode == RepoMode::WorkingCopy {
                                    working.show(ui, repo, &mut controls, &mut self.changes_width);
                                } else {
                                    history.show(
                                        ui,
                                        repo,
                                        &mut controls,
                                        HistoryContext {
                                            focus_search,
                                            waker,
                                            defaults: &defaults,
                                            detail_height: &mut self.detail_height,
                                            customize: &self.customize,
                                            shortcuts: self.commit_file.is_none()
                                                && self.conflict_editor.is_none()
                                                && self.interactive_rebase_repo.is_none()
                                                && self.maintenance.is_none()
                                                && self.statistics.is_none(),
                                        },
                                    );
                                }
                            });
                        });
                });
            });
        }

        if let Some((base, target)) = history.compare_pair {
            history.revisions.compare(base, target);
            controls.mode = RepoMode::Compare;
        }
        let mode_changed = controls.mode != self.repos[index].mode;
        let mut selected_auto_changed = false;
        {
            let repo = &mut self.repos[index];
            if let Some(key) = controls.events.toggle {
                outline.toggle(key);
            }
            repo.outline = outline;
            repo.inspector = history.inspector;
            repo.revisions = history.revisions;
            if history.trace != repo.view.trace {
                repo.view.trace = history.trace;
                ui.request_repaint();
            }
            repo.pending_history_row = history.jump;
            repo.search_query = history.search_query;
            repo.search_method = history.search_method;
            repo.mode = controls.mode;
            if let Some(selected) = history.new_selected {
                repo.selected_commit = Some(selected);
            }
            if let Some(change_index) = controls.events.new_change {
                repo.working.selected_change = Some(change_index);
                working.selected = Some(change_index);
                working.awaiting_pick = false;
                if working.selected_side.is_none() {
                    working.query.clear();
                    working.sections = None;
                }
                if let Some(change) = repo.snapshot.changes.get(change_index) {
                    working.staged = working
                        .selected_side
                        .unwrap_or_else(|| default_staged(change));
                }
            }
            if controls.mode == RepoMode::WorkingCopy {
                if working
                    .selected
                    .is_none_or(|i| i >= repo.snapshot.changes.len())
                {
                    working.awaiting_pick |= !working.query.trim().is_empty();
                    working.selected = None;
                    if !working.awaiting_pick
                        && let Some(change) = repo.snapshot.changes.first()
                    {
                        working.selected = Some(0);
                        working.staged = default_staged(change);
                        selected_auto_changed = true;
                    }
                }
                if mode_changed {
                    working.staged_changed = false;
                }
            }
            repo.working.awaiting_pick = working.awaiting_pick;
            repo.working.selected_change = working.selected;
            repo.working.staged = working.staged;
            repo.working.image = working.image;
            repo.working.change_view = working.change_view;
            repo.working.selection = working.selection;
            repo.working.change_sections = working.sections;
            repo.working.change_query = working.query;
            repo.working.collapsed_dirs = working.collapsed_dirs;
            repo.working.selected_rows = working.selected_rows;
            repo.working.hunk_index = working.hunk_index;
            repo.working.diff_folds = working.folds;
            repo.working.pending_scroll_row = working.pending_scroll_row;
            repo.commit_message = working.commit_message;
            repo.working.amend = working.amend_draft;
            repo.working.collapsed = working.collapsed;
        }
        if self.diff_single_column != controls.single_column
            || self.prefs.wrap_code != controls.wrap
        {
            self.prefs.wrap_code = controls.wrap;
            self.prefs.split_diff = !controls.single_column;
            self.save_preferences();
        }
        self.diff_single_column = controls.single_column;
        self.image_mode = working.image_mode;
        self.image_position = working.image_position;
        if working.cancel_diff_request {
            let repo = &mut self.repos[index];
            if let Some(token) = repo.working.diff_cancel.take() {
                token.cancel();
            }
            repo.working.diff_request = request_id();
            repo.working.diff_loading = false;
            repo.working.diff_cancelled = true;
            repo.working.diff = None;
            repo.working.image = None;
            repo.working.diff_model = None;
            repo.working.diff_blocks.clear();
            repo.working.selected_rows.clear();
            repo.working.hunk_index = 0;
            repo.working.diff_key = None;
        }
        if history.next_page {
            let repo = &self.repos[index];
            let append = matches!(repo.view.source, ViewSource::All) || repo.view.cursor != 0;
            self.load_page(waker, index, append);
        }
        if history.cancel_detail {
            let detail = &mut self.repos[index].detail;
            if let Some(token) = detail.token.take() {
                token.cancel();
            }
            detail.request = request_id();
            detail.loading = false;
            detail.error = Some(t!("read-cancelled").to_string());
        }
        if history.new_selected.is_some() || history.retry_detail {
            self.request_detail_if_needed(waker, index);
        }
        use confirm::Operation;
        let request = header
            .checkout
            .or(controls.events.branch_checkout)
            .map(|name| (name, Operation::Switch))
            .or_else(|| {
                controls
                    .events
                    .remote_checkout
                    .map(|(remote, name)| (name, Operation::Track(remote)))
            })
            .or_else(|| {
                history
                    .commit_checkout
                    .map(|name| (name, Operation::Detach))
            })
            .or_else(|| {
                controls
                    .events
                    .tag_checkout
                    .map(|name| (name, Operation::Tag))
            })
            .or_else(|| {
                controls
                    .events
                    .branch_op
                    .map(|(name, op)| (name, Operation::Branch(op)))
            })
            .or_else(|| {
                controls
                    .commit_op
                    .map(|(sha, op)| (sha, Operation::Commit(op)))
            });
        if let Some((sha, subject, kind)) = controls.mainline {
            self.open_mainline(ui, index, sha, subject, kind);
        }
        self.confirm_history(ui, waker, index, request);
        let jump = Shortcut::command('g');
        if working.open_goto_line
            || (ui.shortcut_pressed(jump)
                && controls.mode == RepoMode::WorkingCopy
                && self.repos[index].working.diff_model.is_some()
                && !self.repo_dialog_open(ui)
                && !ui.is_dialog_open("preferences")
                && !ui.is_dialog_open("command-palette")
                && !ui.is_dialog_open("confirm-discard")
                && !customize::is_bound(&self.prefs, jump))
        {
            let root = self.repos[index].path.clone();
            self.goto_line_draft.clear();
            self.goto_line_error = None;
            self.goto_line_repo = Some(root);
            self.goto_line_commit = false;
            self.open_repo_dialog(ui, "goto-line");
        }
        if let Some(path) = working.open_conflict {
            let info = self.repos[index].snapshot.info.clone();
            let defaults = self.git_defaults();
            let mut editor = ConflictEditorDraft {
                path: path.clone(),
                ..Default::default()
            };
            editor.input.cancellable(waker, move |token| {
                discover_git(defaults)
                    .and_then(|git| git.with_cancel(token).read_conflict(&info, &path))
                    .map_err(diagnostics::git_error)
            });
            self.conflict_editor = Some(editor);
            self.conflict_editor_repo = Some(Review::new(&self.repos[index]));
            ui.open_dialog("conflict-editor");
        }
        if let Some(path) = working.assume_path {
            let root = self.repos[index].path.clone();
            let toast = format!("{}", t!("toast-assume-unchanged"));
            self.run_repo_op_by_root(waker, &root, "git update-index", toast, move |git, info| {
                git.assume_unchanged(info, &path, true)
            });
        }
        if controls.events.open_worktree_create {
            let root = self.repos[index].path.clone();
            self.worktree_create_draft = WorktreeCreateDraft::default();
            self.worktree_create_repo = Some(root);
            self.open_repo_dialog(ui, "worktree-create");
        }
        if let Some(op) = sync_op {
            self.open_sync(ui, index, op, None);
        } else if let Some((remote, op)) = controls.events.remote_op {
            self.open_sync(ui, index, op, Some(remote));
        }
        if controls.events.open_remote_add {
            let root = self.repos[index].path.clone();
            self.remote_add_draft = RemoteSettingsDraft::default();
            self.remote_add_repo = Some(root);
            self.open_repo_dialog(ui, "remote-add");
        }
        if let Some(name) = controls.events.remote_rename {
            let root = self.repos[index].path.clone();
            self.remote_rename_draft = RemoteRenameDraft {
                old_name: name,
                new_name: String::new(),
            };
            self.remote_rename_repo = Some(root);
            self.open_repo_dialog(ui, "remote-rename");
        }
        if let Some(name) = controls.events.remote_url {
            let root = self.repos[index].path.clone();
            let url = self.repos[index]
                .snapshot
                .remotes
                .iter()
                .find(|remote| remote.name == name)
                .map(|remote| remote.url.clone())
                .unwrap_or_default();
            self.remote_url_draft = RemoteUrlDraft { name, url };
            self.remote_url_repo = Some(root);
            self.open_repo_dialog(ui, "remote-url");
        }
        if let Some(name) = controls.events.remote_settings {
            let root = self.repos[index].path.clone();
            let remote = self.repos[index]
                .snapshot
                .remotes
                .iter()
                .find(|remote| remote.name == name);
            let url = remote.map(|r| r.url.clone()).unwrap_or_default();
            self.remote_settings_draft = RemoteSettingsDraft {
                original: name.clone(),
                original_url: url.clone(),
                url,
                name,
                push_url: remote
                    .and_then(|remote| remote.push_url.clone())
                    .unwrap_or_default(),
                ssh_key: remote
                    .and_then(|remote| remote.private_ssh_key.clone())
                    .unwrap_or_default(),
                disable_auto_fetch: remote.is_some_and(|remote| remote.disable_auto_fetch),
            };
            self.remote_settings_repo = Some(root);
            self.open_repo_dialog(ui, "remote-settings");
        }
        if let Some(name) = controls.events.remote_remove
            && let Some(target) = self.repos[index]
                .snapshot
                .remotes
                .iter()
                .find(|t| t.name == name)
                .cloned()
        {
            self.review_removal(ui, index, guard::Removal::Remote(target));
        }
        if controls.events.open_submodule_add {
            let root = self.repos[index].path.clone();
            self.submodule_add_draft = SubmoduleAddDraft::default();
            self.submodule_add_repo = Some(root);
            self.open_repo_dialog(ui, "submodule-add");
        }
        if let Some((path, operation)) = controls.events.submodule_op {
            let root = self.repos[index].path.clone();
            match operation {
                SubmoduleOp::Update => {
                    let toast = format!("{}", t!("toast-submodule-updated"));
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git submodule update",
                        toast,
                        move |git, info| git.submodule_update_path(info, &path, false).map(|_| ()),
                    );
                }
                SubmoduleOp::UpdateRecursive => {
                    let toast = format!("{}", t!("toast-submodule-updated"));
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git submodule update --recursive",
                        toast,
                        move |git, info| git.submodule_update_path(info, &path, true).map(|_| ()),
                    );
                }
                SubmoduleOp::Init => {
                    let toast = format!("{}", t!("toast-submodule-initialized"));
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git submodule init",
                        toast,
                        move |git, info| git.submodule_init_path(info, &path).map(|_| ()),
                    );
                }
            }
        }
        if let Some(path) = controls.events.sync_submodule {
            let root = self.repos[index].path.clone();
            let toast = format!("{}", t!("toast-submodule-synced"));
            self.run_repo_op_by_root(
                waker,
                &root,
                "git submodule sync",
                toast,
                move |git, info| git.submodule_sync(info, Some(&path), false).map(|_| ()),
            );
        }
        if let Some(path) = controls.events.deinit_submodule
            && let Some(target) = self.repos[index]
                .snapshot
                .submodules
                .iter()
                .find(|t| t.path == path)
                .cloned()
        {
            self.review_removal(ui, index, guard::Removal::Submodule(target));
        }
        if let Some((path, operation)) = controls.events.worktree_op {
            let root = self.repos[index].path.clone();
            match operation {
                WorktreeOp::Lock => {
                    let toast = format!("{}", t!("toast-worktree-locked"));
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git worktree lock",
                        toast,
                        move |git, info| {
                            git.worktree_lock(info, std::path::Path::new(&path), None)
                                .map(|_| ())
                        },
                    );
                }
                WorktreeOp::Unlock => {
                    let toast = format!("{}", t!("toast-worktree-unlocked"));
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git worktree unlock",
                        toast,
                        move |git, info| {
                            git.worktree_unlock(info, std::path::Path::new(&path))
                                .map(|_| ())
                        },
                    );
                }
                WorktreeOp::Remove => {
                    if let Some(target) = self.repos[index]
                        .snapshot
                        .worktrees
                        .iter()
                        .find(|t| t.path == path)
                        .cloned()
                    {
                        self.review_removal(ui, index, guard::Removal::Worktree(target));
                    }
                }
            }
        }
        if let Some(path) = controls.events.open_worktree {
            self.start_open(waker.clone(), path);
        }
        if let Some(old_name) = controls.events.branch_rename {
            let root = self.repos[index].path.clone();
            self.branch_rename_draft = BranchRenameDraft {
                old_name,
                new_name: String::new(),
            };
            self.branch_rename_repo = Some(root);
            self.open_repo_dialog(ui, "branch-rename");
        }
        if controls.events.open_branch_create {
            let root = self.repos[index].path.clone();
            self.branch_create_draft = BranchCreateDraft {
                start_point: controls
                    .events
                    .branch_create_start
                    .take()
                    .unwrap_or_default(),
                ..BranchCreateDraft::default()
            };
            self.branch_create_repo = Some(root);
            self.open_repo_dialog(ui, "branch-create");
        }
        if let Some(name) = controls.events.branch_delete
            && let Some(target) = self.repos[index]
                .snapshot
                .branches
                .iter()
                .find(|t| t.is_local && t.name == name)
                .cloned()
        {
            self.review_removal(ui, index, guard::Removal::Branch(target));
        }
        if controls.events.open_tag_create {
            let root = self.repos[index].path.clone();
            self.tag_create_draft = TagCreateDraft {
                target: history.tag_create_target.take().unwrap_or_default(),
                ..TagCreateDraft::default()
            };
            self.tag_create_repo = Some(root);
            self.open_repo_dialog(ui, "tag-create");
        }
        if let Some(name) = controls.events.tag_delete
            && let Some(target) = self.repos[index]
                .snapshot
                .tags
                .iter()
                .find(|t| t.name == name)
                .cloned()
        {
            self.review_removal(ui, index, guard::Removal::Tag(target));
        }
        if let Some(name) = controls.events.copy_name {
            ui.copy_text(name);
            ui.toast(t!("toast-copied"));
        }
        if let Some(sha) = history.reset_target {
            self.reset_draft = ResetDraft {
                sha,
                mode: ResetMode::Mixed,
            };
            self.reset_repo = Some(Review::new(&self.repos[index]));
            ui.open_dialog("reset-commit");
        }
        if let Some((operation, abort)) = operation_action {
            if abort {
                self.review_action(ui, index, guard::Action::Abort);
            } else {
                let review = Review::new(&self.repos[index]);
                let root = review.root.clone();
                self.run_repo_op_by_root(
                    waker,
                    &root,
                    t!("operation-continue"),
                    t!("toast-operation-continued").to_string(),
                    move |git, info| {
                        review.verify(git, info)?;
                        git.continue_operation(info, operation).map(|_| ())
                    },
                );
            }
        }
        if controls.events.clear_stashes {
            self.review_action(
                ui,
                index,
                guard::Action::ClearStashes(self.repos[index].snapshot.stashes.clone()),
            );
        }
        if controls.events.open_stash_create {
            let root = self.repos[index].path.clone();
            self.stash_create_draft = StashCreateDraft::default();
            self.stash_create_repo = Some(root);
            self.open_repo_dialog(ui, "stash-create");
        }
        if let Some((selector, op)) = controls.events.stash_op
            && let Some(stash) = self.repos[index]
                .snapshot
                .stashes
                .iter()
                .find(|s| s.name == selector)
                .cloned()
        {
            self.review_action(ui, index, guard::Action::Stash(op, stash));
        }
        if history.search.filter {
            let draft = self.repos[index]
                .filter_ref
                .as_ref()
                .map(|filter| controls.dates.filter_draft(filter))
                .unwrap_or_default();
            let root = self.repos[index].path.clone();
            self.history_filter_draft = draft;
            self.history_filter_repo = Some(root);
            self.open_repo_dialog(ui, "history-filter");
        }
        if let Some(file) = history.open_file {
            self.open_commit_file_diff(waker, index, file);
            self.open_repo_dialog(ui, "commit-file-diff");
        }
        // A drag or menu can outlive the filter that created it.
        let state = &self.repos[index].working;
        let query = state.change_query.trim();
        if !query.is_empty() {
            let query = query.to_lowercase();
            let visible = |path: &str| path.to_lowercase().contains(&query);
            let current = |preview: &Arc<WorkingPreview>| {
                visible(&preview.diff().path)
                    && state.diff.as_ref().is_some_and(|p| Arc::ptr_eq(p, preview))
            };
            working.pending_discard = working.pending_discard.filter(|target| match target {
                DiscardTarget::All { .. } => false,
                DiscardTarget::File { change } => visible(&change.path),
                DiscardTarget::Lines { preview, .. } => current(preview),
            });
            working.action = working.action.filter(|action| match action {
                WorkingAction::Bulk { changes, .. } => changes.iter().all(|c| visible(&c.path)),
                WorkingAction::Rows { preview, .. } => current(preview),
                WorkingAction::Commit { .. } => true,
            });
        }
        if let Some(target) = working.pending_discard {
            self.begin_discard(index, target, waker);
            ui.open_dialog("confirm-discard");
        }
        let has_action = working.action.is_some();
        if let Some(action) = working.action {
            match action {
                WorkingAction::Bulk { changes, staged } => {
                    let kind = if staged {
                        MutationKind::Unstage
                    } else {
                        MutationKind::Stage
                    };
                    self.spawn_mutation(waker, index, kind, move |git, info| {
                        selection::apply(git, info, &changes, staged)
                    });
                }
                WorkingAction::Rows {
                    preview,
                    staged,
                    rows,
                } => {
                    let review = Review::new(&self.repos[index]);
                    let (kind, action) = if staged {
                        (MutationKind::Unstage, LineAction::Unstage)
                    } else {
                        (MutationKind::Stage, LineAction::Stage)
                    };
                    self.spawn_mutation(waker, index, kind, move |git, info| {
                        review.verify(git, info)?;
                        git.apply_reviewed_lines(info, &preview, action, &rows)
                    });
                }
                WorkingAction::Commit { message, amend } => {
                    let sign = self.prefs.sign_commits;
                    let signing_key = self.prefs.signing_key.clone();
                    let repo = &self.repos[index];
                    let review = if amend {
                        let Some(draft) = &repo.working.amend else {
                            return;
                        };
                        if draft.is_stale()
                            || repo.working.amend_refresh_failed
                            || !draft.review.current(self)
                        {
                            return;
                        }
                        draft.review.clone()
                    } else {
                        Review::new(repo)
                    };
                    self.spawn_mutation(waker, index, MutationKind::Commit, move |git, info| {
                        review.verify(git, info)?;
                        git.commit_signed(info, &message, amend, sign, signing_key.as_deref())
                            .map(|_| ())
                    });
                }
            }
        }
        if (working.awaiting_pick && self.repos[index].working.diff_key.is_some())
            || !has_action
                && !working.cancel_diff_request
                && controls.mode == RepoMode::WorkingCopy
                && (mode_changed
                    || controls.events.new_change.is_some()
                    || working.staged_changed
                    || selected_auto_changed
                    || working.retry_diff)
        {
            self.request_working_diff(waker, index);
        }

        if let Some(action) = controls.events.sidebar_action {
            self.repos[index].mode = RepoMode::History;
            match action {
                SidebarAction::Filter(filter) => self.apply_filter(waker, index, Some(filter)),
                SidebarAction::ClearFilter => self.apply_filter(waker, index, None),
            }
        }
        if history.search.changed {
            let delay = std::time::Duration::from_millis(220);
            self.repos[index].search_due = Some(ui.elapsed() + delay);
            ui.request_repaint_after(delay);
        }
        if self.repos[index]
            .search_due
            .is_some_and(|when| when <= ui.elapsed())
        {
            history.search.submit = true;
        }
        if history.search.clear {
            self.clear_view(waker, index);
        } else if history.search.submit {
            self.apply_search(waker, index);
        }
        if let Some(author) = history.search_author {
            let repo = &mut self.repos[index];
            repo.search_query = author;
            repo.search_method = Some(CommitSearchMethod::ByAuthor);
            self.apply_search(waker, index);
        }
        if let Some(sha) = controls.events.copy_sha {
            ui.copy_text(sha);
            ui.toast(t!("toast-copied"));
        }
        if let Some(sha) = history.copy_short_sha {
            ui.copy_text(sha);
            ui.toast(t!("toast-copied"));
        }
        if let Some(subject) = history.copy_subject {
            ui.copy_text(subject);
            ui.toast(t!("toast-copied"));
        }
        if let Some(path) = controls.events.copy_path {
            ui.copy_text(path);
            ui.toast(t!("toast-copied"));
        }
        if let Some(branch) = controls.events.pin {
            let pins = self
                .prefs
                .pinned_branches
                .entry(self.repos[index].path.clone())
                .or_default();
            if !pins.remove(&branch) {
                pins.insert(branch);
            }
            self.repos[index].outline.rows.clear();
            self.save_preferences();
        }
        if let Some(action) = controls.tool {
            self.execute_action(ui, action, waker);
        }
        if history.search.head {
            self.clear_view(waker, index);
            let repo = &mut self.repos[index];
            if let Some(n) = repo.default_graph.iter().position(|g| g.head) {
                repo.selected_commit = Some(n);
                repo.pending_history_row = Some(n);
                self.request_detail_if_needed(waker, index);
            }
        }
        if refresh {
            self.start_refresh(waker, index);
        }
        if header.check_recent {
            self.request_recent_check();
        }
        if header.close {
            self.close_repository();
        }
        if let Some(path) = header.switch {
            self.open_or_switch(waker.clone(), path);
        }
    }
}
