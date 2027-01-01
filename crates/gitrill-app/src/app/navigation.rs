//! Repository navigation and ownership of operations bound to a repository session.
use super::*;
use gitrill_state::preferences::MAX_RECENT_OPENED;

#[cfg(test)]
mod tests;

struct DialogOwner {
    page: Page,
    repo: Option<(PathBuf, u64)>,
}

#[derive(Default)]
pub(super) struct Navigation {
    /// Only the latest destination may become the live repository.
    pub(super) destination: Option<PathBuf>,
    checking: inspector::Read<Vec<PathBuf>>,
    next_check: std::time::Duration,
    // A switch drops the Git session, but must not discard a typed commit message.
    drafts: HashMap<PathBuf, String>,
    // Completion order can differ from the order of the user's open requests.
    opened_at: HashMap<PathBuf, u64>,
    dialogs: HashMap<&'static str, DialogOwner>,
}

impl GitRillApp {
    pub(super) fn repo_dialog_open(&self, ui: &Ui<'_>) -> bool {
        self.navigation
            .dialogs
            .keys()
            .any(|key| ui.is_dialog_open(key))
    }

    pub(super) fn remember_open(&mut self, root: &Path, request: u64) {
        self.navigation.checking = Default::default();
        self.request_recent_check();
        let opened = &mut self.prefs.recent_repos;
        let order = &mut self.navigation.opened_at;
        if order.get(root).is_some_and(|&newer| newer >= request) {
            return;
        }
        let pos = opened
            .iter()
            .take_while(|p| order.get(*p).is_some_and(|&id| id > request))
            .count();
        if pos >= MAX_RECENT_OPENED {
            return;
        }
        order.insert(root.to_owned(), request);
        if opened.get(pos).is_some_and(|p| p == root) {
            return;
        }
        opened.retain(|p| p != root);
        opened.insert(pos, root.to_owned());
        opened.truncate(MAX_RECENT_OPENED);
        order.retain(|p, _| opened.contains(p));
        self.navigation.drafts.retain(|p, _| opened.contains(p));
    }

    pub(super) fn open_or_switch(&mut self, waker: Waker, path: PathBuf) {
        if let Some(i) = self.repos.iter().position(|r| r.path == path) {
            if self.prefs.recent_repos.contains(&path)
                && self.prefs.recent_repos.first() != Some(&path)
            {
                self.remember_open(&path, request_id());
                self.home.invalidate_library();
                self.save_preferences();
            }
            self.show_repo(i);
        } else {
            self.start_open(waker, path);
        }
    }

    pub(super) fn show_repo(&mut self, index: usize) {
        self.navigation.destination = None;
        self.active_repo = Some(index);
        self.page = Page::Repository;
    }

    /// Drop the watcher, history, previews and pending reads. Writes have their
    /// own lifetime and still report completion for their original root.
    pub(super) fn release_repository(&mut self, index: usize) {
        let repo = self.repos.remove(index);
        if let Some(load) = self.loading.remove(&repo.path) {
            load.token.cancel();
        }
        self.home.opening.remove(&repo.path);
        self.home.placements.remove(&repo.path);
        self.detach_write(&repo.path);
        self.active_repo = None;
        self.next_fetch = None;
        self.home.invalidate_library();
    }

    pub(super) fn close_repository(&mut self) {
        self.navigation.destination = None;
        self.pending_open.clear();
        for path in self.home.opening.drain() {
            if let Some(load) = self.loading.remove(&path) {
                load.token.cancel();
            }
            self.home.placements.remove(&path);
        }
        if !self.repos.is_empty() {
            self.release_repository(0);
        }
        self.page = Page::Welcome;
        self.request_recent_check();
    }

    pub(super) fn replace_repository(&mut self, mut opened: OpenRepo) {
        if let Some(repo) = self.repos.first_mut() {
            if !repo.commit_message.is_empty()
                && !repo.working.mutating
                && repo.working.amend.is_none()
                && Some(&repo.commit_message) != repo.snapshot.commit_template.as_ref()
                && self.prefs.recent_repos.contains(&repo.path)
            {
                self.navigation
                    .drafts
                    .insert(repo.path.clone(), std::mem::take(&mut repo.commit_message));
            }
            self.release_repository(0);
        }
        if let Some(message) = self.navigation.drafts.remove(&opened.path) {
            opened.commit_message = message;
        }
        self.repos.push(opened);
    }

    pub(super) fn forget_recent_state(&mut self, path: &Path) {
        self.navigation.opened_at.remove(path);
        self.navigation.drafts.remove(path);
    }

    pub(super) fn request_recent_check(&mut self) {
        self.navigation.next_check = std::time::Duration::ZERO;
    }

    pub(super) fn poll_recent(&mut self, ui: &mut Ui<'_>) {
        use inspector::Read;
        use std::time::Duration;
        self.navigation.checking.poll();
        if let Read::Ready(missing) = &mut self.navigation.checking {
            let missing = std::mem::take(missing);
            self.navigation.checking = Read::Idle;
            let count = self.prefs.recent_repos.len();
            for path in missing {
                if self.loading.contains_key(&path) || self.writes.contains_key(&path) {
                    continue;
                }
                self.prefs.recent_repos.retain(|p| p != &path);
                self.forget_recent_state(&path);
            }
            if count != self.prefs.recent_repos.len() {
                self.home.invalidate_library();
                self.save_preferences();
            }
        }
        if self.prefs.recent_repos.is_empty() {
            return;
        }
        let now = ui.elapsed();
        if self.navigation.next_check <= now
            && !matches!(self.navigation.checking, Read::Pending(_))
        {
            let mut roots = self.prefs.recent_repos.clone();
            self.navigation.next_check = now + Duration::from_secs(15);
            self.navigation.checking.load(&ui.waker(), move || {
                roots.retain(|root| repository_missing(root));
                Ok(roots)
            });
        }
        if self.navigation.next_check > now {
            ui.request_repaint_after(self.navigation.next_check - now);
        }
    }

    /// Bind every repository-dependent modal, including nested dialogs and the
    /// Settings menu's action launcher, at open time rather than on submit.
    pub(super) fn open_repo_dialog(&mut self, ui: &mut Ui<'_>, key: &'static str) {
        let owner = DialogOwner {
            page: self.page,
            repo: self.active_repo().map(|r| (r.path.clone(), r.session)),
        };
        self.navigation.dialogs.insert(key, owner);
        ui.open_dialog(key);
    }

    /// Called after applying navigation, before evaluating any modal buttons.
    pub(super) fn check_dialog_owners(&mut self, ui: &mut Ui<'_>) {
        let current = self
            .active_repo
            .and_then(|i| self.repos.get(i))
            .map(|r| (&r.path, r.session));
        self.navigation.dialogs.retain(|&key, owner| {
            if !ui.is_dialog_open(key) {
                return false;
            }
            if owner.page == self.page && owner.repo.as_ref().map(|(p, s)| (p, *s)) == current {
                return true;
            }
            ui.close_dialog(key);
            // Drop pending reads and any draft that can receive a late reply.
            match key {
                "gitflow" => self.gitflow_draft = None,
                "bisect" => self.bisect = None,
                "custom-actions" => {
                    self.custom_actions_draft = None;
                    ui.close_dialog("review-custom");
                }
                "preferences" => ui.close_dialog("review-settings-action"),
                "compare" => self.compare = None,
                "statistics" => self.statistics = None,
                "maintenance" => self.maintenance = None,
                "lfs" => {
                    self.lfs_draft = None;
                    ui.close_dialog("review-lfs");
                }
                "commit-file-diff" => self.commit_file = None,
                "interactive-rebase" => {
                    self.interactive_rebase_repo = None;
                    self.interactive_rebase_draft = inspector::Read::Idle;
                }
                _ => {}
            }
            false
        });
    }
}

// Check the recorded root itself. Git discovery from a deleted nested repository
// could otherwise climb to a different repository in a parent directory.
fn repository_missing(root: &Path) -> bool {
    use std::io::ErrorKind::NotFound;
    match std::fs::metadata(root) {
        Ok(meta) if !meta.is_dir() => true,
        Ok(_) => {
            // .git can be a directory or a linked worktree's gitfile.
            // Bare repositories have HEAD directly under their root.
            matches!(root.join(".git").try_exists(), Ok(false))
                && matches!(root.join("HEAD").try_exists(), Ok(false))
        }
        Err(error) if error.kind() == NotFound => {
            // Avoid dropping repositories on unavailable external volumes.
            for parent in root.ancestors().skip(1) {
                if matches!(parent.to_str(), Some("/Volumes" | "/mnt" | "/media")) {
                    return false;
                }
                match std::fs::metadata(parent) {
                    Ok(meta) => return meta.is_dir(),
                    Err(e) if e.kind() == NotFound => continue,
                    Err(_) => return false,
                }
            }
            false
        }
        Err(_) => false,
    }
}
