//! Keep the checkout selected when the user entered amend mode.
use super::*;

#[derive(Debug)]
pub(crate) struct Draft {
    pub(super) review: Review,
    previous: String,
    stale: bool,
}

impl Draft {
    pub(super) fn is_stale(&self) -> bool {
        self.stale
    }

    pub(super) fn refresh(&mut self, snapshot: &gitrill_state::RepoSnapshot) {
        // A second refresh back to the old HEAD must not re-enable an editor
        // after it has already observed a different target.
        self.stale |= !self.review.matches(snapshot);
    }
}

pub(super) fn editor(
    ui: &mut Ui<'_>,
    repo: &OpenRepo,
    draft: &mut Option<Draft>,
    message: &mut String,
) {
    let mut enabled = draft.is_some();
    if (enabled || repo.snapshot.head.is_some())
        && ui.checkbox(&mut enabled, t!("commit-amend")).changed()
    {
        if let Some(old) = draft.take() {
            *message = old.previous;
        } else {
            *draft = Some(Draft {
                review: Review::new(repo),
                previous: std::mem::take(message),
                stale: false,
            });
            // An empty editor means --no-edit. Never use the selected history
            // row's message unless it belongs to the exact HEAD being amended.
            if repo.detail.sha == repo.snapshot.head
                && let Some(detail) = &repo.detail.detail
            {
                *message = detail.message.clone();
            }
        }
    }
}

pub(super) fn target(ui: &mut Ui<'_>, repo: &OpenRepo, draft: &mut Option<Draft>) -> bool {
    let Some(draft) = draft else { return true };
    let old = draft.review.summary();
    ui.text(&old).text_sm().w_fill().truncate().tooltip(&old);
    if repo.working.amend_refresh_failed {
        ui.alert(t!("amend-refresh-failed")).warning();
        return false;
    }
    if !draft.stale {
        return true;
    }
    let current = Review::new(repo);
    let new = current.summary();
    ui.text(format_args!("→ {new}"))
        .text_sm()
        .w_fill()
        .truncate()
        .tooltip(&new);
    ui.alert(t!("amend-target-changed")).warning();
    if ui
        .button(t!("amend-reselect"))
        .small()
        .w_fill()
        .disabled(repo.working.mutating || repo.snapshot.head.is_none())
        .clicked()
    {
        draft.review = current;
        draft.stale = false;
    }
    false
}
