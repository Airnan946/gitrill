use super::*;

impl WorkingPane {
    pub(super) fn preview(&mut self, ui: &mut Ui<'_>, repo: &OpenRepo, controls: &mut Controls) {
        let theme = ui.theme();
        // Unified working-copy diff for the selected change.
        ui.column()
            .w_fill()
            .h_fill()
            .bg(theme.surface)
            .children(|ui| {
                if let Some(change_index) = self.selected
                    && let Some(change) = repo.snapshot.changes.get(change_index)
                {
                    let staged = self.staged;
                    ui.row()
                        .w_fill()
                        .px(10)
                        .h(38)
                        .gap(4)
                        .items_center()
                        .children(|ui| {
                            ui.text(&change.path)
                                .text_sm()
                                .font_semibold()
                                .truncate()
                                .w_fill();
                            if change.worktree != ChangeState::None
                                && change.index != ChangeState::None
                            {
                                self.staged_changed |= ui
                                    .segmented(&mut self.staged)
                                    .small()
                                    .aria_label(t!("diff-stage-view"))
                                    .children(|group| {
                                        group.item(false, t!("diff-unstaged"));
                                        group.item(true, t!("diff-staged"));
                                    });
                            }
                            if change.is_conflicted()
                                && ui
                                    .button(t!("conflict-resolve"))
                                    .small()
                                    .disabled(repo.working.mutating)
                                    .clicked()
                            {
                                self.open_conflict = Some(change.path.clone());
                            }
                            if !staged && !change.is_conflicted() {
                                if ui
                                    .button(self.selection.label(false, change))
                                    .ghost()
                                    .icon(I::Plus)
                                    .small()
                                    .disabled(repo.working.mutating)
                                    .clicked()
                                {
                                    self.action = Some(self.selection.action(repo, false, change));
                                }
                                if ui
                                    .button(t!("diff-discard-file"))
                                    .tooltip(t!("diff-discard-file"))
                                    .icon(I::Trash)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .disabled(repo.working.mutating)
                                    .clicked()
                                {
                                    self.pending_discard = Some(DiscardTarget::File {
                                        change: change.clone(),
                                    });
                                }
                            } else if staged
                                && ui
                                    .button(self.selection.label(true, change))
                                    .small()
                                    .disabled(repo.working.mutating)
                                    .clicked()
                            {
                                self.action = Some(self.selection.action(repo, true, change));
                            }
                            if let Some(model) = &repo.working.diff_model {
                                if self.pending_scroll_row.is_some_and(|n| {
                                    self.folds
                                        .rows(model, controls.single_column)
                                        .visible(n)
                                        .is_none()
                                }) {
                                    self.folds.toggle_all();
                                }
                                context_button(ui, model, &mut self.folds);
                                wrap_button(ui, &mut controls.wrap);
                            }
                            if tool_button(
                                ui,
                                if controls.single_column {
                                    "diff-split"
                                } else {
                                    "diff-unified"
                                },
                                I::Compare,
                                false,
                                false,
                            ) {
                                controls.single_column = !controls.single_column;
                            }
                            if !change.is_conflicted()
                                && chrome::more_button(ui, "working-tools", true).clicked()
                            {
                                self.tools = !self.tools;
                            }
                        });
                    ui.separator();
                    if repo.working.diff_loading {
                        ui.row()
                            .w_fill()
                            .p(12)
                            .gap(8)
                            .items_center()
                            .children(|ui| {
                                ui.spinner();
                                ui.text(t!("diff-loading")).muted();
                                if ui.button(t!("diff-cancel")).small().clicked() {
                                    self.cancel_diff_request = true;
                                }
                            });
                    } else if repo.working.diff_cancelled {
                        ui.row()
                            .w_fill()
                            .p(12)
                            .gap(8)
                            .items_center()
                            .children(|ui| {
                                ui.text(t!("diff-cancelled")).muted();
                                if ui.button(t!("diff-retry")).small().clicked() {
                                    self.retry_diff = true;
                                }
                            });
                    } else if let Some(error) = &repo.working.diff_error {
                        ui.row().w_fill().p(12).children(|ui| {
                            ui.text(error.as_str())
                                .w_fill()
                                .line_clamp(3)
                                .tooltip(error.as_str());
                            self.retry_diff |=
                                ui.button(t!("diff-retry")).small().ghost().clicked();
                        });
                    } else if let Some(preview) = &repo.working.diff {
                        let diff = preview.diff();
                        match &diff.content {
                            FileDiffContent::Text { .. } => {
                                let Some(model) = &repo.working.diff_model else {
                                    return;
                                };
                                let show_tools = self.tools && !change.is_conflicted();
                                if change.is_conflicted() {
                                    self.selected_rows.clear();
                                    ui.text(t!("conflict-line-disabled")).text_sm().muted();
                                } else if !preview.line_editable() {
                                    ui.text(t!("diff-line-disabled")).text_sm().muted();
                                }
                                let blocks = &repo.working.diff_blocks;
                                let hunk_count = blocks.len();
                                if hunk_count > 0 {
                                    self.hunk_index = self.hunk_index.min(hunk_count - 1);
                                } else {
                                    self.hunk_index = 0;
                                }
                                let current_block = if show_tools {
                                    blocks.get(self.hunk_index).map(Vec::as_slice)
                                } else {
                                    None
                                };
                                if show_tools {
                                    ui.row()
                                        .w_fill()
                                        .px(12)
                                        .py(4)
                                        .gap(6)
                                        .items_center()
                                        .children(|ui| {
                                            if ui.button(t!("goto-line")).small().clicked() {
                                                self.open_goto_line = true;
                                            }
                                            let current = if hunk_count == 0 {
                                                0
                                            } else {
                                                self.hunk_index + 1
                                            };
                                            ui.text(format_args!(
                                                "{}: {current}/{hunk_count}",
                                                t!("diff-hunk")
                                            ))
                                            .text_sm()
                                            .muted();
                                            if ui
                                                .button(t!("diff-prev-hunk"))
                                                .small()
                                                .disabled(hunk_count == 0 || self.hunk_index == 0)
                                                .clicked()
                                            {
                                                self.hunk_index = self.hunk_index.saturating_sub(1);
                                            }
                                            if ui
                                                .button(t!("diff-next-hunk"))
                                                .small()
                                                .disabled(
                                                    hunk_count == 0
                                                        || self.hunk_index + 1 >= hunk_count,
                                                )
                                                .clicked()
                                            {
                                                self.hunk_index = (self.hunk_index + 1)
                                                    .min(hunk_count.saturating_sub(1));
                                            }
                                        });
                                    if hunk_count > 0 && preview.line_editable() {
                                        let hunk_rows =
                                            blocks[self.hunk_index.min(hunk_count - 1)].clone();
                                        let selected_rows: Vec<usize> =
                                            self.selected_rows.iter().copied().collect();
                                        let line_ops_blocked =
                                            !staged && change.worktree == ChangeState::Deleted;
                                        ui.flow().w_fill().px(12).py(4).gap(4).children(|ui| {
                                            if staged {
                                                if ui
                                                    .button(t!("diff-unstage-hunk"))
                                                    .small()
                                                    .disabled(repo.working.mutating)
                                                    .clicked()
                                                {
                                                    self.action = Some(WorkingAction::Rows {
                                                        staged,
                                                        preview: preview.clone(),
                                                        rows: hunk_rows.clone(),
                                                    });
                                                }
                                                if ui
                                                    .button(t!("diff-unstage-lines"))
                                                    .small()
                                                    .disabled(
                                                        repo.working.mutating
                                                            || selected_rows.is_empty(),
                                                    )
                                                    .clicked()
                                                {
                                                    self.action = Some(WorkingAction::Rows {
                                                        staged,
                                                        preview: preview.clone(),
                                                        rows: selected_rows.clone(),
                                                    });
                                                }
                                            } else {
                                                if ui
                                                    .button(t!("diff-stage-hunk"))
                                                    .small()
                                                    .disabled(
                                                        repo.working.mutating || line_ops_blocked,
                                                    )
                                                    .clicked()
                                                {
                                                    self.action = Some(WorkingAction::Rows {
                                                        staged,
                                                        preview: preview.clone(),
                                                        rows: hunk_rows.clone(),
                                                    });
                                                }
                                                if ui
                                                    .button(t!("diff-discard-hunk"))
                                                    .danger()
                                                    .small()
                                                    .disabled(
                                                        repo.working.mutating || line_ops_blocked,
                                                    )
                                                    .clicked()
                                                {
                                                    self.pending_discard =
                                                        Some(DiscardTarget::Lines {
                                                            preview: preview.clone(),
                                                            rows: hunk_rows.clone(),
                                                        });
                                                }
                                                if ui
                                                    .button(t!("diff-stage-lines"))
                                                    .small()
                                                    .disabled(
                                                        repo.working.mutating
                                                            || selected_rows.is_empty()
                                                            || line_ops_blocked,
                                                    )
                                                    .clicked()
                                                {
                                                    self.action = Some(WorkingAction::Rows {
                                                        staged,
                                                        preview: preview.clone(),
                                                        rows: selected_rows.clone(),
                                                    });
                                                }
                                                if ui
                                                    .button(t!("diff-discard-lines"))
                                                    .danger()
                                                    .small()
                                                    .disabled(
                                                        repo.working.mutating
                                                            || selected_rows.is_empty()
                                                            || line_ops_blocked,
                                                    )
                                                    .clicked()
                                                {
                                                    self.pending_discard =
                                                        Some(DiscardTarget::Lines {
                                                            preview: preview.clone(),
                                                            rows: selected_rows.clone(),
                                                        });
                                                }
                                            }
                                        });
                                    }
                                }
                                if model.rows.is_empty() {
                                    chrome::empty(ui, I::FileDiff, t!("repo-diff-empty"));
                                } else {
                                    ui.separator();
                                    let can_edit = !change.is_conflicted()
                                        && preview.line_editable()
                                        && (staged || change.worktree != ChangeState::Deleted);
                                    let (_, hover) = diff::preview_with_hunks(
                                        ui,
                                        model,
                                        &mut self.selected_rows,
                                        diff::Options {
                                            folds: Some(&mut self.folds),
                                            single: controls.single_column,
                                            wrap: controls.wrap,
                                            selectable: show_tools && preview.line_editable(),
                                            highlighted: current_block,
                                            jump: self.pending_scroll_row.take(),
                                        },
                                        blocks,
                                    );
                                    if let Some(hit) = hover.filter(|_| can_edit) {
                                        let action = ui.key(
                                            (model.rows.as_ptr() as usize, staged, hit.index),
                                            |ui| {
                                                hunk_actions(
                                                    ui,
                                                    hit.anchor,
                                                    staged,
                                                    repo.working.mutating,
                                                )
                                            },
                                        );
                                        match action {
                                            Some(file_rows::Action::StageToggle) => {
                                                self.action = Some(WorkingAction::Rows {
                                                    staged,
                                                    preview: preview.clone(),
                                                    rows: blocks[hit.index].clone(),
                                                });
                                            }
                                            Some(file_rows::Action::Discard) => {
                                                self.pending_discard = Some(DiscardTarget::Lines {
                                                    preview: preview.clone(),
                                                    rows: blocks[hit.index].clone(),
                                                });
                                            }
                                            None => {}
                                        }
                                    }
                                }
                            }
                            FileDiffContent::Binary { .. } => inspector::binary(ui, diff),
                            FileDiffContent::Image { .. } if self.image.is_none() => {
                                inspector::binary(ui, diff)
                            }
                            FileDiffContent::Image { .. } => {
                                ui.row().w_fill().px(12).py(4).children(|ui| {
                                    image_mode_buttons(ui, &mut self.image_mode);
                                });
                                ui.separator();
                                if let Some(pair) = self.image.as_mut() {
                                    let old_label = t!("diff-binary-old");
                                    let new_label = t!("diff-binary-new");
                                    let empty_label = t!("diff-image-empty");
                                    let differ_label = t!("diff-image-dimensions-differ");
                                    let slider_label = match self.image_mode {
                                        ImageDiffMode::Swipe => {
                                            t!("diff-image-reveal")
                                        }
                                        _ => t!("diff-image-opacity"),
                                    };
                                    image::show(
                                        ui,
                                        pair,
                                        &old_label,
                                        &new_label,
                                        &empty_label,
                                        &differ_label,
                                        &slider_label,
                                        self.image_mode,
                                        &mut self.image_position,
                                    );
                                } else {
                                    chrome::empty(ui, I::FileDiff, t!("diff-image-empty"));
                                }
                            }
                        }
                    }
                } else {
                    if repo.snapshot.changes.is_empty() {
                        chrome::empty(ui, I::Check, t!("nav-clean"));
                    } else if !self.query.trim().is_empty()
                        && self
                            .sections
                            .as_ref()
                            .is_some_and(|r| r.iter().all(|s| s.files == 0))
                    {
                        chrome::empty(ui, I::Search, t!("working-none"));
                    } else {
                        chrome::empty(ui, I::FileDiff, t!("working-pick"));
                    }
                }
            });
    }
}

fn hunk_actions(
    ui: &mut Ui<'_>,
    row: cpui::Rect,
    staged: bool,
    busy: bool,
) -> Option<file_rows::Action> {
    let (key, tip, icon) = if staged {
        ("quick-unstage", "diff-unstage-hunk", I::Minus)
    } else {
        ("quick-stage", "diff-stage-hunk", I::Plus)
    };
    let theme = ui.theme();
    let fonts = ui.font_system();
    let measure = |key: &str| {
        fonts
            .measure(cpui::Font::ui(theme.font_size_sm), &t!(key).to_string())
            .ceil()
            + 38.
    };
    let stage = measure(key);
    let discard = measure("confirm-discard-confirm");
    let width = stage + if staged { 0. } else { discard + 1. } + 4.;
    if row.w < width + 24. {
        return None;
    }
    let place = cpui::Place::At(row.x + row.w - width - 12., row.y);
    ui.overlay(place)
        .w(width)
        .h(row.h)
        .rounded_md()
        .bordered()
        .shadow_sm()
        .bg_surface()
        .children(|ui| {
            ui.row().fill().px(2).gap(1).items_center().children(|ui| {
                let button = |ui: &mut Ui<'_>, key: &str, tip: &str, icon, ink, width: f32| {
                    ui.with_theme(
                        cpui::Theme {
                            foreground: ink,
                            muted: theme.surface.mix(ink, 0.11),
                            control_height_sm: row.h - 4.,
                            radius: 4.,
                            ..theme
                        },
                        |ui| {
                            ui.button(t!(key))
                                .ghost()
                                .icon(icon)
                                .tooltip(t!(tip))
                                .small()
                                .w(width)
                                .disabled(busy)
                                .clicked()
                        },
                    )
                };
                if button(
                    ui,
                    key,
                    tip,
                    icon,
                    gitrill_ui::theme::selection_ink(&theme),
                    stage,
                ) {
                    return Some(file_rows::Action::StageToggle);
                }
                if !staged
                    && button(
                        ui,
                        "confirm-discard-confirm",
                        "diff-discard-hunk",
                        I::Undo,
                        theme.danger,
                        discard,
                    )
                {
                    return Some(file_rows::Action::Discard);
                }
                None
            })
        })
}
