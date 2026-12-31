//! Confirmation data belongs to the original tab and must survive watcher updates.
use super::*;

#[derive(Clone, Debug)]
pub(super) struct Review {
    pub root: PathBuf,
    session: u64,
    branch: Option<String>,
    pub(super) head: Option<String>,
    subject: String,
    operation: gitrill_git::OperationState,
}

impl Review {
    pub fn new(repo: &OpenRepo) -> Self {
        let s = &repo.snapshot;
        Self {
            root: repo.path.clone(),
            session: repo.session,
            branch: s.branch.clone(),
            head: s.head.clone(),
            subject: s.head_subject.clone(),
            operation: s.operation_state.clone(),
        }
    }
    pub fn verify(&self, git: &Git, info: &gitrill_git::RepoInfo) -> Result<(), GitError> {
        if self.root != info.root || self.operation != git.operation_state(info)? {
            return Err(GitError::OperationChanged);
        }
        git.verify_checkout(info, self.branch.as_deref(), self.head.as_deref())
    }
    pub fn matches(&self, snapshot: &gitrill_state::RepoSnapshot) -> bool {
        self.root == snapshot.info.root
            && self.head == snapshot.head
            && self.branch == snapshot.branch
            && self.operation == snapshot.operation_state
    }

    pub fn current(&self, app: &GitRillApp) -> bool {
        app.active_repo()
            .is_some_and(|r| r.session == self.session && self.root == r.path)
    }
    pub(super) fn show_head(&self, ui: &mut Ui<'_>, with_subject: bool) {
        chrome::review_ref(
            ui,
            "review-local",
            self.branch.as_deref().unwrap_or("HEAD"),
            self.head.as_deref(),
        );
        if with_subject {
            chrome::review_subject(ui, &self.subject);
        }
    }

    pub fn summary(&self) -> String {
        let branch = self.branch.as_deref().unwrap_or("HEAD");
        match self.head.as_deref() {
            Some(id) => format!("{} [{}] {}", branch, &id[..id.len().min(8)], self.subject),
            None => branch.to_owned(),
        }
    }
}

pub(super) enum Action {
    ClearStashes(Vec<gitrill_model::Stash>),
    Undo,
    Abort,
    Stash(StashOp, gitrill_model::Stash),
}

impl GitRillApp {
    pub(super) fn review_action(&mut self, ui: &mut Ui<'_>, index: usize, action: Action) {
        let repo = &self.repos[index];
        if repo.working.mutating {
            return;
        }
        self.pending_review = Some((Review::new(repo), action));
        ui.open_dialog("review-action");
    }

    pub(super) fn review_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let key = "review-action";
        let Some((review, action)) = self.pending_review.take() else {
            return;
        };
        if !ui.is_dialog_open(key) || !review.current(self) {
            ui.close_dialog(key);
            return;
        }
        let (title, hint, submit, toast, danger) = match &action {
            Action::ClearStashes(_) => (
                "stash-clear",
                "stash-clear-warning",
                "stash-clear-confirm",
                "toast-stash-clear",
                true,
            ),
            Action::Undo => (
                "undo-commit-title",
                "undo-commit-description",
                "undo-commit-confirm",
                "toast-undo-commit",
                true,
            ),
            Action::Abort => (
                "abort-title",
                "abort-warning",
                "abort-confirm",
                "toast-operation-aborted",
                true,
            ),
            Action::Stash(StashOp::Drop, _) => (
                "stash-drop-title",
                "stash-drop-warning",
                "stash-drop-confirm",
                "toast-stash-dropped",
                true,
            ),
            Action::Stash(StashOp::Pop, _) => (
                "stash-pop",
                "nav-stash-pop",
                "stash-pop",
                "toast-stash-popped",
                false,
            ),
            Action::Stash(StashOp::Apply, _) => (
                "stash-apply",
                "nav-stash-apply",
                "stash-apply",
                "toast-stash-applied",
                false,
            ),
        };
        let mut accept = false;
        let mut cancel = false;
        chrome::dialog(ui, key, t!(title), |ui| {
            ui.column().w_fill().gap(12).children(|ui| {
                if let Action::ClearStashes(stashes) = &action {
                    ui.text(format!("{} ({})", t!("repo-stashes"), stashes.len()))
                        .font_semibold();
                } else if let Action::Stash(_, stash) = &action {
                    ui.text(format_args!(
                        "{} [{}] {}",
                        stash.name,
                        stash.sha.chars().take(8).collect::<String>(),
                        stash.subject()
                    ))
                    .font_semibold()
                    .w_fill()
                    .line_clamp(3);
                } else if let Action::Abort = action {
                    ui.text(t!(chrome::operation_label(review.operation.kind)))
                        .font_semibold();
                }
                chrome::review_panel(ui, 0., |ui| review.show_head(ui, true));
                if danger {
                    ui.alert(t!(hint)).warning();
                } else {
                    ui.text(t!(hint)).w_fill();
                }
                chrome::dialog_actions(ui, |ui| {
                    ui.spacer();
                    cancel = ui.button(t!("action-cancel")).ghost().clicked();
                    let button = ui.button(t!(submit));
                    accept = (if danger {
                        button.danger()
                    } else {
                        button.primary()
                    })
                    .clicked();
                });
            });
        });
        if cancel || ui.dialog_dismissed(key) {
            ui.close_dialog(key);
            return;
        }
        if !accept {
            self.pending_review = Some((review, action));
            return;
        }
        ui.close_dialog(key);
        let root = review.root.clone();
        self.run_repo_op_by_root(
            waker,
            &root,
            t!(submit),
            t!(toast).to_string(),
            move |git, info| {
                review.verify(git, info)?;
                match action {
                    Action::ClearStashes(stashes) => {
                        if stashes.is_empty() || git.stashes(info)? != stashes {
                            return Err(GitError::Io(t!("stash-changed-list").to_string()));
                        }
                        git.stash_clear(info)?;
                    }
                    Action::Undo => {
                        let sha = review
                            .head
                            .as_deref()
                            .ok_or_else(|| GitError::Io("No commit to undo.".into()))?;
                        git.undo_commit(info, sha)?;
                    }
                    Action::Abort => {
                        git.abort_operation(info, review.operation.kind)?;
                    }
                    Action::Stash(op, stash) => {
                        git.verify_stash(info, &stash.name, &stash.sha)?;
                        match op {
                            StashOp::Drop => git.stash_drop(info, &stash.name),
                            StashOp::Apply => git.stash_apply(info, &stash.sha),
                            StashOp::Pop => git.stash_pop(info, &stash.name),
                        }?;
                    }
                }
                Ok(())
            },
        );
    }
}

pub(super) enum Removal {
    Branch(gitrill_model::Branch),
    Tag(gitrill_model::Tag),
    Worktree(gitrill_model::Worktree),
    Submodule(gitrill_model::Submodule),
    Remote(gitrill_model::Remote),
}

impl Removal {
    fn execute(self, git: &Git, info: &gitrill_git::RepoInfo) -> Result<(), GitError> {
        let changed =
            || GitError::Io("Target changed. Refresh and review the removal again.".into());
        match self {
            Self::Branch(b) => {
                if !git.branches(info)?.iter().any(|current| {
                    current.full_name == b.full_name
                        && current.head == b.head
                        && !current.is_current
                }) {
                    return Err(changed());
                }
                git.delete_branch(info, &b.name, false)?;
            }
            Self::Tag(tag) => {
                if !git.tags(info)?.contains(&tag) {
                    return Err(changed());
                }
                git.delete_tag(info, &tag.name)?;
            }
            Self::Worktree(tree) => {
                if !git.worktrees(info)?.contains(&tree) {
                    return Err(changed());
                }
                git.worktree_remove(info, Path::new(&tree.path), false)?;
            }
            Self::Submodule(module) => {
                if !git.submodules(info)?.contains(&module) {
                    return Err(changed());
                }
                git.submodule_deinit(info, Some(&module.path))
                    .map_err(|e| {
                        GitError::Io(format!(
                            "{} {}",
                            t!("submodule-deinit-failed"),
                            diagnostics::git_error(e)
                        ))
                    })?;
            }
            Self::Remote(remote) => {
                git.verify_remote(info, &remote)?;
                git.remote_remove(info, &remote.name)?;
            }
        }
        Ok(())
    }
}

impl GitRillApp {
    pub(super) fn review_removal(&mut self, ui: &mut Ui<'_>, index: usize, target: Removal) {
        let repo = &self.repos[index];
        if repo.working.mutating {
            return;
        }
        self.pending_removal = Some((Review::new(repo), target));
        ui.open_dialog("review-removal");
    }

    pub(super) fn removal_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let key = "review-removal";
        let Some((review, target)) = self.pending_removal.take() else {
            return;
        };
        if !ui.is_dialog_open(key) || !review.current(self) {
            ui.close_dialog(key);
            return;
        }
        let (title, confirm, toast, name) = match &target {
            Removal::Branch(b) => (
                "branch-delete-title",
                "branch-delete-confirm",
                "toast-branch-deleted",
                &b.name,
            ),
            Removal::Tag(t) => (
                "tag-delete-title",
                "tag-delete-confirm",
                "toast-tag-deleted",
                &t.name,
            ),
            Removal::Remote(r) => (
                "remote-remove-title",
                "remote-remove-confirm",
                "toast-remote-removed",
                &r.name,
            ),
            Removal::Worktree(w) => (
                "worktree-remove-title",
                "worktree-remove-confirm",
                "toast-worktree-removed",
                &w.path,
            ),
            Removal::Submodule(m) => (
                "submodule-deinit-title",
                "submodule-deinit-confirm",
                "toast-submodule-deinitialized",
                &m.path,
            ),
        };
        let confirmed = chrome::danger_alert(ui, key, t!(title), name, t!(confirm));
        if confirmed {
            let root = review.root.clone();
            self.run_repo_op_by_root(
                waker,
                &root,
                t!(confirm),
                t!(toast).to_string(),
                move |git, info| {
                    review.verify(git, info)?;
                    target.execute(git, info)
                },
            );
        } else if !ui.dialog_dismissed(key) {
            self.pending_removal = Some((review, target));
        }
    }
}

/// Keep the exact target across frames. Dismissal and cancellation consume it without execution.
pub(super) fn confirm_change<T: 'static>(
    ui: &mut Ui<'_>,
    key: &'static str,
    request: Option<(T, String)>,
) -> Option<T> {
    if request.is_some() {
        ui.open_dialog(key);
    }
    if !ui.is_dialog_open(key) {
        return None;
    }
    let state = ui.local_mut(key, || None::<(T, String)>, Option::take);
    let (target, description) = request.or(state)?;
    let accepted = chrome::danger_alert(ui, key, t!(key), &description, t!("review-confirm"));
    if accepted {
        return Some(target);
    }
    if !ui.dialog_dismissed(key) {
        ui.local_mut(
            key,
            || None::<(T, String)>,
            |pending| *pending = Some((target, description)),
        );
    }
    None
}
