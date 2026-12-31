use super::*;

pub(super) struct WorkingPane {
    pub(super) awaiting_pick: bool,
    pub(super) selected: Option<usize>,
    pub(super) staged: bool,
    pub(super) change_view: ChangeViewMode,
    pub(super) selection: selection::Selection,
    pub(super) sections: Option<[selection::Rows; 2]>,
    pub(super) query: String,
    pub(super) selected_side: Option<bool>,
    pub(super) collapsed_dirs: BTreeSet<String>,
    pub(super) selected_rows: BTreeSet<usize>,
    pub(super) image: Option<ImagePair>,
    pub(super) image_position: f32,
    pub(super) cancel_diff_request: bool,
    pub(super) retry_diff: bool,
    pub(super) pending_scroll_row: Option<usize>,
    pub(super) open_goto_line: bool,
    pub(super) open_conflict: Option<String>,
    pub(super) assume_path: Option<String>,
    pub(super) hunk_index: usize,
    pub(super) commit_message: String,
    pub(super) tools: bool,
    pub(super) amend_draft: Option<amend::Draft>,
    pub(super) collapsed: [bool; 2],
    pub(super) image_mode: ImageDiffMode,
    pub(super) action: Option<WorkingAction>,
    pub(super) pending_discard: Option<DiscardTarget>,
    pub(super) staged_changed: bool,
}

impl WorkingPane {
    pub(super) fn take(
        repo: &mut OpenRepo,
        image_mode: ImageDiffMode,
        image_position: f32,
    ) -> Self {
        Self {
            awaiting_pick: repo.working.awaiting_pick,
            selected: repo.working.selected_change,
            staged: repo.working.staged,
            change_view: repo.working.change_view,
            selection: std::mem::take(&mut repo.working.selection),
            sections: repo.working.change_sections.take(),
            query: std::mem::take(&mut repo.working.change_query),
            selected_side: None,
            collapsed_dirs: std::mem::take(&mut repo.working.collapsed_dirs),
            selected_rows: std::mem::take(&mut repo.working.selected_rows),
            image: repo.working.image.take(),
            image_position,
            cancel_diff_request: false,
            retry_diff: false,
            pending_scroll_row: repo.working.pending_scroll_row.take(),
            open_goto_line: false,
            open_conflict: None,
            assume_path: None,
            hunk_index: repo.working.hunk_index,
            commit_message: std::mem::take(&mut repo.commit_message),
            tools: repo.working.tools,
            amend_draft: repo.working.amend.take(),
            collapsed: repo.working.collapsed,
            image_mode,
            action: None,
            pending_discard: None,
            staged_changed: false,
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        repo: &OpenRepo,
        controls: &mut Controls,
        width: &mut f32,
    ) {
        let theme = ui.theme();
        if repo.snapshot.changes.is_empty() && self.amend_draft.is_none() {
            ui.column()
                .fill()
                .items_center()
                .justify_center()
                .gap(8)
                .children(|ui| {
                    ui.icon(I::Check).size(28).text_color(theme.success);
                    ui.heading(t!("nav-clean"));
                    ui.text(t!("repo-no-changes")).muted();
                    if ui
                        .button(t!("repo-mode-history"))
                        .aria_label(t!("repo-back"))
                        .ghost()
                        .clicked()
                    {
                        controls.mode = RepoMode::History;
                    }
                });
        } else {
            ui.row()
                .w_fill()
                .h(47)
                .px(14)
                .items_center()
                .gap(8)
                .children(|ui| {
                    ui.text(t!("repo-mode-working"))
                        .font_semibold()
                        .text_size(14);
                    ui.text(repo.snapshot.changes.len()).muted().text_sm();
                    ui.spacer();
                    controls.events.open_stash_create |= ui
                        .button(t!("stash-create"))
                        .ghost()
                        .icon(I::Archive)
                        .disabled(repo.snapshot.operation.is_active())
                        .clicked();
                    let more = chrome::more_button(ui, "working-more", false);
                    ui.dropdown_menu(&more).children(|ui| {
                        let blocked = repo.working.mutating || repo.snapshot.operation.is_active();
                        let head = repo.snapshot.branches.iter().find(|b| b.is_current);
                        if ui
                            .menu_item(t!("edit-subject"))
                            .icon(I::Edit)
                            .disabled(blocked || head.is_none())
                            .clicked()
                            && let Some(branch) = head
                        {
                            controls.commit_op = Some((branch.head.clone(), CommitOp::Edit));
                        }
                        for (key, icon, action) in [
                            ("action-undo-commit", I::Undo, Action::UndoLastCommit),
                            ("action-apply-patch", I::FileDiff, Action::ApplyPatch),
                            ("action-maintenance", I::Settings, Action::GitMaintenance),
                        ] {
                            if ui.menu_item(t!(key)).icon(icon).disabled(blocked).clicked() {
                                controls.tool = Some(action);
                            }
                        }
                        ui.menu_separator();
                        if ui
                            .menu_item(t!("discard-all"))
                            .icon(I::Trash)
                            .disabled(
                                blocked
                                    || !self.query.trim().is_empty()
                                    || head.is_none()
                                    || repo.working.counts.conflicts > 0,
                            )
                            .clicked()
                        {
                            self.pending_discard = Some(DiscardTarget::All {
                                changes: repo.snapshot.changes.clone(),
                            });
                        }
                    });
                });
            ui.separator();
            ui.resizable(width)
                .min(220)
                .max(440)
                .min_rest(350)
                .first(|ui| {
                    self.changes(ui, repo, controls);
                })
                .second(|ui| self.preview(ui, repo, controls));
        }
    }
}
