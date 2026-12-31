//! One coordinator per application, independent of the repository read/write queues.
use super::*;
use crate::update::{self, Client, Notes, Offer, install};
use gitrill_state::preferences::UpdateRoute;
use std::{
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
    time::Duration,
};

#[derive(Default)]
struct Schedule {
    next: Option<u64>,
    last: Option<(u64, u64)>,
    clock: u64,
}
impl Schedule {
    fn tick(&mut self, enabled: bool, mono: u64, wall: u64) -> bool {
        if !enabled {
            *self = Self::default();
            return false;
        }
        let clock = match self.last {
            None => 0,
            Some((m, w)) => self.clock + mono.saturating_sub(m).max(wall.saturating_sub(w)),
        };
        self.clock = clock;
        self.last = Some((mono, wall));
        if self.next.is_some_and(|due| clock < due) {
            return false;
        }
        self.next = Some((clock / 3600 + 1) * 3600);
        true
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Task {
    Restore,
    Check,
    Download,
    History,
    Prepare,
}
enum Done {
    Checked(Box<Offer>),
    Downloaded(PathBuf),
    History(Vec<Notes>),
    Prepared(install::Pending),
}
struct Job {
    task: Task,
    manual: bool,
    worker: thread::JoinHandle<update::Result<Done>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU8>,
}
impl Job {
    fn status(&self) -> &'static str {
        match self.task {
            Task::Download if self.progress.load(Ordering::Relaxed) == 100 => "update-verifying",
            Task::Download => "update-downloading",
            Task::Prepare => "update-preparing",
            Task::Check | Task::History | Task::Restore => "update-checking",
        }
    }
}
#[derive(Default)]
pub(super) struct Updates {
    schedule: Schedule,
    started: bool,
    restarted: bool,
    logo: std::cell::OnceCell<Bitmap>,
    restoring: Option<install::Session>,
    job: Option<Job>,
    offer: Option<Offer>,
    notice: Option<&'static str>,
    ready_after: Duration,
    checked: Option<u64>,
    details: bool,
    notes: Vec<Notes>,
    english: Option<bool>,
    history_version: Option<String>,
    pub(super) history_expanded: bool,
    requested_history: Option<String>,
}
impl Drop for Updates {
    fn drop(&mut self) {
        if let Some(j) = &self.job {
            j.cancel.store(true, Ordering::Relaxed)
        }
    }
}
impl GitRillApp {
    pub(crate) fn resume_update(&mut self, session: install::Session) {
        self.pending_open.clone_from(&session.paths);
        self.updates.restoring = Some(session);
        self.updates.restarted = true;
    }
    fn safe_restart(&self) -> bool {
        self.instance.is_some()
            && self.writes.is_empty()
            && self.create.running.is_none()
            && self.home.opening.is_empty()
            && self.pending_open.is_empty()
            && self
                .repos
                .iter()
                .all(|r| !r.working.mutating && r.commit_message.is_empty())
            && self.conflict_editor.is_none()
            && self.interactive_rebase_repo.is_none()
            && self.custom_actions_draft.is_none()
            && self.links_draft.is_none()
            && self.workspace_draft.is_none()
            && !self.customize.unsaved(&self.prefs)
            && self.sync.is_none()
            && self.branch_create_repo.is_none()
            && self.branch_rename_repo.is_none()
            && self.stash_create_repo.is_none()
            && self.tag_create_repo.is_none()
            && self.worktree_create_repo.is_none()
            && self.submodule_add_repo.is_none()
            && self.remote_add_repo.is_none()
            && self.remote_settings_repo.is_none()
            && self.remote_rename_repo.is_none()
            && self.remote_url_repo.is_none()
            && self.apply_patch_repo.is_none()
            && self.archive_repo.is_none()
            && self.format_patch_repo.is_none()
    }
    fn run_update(&mut self, ui: &mut Ui<'_>, task: Task, manual: bool) {
        if let Some(job) = &mut self.updates.job {
            if job.task == Task::Check && task == Task::Check {
                job.manual |= manual
            }
            return;
        }
        if task == Task::Prepare
            && let Some(reason) = self.persistence.warning()
        {
            ui.toast(t!(reason));
            return;
        }
        if task == Task::Prepare && !self.safe_restart() {
            ui.toast(t!("update-busy"));
            return;
        }
        let client = Client {
            mode: self.prefs.update_route,
            proxy: self.prefs.update_proxy.clone(),
        };
        let target = self
            .updates
            .offer
            .as_ref()
            .map(|o| (o.release.clone(), o.kind));
        let session = install::Session {
            paths: self
                .repos
                .iter()
                .filter(|r| !self.home.is_sample(&r.path))
                .map(|r| r.path.clone())
                .collect(),
            active: self
                .active_repo()
                .filter(|r| !self.home.is_sample(&r.path))
                .map(|r| r.path.clone()),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU8::new(0));
        let (stop, p) = (cancel.clone(), progress.clone());
        let waker = ui.waker();
        self.updates.notice = None;
        let worker = thread::spawn(move || {
            let result = (|| match task {
                Task::Check | Task::Restore => client
                    .check(&stop, task == Task::Restore)
                    .map(Box::new)
                    .map(Done::Checked),
                Task::Download => {
                    let (r, k) = target.ok_or("update-missing")?;
                    client
                        .download(&r, k, &stop, &|v| {
                            p.store(v, Ordering::Relaxed);
                            waker.wake()
                        })
                        .map(Done::Downloaded)
                }
                Task::History => client
                    .history(&target.ok_or("update-missing")?.0, &stop)
                    .map(Done::History),
                Task::Prepare => {
                    install::prepare(session, &target.ok_or("update-missing")?.0.version)
                        .map(Done::Prepared)
                }
            })();
            waker.wake();
            result
        });
        self.updates.job = Some(Job {
            task,
            manual,
            worker,
            cancel,
            progress,
        });
        ui.request_repaint();
    }
    pub(super) fn poll_updates(&mut self, ui: &mut Ui<'_>) -> bool {
        let native = self.instance.is_some() && self.persistence.warning().is_none();
        if !self.updates.started {
            self.updates.started = true;
            self.updates.notes = update::bundled();
            if native && !update::KEY.is_empty() {
                self.run_update(ui, Task::Restore, false);
                ui.request_repaint();
            }
            return false;
        }
        if self.home.opening.is_empty()
            && self.pending_open.is_empty()
            && let Some(session) = self.updates.restoring.take()
        {
            self.repos.sort_by_key(|repo| {
                session
                    .paths
                    .iter()
                    .position(|p| p == &repo.path)
                    .unwrap_or(usize::MAX)
            });
            if let Some(idx) = self
                .repos
                .iter()
                .position(|repo| session.active.as_ref() == Some(&repo.path))
            {
                self.show_repo(idx);
            } else {
                self.active_repo = None;
                self.page = Page::Welcome;
            }
        }
        if native && std::mem::take(&mut self.updates.restarted) {
            thread::spawn(|| {
                let _ = install::acknowledge();
            });
            ui.toast(t!("update-complete"));
        }
        let enabled = native
            && !cfg!(debug_assertions)
            && !update::KEY.is_empty()
            && self.prefs.auto_update_check;
        if !enabled {
            self.updates.schedule = Schedule::default();
        }
        if self.updates.job.is_none()
            && self
                .updates
                .schedule
                .tick(enabled, ui.elapsed().as_secs(), update::now())
            && self
                .updates
                .offer
                .as_ref()
                .is_none_or(|o| o.ready.is_none())
        {
            self.run_update(ui, Task::Check, false)
        }
        if enabled {
            let schedule = &self.updates.schedule;
            ui.request_repaint_after(Duration::from_secs(
                schedule
                    .next
                    .unwrap_or(60)
                    .saturating_sub(schedule.clock)
                    .clamp(1, 60),
            ))
        }
        if let Some(job) = self.updates.job.as_ref() {
            if !enabled && !job.manual && job.task == Task::Check {
                job.cancel.store(true, Ordering::Relaxed)
            }
            if !job.worker.is_finished() {
                ui.request_repaint_after(Duration::from_millis(150));
                if job.task == Task::Prepare {
                    ui.column().fill().items_center().children(|ui| {
                        ui.spacer();
                        ui.spinner();
                        ui.text(t!("update-preparing"));
                        ui.spacer();
                    });
                    return true;
                }
                return false;
            }
            let job = self.updates.job.take().unwrap();
            ui.request_repaint();
            let result = job.worker.join().unwrap_or(Err("update-invalid"));
            if job.cancel.load(Ordering::Relaxed) {
                if job.manual {
                    self.updates.notice = Some("update-cancelled")
                }
                return false;
            }
            let notice = match result {
                Ok(Done::Checked(o)) => {
                    self.updates.requested_history = None;
                    if job.task == Task::Check {
                        self.updates.checked = Some(update::now())
                    }
                    let key = if o.release.newer() {
                        "update-available"
                    } else {
                        "update-current"
                    };
                    if job.task == Task::Restore {
                        self.updates.checked = o.checked;
                    }
                    if o.recovery && job.task == Task::Restore {
                        self.updates.details = true;
                        ui.toast(t!("update-recovery"));
                    }
                    if o.release.newer() && self.updates.notes.first() != Some(&o.release.notes) {
                        self.updates.notes.insert(0, o.release.notes.clone());
                        update::sort_notes(&mut self.updates.notes);
                    }
                    self.updates.offer = Some(*o);
                    self.updates.ready_after = ui.elapsed() + Duration::from_millis(800);
                    (job.task == Task::Check).then_some(key)
                }
                Ok(Done::History(items)) => {
                    self.updates.notes = items;
                    None
                }
                Ok(Done::Downloaded(path)) => {
                    if let Some(o) = &mut self.updates.offer {
                        o.ready = Some(path)
                    }
                    self.updates.ready_after = ui.elapsed() + Duration::from_millis(800);
                    Some("update-ready")
                }
                Ok(Done::Prepared(pending)) => {
                    if !self.safe_restart() {
                        Some("update-busy")
                    } else if !self.flush_preferences() {
                        Some("preferences-write-failed")
                    } else if pending.commit().is_err() {
                        Some("update-recovery")
                    } else {
                        ui.quit();
                        return true;
                    }
                }
                Err(_) if job.task == Task::Restore => None,
                Err(key) => {
                    if job.task == Task::Prepare || job.manual {
                        self.updates.details = true;
                    }
                    Some(key)
                }
            };
            self.updates.notice = notice;
            if job.manual
                && let Some(key) = notice
            {
                ui.toast(t!(key));
            }
        }
        false
    }
    pub(super) fn update_button(&mut self, ui: &mut Ui<'_>, bar: bool) {
        let u = &self.updates;
        let mut label = format!("GitRill v{}", update::VERSION);
        let offer = u.offer.as_ref().filter(|o| o.release.newer());
        let (action, key) = match &u.job {
            Some(job) => {
                if job.task == Task::Download {
                    let pct = job.progress.load(Ordering::Relaxed);
                    label.push_str(&format!(" · {pct}%"));
                }
                let action =
                    (!matches!(job.task, Task::Download | Task::Prepare)).then_some(Task::Check);
                (action, job.status())
            }
            None if offer.is_some_and(|o| o.ready.is_some()) => {
                label = t!("update-restart").to_string();
                (Some(Task::Prepare), "update-restart")
            }
            None if offer.is_some() => (Some(Task::Download), "update-download"),
            None => (Some(Task::Check), "update-check"),
        };
        let mut hint = t!(key).to_string();
        if let Some(o) = offer
            && action == Some(Task::Download)
            && let Ok(a) = o.release.asset(o.kind)
        {
            hint = format!(
                "{} {} · {:.1} MB",
                hint,
                o.release.tag,
                a.file.size as f64 / 1e6
            );
        }
        let clicked = if bar {
            let button =
                ui.button(&label)
                    .small()
                    .ghost()
                    .tooltip(&hint)
                    .aria_label(if label == hint {
                        label.clone()
                    } else {
                        format!("{label} · {hint}")
                    });
            if u.job.is_some() {
                button.icon_end(I::Refresh).clicked()
            } else if action == Some(Task::Download) {
                button.icon_end(I::ArrowUp).clicked()
            } else {
                button.clicked()
            }
        } else {
            let button = ui.button(&hint);
            let button = if action == Some(Task::Check) {
                button
            } else {
                button.primary()
            };
            button
                .disabled(u.job.as_ref().is_some_and(|j| j.task != Task::Check))
                .clicked()
        };
        if clicked {
            if let Some(task) = action {
                if task != Task::Prepare || ui.elapsed() >= self.updates.ready_after {
                    self.run_update(ui, task, true)
                }
            } else if bar {
                self.show_settings(ui, preferences::Section::About)
            }
        }
    }
    pub(super) fn update_settings(&mut self, ui: &mut Ui<'_>, details_match: bool) -> bool {
        let mut save = false;
        ui.row()
            .w_fill()
            .py(7)
            .items_center()
            .gap(12)
            .children(|ui| {
                ui.column().w_fill().gap(3).children(|ui| {
                    ui.text(t!("update-auto"));
                    ui.text(t!("update-auto-hint")).w_fill().text_sm().muted();
                });
                save = ui
                    .switch(&mut self.prefs.auto_update_check, "")
                    .aria_label(t!("update-auto"))
                    .changed();
            });
        ui.separator();
        ui.row()
            .w_fill()
            .py(7)
            .items_center()
            .gap(8)
            .children(|ui| {
                ui.column().w_fill().gap(3).children(|ui| {
                    ui.text(t!("settings-updates"));
                    let u = &self.updates;
                    let offer = u.offer.as_ref().filter(|o| o.release.newer());
                    let status = match u.job.as_ref() {
                        Some(job) => job.status(),
                        None => u.notice.unwrap_or(match offer {
                            Some(o) if o.ready.is_some() => "update-ready",
                            Some(_) => "update-available",
                            None if u.offer.is_some() => "update-current",
                            None => "update-unchecked",
                        }),
                    };
                    if let Some(o) = offer
                        && matches!(status, "update-available" | "update-ready")
                    {
                        let color = gitrill_ui::theme::selection_ink(&ui.theme());
                        ui.text(format!("{}  {}", t!(status), o.release.tag))
                            .text_sm()
                            .w_fill()
                            .text_color(color);
                    } else {
                        ui.text(t!(status)).text_sm().w_fill().muted();
                    }
                });
                if let Some(job) = &self.updates.job {
                    ui.spinner();
                    if job.task == Task::Download {
                        ui.text(format!("{}%", job.progress.load(Ordering::Relaxed)));
                        if ui.button(t!("action-cancel")).ghost().clicked() {
                            job.cancel.store(true, Ordering::Relaxed)
                        }
                    }
                }
                if self.updates.offer.is_some()
                    && !details_match
                    && ui
                        .button(t!("update-details"))
                        .small()
                        .ghost()
                        .icon_end(if self.updates.details {
                            I::ChevronDown
                        } else {
                            I::ChevronRight
                        })
                        .clicked()
                {
                    self.updates.details ^= true;
                }
                self.update_button(ui, false);
            });
        if self.updates.offer.is_some() && (self.updates.details || details_match) {
            ui.separator();
            if let Some(o) = &self.updates.offer {
                if o.recovery {
                    ui.alert(t!("update-recovery")).warning();
                }
                ui.text(format!("{}  {}", o.kind, o.source))
                    .text_sm()
                    .muted();
                if let Some(path) = &o.ready {
                    ui.text(path.display().to_string()).w_fill().selectable();
                }
            }
            if self.updates.offer.is_some()
                && self.updates.job.is_none()
                && ui.button(t!("update-recheck")).ghost().clicked()
            {
                self.run_update(ui, Task::Check, true);
            }
            if let Some(time) = self.updates.checked {
                ui.text(format!(
                    "{}  {}",
                    t!("update-last"),
                    Dates::new(&self.prefs).local(time as i64, true)
                ))
                .text_sm()
                .muted();
            }
        }
        ui.separator();
        ui.row()
            .w_fill()
            .py(7)
            .gap(8)
            .items_center()
            .children(|ui| {
                ui.column().w_fill().gap(3).children(|ui| {
                    ui.text(t!("update-route"));
                    if self.prefs.update_route != UpdateRoute::Github {
                        ui.text(t!("update-privacy")).w_fill().muted().text_sm();
                    }
                });
                use UpdateRoute::*;
                let auto = t!("update-route-auto").to_string();
                let legacy = t!("update-proxy").to_string();
                let options = [
                    (Auto, auto.as_str()),
                    (Github, "GitHub"),
                    (GhProxy, "gh-proxy"),
                    (Custom, legacy.as_str()),
                ];
                let count = if self.prefs.update_route == UpdateRoute::Custom {
                    4
                } else {
                    3
                };
                save |= gitrill_ui::theme::field(ui, |ui| {
                    ui.select(&mut self.prefs.update_route, &options[..count])
                        .changed()
                });
            });
        if self.prefs.update_route == UpdateRoute::Custom {
            save |= ui
                .text_input(&mut self.prefs.update_proxy)
                .aria_label(t!("update-proxy"))
                .w_fill()
                .changed();
            if !update::valid_proxy(&self.prefs.update_proxy) {
                ui.text(t!("update-proxy-invalid"))
                    .text_sm()
                    .w_fill()
                    .muted();
            }
        }
        save
    }

    pub(super) fn update_history(&mut self, ui: &mut Ui<'_>) {
        let u = &mut self.updates;
        if let Some(offer) = &u.offer
            && offer.release.newer()
            && u.job.is_none()
            && u.requested_history.as_ref() != Some(&offer.release.version)
        {
            u.requested_history = Some(offer.release.version.clone());
            self.run_update(ui, Task::History, true);
        }
        let u = &mut self.updates;
        let limit = if u.history_expanded { 10 } else { 3 };
        for (index, item) in u.notes.iter().take(limit).enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.key(&item.version, |ui| {
                ui.row()
                    .w_fill()
                    .h(38)
                    .items_center()
                    .gap(8)
                    .children(|ui| {
                        ui.text(format!("v{}", item.version)).font_semibold();
                        if item.version == update::VERSION {
                            ui.text(t!("update-installed")).text_sm().muted();
                        }
                        ui.spacer();
                        if ui
                            .button(t!("about-view"))
                            .small()
                            .ghost()
                            .icon_end(I::ChevronRight)
                            .aria_label(format!("{} v{}", t!("about-view"), item.version))
                            .clicked()
                        {
                            u.history_version = Some(item.version.clone());
                            ui.open_dialog("release-notes");
                        }
                    });
            });
        }
        if u.notes.len() > 3 {
            let (label, icon) = if u.history_expanded {
                ("history-less", I::ChevronUp)
            } else {
                ("history-more", I::ChevronDown)
            };
            ui.separator();
            if ui
                .button(t!(label))
                .ghost()
                .small()
                .icon_end(icon)
                .w_fill()
                .clicked()
            {
                u.history_expanded ^= true;
            }
        }
    }

    pub(super) fn history_dialog(&mut self, ui: &mut Ui<'_>) {
        let u = &mut self.updates;
        let Some(version) = &u.history_version else {
            return;
        };
        let Some(item) = u.notes.iter().find(|n| &n.version == version) else {
            u.history_version = None;
            ui.close_dialog("release-notes");
            return;
        };
        let mut english = u.english.unwrap_or(self.language.tag() == "en-US");
        let (w, h) = ui.window_size();
        let mut close = false;
        let title = format!("{} · v{}", t!("update-history"), item.version);
        chrome::dialog(ui, "release-notes", &title, |ui| {
            ui.overlay(cpui::Place::Center)
                .w(600_f32.min(w * 0.8))
                .h(540_f32.min(h * 0.74))
                .rounded_lg()
                .bg_surface()
                .shadow_lg()
                .p(18)
                .gap(12)
                .children(|ui| {
                    ui.row().w_fill().items_center().gap(10).children(|ui| {
                        ui.text(&title).font_semibold().truncate().w_fill();
                        ui.segmented(&mut english).small().children(|s| {
                            s.item(false, "中文");
                            s.item(true, "English");
                        });
                        close = tool_button(ui, "dialog-close", I::Close, false, false);
                    });
                    ui.separator();
                    ui.key((&item.version, english), |ui| {
                        ui.scroll().fill().children(|ui| {
                            ui.column()
                                .w_fill()
                                .pr(10)
                                .gap(8)
                                .children(|ui| notes(ui, item, english));
                        });
                    });
                });
        });
        if close {
            ui.close_dialog("release-notes");
        }
        if !ui.is_dialog_open("release-notes") {
            u.history_version = None;
        }
        u.english = Some(english);
    }

    pub(super) fn about_header(&self, ui: &mut Ui<'_>) {
        let bg = preferences::panel_color(ui.theme());
        ui.column().w_fill().pb(20).children(|ui| {
            ui.column()
                .w_fill()
                .h(164)
                .items_center()
                .justify_center()
                .rounded_lg()
                .bg(bg)
                .gap(8)
                .children(|ui| {
                    let logo = self.updates.logo.get_or_init(|| {
                        Bitmap::from_png(include_bytes!("../../../../logo.png"))
                            .expect("GitRill logo")
                    });
                    ui.image(logo).size(70, 70);
                    ui.text("GitRill")
                        .text_size(20)
                        .tooltip(t!("about-description"));
                    ui.text(t!(
                        "about-version",
                        version = update::VERSION,
                        arch = update::arch()
                    ))
                    .muted();
                });
        });
    }
    pub(super) fn about_links(&mut self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let muted = cpui::Theme {
            foreground: theme.muted_foreground,
            ..theme
        };
        let branch = document_ref(option_env!("GITHUB_REF"));
        let project = update::URL
            .strip_prefix("https://github.com/")
            .unwrap_or(update::URL);
        about_link(ui, "about-project", project, update::URL, muted);
        let view = t!("about-view").to_string();
        for (key, value, file) in [
            ("about-license-link", "Apache-2.0", "LICENSE-APACHE"),
            ("about-notice", "NOTICE", "NOTICE"),
            ("about-third", &view, "THIRD-PARTY-LICENSES.md"),
        ] {
            ui.separator();
            about_link(
                ui,
                key,
                value,
                &format!("{}/blob/{branch}/{file}", update::URL),
                muted,
            );
        }
    }
}
// Local previews can include the update key before a release tag exists.
fn document_ref(github_ref: Option<&str>) -> &'static str {
    const TAG: &str = concat!("v", env!("CARGO_PKG_VERSION"));
    if github_ref.and_then(|r| r.strip_prefix("refs/tags/")) == Some(TAG) {
        TAG
    } else {
        "main"
    }
}

fn about_link(ui: &mut Ui<'_>, key: &str, value: &str, url: &str, muted: cpui::Theme) {
    ui.row().w_fill().h(40).items_center().children(|ui| {
        ui.text(t!(key)).w_fill();
        ui.with_theme(muted, |ui| {
            if ui
                .button(value)
                .aria_label(t!(key))
                .ghost()
                .icon_end(I::ArrowUpRight)
                .tooltip(url)
                .clicked()
            {
                launch_link(ui, url);
            }
            if tool_button(ui, "update-copy", I::Copy, false, false) {
                copy_link(ui, url);
            }
        });
    });
}
pub(super) fn launch_link(ui: &mut Ui<'_>, url: &str) {
    if links::launch(url.to_string()).is_err() {
        copy_link(ui, url);
    }
}
fn copy_link(ui: &mut Ui<'_>, url: &str) {
    ui.copy_text(url);
    ui.toast(t!("toast-link-copied"));
}
fn notes(ui: &mut Ui<'_>, n: &Notes, english: bool) {
    let mut last = "";
    for e in &n.entries {
        if last != e.category {
            let label = match e.category.as_str() {
                "added" => "update-added",
                "improved" => "update-improved",
                "fixed" => "update-fixed",
                "installation" => "update-installation",
                _ => "update-highlights",
            };
            ui.text(t!(label)).muted().text_sm();
            last = &e.category;
        }
        let text = if english { &e.en } else { &e.zh };
        let prefix = if e.platform == "all" {
            String::new()
        } else {
            format!("{} · ", e.platform)
        };
        ui.text(format!("• {prefix}{text}")).w_fill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_expands_from_three_to_ten_newest_distinct_versions() {
        use cpui_test::{Harness, Role};
        crate::app::tests::install_translations();
        let mut h = Harness::new(GitRillApp::with_preferences_dir(None, None, None));
        h.frame();
        let mut items = (1..=12)
            .chain([11])
            .map(|n| Notes {
                version: format!("0.0.{n}"),
                entries: Vec::new(),
            })
            .collect();
        update::sort_notes(&mut items);
        h.app.updates.notes = items;
        h.resize(1280, 1000);
        h.shortcut(Shortcut::command(','));
        h.click(Role::Button, "About GitRill");
        h.click(Role::TextInput, &t!("settings-search").to_string());
        h.type_text("Release history");
        h.settle();
        let versions = |h: &Harness<GitRillApp>| {
            h.all(Role::Label)
                .into_iter()
                .filter_map(|l| l.name()?.strip_prefix("v0.0.")?.parse::<usize>().ok())
                .collect::<Vec<_>>()
        };
        assert_eq!(versions(&h), [12, 11, 10]);
        h.click(Role::Button, "Show more versions");
        h.settle();
        assert_eq!(versions(&h), (3..=12).rev().collect::<Vec<_>>());
        h.click(Role::Button, "Show fewer versions");
        h.settle();
        assert_eq!(versions(&h), [12, 11, 10]);
    }

    #[test]
    fn about_links_pin_only_the_matching_release_tag() {
        let tag = format!("v{}", update::VERSION);
        assert_eq!(document_ref(None), "main");
        assert_eq!(document_ref(Some("refs/heads/main")), "main");
        assert_eq!(document_ref(Some("refs/tags/other")), "main");
        assert_eq!(document_ref(Some(&format!("refs/tags/{tag}"))), tag);
    }

    #[test]
    fn auto_check_keeps_origin_across_sleep_and_clock_changes() {
        let mut s = Schedule::default();
        assert!(s.tick(true, 90, 5000));
        assert!(!s.tick(true, 3689, 8599));
        assert!(s.tick(true, 3690, 8600));
        assert!(s.tick(true, 7290, 4000));
        assert!(s.tick(true, 7291, 11201));
        assert!(!s.tick(true, 7292, 11202));
        assert!(!s.tick(false, 20000, 50000));
        assert!(s.tick(true, 20001, 50001));
        assert!(!s.tick(true, 20002, 50002));
    }
}
