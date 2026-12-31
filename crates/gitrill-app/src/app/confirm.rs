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
                if matches!(pending.operation, Operation::Branch(_)) {
                    ui.text(format!(
                        "{}  {} [{}]",
                        t!("review-local"),
                        pending.current.as_deref().unwrap_or("HEAD"),
                        pending
                            .review
                            .head
                            .as_deref()
                            .unwrap_or("")
                            .chars()
                            .take(12)
                            .collect::<String>()
                    ))
                    .w_fill()
                    .font_semibold();
                } else {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.icon(I::GitBranch);
                        ui.text(pending.current.as_deref().unwrap_or("HEAD"))
                            .font_semibold()
                            .truncate();
                    });
                }
                ui.text(t!(notice)).muted().w_fill();
                match &mut pending.operation {
                    Operation::Branch(op) if *op != BranchOp::Rebase => {
                        let choices: Vec<_> = repo
                            .snapshot
                            .branches
                            .iter()
                            .filter(|b| b.is_local && !b.is_current)
                            .map(|b| (b.name.clone(), b.name.as_str()))
                            .collect();
                        gitrill_ui::theme::field(ui, |ui| {
                            ui.select(&mut pending.target, &choices).w_fill();
                        });
                        ui.text(format!("{}  {}", t!("review-merge"), pending.target))
                            .w_fill()
                            .font_semibold();
                        let mut no_ff = *op == BranchOp::MergeNoFF;
                        if ui.checkbox(&mut no_ff, t!("merge-noff")).changed() {
                            *op = if no_ff {
                                BranchOp::MergeNoFF
                            } else {
                                BranchOp::Merge
                            };
                        }
                    }
                    Operation::Commit(_) => {
                        ui.text(&pending.target).mono().muted().text_sm();
                        if editing {
                            gitrill_ui::theme::field(ui, |ui| {
                                ui.text_input(&mut pending.subject)
                                    .aria_label(t!("commit-summary"))
                                    .w_fill()
                                    .autofocus();
                            });
                        } else {
                            ui.text(&pending.subject)
                                .font_semibold()
                                .w_fill()
                                .line_clamp(3);
                        }
                    }
                    Operation::Switch => {
                        let choices: Vec<_> = repo
                            .snapshot
                            .branches
                            .iter()
                            .filter(|b| b.is_local && !b.is_current)
                            .map(|b| (b.name.clone(), b.name.as_str()))
                            .collect();
                        gitrill_ui::theme::field(ui, |ui| {
                            ui.select(&mut pending.target, &choices).w_fill();
                        });
                    }
                    Operation::Track(remote) => {
                        ui.text(format_args!("{remote}/{}", pending.target))
                            .font_semibold()
                            .w_fill();
                    }
                    _ => {
                        ui.text(&pending.target).font_semibold().w_fill();
                    }
                }
                let current = pending.operation.resolve(repo, &pending.target);
                if pending.target != previous_target {
                    pending.identity = current.clone();
                }
                let stale = !pending.review.matches(&repo.snapshot)
                    || pending.identity.is_none()
                    || pending.identity != current;
                if stale {
                    ui.alert(t!("checkout-target-changed")).warning();
                } else if let Some(target) = &pending.identity
                    && !matches!(target, RevisionTarget::Commit(_))
                {
                    ui.text(target.commit()).mono().text_sm().muted().truncate();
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
