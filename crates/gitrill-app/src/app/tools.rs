//! Repository tools with a shared modal header and right-aligned actions.
use super::*;
use inspector::Read;

impl ConflictEditorDraft {
    fn update_markers(&mut self) {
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
                ui.column().fill().gap(10).p(16).children(|ui| {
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
                                ui.empty(t!("interactive-rebase-empty"));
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
        let mut wrap = self.prefs.wrap_code;
        let hunks = &d.hunks;
        d.current = d.current.min(hunks.len().saturating_sub(1));
        let height = if d.choose_side { 310. } else { 590. };
        let closed = chrome::wide_dialog(
            ui,
            key,
            t!("conflict-title"),
            t!("conflict-title"),
            (700., height),
            |ui| {
                ui.column().fill().gap(10).p(16).children(|ui| {
                    ui.row()
                        .w_fill()
                        .h(30)
                        .items_center()
                        .gap(8)
                        .children(|ui| {
                            ui.icon(I::FileCode);
                            ui.text(&d.path).font_semibold().w_fill().truncate();
                            if !d.choose_side {
                                wrap_button(ui, &mut wrap);
                                ui.text(format_args!(
                                    "{} {}",
                                    t!("conflict-remaining"),
                                    hunks.len()
                                ))
                                .text_sm()
                                .muted();
                            }
                            if hunks.len() > 1 {
                                if tool_button(
                                    ui,
                                    "conflict-prev",
                                    I::ChevronLeft,
                                    false,
                                    d.current == 0,
                                ) {
                                    d.current -= 1;
                                }
                                ui.text(format_args!("{}/{}", d.current + 1, hunks.len()))
                                    .text_sm();
                                if tool_button(
                                    ui,
                                    "conflict-next",
                                    I::ChevronRight,
                                    false,
                                    d.current + 1 >= hunks.len(),
                                ) {
                                    d.current += 1;
                                }
                            }
                        });
                    if d.choose_side {
                        let stages = &input.stages;
                        if !stages.ours_present || !stages.theirs_present {
                            ui.alert(t!("conflict-binary")).warning();
                        }
                        let side_label = |label: &str, present: bool| {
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
                        let stages = &input.stages;
                        let base = stages.base.as_deref();
                        let n = d.current + 1;
                        let pane = (ui.window_size().1 * 0.19).clamp(100., 146.);
                        let ours = active
                            .map(|h| &d.content[h.ours.clone()])
                            .or(stages.ours.as_deref())
                            .unwrap_or("—");
                        let theirs = active
                            .map(|h| &d.content[h.theirs.clone()])
                            .or(stages.theirs.as_deref())
                            .unwrap_or("—");
                        ui.column().w_fill().h(pane).gap(4).children(|ui| {
                            if d.show_base
                                && let Some(text) = base
                            {
                                ui.text(t!("conflict-read-base")).font_semibold();
                                gitrill_ui::code::sources(ui, text, None, wrap);
                                return;
                            }
                            ui.row().w_fill().h(32).gap(12).children(|ui| {
                                for (label, action, side) in [
                                    (ours_label, "conflict-use-ours", ConflictChoice::Ours),
                                    (theirs_label, "conflict-use-theirs", ConflictChoice::Theirs),
                                ] {
                                    ui.row().fill().items_center().px(10).children(|ui| {
                                        ui.text(t!(label)).font_semibold().w_fill().truncate();
                                        if active.is_some()
                                            && ui
                                                .button(format_args!("{} #{n}", t!(action)))
                                                .small()
                                                .ghost()
                                                .clicked()
                                        {
                                            choice = Some(side);
                                        }
                                    });
                                }
                            });
                            ui.key((n, hunks.len()), |ui| {
                                gitrill_ui::code::sources(ui, ours, Some(theirs), wrap)
                            });
                        });
                        ui.row()
                            .w_fill()
                            .h(32)
                            .gap(8)
                            .items_center()
                            .children(|ui| {
                                ui.text(t!("conflict-result")).font_semibold();
                                if base.is_some()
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
                                    d.show_base = !d.show_base;
                                }
                                ui.spacer();
                                if !d.show_base
                                    && active.is_some()
                                    && ui
                                        .button(format_args!("{} #{n}", t!("conflict-use-both")))
                                        .ghost()
                                        .clicked()
                                {
                                    choice = Some(ConflictChoice::Both);
                                }
                            });
                        gitrill_ui::theme::field(ui, |ui| {
                            let editor = ui
                                .textarea(&mut d.content)
                                .aria_label(t!("conflict-content"))
                                .placeholder(t!("conflict-hint"))
                                .w_fill()
                                .h_fill()
                                .mono();
                            edited = if wrap { editor } else { editor.no_wrap() }.changed();
                        });
                    }
                    let unresolved = if d.choose_side {
                        d.side.is_none()
                    } else {
                        d.unresolved || edited
                    };
                    chrome::dialog_actions(ui, |ui| {
                        if !d.choose_side && unresolved && hunks.is_empty() {
                            ui.text(t!("conflict-markers")).text_sm().muted();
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
        if let Some(choice) = choice {
            conflict::apply_choice_with_width(&mut d.content, d.current, choice, d.marker_width);
            edited = true;
        }
        if edited {
            d.update_markers();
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
                ui.column().fill().p(16).gap(10).children(|ui| {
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
                            ui.empty(t!("maintenance-untracked-none"));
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
                ui.column().fill().p(18).gap(12).children(|ui| {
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
                            ui.empty(t!("stats-empty"));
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
