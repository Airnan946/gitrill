//! Repository tools with a shared modal header and right-aligned actions.
use super::*;
use inspector::Read;

impl ConflictPreview {
    // Display-only placeholders never become part of the editable or staged bytes.
    fn build(content: &str, hunks: &[conflict::ConflictHunk]) -> Self {
        use std::fmt::Write;
        let mut preview = Self::default();
        let mut offset = 0;
        let pending = t!("conflict-pending");
        for (i, h) in hunks.iter().enumerate() {
            preview.text.push_str(&content[offset..h.start]);
            let start = preview.text.len();
            write!(preview.text, "  ⟨ {pending} {} ⟩  ", i + 1).unwrap();
            preview.pending.push(start..preview.text.len());
            preview.text.push('\n');
            offset = h.end;
        }
        preview.text.push_str(&content[offset..]);
        preview
    }
}

impl ConflictEditorDraft {
    fn choose(&mut self, choice: ConflictChoice) {
        let Some(hunk) = self.hunks.get(self.current) else {
            return;
        };
        let old = self.content[hunk.start..hunk.end].to_owned();
        let tail = self.content.len() - hunk.end;
        if conflict::apply_choice_with_width(
            &mut self.content,
            self.current,
            choice,
            self.marker_width,
        ) {
            self.undo.push(ConflictUndo {
                index: self.current,
                replacement: hunk.start..self.content.len() - tail,
                original: old,
            });
            let start = hunk.start;
            self.update_markers();
            self.current = self.current.min(self.hunks.len().saturating_sub(1));
            self.reveal = Some(self.hunks.get(self.current).map_or(start, |h| h.start));
        }
    }

    fn undo_choice(&mut self) {
        if let Some(last) = self.undo.pop() {
            self.content.replace_range(last.replacement, &last.original);
            self.current = last.index;
            self.show_base = false;
            self.update_markers();
            self.reveal = self.hunks.get(self.current).map(|h| h.start);
        }
    }

    fn update_markers(&mut self) {
        self.preview = None;
        self.hunks = conflict::parse_conflicts_with_width(&self.content, self.marker_width);
        self.unresolved = !self.hunks.is_empty()
            || conflict::has_unresolved_markers_with_width(&self.content, self.marker_width);
    }
}

impl GitRillApp {
    pub(super) fn open_rebase(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let Some(repo) = self.active_repo() else {
            return;
        };
        let Some(first) = repo.selected_commit().cloned() else {
            return;
        };
        let info = repo.snapshot.info.clone();
        let defaults = self.git_defaults();
        self.interactive_rebase_repo = Some(info.root.clone());
        self.interactive_rebase_draft
            .cancellable(waker, move |token| {
                discover_git(defaults)
                    .and_then(|git| {
                        let git = git.with_cancel(token);
                        let branch = git.current_branch(&info)?;
                        let head = git
                            .command(&info.root)
                            .args(["rev-parse", "HEAD"])
                            .run()?
                            .into_success()?;
                        let items = git
                            .rebase_commits(&info, &first)?
                            .into_iter()
                            .map(|c| RebaseTodoItem {
                                sha: c.sha,
                                subject: c.subject,
                                action: RebaseAction::Pick,
                            })
                            .collect();
                        Ok(InteractiveRebaseDraft {
                            first,
                            branch,
                            head,
                            items,
                        })
                    })
                    .map_err(|e| e.to_string())
            });
        self.open_repo_dialog(ui, "interactive-rebase");
    }

    pub(super) fn interactive_rebase_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let key = "interactive-rebase";
        if !ui.is_dialog_open(key) {
            return;
        }
        let busy = self.active_repo().is_some_and(|r| r.working.mutating);
        let mut start = false;
        let mut cancel = false;
        self.interactive_rebase_draft.poll();
        let count = match &self.interactive_rebase_draft {
            Read::Ready(d) => d.items.len(),
            _ => 0,
        };
        let height = 216. + (count.clamp(2, 9) * 42) as f32;
        let closed = chrome::wide_dialog(
            ui,
            key,
            t!("interactive-rebase-title"),
            t!("interactive-rebase-title"),
            (700., height),
            |ui| {
                chrome::tool_body(ui, |ui| {
                    let mut valid = false;
                    match &mut self.interactive_rebase_draft {
                        Read::Ready(draft) => {
                            let base = draft.first.parents.first().map_or_else(
                                || t!("interactive-rebase-root").to_string(),
                                |p| p.chars().take(8).collect(),
                            );
                            let first = draft.items.iter().find(|r| r.action != RebaseAction::Drop);
                            valid = first.is_some_and(|item| {
                                !matches!(item.action, RebaseAction::Fixup | RebaseAction::Squash)
                            });
                            if !valid && first.is_some() {
                                ui.alert(t!("rebase-invalid-first")).danger();
                            } else {
                                ui.alert(t!("rebase-warning")).warning();
                            }
                            ui.row().w_fill().items_center().gap(8).children(|ui| {
                                ui.text(t!("interactive-rebase-upstream")).text_sm().muted();
                                ui.text(base).text_sm().mono();
                                ui.spacer();
                                ui.text(draft.branch.as_deref().unwrap_or("HEAD"))
                                    .font_semibold();
                            });
                            if count == 0 {
                                chrome::empty(ui, I::FileGit, t!("interactive-rebase-empty"));
                            }
                            let mut reorder = None;
                            ui.list(count).fill().row_height(42).show(|ui, n| {
                                let item = &mut draft.items[n];
                                let short = item.sha.chars().take(8).collect::<String>();
                                ui.row().fill().gap(10).items_center().children(|ui| {
                                    let menu = ui
                                        .button(t!(item.action.label_key()))
                                        .w(134)
                                        .icon_end(I::ChevronDown)
                                        .ghost()
                                        .response();
                                    ui.dropdown_menu(&menu).children(|ui| {
                                        for action in [
                                            RebaseAction::Pick,
                                            RebaseAction::Reword,
                                            RebaseAction::Edit,
                                            RebaseAction::Squash,
                                            RebaseAction::Fixup,
                                            RebaseAction::Drop,
                                        ] {
                                            let entry = ui.menu_item(t!(action.label_key()));
                                            let entry = if action == item.action {
                                                entry.icon(I::Check)
                                            } else {
                                                entry.icon(match action {
                                                    RebaseAction::Pick => I::GitCommit,
                                                    RebaseAction::Reword => I::FileText,
                                                    RebaseAction::Edit => I::Edit,
                                                    RebaseAction::Squash => I::GitMerge,
                                                    RebaseAction::Fixup => I::Layers,
                                                    RebaseAction::Drop => I::Trash,
                                                })
                                            };
                                            if entry.clicked() {
                                                item.action = action;
                                            }
                                        }
                                    });
                                    ui.text(&short).mono().text_sm().muted();
                                    let danger = ui.theme().danger;
                                    {
                                        let text = ui.text(&item.subject).truncate().w_fill();
                                        if item.action == RebaseAction::Drop {
                                            text.text_color(danger);
                                        }
                                    }
                                    for (name, icon, to) in [
                                        ("rebase-move-up", I::ArrowUp, n.checked_sub(1)),
                                        (
                                            "rebase-move-down",
                                            I::ArrowDown,
                                            (n + 1 < count).then_some(n + 1),
                                        ),
                                    ] {
                                        if ui
                                            .button(format_args!("{} {short}", t!(name)))
                                            .icon(icon)
                                            .icon_only()
                                            .ghost()
                                            .small()
                                            .tooltip(t!(name))
                                            .disabled(to.is_none())
                                            .clicked()
                                            && let Some(to) = to
                                        {
                                            reorder = Some((n, to));
                                        }
                                    }
                                });
                            });
                            if let Some((i, j)) = reorder {
                                draft.items.swap(i, j);
                            }
                        }
                        Read::Failed(e) => {
                            ui.alert(e.as_str()).danger();
                            ui.spacer();
                        }
                        _ => {
                            ui.spinner();
                            ui.spacer();
                        }
                    }
                    chrome::dialog_actions(ui, |ui| {
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        start = ui
                            .button(t!("rebase-start"))
                            .primary()
                            .disabled(busy || !valid)
                            .clicked();
                    });
                });
            },
        );
        if closed || cancel || start {
            ui.close_dialog(key);
            let root = self.interactive_rebase_repo.take();
            let draft = std::mem::take(&mut self.interactive_rebase_draft);
            if start && let (Some(root), Read::Ready(draft)) = (root, draft) {
                let message = t!("rebase-changed").to_string();
                self.run_repo_op_by_root(
                    waker,
                    &root,
                    "git rebase -i",
                    t!("toast-rebased").to_string(),
                    move |git, info| {
                        let head = git
                            .command(&info.root)
                            .args(["rev-parse", "HEAD"])
                            .run()?
                            .into_success()?;
                        if head != draft.head || git.current_branch(info)? != draft.branch {
                            return Err(GitError::Io(message));
                        }
                        let todo: String = draft
                            .items
                            .iter()
                            .map(|item| {
                                format!("{} {} {}\n", item.action.keyword(), item.sha, item.subject)
                            })
                            .collect();
                        git.interactive_rebase(
                            info,
                            draft.first.parents.first().map(String::as_str),
                            &todo,
                        )
                        .map(|_| ())
                    },
                );
            }
        }
    }
}

impl GitRillApp {
    pub(super) fn conflict_editor_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let key = "conflict-editor";
        if !ui.is_dialog_open(key)
            || !self
                .conflict_editor_repo
                .as_ref()
                .is_some_and(|r| r.current(self))
        {
            if self.conflict_editor.take().is_some() {
                ui.close_dialog(key);
            }
            self.conflict_editor_repo = None;
            return;
        }
        let rebasing = self
            .active_repo()
            .is_some_and(|r| r.snapshot.operation == RepoOperation::Rebase);
        let (ours_label, theirs_label) = if rebasing {
            ("conflict-upstream", "conflict-replayed")
        } else {
            ("conflict-ours", "conflict-theirs")
        };
        let branch = self.active_repo().and_then(|r| r.snapshot.branch.clone());
        let Some(d) = self.conflict_editor.as_mut() else {
            ui.close_dialog(key);
            return;
        };
        d.input.poll();
        if d.marker_width == 0
            && let Read::Ready(input) = &mut d.input
        {
            d.marker_width = input.marker_width;
            d.can_edit = input.content.is_some();
            d.choose_side = input.content.is_none()
                || !input.stages.ours_present
                || !input.stages.theirs_present;
            d.content = input.content.take().unwrap_or_default();
            d.update_markers();
            d.reveal = d.hunks.first().map(|h| h.start);
        }
        let Read::Ready(input) = &d.input else {
            let mut close = false;
            chrome::dialog(ui, key, t!("conflict-title"), |ui| {
                match &d.input {
                    Read::Pending(_) => {
                        ui.spinner();
                    }
                    Read::Failed(error) => {
                        ui.text(error.as_str()).text_sm().w_fill();
                    }
                    _ => {
                        ui.text(t!("read-cancelled"));
                    }
                }
                close = ui.button(t!("action-cancel")).clicked();
            });
            if close || ui.dialog_dismissed(key) {
                self.conflict_editor = None;
                self.conflict_editor_repo = None;
                ui.close_dialog(key);
            }
            return;
        };
        let mut edited = false;
        let mut cancel = false;
        let mut save = false;
        let mut choice = None;
        let mut undo = false;
        let mut wrap = self.prefs.wrap_code;
        let hunks = &d.hunks;
        d.current = d.current.min(hunks.len().saturating_sub(1));
        let height = if d.choose_side { 310. } else { 720. };
        let closed = chrome::wide_dialog(
            ui,
            key,
            t!("conflict-title"),
            t!("conflict-title"),
            (if d.choose_side { 700. } else { 980. }, height),
            |ui| {
                chrome::tool_body(ui, |ui| {
                    ui.row()
                        .w_fill()
                        .h(30)
                        .items_center()
                        .gap(8)
                        .children(|ui| {
                            ui.icon(I::FileCode);
                            ui.text(&d.path)
                                .font_semibold()
                                .w_fill()
                                .truncate()
                                .tooltip(&d.path);
                            if d.choose_side {
                                return;
                            }
                            if !hunks.is_empty() {
                                let before = d.current;
                                if hunks.len() > 1
                                    && tool_button(
                                        ui,
                                        "conflict-prev",
                                        I::ChevronLeft,
                                        false,
                                        d.current == 0,
                                    )
                                {
                                    d.current -= 1;
                                }
                                ui.text(format_args!(
                                    "{}  {} / {}",
                                    t!("conflict-hunk"),
                                    d.current + 1,
                                    hunks.len()
                                ))
                                .text_sm();
                                if hunks.len() > 1
                                    && tool_button(
                                        ui,
                                        "conflict-next",
                                        I::ChevronRight,
                                        false,
                                        d.current + 1 == hunks.len(),
                                    )
                                {
                                    d.current += 1;
                                }
                                if before != d.current {
                                    d.reveal = Some(hunks[d.current].start);
                                    d.show_base = false;
                                }
                            }
                            if input.stages.base.is_some()
                                && ui
                                    .button(if d.show_base {
                                        t!("conflict-show-sides")
                                    } else {
                                        t!("conflict-base")
                                    })
                                    .small()
                                    .ghost()
                                    .clicked()
                            {
                                d.show_base ^= true;
                            }
                            wrap_button(ui, &mut wrap);
                        });
                    if d.choose_side {
                        let stages = &input.stages;
                        if !stages.ours_present || !stages.theirs_present {
                            ui.alert(t!("conflict-binary")).warning();
                        } else {
                            ui.text(t!("conflict-binary-pick")).muted().w_fill();
                        }
                        let side_label = |label: &str, present: bool| {
                            if stages.ours_present && stages.theirs_present {
                                return t!(label).to_string();
                            }
                            format!(
                                "{} ({})",
                                t!(label),
                                if present {
                                    t!("conflict-keep")
                                } else {
                                    t!("conflict-delete")
                                }
                            )
                        };
                        ui.segmented(&mut d.side).children(|g| {
                            g.item(
                                Some(ConflictSide::Ours),
                                side_label(ours_label, stages.ours_present),
                            );
                            g.item(
                                Some(ConflictSide::Theirs),
                                side_label(theirs_label, stages.theirs_present),
                            );
                        });
                        if d.can_edit
                            && ui
                                .button(t!("conflict-edit-file"))
                                .small()
                                .ghost()
                                .clicked()
                        {
                            d.side = None;
                            d.choose_side = false;
                        }
                        ui.spacer();
                    } else {
                        let active = hunks.get(d.current);
                        let pane = (ui.window_size().1 * 0.26).clamp(136., 210.);
                        let colors = gitrill_ui::code::conflict_colors(&ui.theme());
                        if d.show_base
                            && let Some(base) = input.stages.base.as_deref()
                        {
                            ui.column().w_fill().h(pane).gap(6).children(|ui| {
                                ui.text(t!("conflict-read-base")).font_semibold();
                                gitrill_ui::code::sources(ui, base, None, wrap);
                            });
                        } else if let Some(h) = active {
                            let label = |r: std::ops::Range<usize>| {
                                d.content[r]
                                    .get(d.marker_width..)
                                    .unwrap_or_default()
                                    .trim()
                            };
                            let left = label(h.start..h.ours.start);
                            let left = if left == "HEAD" {
                                branch.as_deref().unwrap_or(left)
                            } else {
                                left
                            };
                            let right = label(h.theirs.end..h.end);
                            ui.column().w_fill().h(pane).gap(6).children(|ui| {
                                ui.row()
                                    .w_fill()
                                    .h(24)
                                    .gap(gitrill_ui::code::CONFLICT_GUTTER)
                                    .items_center()
                                    .children(|ui| {
                                        for (title, name, ink) in [
                                            (ours_label, left, colors[0]),
                                            (theirs_label, right, colors[1]),
                                        ] {
                                            ui.row().w_fill().gap(8).items_center().children(
                                                |ui| {
                                                    ui.text(t!(title))
                                                        .font_semibold()
                                                        .text_color(ink);
                                                    ui.text(name)
                                                        .mono()
                                                        .text_sm()
                                                        .muted()
                                                        .w_fill()
                                                        .truncate()
                                                        .tooltip(name);
                                                },
                                            );
                                        }
                                    });
                                let empty = t!("conflict-empty").to_string();
                                let source = |r: std::ops::Range<usize>| {
                                    if r.is_empty() {
                                        empty.as_str()
                                    } else {
                                        &d.content[r]
                                    }
                                };
                                ui.key((d.current, hunks.len()), |ui| {
                                    gitrill_ui::code::conflict_sources(
                                        ui,
                                        source(h.ours.clone()),
                                        source(h.theirs.clone()),
                                        wrap,
                                        |ui| {
                                            choice = conflict_choices(ui, colors);
                                        },
                                    );
                                });
                            });
                        }
                        ui.row()
                            .w_fill()
                            .h(28)
                            .gap(10)
                            .items_center()
                            .children(|ui| {
                                ui.text(t!("conflict-result")).font_semibold();
                                if !d.unresolved {
                                    ui.icon(I::Check).size(14).text_color(colors[1]);
                                    ui.text(t!("conflict-ready")).text_sm().muted();
                                } else if let Some(h) = active {
                                    let label = if d.manual {
                                        "conflict-preview"
                                    } else {
                                        "conflict-manual"
                                    };
                                    if ui.button(t!(label)).small().ghost().clicked() {
                                        d.manual ^= true;
                                        d.reveal = Some(h.start);
                                    }
                                }
                                ui.spacer();
                                if !d.undo.is_empty() {
                                    undo = ui
                                        .button(t!("conflict-undo"))
                                        .icon(I::Undo)
                                        .small()
                                        .ghost()
                                        .clicked();
                                }
                            });
                        let previewing = active.is_some() && !d.manual;
                        let preview = previewing.then(|| {
                            d.preview
                                .get_or_insert_with(|| ConflictPreview::build(&d.content, hunks))
                        });
                        let (content, marker) = match preview {
                            Some(p) => (&mut p.text, Some(p.pending[d.current].clone())),
                            None => (&mut d.content, None),
                        };
                        ui.key(("merge-result", previewing), |ui| {
                            gitrill_ui::theme::field(ui, |ui| {
                                let pending = ui.theme().warning.alpha(0.22);
                                let mut editor = ui
                                    .textarea(content)
                                    .aria_label(t!("conflict-content"))
                                    .placeholder(t!("conflict-hint"))
                                    .w_fill()
                                    .h_fill()
                                    .mono();
                                if let Some(range) = &marker {
                                    editor = editor.read_only().highlight(range.clone(), pending);
                                } else if let Some(h) = active {
                                    editor = editor
                                        .highlight(h.ours.clone(), colors[0].alpha(0.19))
                                        .highlight(h.theirs.clone(), colors[1].alpha(0.19));
                                }
                                let response =
                                    if wrap { editor } else { editor.no_wrap() }.response();
                                edited = !previewing && response.changed();
                                if let Some(at) = d.reveal.take() {
                                    let pos = marker.map_or(at, |r| r.start);
                                    ui.select_text(&response, pos..pos);
                                }
                            });
                        });
                    }
                    let unresolved = if d.choose_side {
                        d.side.is_none()
                    } else {
                        d.unresolved || edited
                    };
                    chrome::dialog_actions(ui, |ui| {
                        if !d.choose_side {
                            let hint = if !hunks.is_empty() && !d.manual {
                                "conflict-guide"
                            } else if unresolved && hunks.is_empty() {
                                "conflict-markers"
                            } else {
                                "conflict-draft"
                            };
                            ui.text(t!(hint)).text_sm().muted().truncate();
                        }
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        save = ui
                            .button(t!("conflict-save"))
                            .primary()
                            .disabled(unresolved)
                            .clicked();
                    });
                });
            },
        );
        if edited {
            // Manual edits invalidate the offsets saved by earlier choices.
            d.undo.clear();
            d.update_markers();
        } else if undo {
            d.undo_choice();
        } else if let Some(choice) = choice {
            d.choose(choice);
        }
        if edited || undo || choice.is_some() {
            ui.request_repaint();
        }
        if wrap != self.prefs.wrap_code {
            self.prefs.wrap_code = wrap;
            self.save_preferences();
        }
        if closed || cancel || save {
            ui.close_dialog(key);
            let draft = self.conflict_editor.take();
            let review = self.conflict_editor_repo.take();
            if save
                && let (Some(review), Some(d)) = (review, draft)
                && review.current(self)
                && let Read::Ready(input) = d.input
            {
                let root = review.root.clone();
                self.run_repo_op_by_root(
                    waker,
                    &root,
                    "git add",
                    t!("toast-conflict-resolved").to_string(),
                    move |git, info| {
                        review.verify(git, info)?;
                        git.resolve_reviewed_conflict(info, &input.review, d.side, &d.content)
                    },
                );
            }
        }
    }

    pub(super) fn maintenance_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let key = "maintenance";
        if !ui.is_dialog_open(key) {
            return;
        }
        let Some(draft) = self.maintenance.as_mut() else {
            ui.close_dialog(key);
            return;
        };
        let mut changed = false;
        let mut cancel = false;
        let mut gc = false;
        let mut restore = None;
        let mut clean = false;
        let height = draft.snapshot.as_ref().map_or(386., |s| {
            310. + 32. * s.untracked.len().clamp(2, 7) as f32
                + 34. * s.assumed_unchanged.len().min(3).saturating_sub(1) as f32
        });
        let closed = chrome::wide_dialog(
            ui,
            key,
            t!("maintenance-title"),
            t!("maintenance-title"),
            (560., height),
            |ui| {
                chrome::tool_body(ui, |ui| {
                    changed = ui
                        .checkbox(
                            &mut draft.include_ignored,
                            t!("maintenance-include-ignored"),
                        )
                        .changed();
                    ui.alert(t!("maintenance-warning")).warning();
                    if draft.loading {
                        ui.spinner();
                        ui.spacer();
                    } else if let Some(error) = &draft.error {
                        ui.alert(error).danger();
                        ui.spacer();
                    } else if let Some(snapshot) = &draft.snapshot {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.text(t!("maintenance-untracked")).font_semibold();
                            ui.text(format_args!(
                                "{} / {}",
                                draft.selected.len(),
                                snapshot.untracked.len()
                            ))
                            .text_sm()
                            .muted();
                        });
                        if snapshot.untracked.is_empty() {
                            chrome::empty(ui, I::Check, t!("maintenance-untracked-none"));
                        } else {
                            ui.list(snapshot.untracked.len())
                                .fill()
                                .row_height(32)
                                .show(|ui, n| {
                                    let path = &snapshot.untracked[n];
                                    let mut checked = draft.selected.contains(path);
                                    if ui.checkbox(&mut checked, path).changed() {
                                        if checked {
                                            draft.selected.insert(path.clone());
                                        } else {
                                            draft.selected.remove(path);
                                        }
                                    }
                                });
                        }
                        ui.separator();
                        ui.text(t!("maintenance-assumed")).font_semibold();
                        if snapshot.assumed_unchanged.is_empty() {
                            ui.text(t!("maintenance-assumed-none")).muted();
                        } else {
                            ui.list(snapshot.assumed_unchanged.len())
                                .w(Sizing::FILL)
                                .h((snapshot.assumed_unchanged.len().min(3) * 34) as f32)
                                .row_height(34)
                                .show(|ui, n| {
                                    let path = &snapshot.assumed_unchanged[n];
                                    ui.row().fill().items_center().children(|ui| {
                                        ui.text(path).mono().text_sm().truncate().w_fill();
                                        if ui
                                            .button(format_args!(
                                                "{} {path}",
                                                t!("maintenance-restore")
                                            ))
                                            .small()
                                            .ghost()
                                            .clicked()
                                        {
                                            restore = Some(path.clone());
                                        }
                                    });
                                });
                        }
                    }
                    chrome::dialog_actions(ui, |ui| {
                        gc = ui.button(t!("maintenance-gc")).ghost().clicked();
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        clean = ui
                            .button(t!("maintenance-selected"))
                            .danger()
                            .disabled(draft.selected.is_empty() || changed || draft.loading)
                            .clicked();
                    });
                });
            },
        );
        let root = draft.root.clone();
        let ignored = draft.include_ignored;
        if changed {
            draft.selected.clear();
            draft.snapshot = None;
            draft.error = None;
            draft.loading = true;
            self.spawn_maintenance_load(waker, root, ignored);
            return;
        }
        let review = clean.then(|| {
            let paths = draft
                .selected
                .iter()
                .take(6)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            let message = format!(
                "{}\n{}\n{}{}",
                t!("maintenance-delete-count", count = draft.selected.len()),
                root.display(),
                paths,
                if draft.selected.len() > 6 {
                    "\n…"
                } else {
                    ""
                }
            );
            ((root.clone(), ignored, draft.selected.clone()), message)
        });
        let clean = guard::confirm_change(ui, "review-clean", review).is_some_and(
            |(path, include, files)| path == root && ignored == include && files == draft.selected,
        );
        if closed || cancel || clean || gc || restore.is_some() {
            ui.close_dialog(key);
            let paths = std::mem::take(&mut draft.selected)
                .into_iter()
                .collect::<Vec<_>>();
            self.maintenance = None;
            if clean {
                self.run_repo_op_by_root(
                    waker,
                    &root,
                    "git clean",
                    t!("toast-maintenance-cleaned").to_string(),
                    move |git, info| git.clean_selected(info, ignored, &paths),
                );
            } else if let Some(path) = restore {
                self.run_repo_op_by_root(
                    waker,
                    &root,
                    "git update-index",
                    t!("toast-maintenance-restored").to_string(),
                    move |git, info| git.assume_unchanged(info, &path, false),
                );
            } else if gc {
                self.run_repo_op_by_root(
                    waker,
                    &root,
                    "git gc",
                    t!("toast-gc-complete").to_string(),
                    move |git, info| git.gc(info, false).map(|_| ()),
                );
            }
        }
    }

    pub(super) fn statistics_dialog(&mut self, ui: &mut Ui<'_>) {
        let key = "statistics";
        if !ui.is_dialog_open(key) {
            return;
        }
        let Some(view) = self.statistics.as_ref() else {
            ui.close_dialog(key);
            return;
        };
        let branches = self.active_repo().map_or(0, |repo| {
            repo.snapshot.branches.iter().filter(|b| b.is_local).count()
        });
        let height = view.stats.as_ref().map_or(296., |s| {
            162. + 40. * s.contributors.len().clamp(2, 9) as f32
        });
        let closed = chrome::wide_dialog(
            ui,
            key,
            t!("stats-title"),
            t!("stats-title"),
            (560., height),
            |ui| {
                chrome::tool_body(ui, |ui| {
                    if view.loading {
                        ui.spinner();
                    } else if let Some(error) = &view.error {
                        ui.alert(error).danger();
                    } else if let Some(stats) = &view.stats {
                        ui.row().w_fill().gap(16).items_center().children(|ui| {
                            ui.text(format_args!(
                                "{}: {}",
                                t!("stats-commits"),
                                stats.total_commits
                            ))
                            .font_semibold();
                            ui.text(format_args!("{}: {}", t!("stats-branches"), branches))
                                .muted();
                            ui.text(format_args!(
                                "{}: {}",
                                t!("stats-files"),
                                stats.tracked_files
                            ))
                            .muted();
                        });
                        ui.row()
                            .w_fill()
                            .pt(6)
                            .gap(8)
                            .items_center()
                            .children(|ui| {
                                ui.text(t!("stats-contributors")).font_semibold();
                                ui.text(stats.contributors.len()).text_sm().muted();
                            });
                        if stats.contributors.is_empty() {
                            chrome::empty(ui, I::FileGit, t!("stats-empty"));
                        } else {
                            ui.list(stats.contributors.len())
                                .fill()
                                .row_height(40)
                                .show(|ui, n| {
                                    let c = &stats.contributors[n];
                                    ui.row().fill().gap(10).items_center().children(|ui| {
                                        history::avatar(
                                            ui,
                                            &c.name,
                                            self.customize.picture("", &c.name),
                                        );
                                        ui.text(&c.name).truncate().w_fill();
                                        ui.progress(
                                            c.commits as f64 / stats.total_commits.max(1) as f64,
                                        )
                                        .w(208);
                                        ui.text(c.commits).mono().text_sm().w(46);
                                    });
                                });
                        }
                    }
                });
            },
        );
        if closed {
            self.statistics = None;
        }
    }
}

fn conflict_choices(ui: &mut Ui<'_>, colors: [cpui::Color; 2]) -> Option<ConflictChoice> {
    let theme = ui.theme();
    let mut choice = None;
    for (side, label, tip, ink) in [
        (
            ConflictChoice::Ours,
            "conflict-use-ours",
            "conflict-to-right",
            colors[0],
        ),
        (
            ConflictChoice::Theirs,
            "conflict-use-theirs",
            "conflict-to-left",
            colors[1],
        ),
        (
            ConflictChoice::Both,
            "conflict-use-both",
            "conflict-both-order",
            theme.foreground,
        ),
    ] {
        ui.with_theme(
            cpui::Theme {
                foreground: ink,
                secondary: theme.surface.mix(ink, 0.11),
                secondary_foreground: ink,
                muted: theme.surface.mix(ink, 0.12),
                control_height_sm: 28.,
                ..theme
            },
            |ui| {
                let button = ui.button(t!(label)).w_fill().small().tooltip(t!(tip));
                let button = match side {
                    ConflictChoice::Ours => button.icon_end(I::ArrowRight),
                    ConflictChoice::Theirs => button.icon(I::ArrowLeft),
                    ConflictChoice::Both => button.ghost(),
                };
                if button.clicked() {
                    choice = Some(side);
                }
            },
        );
    }
    choice
}
