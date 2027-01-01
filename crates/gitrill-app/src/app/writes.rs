//! Serialize writes by canonical repository root, independent of the visible tab.
//! Keep the reservation until the post-write snapshot arrives.
use super::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn request_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

use std::time::{Duration, Instant};

pub(super) enum Feedback {
    Background,
    Quick,
    Foreground,
    Commit,
}

pub(super) struct Write {
    popup: Option<Instant>,
    id: u64,
    session: u64,
    name: String,
    pub(super) label: String,
    toast: Option<String>,
    commit: Option<(String, bool)>,
    done: Option<Result<(), GitError>>,
}

fn write_result(repo: &str, operation: &str, result: impl ToString) -> String {
    t!(
        "write-result",
        repo = repo,
        operation = operation,
        result = result.to_string()
    )
    .to_string()
}

const NOTICE_LIMIT: usize = 32;

#[derive(Default)]
pub(super) struct Notices {
    queue: VecDeque<String>,
    overflow: bool,
}

impl Notices {
    fn push(&mut self, message: String) {
        if self.queue.len() == NOTICE_LIMIT {
            self.queue.pop_front();
            self.overflow = true;
        }
        self.queue.push_back(message);
    }

    pub(super) fn show(&mut self, ui: &mut Ui<'_>) {
        let Some(message) = self.queue.front() else {
            return;
        };
        let mut dismiss = false;
        ui.row()
            .w_fill()
            .px(16)
            .h(32)
            .gap(8)
            .items_center()
            .children(|ui| {
                if self.queue.len() > 1 {
                    ui.badge(self.queue.len().to_string());
                }
                if self.overflow {
                    let warning = ui.theme().warning;
                    ui.text(t!("write-overflow")).text_sm().text_color(warning);
                }
                ui.text(message)
                    .text_sm()
                    .truncate()
                    .w_fill()
                    .tooltip(message);
                dismiss = ui.button(t!("write-dismiss")).small().ghost().clicked();
            });
        if dismiss {
            self.queue.pop_front();
            self.overflow = false;
        }
    }
}

impl GitRillApp {
    fn begin_write(
        &mut self,
        root: &Path,
        label: String,
        toast: Option<String>,
        commit: bool,
    ) -> Option<u64> {
        let repo = self.repos.iter_mut().find(|r| r.path == root)?;
        if self.writes.contains_key(root) {
            self.pending_toast = Some(t!("write-busy", repo = &repo.name).to_string());
            return None;
        }
        let id = request_id();
        self.writes.insert(
            root.to_owned(),
            Write {
                popup: None,
                id,
                session: repo.session,
                name: repo.name.clone(),
                label,
                toast,
                commit: commit.then(|| (repo.commit_message.clone(), repo.working.amend.is_some())),
                done: None,
            },
        );
        repo.working.mutating = true;
        repo.working.mutation_error = None;
        Some(id)
    }

    pub(super) fn spawn_write(
        &mut self,
        waker: &Waker,
        root: &Path,
        label: String,
        toast: Option<String>,
        feedback: Feedback,
        task: impl FnOnce(&gitrill_git::RepoInfo) -> Result<(), GitError> + Send + 'static,
    ) {
        let Some(id) = self.begin_write(root, label, toast, matches!(feedback, Feedback::Commit))
        else {
            return;
        };
        self.writes.get_mut(root).unwrap().popup = match feedback {
            Feedback::Background => None,
            Feedback::Quick => Some(Instant::now() + Duration::from_millis(400)),
            Feedback::Foreground | Feedback::Commit => Some(Instant::now()),
        };
        let info = self
            .repos
            .iter()
            .find(|r| r.path == root)
            .unwrap()
            .snapshot
            .info
            .clone();
        let sender = self.task_tx.clone();
        let waker = waker.clone();
        thread::spawn(move || {
            let result = task(&info);
            let _ = sender.send(BackgroundResult::WriteDone {
                root: info.root,
                id,
                result,
            });
            waker.wake();
        });
    }

    pub(super) fn run_repo_op_by_root(
        &mut self,
        waker: &Waker,
        root: &Path,
        label: impl ToString,
        toast: String,
        task: impl FnOnce(&Git, &gitrill_git::RepoInfo) -> Result<(), GitError> + Send + 'static,
    ) {
        let defaults = self.git_defaults();
        self.spawn_write(
            waker,
            root,
            label.to_string(),
            Some(toast),
            Feedback::Foreground,
            move |info| discover_git(defaults).and_then(|git| task(&git, info)),
        );
    }

    pub(super) fn spawn_mutation(
        &mut self,
        waker: &Waker,
        index: usize,
        kind: MutationKind,
        task: impl FnOnce(&Git, &gitrill_git::RepoInfo) -> Result<(), GitError> + Send + 'static,
    ) {
        let Some(repo) = self.repos.get(index) else {
            return;
        };
        let root = repo.path.clone();
        let label = match kind {
            MutationKind::Stage => "diff-stage-file",
            MutationKind::Unstage => "diff-unstage-file",
            MutationKind::Discard => "confirm-discard-confirm",
            MutationKind::Commit => "commit-button",
        };
        let defaults = self.git_defaults();
        self.spawn_write(
            waker,
            &root,
            t!(label).to_string(),
            None,
            if kind == MutationKind::Commit {
                Feedback::Commit
            } else {
                Feedback::Quick
            },
            move |info| discover_git(defaults).and_then(|git| task(&git, info)),
        );
    }

    // The popup belongs to the reservation. Dismissing it must never affect the
    // task, its post-write refresh, or another tab's feedback.
    pub(super) fn write_progress(&mut self, ui: &mut Ui<'_>) {
        let Some(repo) = self.active_repo.and_then(|i| self.repos.get(i)) else {
            return;
        };
        let Some(write) = self
            .writes
            .get_mut(&repo.path)
            .filter(|w| self.page == Page::Repository && w.session == repo.session)
        else {
            return;
        };
        let Some(start) = write.popup else { return };
        if let Some(wait) = start.checked_duration_since(Instant::now()) {
            ui.request_repaint_after(wait);
            return;
        }
        let (w, h) = ui.window_size();
        let width = 320_f32.min(w - 32.);
        ui.overlay(cpui::Place::At(w - width - 16., h - 136.))
            .w(width)
            .p(12)
            .gap(6)
            .rounded_lg()
            .bg_surface()
            .shadow_lg()
            .children(|ui| {
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.spinner();
                    ui.text(&write.label)
                        .font_semibold()
                        .truncate()
                        .w_fill()
                        .tooltip(&write.label);
                    if tool_button(ui, "progress-hide", I::Close, false, false) {
                        write.popup = None;
                    }
                });
                ui.text(if write.done.is_some() {
                    t!("progress-refresh", repo = &write.name)
                } else {
                    t!("progress-running", repo = &write.name)
                })
                .muted()
                .text_sm()
                .truncate()
                .w_fill();
                ui.progress(None).w_fill();
            });
    }

    pub(super) fn write_done(
        &mut self,
        waker: &Waker,
        root: PathBuf,
        id: u64,
        result: Result<(), GitError>,
    ) {
        let Some(write) = self
            .writes
            .get_mut(&root)
            .filter(|w| w.id == id && w.done.is_none())
        else {
            return;
        };
        write.done = Some(result);
        // A watcher or F5 may already have started a read before Git finished.
        let reading = self.loading.remove(&root).is_some_and(|load| {
            load.token.cancel();
            true
        });
        if let Some(index) = self.repos.iter().position(|r| r.path == root) {
            self.start_refresh(waker, index);
        } else {
            self.finish_write(&root, false);
            if reading && self.home.opening.contains(&root) {
                // Restart the read without overriding a newer navigation choice.
                self.spawn_repo_load(waker.clone(), root.clone(), root, None);
            }
        }
    }

    pub(super) fn detach_write(&mut self, root: &Path) {
        let Some(write) = self.writes.get(root) else {
            return;
        };
        if write.done.is_some() {
            // Closing cancelled only the snapshot. Git has already returned.
            self.finish_write(root, false);
        } else {
            self.pending_toast = Some(write_result(
                &write.name,
                &write.label,
                t!("write-background"),
            ));
        }
    }

    pub(super) fn finish_write(&mut self, root: &Path, refresh_failed: bool) {
        let Some(result) = self.writes.get_mut(root).and_then(|w| w.done.take()) else {
            return;
        };
        let Some(write) = self.writes.remove(root) else {
            return;
        };
        let index = self.repos.iter().position(|r| r.path == root);
        if let Some(index) = index {
            self.repos[index].working.mutating = false;
        }
        // A reopened tab shares the reservation, never the previous tab's draft or error.
        let Some(index) = index.filter(|&i| self.repos[i].session == write.session) else {
            // Do not retain raw I/O errors, paths, remote URLs or command output.
            let outcome = match result {
                Ok(()) if refresh_failed => t!("write-refresh-failed").to_string(),
                Ok(()) => t!("write-completed").to_string(),
                Err(GitError::Cancelled) => t!("write-cancelled").to_string(),
                Err(error @ GitError::Command { .. }) => diagnostics::git_error(error),
                Err(_) => t!("write-failed").to_string(),
            };
            self.write_notices
                .push(write_result(&write.name, &write.label, outcome));
            return;
        };
        let repo = &mut self.repos[index];
        if let Err(error) = result {
            repo.working.mutation_error = Some(write_result(
                &repo.name,
                &write.label,
                diagnostics::git_error(error),
            ));
            return;
        }
        if let Some((message, amend)) = write.commit
            && repo.commit_message == message
            && repo.working.amend.is_some() == amend
        {
            repo.commit_message.clear();
            repo.working.amend = None;
        }
        if refresh_failed {
            let notice = write_result(&repo.name, &write.label, t!("write-refresh-failed"));
            self.pending_toast = Some(notice.clone());
            return;
        }
        if self.active_repo == Some(index)
            && self.page == Page::Repository
            && let Some(toast) = write.toast
        {
            self.pending_toast = Some(toast);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn open(app: &mut GitRillApp, root: &Path) {
        std::fs::create_dir_all(root).unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(root)
                .status()
                .unwrap()
                .success()
        );
        let snapshot = gitrill_state::load_snapshot(&Git::discover().unwrap(), root).unwrap();
        let mut repo = OpenRepo::new(snapshot, None);
        repo.session = request_id();
        app.repos.push(repo);
    }

    fn receive(app: &mut GitRillApp, waker: &Waker) {
        let msg = app.task_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        app.handle_background(msg, waker);
    }

    #[test]
    fn diagnostics_do_not_publish_custom_action_output_or_git_arguments() {
        crate::translations::install_for_tests();
        let tmp = tempfile::tempdir().unwrap();
        let mut app = GitRillApp::for_test();
        let w = Waker::new(|| {});
        open(&mut app, tmp.path());
        let root = app.repos[0].path.clone();
        let command = if cfg!(windows) {
            "echo TEST_SENTINEL & echo TEST_SENTINEL 1>&2 & exit /b 37"
        } else {
            "echo TEST_SENTINEL; echo TEST_SENTINEL >&2; exit 37"
        };
        app.run_custom_action(&w, root.clone(), command.into());
        receive(&mut app, &w);
        receive(&mut app, &w);
        let error = app.repos[0].working.mutation_error.as_deref().unwrap();
        assert!(!error.contains("TEST_SENTINEL"));
        assert!(error.contains("37"));

        app.run_repo_op_by_root(&w, &root, "Remote", String::new(), |git, info| {
            git.remote_add(info, "origin", "../existing")?;
            git.remote_add(info, "origin", "https://TEST_SENTINEL@example.invalid")?;
            Ok(())
        });
        receive(&mut app, &w);
        receive(&mut app, &w);
        let error = app.repos[0].working.mutation_error.as_deref().unwrap();
        assert!(!error.contains("TEST_SENTINEL"));
        assert!(error.contains("remote"));
        assert!(error.len() < 512);
    }

    #[test]
    fn write_reservation_survives_refresh_and_limits_failures_to_the_owner() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = GitRillApp::for_test();
        let w = Waker::new(|| {});
        open(&mut app, &tmp.path().join("first"));
        open(&mut app, &tmp.path().join("second"));
        let a = app.repos[0].path.clone();
        let b = app.repos[1].path.clone();
        app.active_repo = Some(0);
        let (tx, rx) = mpsc::channel();
        app.spawn_write(
            &w,
            &a,
            "Push".into(),
            None,
            Feedback::Foreground,
            move |_| {
                rx.recv_timeout(Duration::from_secs(10)).unwrap();
                Err(GitError::Io("rejected".to_owned()))
            },
        );
        app.start_refresh(&w, 0);
        receive(&mut app, &w);
        assert!(app.repos[0].working.mutating);
        app.spawn_mutation(&w, 0, MutationKind::Discard, |_, _| {
            panic!("duplicate write")
        });
        assert_eq!(app.writes[&a].label, "Push");
        app.active_repo = Some(1);
        app.run_repo_op_by_root(&w, &b, "git rebase", String::new(), |_, _| Ok(()));
        receive(&mut app, &w);
        receive(&mut app, &w);
        assert!(!app.repos[1].working.mutating);
        tx.send(()).unwrap();
        receive(&mut app, &w);
        assert!(app.loading.contains_key(&a));
        assert!(!app.loading.contains_key(&b));
        assert!(app.repos[0].working.mutating);
        receive(&mut app, &w);
        assert_eq!(
            app.repos[0].working.mutation_error.as_deref(),
            Some("Push (first): rejected")
        );
        assert!(app.repos[1].working.mutation_error.is_none());
        assert!(app.writes.is_empty());
    }

    #[test]
    fn completed_write_is_distinct_from_failed_refresh_and_can_recover() {
        crate::translations::install_for_tests();
        let tmp = tempfile::tempdir().unwrap();
        let mut app = GitRillApp::for_test();
        let w = Waker::new(|| {});
        open(&mut app, tmp.path());
        let root = app.repos[0].path.clone();
        app.spawn_write(
            &w,
            &root,
            "save".into(),
            Some("success".into()),
            Feedback::Foreground,
            |info| {
                std::fs::write(info.root.join("saved"), "saved")
                    .map_err(|e| GitError::Io(e.to_string()))
            },
        );
        receive(&mut app, &w);
        let id = app.loading[&root].id;
        app.loading[&root].token.cancel();
        app.handle_background(
            BackgroundResult::RepoLoaded {
                request: id,
                request_path: root.clone(),
                result: Err(GitError::NotFound),
            },
            &w,
        );
        assert!(!app.repos[0].working.mutating);
        assert!(app.writes.is_empty());
        assert!(app.repos[0].refresh_error.is_some());
        assert!(
            app.pending_toast
                .as_deref()
                .unwrap()
                .contains("Write completed")
        );
        assert!(root.join("saved").exists());
        app.start_refresh(&w, 0);
        while app.loading.contains_key(&root) {
            receive(&mut app, &w);
        }
        assert!(app.repos[0].refresh_error.is_none());
        assert!(
            app.repos[0]
                .snapshot
                .changes
                .iter()
                .any(|c| c.path == "saved")
        );
    }

    #[test]
    fn closing_tab_cancels_a_snapshot_in_flight() {
        let tmp = tempfile::tempdir().unwrap();
        let mut app = GitRillApp::for_test();
        open(&mut app, tmp.path());
        let root = app.repos[0].path.clone();
        app.start_refresh(&Waker::new(|| {}), 0);
        let token = app.loading[&root].token.clone();
        app.close_repository();
        assert!(token.is_cancelled());
        assert!(app.loading.is_empty());
    }

    #[test]
    fn late_commit_does_not_clear_reopened_draft_or_reuse_load_ids() {
        crate::translations::install_for_tests();
        let tmp = tempfile::tempdir().unwrap();
        let mut app = GitRillApp::for_test();
        let w = Waker::new(|| {});
        open(&mut app, tmp.path());
        let root = app.repos[0].path.clone();
        app.repos[0].commit_message = "my draft".into();
        app.spawn_mutation(&w, 0, MutationKind::Commit, |_, _| Ok(()));
        app.close_repository();
        let old = request_id();
        app.home.opening.insert(root.clone());
        app.navigation.destination = Some(root.clone());
        let (fresh, _) = app.begin_load(&root, gitrill_state::RefreshScope::ALL);
        app.handle_background(
            BackgroundResult::RepoLoaded {
                request_path: root.clone(),
                request: old,
                result: Err(GitError::NotFound),
            },
            &w,
        );
        assert_eq!(app.loading.get(&root).map(|load| load.id), Some(fresh));
        let snapshot = gitrill_state::load_snapshot(&Git::discover().unwrap(), &root).unwrap();
        app.handle_background(
            BackgroundResult::RepoLoaded {
                request_path: root,
                request: fresh,
                result: Ok(Box::new(refresh::Loaded {
                    graph: graph::layout_history(&snapshot.commits),
                    snapshot,
                    watcher: None,
                })),
            },
            &w,
        );
        assert!(app.repos[0].working.mutating);
        app.repos[0].commit_message = "my draft".into();
        receive(&mut app, &w);
        receive(&mut app, &w);
        assert!(!app.repos[0].working.mutating);
        assert_eq!(app.repos[0].commit_message, "my draft");
        assert!(app.repos[0].working.mutation_error.is_none());
        assert_eq!(app.write_notices.queue.len(), 1);
        assert!(app.write_notices.queue[0].contains(&t!("write-completed").to_string()));
    }

    #[test]
    fn closed_tab_reports_failed_git_commit_once_and_keeps_other_reservations() {
        crate::translations::install_for_tests();
        let tmp = tempfile::tempdir().unwrap();
        let mut app = GitRillApp::for_test();
        let w = Waker::new(|| {});
        open(&mut app, &tmp.path().join("empty"));
        open(&mut app, &tmp.path().join("other"));
        let root = app.repos[0].path.clone();
        let other = app.repos[1].path.clone();
        let other_id = app
            .begin_write(&other, "Fetch".into(), None, false)
            .unwrap();
        let (tx, rx) = mpsc::channel();
        app.spawn_mutation(&w, 0, MutationKind::Commit, move |git, info| {
            rx.recv_timeout(Duration::from_secs(10)).unwrap();
            git.commit(info, "TEST_SENTINEL", false).map(|_| ())
        });
        let id = app.writes[&root].id;
        app.close_repository();
        assert!(app.pending_toast.as_deref().unwrap().contains("background"));
        assert!(app.writes.contains_key(&root));
        assert!(app.write_notices.queue.is_empty());
        tx.send(()).unwrap();
        receive(&mut app, &w);
        assert!(!app.writes.contains_key(&root));
        app.write_done(&w, root.clone(), id, Ok(()));
        assert_eq!(app.writes[&other].id, other_id);
        assert!(app.repos[0].working.mutating);
        assert_eq!(app.write_notices.queue.len(), 1);
        let notice = &app.write_notices.queue[0];
        assert!(notice.starts_with("Commit (empty): git commit"), "{notice}");
        assert!(!notice.contains("TEST_SENTINEL"));
        assert!(
            gitrill_state::load_snapshot(&Git::discover().unwrap(), &root)
                .unwrap()
                .head
                .is_none()
        );
    }

    #[test]
    fn closing_after_stage_preserves_success_and_ignores_stale_refresh_and_completion() {
        crate::translations::install_for_tests();
        let tmp = tempfile::tempdir().unwrap();
        let mut app = GitRillApp::for_test();
        let w = Waker::new(|| {});
        open(&mut app, &tmp.path().join("stage"));
        let root = app.repos[0].path.clone();
        std::fs::write(root.join("saved"), "ok").unwrap();
        app.spawn_mutation(&w, 0, MutationKind::Stage, |git, info| {
            git.stage_paths(info, &["saved".into()])
        });
        let id = app.writes[&root].id;
        receive(&mut app, &w);
        let request = app.loading[&root].id;
        app.close_repository();
        assert!(app.writes.is_empty());
        assert!(app.write_notices.queue[0].contains("Operation completed"));
        let bytes = Command::new("git")
            .args(["show", ":saved"])
            .current_dir(&root)
            .output()
            .unwrap();
        assert_eq!(bytes.stdout, b"ok");
        open(&mut app, &root);
        let next = app.begin_write(&root, "Push".into(), None, false).unwrap();
        app.write_done(&w, root.clone(), id, Err(GitError::Cancelled));
        app.handle_background(
            BackgroundResult::RepoLoaded {
                request_path: root.clone(),
                request,
                result: Err(GitError::NotFound),
            },
            &w,
        );
        assert_eq!(app.writes[&root].id, next);
        assert!(app.repos[0].working.mutating);
        assert_eq!(app.write_notices.queue.len(), 1);
    }

    #[test]
    fn reopened_tab_separates_cancel_failure_and_refresh_failure_from_new_draft() {
        crate::translations::install_for_tests();
        let tmp = tempfile::tempdir().unwrap();
        let mut app = GitRillApp::for_test();
        let w = Waker::new(|| {});
        open(&mut app, tmp.path());
        let root = app.repos[0].path.clone();
        app.repos[0].commit_message = "new draft".into();
        for (result, expected) in [
            (
                Err(GitError::Command {
                    operation: "push",
                    code: Some(1),
                    reason: gitrill_git::CommandFailure::Rejected,
                }),
                "git-error-rejected",
            ),
            (Err(GitError::Cancelled), "write-cancelled"),
            (Err(GitError::Io("TEST_SENTINEL".into())), "write-failed"),
            (Ok(()), "write-refresh-failed"),
        ] {
            let id = app.begin_write(&root, "Push".into(), None, false).unwrap();
            app.close_repository();
            open(&mut app, &root);
            app.repos[0].commit_message = "new draft".into();
            app.repos[0].working.mutating = true;
            app.write_done(&w, root.clone(), id, result);
            let load = &app.loading[&root];
            load.token.cancel();
            app.handle_background(
                BackgroundResult::RepoLoaded {
                    request_path: root.clone(),
                    request: load.id,
                    result: Err(GitError::NotFound),
                },
                &w,
            );
            assert!(app.writes.is_empty());
            assert!(!app.repos[0].working.mutating);
            assert!(app.repos[0].working.mutation_error.is_none());
            assert_eq!(app.repos[0].commit_message, "new draft");
            assert!(
                app.write_notices
                    .queue
                    .back()
                    .unwrap()
                    .contains(&t!(expected).to_string())
            );
        }
        assert_eq!(app.write_notices.queue.len(), 4);
        assert!(
            app.write_notices
                .queue
                .iter()
                .all(|msg| !msg.contains("TEST_SENTINEL"))
        );
    }

    #[test]
    fn write_results_stay_visible_until_dismissed_in_order() {
        use cpui_test::{Harness, Role, Setup};
        crate::translations::install_for_tests();
        for (width, height, scale, theme) in [
            (900, 600, 1., gitrill_ui::light()),
            (900, 600, 2., gitrill_ui::dark()),
            (1280, 800, 2., gitrill_ui::dark()),
            (1280, 800, 1., gitrill_ui::light()),
        ] {
            let mut app = GitRillApp::for_test();
            app.write_notices.push(format!(
                "Push ({}): Operation cancelled.",
                "中文仓库".repeat(22)
            ));
            app.write_notices
                .push("Commit (second): Operation completed.".into());
            let mut h = Harness::with(
                Setup::new().size(width, height).scale(scale).theme(theme),
                app,
            );
            h.frame();
            h.click(Role::Button, "Dismiss result");
            h.frame();
            assert_eq!(h.app.write_notices.queue.len(), 1);
            assert!(
                h.find(Role::Label, "Commit (second): Operation completed.")
                    .is_some()
            );
            h.click(Role::Button, "Dismiss result");
            h.frame();
            assert!(h.app.write_notices.queue.is_empty());
            assert!(h.find(Role::Button, "Dismiss result").is_none());
        }
    }

    #[test]
    fn overflow_discloses_eviction_and_preserves_newest_results() {
        use cpui_test::{Harness, Role, Setup};
        crate::translations::install_for_tests();
        let mut app = GitRillApp::for_test();
        for n in 0..NOTICE_LIMIT + 2 {
            app.write_notices
                .push(format!("Push (repo-{n}): Operation cancelled."));
        }
        assert_eq!(app.write_notices.queue.len(), NOTICE_LIMIT);
        assert!(app.write_notices.queue[0].starts_with("Push (repo-2):"));
        assert!(
            app.write_notices
                .queue
                .back()
                .unwrap()
                .starts_with(&format!("Push (repo-{}):", NOTICE_LIMIT + 1))
        );
        let mut h = Harness::with(Setup::new().size(900, 600), app);
        h.frame();
        assert!(h.find(Role::Label, "Older results were removed.").is_some());
        h.click(Role::Button, "Dismiss result");
        h.frame();
        assert!(!h.app.write_notices.overflow);
        assert_eq!(h.app.write_notices.queue.len(), NOTICE_LIMIT - 1);
    }
}
