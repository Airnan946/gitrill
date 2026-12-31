use super::*;

impl GitRillApp {
    pub(in crate::app) fn gitflow_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("gitflow") {
            return;
        }
        let Some(mut draft) = self.gitflow_draft.take() else {
            ui.close_dialog("gitflow");
            return;
        };
        let mut action = None;
        let mut cancel = false;
        let blocked = self
            .active_repo()
            .is_some_and(|repo| repo.snapshot.operation == gitrill_model::RepoOperation::Merge);
        let closed = chrome::wide_dialog(
            ui,
            "gitflow",
            t!("gitflow-title"),
            t!("gitflow-title"),
            (
                512.,
                (if draft.step == FlowStep::Init {
                    204.
                } else if draft.step == FlowStep::Finish && draft.kind != GitFlowKind::Feature {
                    268.
                } else {
                    224.
                }) + if blocked { 96. } else { 0. },
            ),
            |ui| {
                chrome::tool_body(ui, |ui| {
                    ui.scroll().fill().children(|ui| {
                        ui.column().w_fill().gap(12).children(|ui| {
                            if blocked {
                                ui.alert(t!("flow-recover")).warning();
                            }
                            ui.segmented(&mut draft.step).w_fill().children(|s| {
                                s.item(FlowStep::Start, t!("flow-start"));
                                s.item(FlowStep::Finish, t!("flow-finish"));
                                s.item(FlowStep::Init, t!("flow-init"));
                            });
                            if draft.step == FlowStep::Init {
                                ui.text(t!("flow-init-hint")).w_fill().muted();
                            } else {
                                ui.row().w_fill().gap(12).children(|ui| {
                                    ui.column().w(164).gap(6).children(|ui| {
                                        ui.text(t!("flow-kind")).text_sm().muted();
                                        gitrill_ui::theme::field(ui, |ui| {
                                            ui.select(
                                                &mut draft.kind,
                                                &[
                                                    (GitFlowKind::Feature, "feature"),
                                                    (GitFlowKind::Release, "release"),
                                                    (GitFlowKind::Hotfix, "hotfix"),
                                                ],
                                            )
                                            .aria_label(t!("flow-kind"))
                                            .w_fill();
                                        });
                                    });
                                    ui.column().w_fill().gap(6).children(|ui| {
                                        ui.text(t!("gitflow-name")).text_sm().muted();
                                        gitrill_ui::theme::field(ui, |ui| {
                                            ui.text_input(&mut draft.name)
                                                .w_fill()
                                                .aria_label(t!("gitflow-name"));
                                        });
                                    });
                                });
                                if draft.step == FlowStep::Finish
                                    && draft.kind != GitFlowKind::Feature
                                {
                                    repo_fields::input(ui, "gitflow-tag", &mut draft.tag, None);
                                }
                            }
                        });
                    });
                    chrome::dialog_actions(ui, |ui| {
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        let (op, key) = match draft.step {
                            FlowStep::Init => (GitFlowAction::Init, "gitflow-init"),
                            FlowStep::Start => (
                                GitFlowAction::Start(draft.kind),
                                match draft.kind {
                                    GitFlowKind::Feature => "gitflow-start-feature",
                                    GitFlowKind::Release => "gitflow-start-release",
                                    GitFlowKind::Hotfix => "gitflow-start-hotfix",
                                },
                            ),
                            FlowStep::Finish => (
                                GitFlowAction::Finish(draft.kind),
                                match draft.kind {
                                    GitFlowKind::Feature => "gitflow-finish-feature",
                                    GitFlowKind::Release => "gitflow-finish-release",
                                    GitFlowKind::Hotfix => "gitflow-finish-hotfix",
                                },
                            ),
                        };
                        if ui
                            .button(t!(key))
                            .primary()
                            .disabled(
                                blocked
                                    || (draft.step != FlowStep::Init
                                        && draft.name.trim().is_empty()),
                            )
                            .clicked()
                        {
                            action = Some(op);
                        }
                    });
                });
            },
        );
        cancel |= closed;
        let name = draft.name.trim().to_owned();
        let tag = draft.tag.trim().to_owned();
        self.gitflow_draft = Some(draft);
        if cancel || ui.dialog_dismissed("gitflow") {
            self.gitflow_draft = None;
            ui.close_dialog("gitflow");
            return;
        }
        if let Some(action) = action {
            self.gitflow_draft = None;
            ui.close_dialog("gitflow");
            let Some(index) = self.active_repo else {
                return;
            };
            let root = self.repos[index].path.clone();
            match action {
                GitFlowAction::Init => {
                    let toast = format!("{}", t!("toast-gitflow-initialized"));
                    self.run_repo_op_by_root(waker, &root, "git flow init", toast, |git, info| {
                        git.gitflow_init(info).map(|_| ())
                    });
                }
                GitFlowAction::Start(kind) => {
                    let toast = format!("{}", t!("toast-gitflow-started"));
                    let name = name.clone();
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git flow start",
                        toast,
                        move |git, info| git.gitflow_start(info, kind, &name).map(|_| ()),
                    );
                }
                GitFlowAction::Finish(kind) => {
                    let toast = format!("{}", t!("toast-gitflow-finished"));
                    let name = name.clone();
                    let tag = (!tag.is_empty()).then_some(tag.clone());
                    self.run_repo_op_by_root(
                        waker,
                        &root,
                        "git flow finish",
                        toast,
                        move |git, info| {
                            git.gitflow_finish(info, kind, &name, tag.as_deref())
                                .map(|_| ())
                        },
                    );
                }
            }
        }
    }

    pub(in crate::app) fn compare_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("compare") {
            return;
        }
        let Some(mut view) = self.compare.take() else {
            ui.close_dialog("compare");
            return;
        };
        let mut show = false;
        let mut changed = false;
        view.result.poll();
        let mut open_file = None;
        chrome::dialog(ui, "compare", t!("compare-title"), |ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.row().w_fill().items_end().gap(10).children(|ui| {
                    for (key, hint, value) in [
                        ("compare-base", "compare-base-placeholder", &mut view.base),
                        ("compare-head", "compare-head-placeholder", &mut view.head),
                    ] {
                        ui.column().w_fill().gap(6).children(|ui| {
                            ui.text(t!(key)).text_sm().muted();
                            gitrill_ui::theme::field(ui, |ui| {
                                changed |= ui
                                    .text_input(value)
                                    .small()
                                    .w_fill()
                                    .placeholder(t!(hint))
                                    .aria_label(t!(key))
                                    .changed();
                            });
                        });
                    }
                    if tool_button(ui, "nav-swap", I::ArrowLeftRight, false, false) {
                        std::mem::swap(&mut view.base, &mut view.head);
                        changed = true;
                    }
                    if ui.button(t!("compare-show")).primary().small().clicked() {
                        show = true;
                    }
                });
                if changed {
                    view.dirty |= !matches!(view.result, inspector::Read::Idle);
                    view.result = inspector::Read::Idle;
                }
                if view.dirty {
                    ui.text(t!("compare-again")).muted();
                }
                if let inspector::Read::Ready((base, head, changes)) = &view.result {
                    ui.text(format!("{} → {}", &base[..12], &head[..12]))
                        .mono()
                        .text_sm();
                    if changes.is_empty() {
                        chrome::empty(ui, I::FileDiff, t!("compare-empty"));
                    } else {
                        let mut clicked = None;
                        ui.list(changes.len())
                            .row_height(28)
                            .h((changes.len() as f32 * 28.).min(280.))
                            .w(Sizing::Grow(1.0))
                            .show(|ui, index| {
                                let change = &changes[index];
                                let label = format!("{} {}", change.index.badge(), change.path);
                                if ui.button(label).small().w_fill().clicked() {
                                    clicked = Some(index);
                                }
                            });
                        if let Some(index) = clicked {
                            open_file = Some((base.clone(), head.clone(), changes[index].clone()));
                        }
                    }
                } else if !matches!(view.result, inspector::Read::Idle) {
                    view.result.feedback(ui);
                    show |= matches!(view.result, inspector::Read::Idle);
                }
            });
        });
        if let Some((base, head, change)) = open_file {
            self.compare = None;
            ui.close_dialog("compare");
            if let Some(repo_index) = self.active_repo {
                self.open_commit_file_diff(
                    waker,
                    repo_index,
                    inspector::OpenFile {
                        sha: head,
                        parent: Some(base),
                        change,
                        preview: Default::default(),
                    },
                );
                self.open_repo_dialog(ui, "commit-file-diff");
            }
            return;
        }
        if show {
            let base = view.base.trim().to_owned();
            let head = view.head.trim().to_owned();
            if base.is_empty() || head.is_empty() {
                view.dirty = false;
                view.result = inspector::Read::Failed(t!("compare-incomplete").to_string());
                self.compare = Some(view);
                return;
            }
            let Some(index) = self.active_repo else {
                self.compare = Some(view);
                return;
            };
            let info = self.repos[index].snapshot.info.clone();
            let defaults = self.git_defaults();
            view.dirty = false;
            view.result.cancellable(waker, move |token| {
                discover_git(defaults)
                    .and_then(|git| {
                        let git = git.with_cancel(token);
                        let base = git.resolve_revision(&info, &base)?;
                        let head = git.resolve_revision(&info, &head)?;
                        let files = git.compare_revisions(&info, &base, &head)?;
                        Ok((base, head, files))
                    })
                    .map_err(diagnostics::git_error)
            });
        }
        if ui.dialog_dismissed("compare") {
            self.compare = None;
            ui.close_dialog("compare");
        } else {
            self.compare = Some(view);
        }
    }

    pub(in crate::app) fn lfs_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("lfs") {
            return;
        }
        let Some(mut draft) = self.lfs_draft.take() else {
            ui.close_dialog("lfs");
            return;
        };
        let mut track = false;
        draft.dependency.poll();
        if matches!(draft.patterns, inspector::Read::Idle) {
            let root = draft.root.clone();
            draft.patterns.cancellable(waker, move |token| {
                read_lfs_patterns(&root, &token).map_err(|_| t!("lfs-read-failed").to_string())
            });
        }
        let was_pending = matches!(draft.patterns, inspector::Read::Pending(_));
        draft.patterns.poll();
        // Always leave room for the asynchronous dependency warning.
        let extra_rows = match &draft.patterns {
            inspector::Read::Ready(items) => items.len().saturating_sub(1).min(3),
            _ => 0,
        };
        let mut untrack = None;
        let mut cancel = false;
        let closed = chrome::wide_dialog(
            ui,
            "lfs",
            t!("lfs-title"),
            t!("lfs-title"),
            (512., 344. + 34. * extra_rows as f32),
            |ui| {
                chrome::tool_body(ui, |ui| {
                    let changed = repo_fields::row(ui, t!("lfs-pattern"), |ui| {
                        gitrill_ui::theme::field(ui, |ui| {
                            ui.text_input(&mut draft.pattern)
                                .w_fill()
                                .autofocus()
                                .placeholder(t!("lfs-pattern-placeholder"))
                                .aria_label(t!("lfs-pattern"))
                                .changed()
                        })
                    });
                    ui.text(t!("lfs-hint")).text_sm().muted().w_fill();
                    ui.separator();
                    ui.text(t!("lfs-patterns")).font_semibold();
                    if let inspector::Read::Ready(patterns) = &draft.patterns {
                        if changed || was_pending {
                            draft.duplicate = patterns.iter().any(|p| p == draft.pattern.trim());
                        }
                        if patterns.is_empty() {
                            ui.text(t!("lfs-empty")).muted();
                            ui.spacer();
                        } else {
                            ui.list(patterns.len()).row_height(34).fill().show(|ui, n| {
                                let pattern = &patterns[n];
                                ui.row().fill().items_center().gap(8).children(|ui| {
                                    ui.text(pattern).mono().truncate().w_fill().tooltip(pattern);
                                    if ui
                                        .button(format_args!("{} {pattern}", t!("lfs-remove")))
                                        .icon(I::Trash)
                                        .icon_only()
                                        .ghost()
                                        .tooltip(t!("lfs-remove"))
                                        .small()
                                        .clicked()
                                    {
                                        untrack = Some(pattern.clone());
                                    }
                                });
                            });
                        }
                    } else {
                        draft.patterns.feedback(ui);
                        ui.spacer();
                    }
                    // The dependency check finishes independently of the file
                    // read. Shrink the flexible area, keep active controls still.
                    if matches!(draft.dependency, inspector::Read::Failed(_)) {
                        ui.alert(t!("lfs-missing")).warning();
                    }
                    chrome::dialog_actions(ui, |ui| {
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        if matches!(draft.patterns, inspector::Read::Ready(_)) {
                            track = ui
                                .button(t!("lfs-track"))
                                .primary()
                                .disabled(draft.pattern.trim().is_empty() || draft.duplicate)
                                .clicked();
                        }
                    });
                });
            },
        );
        cancel |= closed;
        let root = draft.root.clone();
        let pattern = draft.pattern.trim().to_owned();
        self.lfs_draft = Some(draft);
        if cancel || ui.dialog_dismissed("lfs") {
            self.lfs_draft = None;
            ui.close_dialog("lfs");
            return;
        }
        if track {
            self.lfs_draft = None;
            ui.close_dialog("lfs");
            let toast = format!("{}", t!("toast-lfs-tracked"));
            self.run_repo_op_by_root(waker, &root, "git lfs track", toast, move |git, info| {
                git.lfs_track(info, &pattern).map(|_| ())
            });
            return;
        }
        let request = untrack.map(|pattern| {
            let message = format!("{}\n{}", root.display(), pattern);
            ((root.clone(), pattern), message)
        });
        if let Some((target, pattern)) = guard::confirm_change(ui, "review-lfs", request)
            && target == root
        {
            self.lfs_draft = None;
            ui.close_dialog("lfs");
            let toast = format!("{}", t!("toast-lfs-removed"));
            self.run_repo_op_by_root(waker, &root, "git lfs untrack", toast, move |git, info| {
                git.lfs_untrack(info, &pattern).map(|_| ())
            });
        }
    }
}
