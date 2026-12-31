//! Repository navigation and ownership of operations opened from a tab.
use super::*;

#[cfg(test)]
mod tests;

struct DialogOwner {
    page: Page,
    repo: Option<(PathBuf, u64)>,
}

#[derive(Default)]
pub(super) struct Navigation {
    /// Opening another tab is allowed to populate the library even if the
    /// user chose a different destination while Git was reading the snapshot.
    pub(super) destination: Option<PathBuf>,
    pub(super) closed: HashMap<PathBuf, u64>,
    dialogs: HashMap<&'static str, DialogOwner>,
}

impl GitRillApp {
    pub(super) fn repo_dialog_open(&self, ui: &Ui<'_>) -> bool {
        self.navigation
            .dialogs
            .keys()
            .any(|key| ui.is_dialog_open(key))
    }

    pub(super) fn show_repo(&mut self, index: usize) {
        self.navigation.destination = None;
        self.active_repo = Some(index);
        self.page = Page::Repository;
    }

    /// Bind every tab-dependent modal, including nested dialogs and the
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
