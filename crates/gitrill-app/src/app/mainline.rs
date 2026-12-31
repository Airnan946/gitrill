//! The picker and final confirmation share one immutable, reviewed Git plan.
use super::*;
use gitrill_git::{MainlinePlan, ReplayParent};
use inspector::Read;

const KEY: &str = "mainline";

pub(super) struct Dialog {
    review: Review,
    target: String,
    subject: String,
    kind: ReplayKind,
    parents: Read<Vec<ReplayParent>>,
    selected: Option<ReplayParent>,
    plan: Read<MainlinePlan>,
    browser: revisions::FileBrowser,
    single: bool,
    wrap: bool,
    confirming: bool,
}

#[derive(Default)]
enum Action {
    #[default]
    Stay,
    Cancel,
    Back,
    Review,
    Apply,
}

impl GitRillApp {
    pub(super) fn open_mainline(
        &mut self,
        ui: &mut Ui<'_>,
        index: usize,
        target: String,
        subject: String,
        kind: ReplayKind,
    ) {
        let repo = &self.repos[index];
        if repo.working.mutating || repo.snapshot.info.bare || repo.snapshot.operation.is_active() {
            return;
        }
        self.mainline = Some(Dialog::new(
            repo,
            target,
            subject,
            kind,
            self.diff_single_column,
            self.prefs.wrap_code,
        ));
        ui.open_dialog(KEY);
    }

    pub(super) fn mainline_dialog(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        let Some(mut dialog) = self.mainline.take() else {
            return;
        };
        let Some(repo) = dialog.owner(self).filter(|_| ui.is_dialog_open(KEY)) else {
            ui.close_dialog(KEY);
            return;
        };
        let current = dialog.review.matches(&repo.snapshot) && !repo.working.mutating;
        let (title, _, toast) = replay_labels(dialog.kind);
        let mut action = Action::Stay;
        if dialog.confirming {
            chrome::dialog(ui, KEY, t!(title), |ui| {
                ui.key("confirm-mainline", |ui| {
                    action = dialog.confirm(ui, title, current);
                });
            });
        } else {
            chrome::wide_dialog(ui, KEY, t!(title), t!(title), (1040., 680.), |ui| {
                ui.column().fill().px(16).pb(12).gap(6).children(|ui| {
                    action = dialog.picker(ui, repo, &self.git_defaults(), current);
                });
            });
        }
        if ui.dialog_dismissed(KEY) || !ui.is_dialog_open(KEY) || matches!(action, Action::Cancel) {
            ui.close_dialog(KEY);
            return;
        }
        match action {
            Action::Apply if dialog.confirming && current && dialog.ready() => {
                ui.close_dialog(KEY);
                let Read::Ready(plan) = dialog.plan else {
                    return;
                };
                let review = dialog.review;
                let root = review.root.clone();
                self.run_repo_op_by_root(
                    waker,
                    &root,
                    t!(title),
                    t!(toast).to_string(),
                    move |git, info| {
                        review.verify(git, info)?;
                        git.apply_mainline(info, &plan).map(|_| ())
                    },
                );
                return;
            }
            Action::Review if current && dialog.ready() => dialog.confirming = true,
            Action::Back => dialog.confirming = false,
            _ => {}
        }
        self.mainline = Some(dialog);
    }
}

impl Dialog {
    fn new(
        repo: &OpenRepo,
        target: String,
        subject: String,
        kind: ReplayKind,
        single: bool,
        wrap: bool,
    ) -> Self {
        Self {
            review: Review::new(repo),
            target,
            subject,
            kind,
            single,
            wrap,
            parents: Read::Idle,
            selected: None,
            plan: Read::Idle,
            browser: Default::default(),
            confirming: false,
        }
    }

    fn owner<'a>(&self, app: &'a GitRillApp) -> Option<&'a OpenRepo> {
        if app.page != Page::Repository || !self.review.current(app) {
            return None;
        }
        app.active_repo()
    }

    fn select(&mut self, parent: ReplayParent) {
        if self.selected.as_ref() != Some(&parent) {
            self.selected = Some(parent);
            // Drop both receivers and cancel their jobs before starting a new pair.
            self.plan = Read::Idle;
            self.browser.reset();
            self.confirming = false;
        }
    }

    fn ready(&self) -> bool {
        let Read::Ready(plan) = &self.plan else {
            return false;
        };
        !plan.files().is_empty()
            && !plan.head_matches_destination()
            && plan.kind() == self.kind
            && plan.target() == self.target
            && self.selected.as_ref() == Some(plan.parent())
            && self.browser.ready()
    }

    fn parent_list(&mut self, ui: &mut Ui<'_>, repo: &OpenRepo, defaults: &GitDefaults) {
        if matches!(self.parents, Read::Idle) {
            let target = self.target.clone();
            let info = repo.snapshot.info.clone();
            let defaults = defaults.clone();
            self.parents.cancellable(&ui.waker(), move |token| {
                discover_git(defaults)
                    .and_then(|git| git.with_cancel(token).mainline_parents(&info, &target))
                    .map_err(diagnostics::git_error)
            });
        }
        self.parents.poll();
        let Read::Ready(parents) = &self.parents else {
            self.parents.feedback(ui);
            return;
        };
        let mut choice = None;
        ui.list(parents.len())
            .row_height(34)
            .h((parents.len().min(4) * 34) as f32)
            .show(|ui, i| {
                let parent = &parents[i];
                ui.row().fill().items_center().gap(10).children(|ui| {
                    let button = ui
                        .button(format!("{} {}", t!("mainline-parent"), parent.number))
                        .small();
                    let selected = self.selected.as_ref() == Some(parent);
                    if (if selected {
                        button.primary()
                    } else {
                        button.outline()
                    })
                    .clicked()
                    {
                        choice = Some(parent.clone());
                    }
                    ui.text(&parent.sha[..12])
                        .mono()
                        .text_sm()
                        .tooltip(&parent.sha);
                    ui.text(&parent.subject)
                        .w_fill()
                        .truncate()
                        .tooltip(&parent.subject);
                });
            });
        if let Some(parent) = choice {
            self.select(parent);
        }
    }

    fn picker(
        &mut self,
        ui: &mut Ui<'_>,
        repo: &OpenRepo,
        defaults: &GitDefaults,
        current: bool,
    ) -> Action {
        self.merge_label(ui);
        ui.text(t!(match self.kind {
            ReplayKind::CherryPick => "mainline-pick-direction",
            ReplayKind::Revert => "mainline-revert-direction",
        }))
        .text_sm()
        .muted()
        .w_fill();
        self.parent_list(ui, repo, defaults);
        ui.separator();
        ui.column().fill().children(|ui| {
            if !current {
                ui.alert(t!("mainline-changed")).warning();
            } else if let Some(parent) = &self.selected {
                ui.key(parent.number, |ui| {
                    self.preview(ui, repo, defaults);
                });
            } else if matches!(self.parents, Read::Ready(_)) {
                chrome::empty(ui, I::GitBranch, t!("mainline-select"));
            }
        });
        ui.separator();
        let mut action = Action::Stay;
        chrome::dialog_actions(ui, |ui| {
            if let Read::Ready(plan) = &self.plan {
                direction(ui, plan);
            }
            ui.spacer();
            if ui.button(t!("action-cancel")).ghost().clicked() {
                action = Action::Cancel;
            }
            if ui
                .button(t!("mainline-review"))
                .primary()
                .disabled(!current || !self.ready())
                .clicked()
            {
                action = Action::Review;
            }
        });
        action
    }

    fn preview(&mut self, ui: &mut Ui<'_>, repo: &OpenRepo, defaults: &GitDefaults) {
        if matches!(self.plan, Read::Idle) {
            let Some(parent) = self.selected.clone() else {
                return;
            };
            let target = self.target.clone();
            let info = repo.snapshot.info.clone();
            let defaults = defaults.clone();
            let review = self.review.clone();
            let kind = self.kind;
            self.plan.cancellable(&ui.waker(), move |token| {
                discover_git(defaults)
                    .and_then(|git| {
                        let git = git.with_cancel(token);
                        let plan = git.prepare_mainline(&info, &target, kind, &parent)?;
                        review.verify(&git, &info)?;
                        Ok(plan)
                    })
                    .map_err(diagnostics::git_error)
            });
        }
        self.plan.poll();
        let Read::Ready(plan) = &self.plan else {
            self.plan.feedback(ui);
            return;
        };
        if plan.files().is_empty() {
            chrome::empty(ui, I::FileDiff, t!("mainline-empty"));
            return;
        }
        if plan.head_matches_destination() {
            ui.text(t!("mainline-already-applied"))
                .w_fill()
                .text_sm()
                .font_semibold();
        }
        self.browser.show(
            ui,
            repo,
            revisions::FilePair {
                base: plan.from(),
                head: plan.to(),
                files: plan.files(),
                stats: plan.stats(),
                untracked: None,
                expandable: false,
            },
            &mut self.single,
            &mut self.wrap,
            defaults,
        );
    }

    fn merge_label(&self, ui: &mut Ui<'_>) {
        let label = format!(
            "{} [{}] {}",
            t!("mainline-merge"),
            self.target.get(..12).unwrap_or(&self.target),
            self.subject
        );
        ui.text(&label)
            .font_semibold()
            .w_fill()
            .truncate()
            .tooltip(format!("{}\n{}", self.target, self.subject));
    }

    fn confirm(&self, ui: &mut Ui<'_>, title: &'static str, current: bool) -> Action {
        let Read::Ready(plan) = &self.plan else {
            return Action::Back;
        };
        let mut action = Action::Stay;
        ui.column().w_fill().gap(10).children(|ui| {
            self.merge_label(ui);
            let parent = plan.parent();
            ui.text(format!(
                "{} {} [{}] {}",
                t!("mainline-parent"),
                parent.number,
                &parent.sha[..12],
                parent.subject
            ))
            .w_fill()
            .truncate()
            .tooltip(format!("{}\n{}", parent.sha, parent.subject));
            direction(ui, plan);
            let destination =
                t!("mainline-destination", target = self.review.summary()).to_string();
            ui.text(&destination)
                .font_semibold()
                .w_fill()
                .line_clamp(2)
                .tooltip(&destination);
            ui.text(t!("mainline-conflict")).w_fill();
            if self.kind == ReplayKind::Revert {
                ui.alert(t!("mainline-remerge")).warning();
            }
            if !current {
                ui.alert(t!("mainline-changed")).warning();
            }
            chrome::dialog_actions(ui, |ui| {
                if ui.button(t!("repo-back")).ghost().clicked() {
                    action = Action::Back;
                }
                ui.spacer();
                if ui.button(t!("action-cancel")).ghost().clicked() {
                    action = Action::Cancel;
                }
                if ui
                    .button(t!(title))
                    .primary()
                    .disabled(!current || !self.ready())
                    .clicked()
                {
                    action = Action::Apply;
                }
            });
        });
        action
    }
}

fn direction(ui: &mut Ui<'_>, plan: &MainlinePlan) {
    ui.text(format!(
        "{} → {}  ({})",
        &plan.from()[..12],
        &plan.to()[..12],
        t!("mainline-files", count = plan.files().len())
    ))
    .text_sm()
    .muted();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, GitRillApp, Dialog) {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
        let mut app = GitRillApp::for_test();
        let snapshot = gitrill_state::load_snapshot(&Git::discover().unwrap(), dir.path()).unwrap();
        let mut repo = OpenRepo::new(snapshot, None);
        repo.session = request_id();
        let dialog = Dialog::new(
            &repo,
            "a".repeat(40),
            "Merge".into(),
            ReplayKind::Revert,
            false,
            false,
        );
        app.repos.push(repo);
        app.active_repo = Some(0);
        app.page = Page::Repository;
        (dir, app, dialog)
    }

    #[test]
    fn reopening_the_same_worktree_cannot_reuse_an_old_picker() {
        let (_dir, mut app, dialog) = fixture();
        assert!(dialog.owner(&app).is_some());
        app.page = Page::Welcome;
        assert!(dialog.owner(&app).is_none());
        app.page = Page::Repository;
        app.repos[0].session = request_id();
        assert!(dialog.owner(&app).is_none());
    }

    #[test]
    fn switching_parent_discards_the_pending_plan_and_its_confirmation() {
        let (_dir, _app, mut dialog) = fixture();
        let first = ReplayParent {
            number: 1,
            sha: "b".repeat(40),
            subject: "One".into(),
        };
        dialog.select(first.clone());
        let (tx, rx) = mpsc::channel();
        dialog.plan.cancellable(&Waker::new(|| {}), move |token| {
            tx.send(token).unwrap();
            Err("late result".to_string())
        });
        let token = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        dialog.select(first);
        assert!(!token.is_cancelled());
        dialog.confirming = true;
        dialog.select(ReplayParent {
            number: 2,
            sha: "c".repeat(40),
            subject: "Two".into(),
        });
        assert!(token.is_cancelled());
        dialog.plan.poll();
        assert!(matches!(dialog.plan, Read::Idle));
        assert!(!dialog.confirming);
        assert!(!dialog.ready());
    }
}
