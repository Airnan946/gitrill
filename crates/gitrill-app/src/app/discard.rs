//! Build the file identity on a worker before enabling the destructive button.
use super::*;
use inspector::Read;

pub(super) struct PendingDiscard {
    review: Review,
    description: String,
    all: bool,
    plan: Read<Action>,
}

enum Action {
    Files(gitrill_git::DiscardPlan),
    Lines(Arc<WorkingPreview>, Vec<usize>),
}

impl GitRillApp {
    pub(super) fn begin_discard(&mut self, index: usize, target: DiscardTarget, waker: &Waker) {
        let repo = &self.repos[index];
        let review = Review::new(repo);
        let info = repo.snapshot.info.clone();
        let defaults = self.git_defaults();
        let all = matches!(target, DiscardTarget::All { .. });
        let mut plan = Read::Idle;
        let (description, changes) = match target {
            DiscardTarget::All { changes } => (
                t!("discard-all-hint", count = changes.len()).to_string(),
                changes,
            ),
            DiscardTarget::File { change } => (change.path.clone(), vec![change]),
            DiscardTarget::Lines { preview, rows } => {
                let desc = format!("{} ({})", preview.diff().path, rows.len());
                plan = Read::Ready(Action::Lines(preview, rows));
                (desc, vec![])
            }
        };
        if matches!(plan, Read::Idle) {
            plan.cancellable(waker, move |token| {
                discover_git(defaults)
                    .and_then(|git| git.with_cancel(token).prepare_discard(&info, &changes, all))
                    .map(Action::Files)
                    .map_err(|e| e.to_string())
            });
        }
        self.pending_discard = Some(PendingDiscard {
            review,
            description,
            all,
            plan,
        });
    }

    pub(super) fn discard_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let key = "confirm-discard";
        let Some(mut pending) = self.pending_discard.take() else {
            return;
        };
        if !ui.is_dialog_open(key) || !pending.review.current(self) {
            ui.close_dialog(key);
            return;
        }
        pending.plan.poll();
        let title = if pending.all {
            t!("discard-all")
        } else {
            t!("confirm-discard-title")
        };
        let mut close = false;
        let confirmed = if matches!(pending.plan, Read::Ready(_)) {
            chrome::danger_alert(
                ui,
                key,
                title,
                t!("confirm-discard-desc", target = &pending.description),
                if pending.all {
                    t!("discard-all-submit")
                } else {
                    t!("confirm-discard-confirm")
                },
            )
        } else {
            chrome::dialog(ui, key, title, |ui| {
                match &pending.plan {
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
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    close = ui.button(t!("action-cancel")).ghost().clicked();
                });
            });
            false
        };
        if confirmed {
            let Read::Ready(action) = pending.plan else {
                return;
            };
            let Some(index) = self.active_repo else {
                return;
            };
            if let Action::Lines(preview, _) = &action
                && !self.repos[index]
                    .working
                    .diff
                    .as_ref()
                    .is_some_and(|live| Arc::ptr_eq(live, preview))
            {
                self.pending_toast = Some(t!("diff-selection-expired").to_string());
                return;
            }
            self.spawn_mutation(waker, index, MutationKind::Discard, move |git, info| {
                pending.review.verify(git, info)?;
                match action {
                    Action::Files(plan) => git.discard_reviewed(info, &plan),
                    Action::Lines(preview, rows) => {
                        git.apply_reviewed_lines(info, &preview, LineAction::Discard, &rows)
                    }
                }
            });
        } else if close || ui.dialog_dismissed(key) {
            ui.close_dialog(key);
        } else {
            self.pending_discard = Some(pending);
        }
    }
}
