use super::*;

impl WorkingPane {
    pub(super) fn changes(&mut self, ui: &mut Ui<'_>, repo: &OpenRepo, controls: &mut Controls) {
        let theme = ui.theme();
        ui.column().fill().bg(theme.surface).children(|ui| {
            ui.row().w_fill().p(6).children(|ui| {
                repo_fields::picker_row(ui, |ui| {
                    let (input, cleared) = repo_fields::search_input(
                        ui,
                        &mut self.query,
                        "working-search",
                        "working-search",
                        "repo-clear",
                        false,
                    );
                    if input.changed() || cleared {
                        self.sections = None;
                    }
                    let (key, icon, next) = if self.change_view == ChangeViewMode::List {
                        ("changes-tree", I::ListTree, ChangeViewMode::Tree)
                    } else {
                        ("changes-list", I::List, ChangeViewMode::List)
                    };
                    if tool_button(ui, key, icon, false, false) {
                        self.change_view = next;
                        self.sections = None;
                    }
                });
            });
            let changes = &repo.snapshot.changes;
            let rebuilding = self.sections.is_none();
            let rows = self.sections.get_or_insert_with(|| {
                let q = self.query.trim().to_lowercase();
                let expanded = BTreeSet::new();
                let rows = [false, true].map(|staged| {
                    selection::Rows::new(filtered_change_rows(
                        changes,
                        self.change_view,
                        if q.is_empty() {
                            &self.collapsed_dirs
                        } else {
                            &expanded
                        },
                        |c| {
                            let belongs = if staged {
                                c.index != ChangeState::None && !c.is_conflicted()
                            } else {
                                c.worktree != ChangeState::None || c.is_conflicted()
                            };
                            belongs && (q.is_empty() || c.path.to_lowercase().contains(&q))
                        },
                    ))
                });
                self.selection.reconcile(&rows, changes);
                rows
            });
            let mut invalidate = false;
            let many_unstaged = rows[0].items.len() > 3;
            for (staged, rows) in [(false, &rows[0]), (true, &rows[1])] {
                let closed = &mut self.collapsed[usize::from(staged)];
                self.selection.header(
                    ui,
                    repo,
                    staged,
                    closed,
                    (!self.query.trim().is_empty()).then_some(rows.files),
                    &mut self.action,
                );
                if *closed {
                    self.selection.close_side(staged);
                    continue;
                }
                let list = ui.list(rows.items.len()).row_height(file_rows::HEIGHT);
                let list = if rows.items.len() <= 3 && (!staged || many_unstaged) {
                    list.h(rows.items.len() as f32 * file_rows::HEIGHT)
                } else {
                    list.fill()
                };
                let area = list.show(|ui, n| match &rows.items[n] {
                    ChangeRow::Directory {
                        depth,
                        path,
                        name,
                        count,
                    } => {
                        let closed =
                            self.query.trim().is_empty() && self.collapsed_dirs.contains(path);
                        let label =
                            format!("{} {} ({count})", if closed { "▸" } else { "▾" }, name);
                        ui.row()
                            .fill()
                            .items_center()
                            .pl((*depth).min(8) as f32 * 14.0)
                            .children(|ui| {
                                let r = sidebar::compact_folder(
                                    ui,
                                    &label,
                                    &format!("{name} ({count})"),
                                    closed,
                                );
                                if self.query.trim().is_empty() && sidebar::activated(ui, &r) {
                                    if !self.collapsed_dirs.remove(path) {
                                        self.collapsed_dirs.insert(path.clone());
                                    }
                                    invalidate = true;
                                }
                            });
                    }
                    ChangeRow::File {
                        depth,
                        change_index,
                    } => {
                        let i = *change_index;
                        let change = &changes[i];
                        let state = if staged {
                            change.index
                        } else {
                            change.worktree
                        };
                        let name = if self.change_view == ChangeViewMode::Tree {
                            change.path.rsplit('/').next().unwrap_or(&change.path)
                        } else {
                            &change.path
                        };
                        let label = format!("{} {name}", state.badge());
                        let active = if self.selection.len(staged) > 0 {
                            self.selection.contains(staged, change)
                        } else {
                            self.selected == Some(i) && self.staged == staged
                        };
                        let actions = !change.is_conflicted();
                        ui.stack().fill().px(4).children(|ui| {
                            let (response, hover) = file_rows::FileRow {
                                path: &change.path,
                                state,
                                depth: (self.change_view == ChangeViewMode::Tree).then_some(*depth),
                                active,
                                counts: repo.line_stats.get(staged, &change.path),
                            }
                            .show(ui, &label, actions);
                            let input = ui.input();
                            if response.double_clicked()
                                && actions
                                && !repo.working.mutating
                                && self.selection.contains(staged, change)
                                && !(input.command || input.shift)
                            {
                                self.action = Some(WorkingAction::Bulk {
                                    changes: vec![change.clone()],
                                    staged,
                                });
                            }
                            if sidebar::activated(ui, &response) || response.secondary_clicked() {
                                if !response.secondary_clicked()
                                    || !self.selection.contains(staged, change)
                                {
                                    self.selection.click(
                                        staged,
                                        rows,
                                        changes,
                                        change,
                                        ui.input().command,
                                        ui.input().shift,
                                    );
                                }
                                controls.events.new_change = Some(i);
                                self.selected_side = Some(staged);
                            }
                            if !change.is_conflicted()
                                && !repo.working.mutating
                                && ui.drag_source(&response, || selection::Drag {
                                    session: repo.session,
                                    staged,
                                    changes: self.selection.targets(changes, staged, change),
                                })
                            {
                                ui.drag_preview(|ui| {
                                    ui.text(&change.path);
                                });
                            }
                            if actions {
                                let hint = self.selection.label(staged, change);
                                match file_rows::actions(
                                    ui,
                                    &change.path,
                                    staged,
                                    &hint,
                                    hover,
                                    repo.working.mutating,
                                ) {
                                    Some(file_rows::Action::StageToggle) => {
                                        self.action =
                                            Some(self.selection.action(repo, staged, change));
                                    }
                                    Some(file_rows::Action::Discard) => {
                                        self.pending_discard = Some(DiscardTarget::File {
                                            change: change.clone(),
                                        });
                                    }
                                    None => {}
                                }
                            }
                            ui.context_menu(&response).children(|ui| {
                                working_change_menu(
                                    &self.selection,
                                    ui,
                                    repo,
                                    Some(i),
                                    &mut WorkingMenuOutput {
                                        working_action: &mut self.action,
                                        pending_discard: &mut self.pending_discard,
                                        copy_path: &mut controls.events.copy_path,
                                        open_conflict: &mut self.open_conflict,
                                        assume_path: &mut self.assume_path,
                                    },
                                );
                            });
                        });
                    }
                });
                selection::receive(ui, &area, repo, staged, &mut self.action);
            }
            // Check only rebuilt rows. Stable frames stay independent of list size.
            if let Some(i) = self.selected
                && (self.collapsed[self.staged as usize]
                    || (rebuilding
                        && !rows[self.staged as usize].items.iter().any(
                            |r| matches!(r,ChangeRow::File{change_index,..} if *change_index==i),
                        )))
            {
                self.selected = None;
                self.awaiting_pick = true;
                self.selected_rows.clear();
                self.pending_scroll_row = None;
            }
            if invalidate {
                self.sections = None;
            }

            ui.separator();
            let editor_height = match self.amend_draft.as_ref() {
                Some(draft) if draft.is_stale() || repo.working.amend_refresh_failed => 332,
                Some(_) => 220,
                None => 192,
            };
            ui.column()
                .w_fill()
                .h(editor_height)
                .p(10)
                .gap(8)
                .children(|ui| {
                    repo_fields::picker_row(ui, |ui| {
                        let mut summary = self
                            .commit_message
                            .lines()
                            .next()
                            .unwrap_or_default()
                            .to_string();
                        if ui
                            .text_input(&mut summary)
                            .unframed()
                            .w_fill()
                            .aria_label(t!("commit-message-placeholder"))
                            .placeholder(t!("commit-summary"))
                            .changed()
                        {
                            let end = self
                                .commit_message
                                .find('\n')
                                .unwrap_or(self.commit_message.len());
                            self.commit_message.replace_range(..end, &summary);
                        }
                        let menu = ui
                            .button(t!("commit-type"))
                            .icon(I::ChevronDown)
                            .icon_only()
                            .small()
                            .ghost()
                            .tooltip(t!("commit-type"))
                            .response();
                        ui.dropdown_menu(&menu).children(|ui| {
                            let mut kind = CommitType::from_message(&self.commit_message);
                            let previous = kind;
                            let types = [
                                (CommitType::None, t!("commit-type-none")),
                                (CommitType::Feat, t!("commit-type-feat")),
                                (CommitType::Fix, t!("commit-type-fix")),
                                (CommitType::Docs, t!("commit-type-docs")),
                                (CommitType::Style, t!("commit-type-style")),
                                (CommitType::Refactor, t!("commit-type-refactor")),
                                (CommitType::Perf, t!("commit-type-perf")),
                                (CommitType::Test, t!("commit-type-test")),
                                (CommitType::Build, t!("commit-type-build")),
                                (CommitType::Ci, t!("commit-type-ci")),
                                (CommitType::Chore, t!("commit-type-chore")),
                                (CommitType::Revert, t!("commit-type-revert")),
                            ];

                            for (value, name) in types {
                                if ui.menu_item(name).icon(I::GitCommit).clicked() {
                                    kind = value;
                                }
                            }
                            if kind != previous {
                                self.commit_message = apply_commit_type(&self.commit_message, kind);
                            }
                        });
                    });
                    let mut body = self
                        .commit_message
                        .split_once('\n')
                        .map_or("", |(_, s)| s.strip_prefix('\n').unwrap_or(s))
                        .to_owned();
                    if gitrill_ui::theme::field(ui, |ui| {
                        ui.textarea(&mut body)
                            .h_fill()
                            .w_fill()
                            .aria_label(t!("commit-body"))
                            .placeholder(t!("commit-body"))
                            .changed()
                    }) {
                        self.commit_message.truncate(
                            self.commit_message
                                .find('\n')
                                .unwrap_or(self.commit_message.len()),
                        );
                        if !body.is_empty() {
                            self.commit_message.push_str("\n\n");
                            self.commit_message.push_str(&body);
                        }
                    }
                    amend::editor(ui, repo, &mut self.amend_draft, &mut self.commit_message);
                    let amend = self.amend_draft.is_some();
                    let valid_target = amend::target(ui, repo, &mut self.amend_draft);
                    let n = repo.working.counts.staged;
                    let key = if amend {
                        "amend-button"
                    } else {
                        "commit-button"
                    };
                    let label = format!(
                        "{} {} ({n})",
                        t!(key),
                        chrome::clipped(repo.snapshot.branch.as_deref().unwrap_or("HEAD"), 14)
                    );
                    let disabled = repo.working.mutating
                        || !valid_target
                        || (!amend && n == 0)
                        || (!(amend && self.commit_message.trim().is_empty())
                            && self
                                .commit_message
                                .lines()
                                .next()
                                .is_none_or(|s| s.trim().is_empty()))
                        || repo.working.counts.conflicts > 0;
                    if ui
                        .button(label)
                        .aria_label(t!(key))
                        .primary()
                        .icon(I::GitBranch)
                        .w_fill()
                        .disabled(disabled)
                        .clicked()
                    {
                        self.action = Some(WorkingAction::Commit {
                            message: self.commit_message.clone(),
                            amend,
                        });
                    }
                });
            if let Some(error) = &repo.working.mutation_error {
                ui.alert(error.as_str()).danger();
            }
        });
    }
}
