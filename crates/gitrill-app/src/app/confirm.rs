//! Resolve context menu commands before mutating the active working tree.
use super::*;
use gitrill_git::RevisionTarget;

pub(super) enum Operation {
    Branch(BranchOp),
    Commit(CommitOp),
    Switch,
    Track(String),
    Detach,
    Tag,
}

impl Operation {
    fn resolve(&self, repo: &OpenRepo, name: &str) -> Option<RevisionTarget> {
        let snapshot = &repo.snapshot;
        match self {
            Self::Commit(_) | Self::Detach => Some(RevisionTarget::Commit(name.to_owned())),
            Self::Switch | Self::Branch(_) => snapshot
                .branches
                .iter()
                .find(|b| b.is_local && !b.is_detached_head && !b.is_current && b.name == name)
                .map(|b| RevisionTarget::Local {
                    name: b.name.clone(),
                    oid: b.head.clone(),
                }),
            Self::Track(remote) => snapshot
                .branches
                .iter()
                .find(|b| !b.is_local && b.remote.as_ref() == Some(remote) && b.name == name)
                .map(|b| RevisionTarget::Remote {
                    remote: remote.clone(),
                    name: b.name.clone(),
                    oid: b.head.clone(),
                }),
            Self::Tag => snapshot
                .tags
                .iter()
                .find(|tag| tag.name == name)
                .map(|tag| RevisionTarget::Tag {
                    name: tag.name.clone(),
                    object: tag.object.clone(),
                    commit: tag.sha.clone(),
                }),
        }
    }
}

pub(super) struct Confirmation {
    identity: Option<RevisionTarget>,
    review: Review,
    current: Option<String>,
    operation: Operation,
    target: String,
    subject: String,
}

impl GitRillApp {
    pub(super) fn confirm_history(
        &mut self,
        ui: &mut Ui<'_>,
        waker: &Waker,
        index: usize,
        request: Option<(String, Operation)>,
    ) {
        let repo = &self.repos[index];
        if let Some((target, operation)) = request {
            let subject = repo
                .snapshot
                .commits
                .iter()
                .chain(repo.commits().iter())
                .find(|c| c.sha == target)
                .map(|c| c.subject.clone())
                .unwrap_or_default();
            self.confirmation = Some(Confirmation {
                identity: operation.resolve(repo, &target),
                review: Review::new(repo),
                current: repo.snapshot.branch.clone(),
                operation,
                target,
                subject,
            });
            ui.open_dialog("history-action");
        }
        let Some(mut pending) = self.confirmation.take() else {
            return;
        };
        if !ui.is_dialog_open("history-action")
            || !pending.review.current(self)
            || repo.snapshot.branch != pending.current
        {
            ui.close_dialog("history-action");
            return;
        }
        let (title, notice, toast) = match &pending.operation {
            Operation::Branch(BranchOp::Rebase) => {
                ("branch-rebase", "rebase-notice", "toast-rebased")
            }
            Operation::Branch(_) => ("merge-title", "merge-notice", "toast-merged"),
            Operation::Switch | Operation::Track(_) => {
                ("nav-switch", "nav-switch-hint", "toast-branch-checked-out")
            }
            Operation::Detach | Operation::Tag => (
                "commit-checkout",
                "detach-notice",
                "toast-commit-checked-out",
            ),
            Operation::Commit(CommitOp::Replay(kind)) => replay_labels(*kind),
            Operation::Commit(CommitOp::Edit) => ("edit-subject", "edit-notice", "subject-saved"),
        };
        let mut accepted = false;
        let previous_target = pending.target.clone();
        let mut cancel = false;
        let editing = matches!(pending.operation, Operation::Commit(CommitOp::Edit));
        chrome::dialog(ui, "history-action", t!(title), |ui| {
            ui.column().w_fill().gap(12).children(|ui| {
                ui.text(t!(notice)).muted().w_fill();
                let merge = matches!(
                    pending.operation,
                    Operation::Branch(BranchOp::Merge | BranchOp::MergeNoFF)
                );
                if merge || matches!(pending.operation, Operation::Switch) {
                    let choices: Vec<_> = repo
                        .snapshot
                        .branches
                        .iter()
                        .filter(|b| b.is_local && !b.is_current)
                        .map(|b| (b.name.clone(), b.name.as_str()))
                        .collect();
                    gitrill_ui::theme::field(ui, |ui| {
                        ui.select(&mut pending.target, &choices)
                            .aria_label(t!(if merge {
                                "review-merge"
                            } else {
                                "review-destination"
                            }))
                            .w_fill();
                    });
                }
                let current = pending.operation.resolve(repo, &pending.target);
                if pending.target != previous_target {
                    pending.identity = current.clone();
                }
                let stale = !pending.review.matches(&repo.snapshot)
                    || pending.identity.is_none()
                    || pending.identity != current;
                chrome::review_panel(ui, 0., |ui| {
                    pending.review.show_head(ui, false);
                    let sha = pending.identity.as_ref().map(|target| target.commit());
                    match &pending.operation {
                        Operation::Commit(_) | Operation::Detach => {
                            chrome::review_row(ui, "review-commit", |ui| {
                                ui.text(&pending.target).mono().text_sm().w_fill();
                            });
                            if !editing {
                                chrome::review_subject(ui, &pending.subject);
                            }
                        }
                        Operation::Track(remote) => {
                            chrome::review_ref(
                                ui,
                                "review-target",
                                &format!("{remote}/{}", pending.target),
                                sha,
                            );
                        }
                        op => {
                            let label = match op {
                                Operation::Branch(BranchOp::Rebase) => "review-onto",
                                Operation::Branch(_) => "review-merge",
                                _ => "review-destination",
                            };
                            chrome::review_ref(ui, label, &pending.target, sha);
                        }
                    }
                });
                if merge {
                    let mut no_ff =
                        matches!(pending.operation, Operation::Branch(BranchOp::MergeNoFF));
                    if ui.checkbox(&mut no_ff, t!("merge-noff")).changed() {
                        pending.operation = Operation::Branch(if no_ff {
                            BranchOp::MergeNoFF
                        } else {
                            BranchOp::Merge
                        });
                    }
                } else if editing {
                    gitrill_ui::theme::field(ui, |ui| {
                        ui.text_input(&mut pending.subject)
                            .aria_label(t!("commit-summary"))
                            .w_fill()
                            .autofocus();
                    });
                }
                if stale {
                    ui.alert(t!("checkout-target-changed")).warning();
                }
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    accepted = ui
                        .button(if editing {
                            t!("settings-save")
                        } else {
                            t!(title)
                        })
                        .primary()
                        .disabled(
                            repo.working.mutating
                                || stale
                                || (editing && pending.subject.trim().is_empty()),
                        )
                        .clicked();
                });
            });
        });
        if accepted {
            ui.close_dialog("history-action");
            let repo_root = pending.review.root.clone();
            let Some(identity) = pending.identity else {
                return;
            };
            let target = pending.target;
            if matches!(
                pending.operation,
                Operation::Switch | Operation::Track(_) | Operation::Detach | Operation::Tag
            ) {
                self.clear_view(waker, index);
            }
            let sign = self.prefs.sign_commits;
            let key = self.prefs.signing_key.clone();
            self.run_repo_op_by_root(
                waker,
                &repo_root,
                t!(title),
                t!(toast).to_string(),
                move |git, info| {
                    pending.review.verify(git, info)?;
                    if matches!(
                        pending.operation,
                        Operation::Commit(_) | Operation::Branch(_)
                    ) {
                        identity.verify(git, info)?;
                    }
                    match pending.operation {
                        Operation::Branch(BranchOp::Rebase) => git.rebase(info, identity.commit()),
                        Operation::Branch(op) => {
                            git.merge(info, identity.commit(), op == BranchOp::MergeNoFF)
                        }
                        Operation::Commit(CommitOp::Replay(ReplayKind::CherryPick)) => {
                            git.cherry_pick(info, &target, false)
                        }
                        Operation::Commit(CommitOp::Replay(ReplayKind::Revert)) => {
                            git.revert(info, &target, false)
                        }
                        Operation::Commit(CommitOp::Edit) => git.edit_head_subject(
                            info,
                            &target,
                            &pending.subject,
                            sign,
                            key.as_deref(),
                        ),
                        Operation::Switch
                        | Operation::Detach
                        | Operation::Tag
                        | Operation::Track(_) => git.checkout_reviewed(info, &identity),
                    }
                    .map(|_| ())
                },
            );
        } else if cancel || ui.dialog_dismissed("history-action") {
            ui.close_dialog("history-action");
        } else {
            self.confirmation = Some(pending);
        }
    }
}
