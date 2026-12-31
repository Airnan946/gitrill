use super::*;

impl GitRillApp {
    pub(in crate::app) fn branch_create_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("branch-create") {
            return;
        }
        let mut draft = std::mem::take(&mut self.branch_create_draft);
        let mut create = false;
        let mut cancel = false;
        chrome::dialog(ui, "branch-create", t!("branch-create-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                repo_fields::input(ui, "branch-name", &mut draft.name, None);
                repo_fields::input(
                    ui,
                    "branch-start-point",
                    &mut draft.start_point,
                    Some("branch-start-point-placeholder"),
                );
                repo_fields::switch(ui, &mut draft.checkout, "branch-create-checkout");
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("branch-create-submit"))
                        .primary()
                        .disabled(draft.name.trim().is_empty())
                        .clicked()
                    {
                        create = true;
                    }
                });
            });
        });
        self.branch_create_draft = draft;
        if cancel || ui.dialog_dismissed("branch-create") {
            self.branch_create_draft = BranchCreateDraft::default();
            self.branch_create_repo = None;
            ui.close_dialog("branch-create");
            return;
        }
        if create {
            let draft = std::mem::take(&mut self.branch_create_draft);
            let Some(root) = self.branch_create_repo.take() else {
                return;
            };
            ui.close_dialog("branch-create");
            let start = {
                let trimmed = draft.start_point.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            };
            let toast = if draft.checkout {
                format!("{}", t!("toast-branch-created-checkout"))
            } else {
                format!("{}", t!("toast-branch-created"))
            };
            self.run_repo_op_by_root(waker, &root, "git branch", toast, move |git, info| {
                git.create_branch(info, &draft.name, start.as_deref(), draft.checkout)
                    .map(|_| ())
            });
        }
    }

    pub(in crate::app) fn branch_rename_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("branch-rename") {
            return;
        }
        let mut draft = std::mem::take(&mut self.branch_rename_draft);
        let mut rename = false;
        let mut cancel = false;
        chrome::dialog(ui, "branch-rename", t!("branch-rename-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                repo_fields::value(ui, "branch-old-name", &draft.old_name);
                repo_fields::input(ui, "branch-new-name", &mut draft.new_name, None);
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    let invalid =
                        draft.new_name.trim().is_empty() || draft.new_name.trim() == draft.old_name;
                    if ui
                        .button(t!("branch-rename-submit"))
                        .primary()
                        .disabled(invalid)
                        .clicked()
                    {
                        rename = true;
                    }
                });
            });
        });
        self.branch_rename_draft = draft;
        if cancel || ui.dialog_dismissed("branch-rename") {
            self.branch_rename_draft = BranchRenameDraft::default();
            self.branch_rename_repo = None;
            ui.close_dialog("branch-rename");
            return;
        }
        if rename {
            let draft = std::mem::take(&mut self.branch_rename_draft);
            let Some(root) = self.branch_rename_repo.take() else {
                return;
            };
            ui.close_dialog("branch-rename");
            let toast = format!("{}", t!("toast-branch-renamed"));
            self.run_repo_op_by_root(waker, &root, "git branch -m", toast, move |git, info| {
                git.rename_branch(info, &draft.old_name, &draft.new_name)
                    .map(|_| ())
            });
        }
    }

    pub(in crate::app) fn tag_create_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("tag-create") {
            return;
        }
        let mut draft = std::mem::take(&mut self.tag_create_draft);
        let mut create = false;
        let mut cancel = false;
        chrome::dialog(ui, "tag-create", t!("tag-create-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                repo_fields::input(ui, "tag-name", &mut draft.name, None);
                repo_fields::input(ui, "tag-message", &mut draft.message, None);
                repo_fields::input(
                    ui,
                    "tag-target",
                    &mut draft.target,
                    Some("tag-target-placeholder"),
                );
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("tag-create-submit"))
                        .primary()
                        .disabled(draft.name.trim().is_empty())
                        .clicked()
                    {
                        create = true;
                    }
                });
            });
        });
        self.tag_create_draft = draft;
        if cancel || ui.dialog_dismissed("tag-create") {
            self.tag_create_draft = TagCreateDraft::default();
            self.tag_create_repo = None;
            ui.close_dialog("tag-create");
            return;
        }
        if create {
            let draft = std::mem::take(&mut self.tag_create_draft);
            let Some(root) = self.tag_create_repo.take() else {
                return;
            };
            ui.close_dialog("tag-create");
            let target = {
                let trimmed = draft.target.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            };
            let toast = format!("{}", t!("toast-tag-created"));
            self.run_repo_op_by_root(waker, &root, "git tag", toast, move |git, info| {
                git.create_tag(info, &draft.name, Some(&draft.message), target.as_deref())
                    .map(|_| ())
            });
        }
    }

    pub(in crate::app) fn stash_create_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("stash-create") {
            return;
        }
        let mut draft = std::mem::take(&mut self.stash_create_draft);
        let changes = self
            .repos
            .iter()
            .find(|repo| Some(&repo.path) == self.stash_create_repo.as_ref())
            .map_or(&[][..], |repo| repo.snapshot.changes.as_slice());
        let tracked = changes.iter().any(|c| c.worktree != ChangeState::Untracked);
        let untracked = changes.iter().any(|c| c.worktree == ChangeState::Untracked);
        let mut create = false;
        let mut cancel = false;
        chrome::dialog(ui, "stash-create", t!("stash-create-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                repo_fields::input(ui, "stash-message", &mut draft.message, None);
                repo_fields::switch(ui, &mut draft.include_untracked, "stash-include-untracked");
                let eligible = tracked || (untracked && draft.include_untracked);
                if !tracked && !untracked {
                    ui.text(t!("stash-no-changes")).text_sm().muted();
                } else if untracked && !draft.include_untracked {
                    ui.text(t!("stash-untracked-excluded")).text_sm().muted();
                }
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui
                        .button(t!("stash-create-submit"))
                        .primary()
                        .disabled(!eligible)
                        .clicked()
                    {
                        create = true;
                    }
                });
            });
        });
        self.stash_create_draft = draft;
        if cancel || ui.dialog_dismissed("stash-create") {
            self.stash_create_draft = StashCreateDraft::default();
            self.stash_create_repo = None;
            ui.close_dialog("stash-create");
            return;
        }
        if create {
            let draft = std::mem::take(&mut self.stash_create_draft);
            let Some(root) = self.stash_create_repo.take() else {
                return;
            };
            ui.close_dialog("stash-create");
            let toast = format!("{}", t!("toast-stashed"));
            self.run_repo_op_by_root(waker, &root, "git stash push", toast, move |git, info| {
                git.stash_push(info, Some(&draft.message), draft.include_untracked)
                    .map(|_| ())
            });
        }
    }

    pub(in crate::app) fn worktree_create_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("worktree-create") {
            return;
        }
        let mut draft = std::mem::take(&mut self.worktree_create_draft);
        let mut create = false;
        let mut cancel = false;
        chrome::dialog(ui, "worktree-create", t!("worktree-create-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                let valid = draft.check.field(
                    ui,
                    self.worktree_create_repo.as_deref(),
                    &mut draft.path,
                    "worktree-path",
                    forms::Rule::Worktree,
                    None,
                );
                repo_fields::switch(ui, &mut draft.new_branch, "worktree-new-branch");
                repo_fields::input(
                    ui,
                    "worktree-branch",
                    &mut draft.branch,
                    Some("worktree-branch-placeholder"),
                );
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    let invalid = !valid || (draft.new_branch && draft.branch.trim().is_empty());
                    if ui
                        .button(t!("worktree-create-submit"))
                        .primary()
                        .disabled(invalid)
                        .clicked()
                    {
                        create = true;
                    }
                });
            });
        });
        self.worktree_create_draft = draft;
        if cancel || ui.dialog_dismissed("worktree-create") {
            self.worktree_create_draft = WorktreeCreateDraft::default();
            self.worktree_create_repo = None;
            ui.close_dialog("worktree-create");
            return;
        }
        if create {
            let draft = std::mem::take(&mut self.worktree_create_draft);
            let Some(root) = self.worktree_create_repo.take() else {
                return;
            };
            ui.close_dialog("worktree-create");
            let toast = format!("{}", t!("toast-worktree-added"));
            self.run_repo_op_by_root(waker, &root, "git worktree add", toast, move |git, info| {
                let path = std::path::PathBuf::from(draft.path.trim());
                forms::Rule::Worktree.recheck(&info.root.join(&path), false)?;
                git.worktree_add(info, &path, Some(&draft.branch), draft.new_branch)
                    .map(|_| ())
            });
        }
    }

    pub(in crate::app) fn reset_commit_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("reset-commit") {
            return;
        }
        if !self.reset_repo.as_ref().is_some_and(|r| r.current(self)) {
            ui.close_dialog("reset-commit");
            self.reset_repo = None;
            return;
        }
        let mut draft = std::mem::take(&mut self.reset_draft);
        let mut apply = false;
        let mut cancel = false;
        chrome::dialog(ui, "reset-commit", t!("reset-commit-title"), |ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                chrome::review_panel(ui, 0., |ui| {
                    if let Some(review) = &self.reset_repo {
                        review.show_head(ui, true);
                    }
                    ui.separator();
                    chrome::review_row(ui, "reset-target", |ui| {
                        ui.text(&draft.sha).mono().text_sm().w_fill();
                    });
                });
                ui.row().w_fill().gap(6).children(|ui| {
                    if nav_button(ui, t!("reset-soft"), draft.mode == ResetMode::Soft).clicked() {
                        draft.mode = ResetMode::Soft;
                    }
                    if nav_button(ui, t!("reset-mixed"), draft.mode == ResetMode::Mixed).clicked() {
                        draft.mode = ResetMode::Mixed;
                    }
                    if nav_button(ui, t!("reset-hard"), draft.mode == ResetMode::Hard).clicked() {
                        draft.mode = ResetMode::Hard;
                    }
                });
                if draft.mode == ResetMode::Hard {
                    ui.alert(t!("reset-hard-warning")).danger();
                }
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    if ui.button(t!("reset-submit")).danger().clicked() {
                        apply = true;
                    }
                });
            });
        });
        self.reset_draft = draft;
        if cancel || ui.dialog_dismissed("reset-commit") {
            self.reset_draft = ResetDraft::default();
            self.reset_repo = None;
            ui.close_dialog("reset-commit");
            return;
        }
        if apply {
            let draft = std::mem::take(&mut self.reset_draft);
            let Some(review) = self.reset_repo.take() else {
                return;
            };
            ui.close_dialog("reset-commit");
            let root = review.root.clone();
            let toast = format!("{}", t!("toast-reset"));
            self.run_repo_op_by_root(waker, &root, "git reset", toast, move |git, info| {
                review.verify(git, info)?;
                git.reset(info, draft.mode, &draft.sha).map(|_| ())
            });
        }
    }
}
