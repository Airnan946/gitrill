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
                    let blocks = &repo.working.diff_blocks;
                    let multiple = blocks.len() > 1 && !change.is_conflicted();
                    let width = ui.available_width();
                    let compact = width < 560.;
                    self.hunk_index = self.hunk_index.min(blocks.len().saturating_sub(1));
                    ui.row()
                        .w_fill()
                        .px(if compact { 5 } else { 10 })
                        .h(38)
                        .gap(if compact { 1 } else { 4 })
                        .items_center()
                        .children(|ui| {
                            ui.text(&change.path)
                                .text_sm()
                                .tooltip(&change.path)
                                .font_semibold()
                                .truncate()
                                .w_fill();
                            if change.worktree != ChangeState::None
                                && change.index != ChangeState::None
                            {
                                if width < 398. || (multiple && compact) {
                                    let next = if staged {
                                        "diff-switch-unstaged"
                                    } else {
                                        "diff-switch-staged"
                                    };
                                    if tool_button(ui, next, I::ArrowLeftRight, false, false) {
                                        self.staged = !staged;
                                        self.staged_changed = true;
                                    }
                                } else {
                                    self.staged_changed |= ui
                                        .segmented(&mut self.staged)
                                        .small()
                                        .aria_label(t!("diff-stage-view"))
                                        .children(|group| {
                                            group.item(false, t!("diff-unstaged"));
                                            group.item(true, t!("diff-staged"));
                                        });
                                }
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
                            if !change.is_conflicted() {
                                let label = self.selection.label(staged, change);
                                let button = ui
                                    .button(&label)
                                    .tooltip(&label)
                                    .ghost()
                                    .icon(if staged { I::Minus } else { I::Plus })
                                    .small()
                                    .disabled(repo.working.mutating);
                                if (if compact { button.icon_only() } else { button }).clicked() {
                                    self.action = Some(self.selection.action(repo, staged, change));
                                }
                                if !staged
                                    && tool_button(
                                        ui,
                                        "diff-discard-file",
                                        I::Trash,
                                        false,
                                        repo.working.mutating,
                                    )
                                {
                                    self.pending_discard = Some(DiscardTarget::File {
                                        change: change.clone(),
                                    });
                                }
                            }
                            if let Some(model) = &repo.working.diff_model {
                                if multiple {
                                    let prev = tool_button(
                                        ui,
                                        "diff-prev-hunk",
                                        I::ArrowUp,
                                        false,
                                        self.hunk_index == 0,
                                    );
                                    ui.text(format_args!(
                                        "{}/{}",
                                        self.hunk_index + 1,
                                        blocks.len()
                                    ))
                                    .text_sm()
                                    .muted();
                                    let next = tool_button(
                                        ui,
                                        "diff-next-hunk",
                                        I::ArrowDown,
                                        false,
                                        self.hunk_index + 1 == blocks.len(),
                                    );
                                    if prev || next {
                                        if prev {
                                            self.hunk_index -= 1;
                                        } else {
                                            self.hunk_index += 1;
                                        }
                                        self.pending_scroll_row = diff::block_start(
                                            model,
                                            blocks[self.hunk_index][0],
                                            controls.single_column,
                                        );
                                    }
                                }
                                self.open_goto_line = ui
                                    .button(t!("goto-line"))
                                    .icon(I::Hash)
                                    .icon_only()
                                    .small()
                                    .ghost()
                                    .tooltip(format!(
                                        "{}  {}",
                                        t!("goto-line"),
                                        Shortcut::command('g')
                                    ))
                                    .clicked();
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
                                if change.is_conflicted() {
                                    self.selected_rows.clear();
                                    ui.text(t!("conflict-line-disabled")).text_sm().muted();
                                } else if !preview.line_editable() {
                                    ui.text(t!("diff-line-disabled")).text_sm().muted();
                                }
                                if model.rows.is_empty() {
                                    chrome::empty(ui, I::FileDiff, t!("repo-diff-empty"));
                                } else {
                                    ui.separator();
                                    let can_edit = !change.is_conflicted()
                                        && preview.line_editable()
                                        && (staged || change.worktree != ChangeState::Deleted);
                                    let response = diff::preview_with_hunks(
                                        ui,
                                        model,
                                        &mut self.selected_rows,
                                        diff::Options {
                                            folds: Some(&mut self.folds),
                                            single: controls.single_column,
                                            wrap: controls.wrap,
                                            selectable: can_edit,
                                            highlighted: multiple
                                                .then(|| blocks[self.hunk_index].as_slice()),
                                            jump: self.pending_scroll_row.take(),
                                        },
                                        blocks,
                                    );
                                    if !can_edit {
                                        return;
                                    }
                                    let busy = repo.working.mutating;
                                    let document = model.rows.as_ptr() as usize;
                                    let (action, block) = if !self.selected_rows.is_empty() {
                                        if response.text_active {
                                            return;
                                        }
                                        let action =
                                            ui.key((document, staged, "selected-lines"), |ui| {
                                                selected_actions(
                                                    ui,
                                                    &response.list,
                                                    staged,
                                                    busy,
                                                    &mut self.selected_rows,
                                                )
                                            });
                                        (action, None)
                                    } else if let Some(hit) = response.hover {
                                        let action = ui.key((document, staged, hit.index), |ui| {
                                            row_actions(ui, hit.anchor, staged, busy, None)
                                        });
                                        (action, Some(hit.index))
                                    } else {
                                        return;
                                    };
                                    if let Some(action) = action {
                                        let rows = match block {
                                            Some(i) => blocks[i].clone(),
                                            None => self.selected_rows.iter().copied().collect(),
                                        };
                                        match action {
                                            file_rows::Action::StageToggle => {
                                                self.action = Some(WorkingAction::Rows {
                                                    staged,
                                                    preview: preview.clone(),
                                                    rows,
                                                });
                                            }
                                            file_rows::Action::Discard => {
                                                self.pending_discard = Some(DiscardTarget::Lines {
                                                    preview: preview.clone(),
                                                    rows,
                                                });
                                            }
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

fn line_toggle(staged: bool) -> (&'static str, I) {
    if staged {
        ("diff-unstage-lines", I::Minus)
    } else {
        ("diff-stage-lines", I::Plus)
    }
}

fn selected_actions(
    ui: &mut Ui<'_>,
    list: &cpui::Response,
    staged: bool,
    busy: bool,
    selected: &mut BTreeSet<usize>,
) -> Option<file_rows::Action> {
    if let Some(action) = ui.context_menu(list).children(|ui| {
        let (label, icon) = line_toggle(staged);
        if ui.menu_item(t!(label)).icon(icon).disabled(busy).clicked() {
            return Some(file_rows::Action::StageToggle);
        }
        if !staged
            && ui
                .menu_item(t!("diff-discard-lines"))
                .icon(I::Undo)
                .danger()
                .disabled(busy)
                .clicked()
        {
            return Some(file_rows::Action::Discard);
        }
        if ui
            .menu_item(t!("diff-clear-lines"))
            .icon(I::Close)
            .clicked()
        {
            selected.clear();
        }
        None
    }) {
        return action;
    }
    let rect = list.rect();
    if rect.h < 42. {
        return None;
    }
    let anchor = cpui::Rect::new(rect.x, rect.y + rect.h - 42., rect.w, 32.);
    row_actions(ui, anchor, staged, busy, Some(selected))
}

fn row_actions(
    ui: &mut Ui<'_>,
    row: cpui::Rect,
    staged: bool,
    busy: bool,
    selected: Option<&mut BTreeSet<usize>>,
) -> Option<file_rows::Action> {
    let (key, tip, icon) = if selected.is_some() {
        let (label, icon) = line_toggle(staged);
        (label, label, icon)
    } else if staged {
        ("quick-unstage", "diff-unstage-hunk", I::Minus)
    } else {
        ("quick-stage", "diff-stage-hunk", I::Plus)
    };
    let (discard_key, discard_tip) = if selected.is_some() {
        ("diff-discard-lines", "diff-discard-lines")
    } else {
        ("confirm-discard-confirm", "diff-discard-hunk")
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
    let discard = measure(discard_key);
    let width = stage
        + if staged { 0. } else { discard + 1. }
        + 4.
        + if selected.is_some() { 30. } else { 0. };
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
                if !staged && button(ui, discard_key, discard_tip, I::Undo, theme.danger, discard) {
                    return Some(file_rows::Action::Discard);
                }
                if let Some(selected) = selected
                    && tool_button(ui, "diff-clear-lines", I::Close, false, false)
                {
                    selected.clear();
                }
                None
            })
        })
}
