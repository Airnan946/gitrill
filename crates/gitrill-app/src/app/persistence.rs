//! At most one writer and one pending revision. A burst of edits updates a
//! deadline; cloning and serialization are deferred until the burst settles.
use super::*;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const DEBOUNCE: Duration = Duration::from_millis(150);
const READ_FAILED: &str = "preferences-read-failed";
const WRITE_FAILED: &str = "preferences-write-failed";

#[derive(Default)]
enum Store {
    #[default]
    InMemory,
    Protected,
    Directory(PathBuf),
}

#[derive(Default)]
pub(super) struct Persistence {
    store: Store,
    due: Option<Instant>,
    notice: Option<&'static str>,
    writing: Option<thread::JoinHandle<std::io::Result<()>>>,
    failed: bool,
    writing_notice: Option<&'static str>,
}

impl GitRillApp {
    pub(super) fn with_preferences_dir(
        instance: Option<SingleInstance>,
        initial_path: Option<PathBuf>,
        directory: Option<PathBuf>,
    ) -> Self {
        let (prefs, store) = match directory {
            Some(dir) => match Preferences::try_load_from(&dir) {
                Ok(prefs) => (prefs, Store::Directory(dir)),
                Err(_) => (Preferences::default(), Store::Protected),
            },
            None => (Preferences::default(), Store::Protected),
        };
        let mut app = Self::with_state(prefs, instance, initial_path.into_iter().collect());
        if matches!(store, Store::Protected) {
            app.pending_toast = Some(t!(READ_FAILED).to_string());
        }
        app.persistence.store = store;
        app
    }

    pub(super) fn save_preferences(&mut self) {
        self.schedule_save(None);
    }

    pub(super) fn schedule_save(&mut self, notice: Option<&'static str>) {
        let state = &mut self.persistence;
        match state.store {
            Store::InMemory => {
                if let Some(key) = notice {
                    self.pending_toast = Some(t!(key).to_string());
                }
            }
            Store::Protected => self.pending_toast = Some(t!(READ_FAILED).to_string()),
            Store::Directory(_) => {
                if notice.is_some() {
                    state.notice = notice;
                }
                state.due = Some(if state.notice.is_some() {
                    Instant::now()
                } else {
                    Instant::now() + DEBOUNCE
                });
            }
        }
    }

    fn persistent_preferences(&self) -> Preferences {
        let mut prefs = self.prefs.clone();
        if !crate::update::valid_proxy(&prefs.update_proxy) {
            prefs.update_proxy.clear();
        }
        prefs.pinned_branches.retain(|p, _| !self.home.is_sample(p));
        prefs
    }

    pub(super) fn poll_preferences(&mut self, ui: &mut Ui<'_>) {
        if let Some(job) = &self.persistence.writing {
            if !job.is_finished() {
                ui.request_repaint_after(Duration::from_millis(40));
                return;
            }
            if let Some(key) = self.persistence.finish() {
                ui.toast(t!(key));
            }
        }
        let Some(due) = self.persistence.due else {
            return;
        };
        let remaining = due.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            ui.request_repaint_after(remaining);
            return;
        }
        let Store::Directory(dir) = &self.persistence.store else {
            return;
        };
        let dir = dir.clone();
        let prefs = self.persistent_preferences();
        self.persistence.due = None;
        let notice = self.persistence.notice.take();
        match thread::Builder::new()
            .name("preferences".into())
            .spawn(move || prefs.save_to(&dir))
        {
            Ok(job) => {
                self.persistence.writing = Some(job);
                self.persistence.writing_notice = notice;
                ui.request_repaint_after(Duration::from_millis(40));
            }
            Err(_) => {
                self.persistence.failed = true;
                ui.toast(t!(WRITE_FAILED));
            }
        }
    }

    pub(super) fn flush_preferences(&mut self) -> bool {
        self.persistence.finish();
        let pending = self.persistence.due.take().is_some();
        let failed = std::mem::take(&mut self.persistence.failed);
        if let Store::Directory(dir) = &self.persistence.store
            && (pending || failed)
            && self.persistent_preferences().save_to(dir).is_err()
        {
            eprintln!("{}", t!(WRITE_FAILED));
            self.persistence.failed = true;
            return false;
        }
        !matches!(self.persistence.store, Store::Protected)
    }
}

impl Persistence {
    pub(super) fn warning(&self) -> Option<&'static str> {
        match self.store {
            Store::Protected => Some(READ_FAILED),
            _ if self.failed => Some(WRITE_FAILED),
            _ => None,
        }
    }
    fn finish(&mut self) -> Option<&'static str> {
        let result = self.writing.take()?.join();
        let notice = self.writing_notice.take();
        self.failed = !matches!(result, Ok(Ok(())));
        if self.failed {
            Some(WRITE_FAILED)
        } else {
            notice
        }
    }
}

impl Drop for GitRillApp {
    fn drop(&mut self) {
        self.flush_preferences();
    }
}
