//! Command palette, action dispatch and keyboard shortcuts.
use super::*;

const PALETTE_ROW: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Selection {
    action: Action,
    row: usize,
}

impl Selection {
    fn resolve(entries: &[PaletteEntry], previous: Option<Self>, delta: isize) -> Option<Self> {
        if entries.is_empty() {
            return None;
        }
        let row = previous
            .and_then(|old| entries.iter().position(|entry| entry.action == old.action))
            .unwrap_or(0);
        let row = (row as isize + delta).rem_euclid(entries.len() as isize) as usize;
        Some(Self {
            action: entries[row].action,
            row,
        })
    }
}

fn palette_row(ui: &mut Ui<'_>, entry: &PaletteEntry, active: bool) -> bool {
    use cpui::{Font, Rect};
    let font = Font::ui(13.);
    let small = Font::ui(12.);
    let y = crate::history::center_text(ui, font, PALETTE_ROW);
    let key_y = crate::history::center_text(ui, small, PALETTE_ROW);
    let mut clipped = false;
    let r = ui
        .canvas(Sizing::FILL, PALETTE_ROW)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(&entry.label)
        .keys(&[Key::Space, Key::Enter])
        .paint(|p| {
            let t = *p.theme();
            let (width, height) = p.size();
            let bg = if active {
                sidebar::selected_background(&t)
            } else {
                t.surface.mix(t.foreground, 0.06)
            };
            if active || p.response().hovered() {
                p.rounded(Rect::new(0., 1., width, height - 2.), 5., bg);
            }
            if active {
                p.rounded(
                    Rect::new(3., 6., 3., height - 12.),
                    1.5,
                    gitrill_ui::theme::selection_ink(&t),
                );
            }
            let mut right = width - 10.;
            if let Some(shortcut) = &entry.shortcut {
                right -= p.measure(small, shortcut);
                p.text(
                    small,
                    (right, key_y),
                    shortcut,
                    gitrill_ui::theme::readable(t.muted_foreground, bg),
                );
                right -= 12.;
            }
            let label = file_rows::fit(p, font, &entry.label, right - 13., false);
            clipped = label != entry.label;
            p.text(font, (13., y), label, t.foreground);
        });
    if clipped {
        ui.tooltip(&r, &entry.label);
    }
    sidebar::activated(ui, &r)
}

impl GitRillApp {
    pub(super) fn open_palette(&mut self, ui: &mut Ui<'_>) {
        self.palette_query.clear();
        self.palette_selected = None;
        self.open_repo_dialog(ui, "command-palette");
    }

    pub(super) fn palette_entries(&self, query: &str) -> Vec<PaletteEntry> {
        let mut actions = vec![
            Action::OpenRepository,
            Action::Welcome,
            Action::Settings,
            Action::CustomActions,
            Action::Shortcuts,
            Action::CloneRepository,
            Action::InitRepository,
            Action::Sample,
        ];
        if let Some(repo) = self.active_repo() {
            actions.push(Action::RefreshRepository);
            actions.extend(SidebarSection::ALL.map(Action::Sidebar));
            actions.push(Action::ClearView);
            actions.push(Action::ApplyPatch);
            actions.push(Action::CreateArchive);
            actions.push(Action::FormatPatch);
            actions.push(Action::GitMaintenance);
            actions.push(Action::GitGc);
            actions.push(Action::UndoLastCommit);
            actions.push(Action::RepositoryStatistics);
            actions.push(Action::GitBisect);
            actions.push(Action::GitLfs);
            actions.push(Action::CompareRevisions);
            actions.push(Action::GitFlow);
            actions.push(Action::RepoLinks);

            if repo.selected_commit().is_some() {
                actions.extend([
                    Action::CopySelectedSha,
                    Action::CopySelectedSubject,
                    Action::SearchByAuthor,
                    Action::InteractiveRebase,
                ]);
            }
        }
        actions.extend([
            Action::AppearanceSystem,
            Action::AppearanceLight,
            Action::AppearanceDark,
            Action::LanguageEnglish,
            Action::LanguageChinese,
            Action::LanguageTraditional,
            Action::GitCredentials,
            Action::Workspaces,
        ]);
        let needle = query.trim().to_lowercase();
        actions
            .into_iter()
            .filter_map(|action| {
                let label = self.action_label(action);
                if needle.is_empty() || label.to_lowercase().contains(&needle) {
                    Some(PaletteEntry {
                        action,
                        label,
                        shortcut: action_shortcut(action, &self.prefs),
                    })
                } else {
                    None
                }
            })
            .collect()
    }

    pub(super) fn action_label(&self, action: Action) -> String {
        match action {
            Action::OpenRepository => t!("action-open").to_string(),
            Action::RefreshRepository => t!("action-refresh").to_string(),
            Action::Welcome => t!("action-welcome").to_string(),
            Action::Shortcuts => t!("settings-keys").to_string(),
            Action::Settings => t!("repo-settings").to_string(),
            Action::Sample => t!("start-demo").to_string(),
            Action::CloneRepository => t!("create-clone").to_string(),
            Action::InitRepository => t!("create-init").to_string(),
            Action::Sidebar(section) => {
                format!("{}: {}", t!("action-sidebar"), t!(section.label_key()))
            }
            Action::ClearView => t!("action-clear").to_string(),
            Action::CopySelectedSha => t!("action-copy-sha").to_string(),
            Action::CopySelectedSubject => t!("action-copy-subject").to_string(),
            Action::SearchByAuthor => t!("action-search-author").to_string(),
            Action::AppearanceSystem => t!("action-appearance-system").to_string(),
            Action::AppearanceLight => t!("action-appearance-light").to_string(),
            Action::AppearanceDark => t!("action-appearance-dark").to_string(),
            Action::LanguageEnglish => t!("action-language-en").to_string(),
            Action::LanguageChinese => t!("action-language-zh").to_string(),
            Action::LanguageTraditional => t!("action-language-tw").to_string(),
            Action::ApplyPatch => t!("action-apply-patch").to_string(),
            Action::InteractiveRebase => t!("action-interactive-rebase").to_string(),
            Action::CreateArchive => t!("action-create-archive").to_string(),
            Action::FormatPatch => t!("action-format-patch").to_string(),
            Action::GitCredentials => t!("action-git-credentials").to_string(),
            Action::GitMaintenance => t!("action-maintenance").to_string(),
            Action::GitGc => t!("action-gc").to_string(),
            Action::UndoLastCommit => t!("action-undo-commit").to_string(),
            Action::RepositoryStatistics => t!("action-statistics").to_string(),
            Action::GitBisect => t!("action-bisect").to_string(),
            Action::GitLfs => t!("action-lfs").to_string(),
            Action::CompareRevisions => t!("action-compare").to_string(),
            Action::GitFlow => t!("action-gitflow").to_string(),
            Action::RepoLinks => t!("action-links").to_string(),
            Action::CustomActions => t!("action-custom-actions").to_string(),
            Action::Workspaces => t!("action-workspaces").to_string(),
        }
    }

    pub(super) fn execute_action(&mut self, ui: &mut Ui<'_>, action: Action, waker: &Waker) {
        match action {
            Action::OpenRepository => {
                self.open_folder_form(ui);
            }
            Action::RefreshRepository => {
                if let Some(index) = self.active_repo {
                    self.start_refresh(waker, index);
                }
            }
            Action::Shortcuts => self.show_settings(ui, preferences::Section::Keys),
            Action::Settings => self.show_settings(ui, preferences::Section::General),
            Action::Welcome => {
                self.navigation.destination = None;
                self.page = Page::Welcome;
            }
            Action::Sample => self.open_sample(ui),
            Action::CloneRepository => self.open_create(ui, true),
            Action::InitRepository => self.open_create(ui, false),
            Action::Sidebar(section) => {
                if let Some(index) = self.active_repo {
                    self.show_repo(index);
                    if let Some(repo) = self.repos.get_mut(index) {
                        if section == SidebarSection::Stashes {
                            repo.mode = RepoMode::Stashes;
                            repo.outline.reveal(SidebarSection::Branches);
                        } else {
                            repo.mode = RepoMode::History;
                            repo.outline.reveal(section);
                        }
                    }
                }
            }
            Action::ClearView => {
                if let Some(index) = self.active_repo {
                    self.clear_view(waker, index);
                }
            }
            Action::CopySelectedSha => {
                if let Some(sha) = self.selected_commit().map(|commit| commit.sha.clone()) {
                    ui.copy_text(sha);
                    ui.toast(t!("toast-copied"));
                }
            }
            Action::CopySelectedSubject => {
                if let Some(subject) = self.selected_commit().map(|commit| commit.subject.clone()) {
                    ui.copy_text(subject);
                    ui.toast(t!("toast-copied"));
                }
            }
            Action::SearchByAuthor => {
                if let Some(index) = self.active_repo {
                    let author = self.repos[index]
                        .selected_commit()
                        .map(|commit| commit.author.name.clone());
                    if let Some(author) = author {
                        let repo = &mut self.repos[index];
                        repo.mode = RepoMode::History;
                        self.focus_search = true;
                        repo.search_query = author;
                        repo.search_method = Some(CommitSearchMethod::ByAuthor);
                        self.show_repo(index);
                        self.apply_search(waker, index);
                    }
                }
            }
            Action::AppearanceSystem | Action::AppearanceLight | Action::AppearanceDark => {
                self.appearance = match action {
                    Action::AppearanceLight => AppearancePreference::Light,
                    Action::AppearanceDark => AppearancePreference::Dark,
                    _ => AppearancePreference::System,
                };
                ui.set_appearance(appearance_to_cpui(self.appearance));
                self.prefs.appearance = self.appearance;
                self.save_preferences();
            }
            Action::LanguageEnglish | Action::LanguageChinese | Action::LanguageTraditional => {
                self.language = match action {
                    Action::LanguageChinese => LanguageChoice::Chinese,
                    Action::LanguageTraditional => LanguageChoice::Traditional,
                    _ => LanguageChoice::English,
                };
                let tag = self.language.tag();
                ui.set_language(tag);
                self.prefs.language = Some(tag.to_owned());
                self.save_preferences();
            }
            Action::ApplyPatch => {
                if let Some(index) = self.active_repo {
                    let root = self.repos[index].path.clone();
                    self.apply_patch_draft = ApplyPatchDraft::default();
                    self.apply_patch_repo = Some(root);
                    self.open_repo_dialog(ui, "apply-patch");
                }
            }
            Action::InteractiveRebase => self.open_rebase(ui, waker),
            Action::CreateArchive => {
                if let Some(index) = self.active_repo {
                    let root = self.repos[index].path.clone();
                    let target = self.repos[index]
                        .selected_commit()
                        .map(|commit| commit.sha.clone())
                        .unwrap_or_else(|| "HEAD".to_owned());
                    self.archive_draft = ArchiveDraft {
                        target,
                        ..Default::default()
                    };
                    self.archive_repo = Some(root);
                    self.open_repo_dialog(ui, "create-archive");
                }
            }
            Action::FormatPatch => {
                if let Some(index) = self.active_repo {
                    let root = self.repos[index].path.clone();
                    let target = self.repos[index]
                        .selected_commit()
                        .map(|commit| commit.sha.clone())
                        .unwrap_or_else(|| "HEAD".to_owned());
                    self.format_patch_draft = FormatPatchDraft {
                        target,
                        ..Default::default()
                    };
                    self.format_patch_repo = Some(root);
                    self.open_repo_dialog(ui, "format-patch");
                }
            }
            Action::GitCredentials => {
                self.git_credentials_draft = GitCredentialsDraft {
                    ssh_key: self.prefs.ssh_key.clone().unwrap_or_default(),
                    credential_helper: self.prefs.credential_helper.clone().unwrap_or_default(),
                    signing_key: self.prefs.signing_key.clone().unwrap_or_default(),
                    sign_commits: self.prefs.sign_commits,
                };
                ui.open_dialog("git-credentials");
            }
            Action::GitMaintenance => {
                if let Some(index) = self.active_repo {
                    let root = self.repos[index].path.clone();
                    self.maintenance = Some(MaintenanceDraft {
                        request: 0,
                        selected: BTreeSet::new(),
                        root: root.clone(),
                        include_ignored: false,
                        loading: true,
                        error: None,
                        snapshot: None,
                    });
                    self.spawn_maintenance_load(waker, root, false);
                    self.open_repo_dialog(ui, "maintenance");
                }
            }
            Action::GitGc => {
                if let Some(index) = self.active_repo {
                    let root = self.repos[index].path.clone();
                    let toast = format!("{}", t!("toast-gc-complete"));
                    self.run_repo_op_by_root(waker, &root, "git gc", toast, move |git, info| {
                        git.gc(info, false).map(|_| ())
                    });
                }
            }
            Action::UndoLastCommit => {
                if let Some(index) = self.active_repo {
                    let repo = &self.repos[index];
                    if repo.snapshot.head.is_some()
                        && repo.snapshot.branch.is_some()
                        && !repo.snapshot.operation.is_active()
                    {
                        self.review_action(ui, index, guard::Action::Undo);
                    } else {
                        ui.toast(t!("undo-unavailable"));
                    }
                }
            }
            Action::RepositoryStatistics => {
                if let Some(index) = self.active_repo {
                    let info = self.repos[index].snapshot.info.clone();
                    self.open_statistics(waker, &info);
                    self.open_repo_dialog(ui, "statistics");
                }
            }
            Action::GitBisect => {
                if let Some(index) = self.active_repo {
                    let info = self.repos[index].snapshot.info.clone();
                    self.open_bisect(ui, waker, &info);
                }
            }
            Action::GitLfs => {
                if let Some(index) = self.active_repo {
                    let root = self.repos[index].path.clone();
                    let mut dependency = inspector::Read::Idle;
                    let cwd = root.clone();
                    let defaults = self.git_defaults();
                    dependency.cancellable(waker, move |token| {
                        discover_git(defaults)
                            .and_then(|git| {
                                git.with_cancel(token)
                                    .command(cwd)
                                    .args(["lfs", "version"])
                                    .run()?
                                    .into_success()
                            })
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                    });
                    self.lfs_draft = Some(LfsDraft {
                        dependency,
                        root,
                        patterns: inspector::Read::Idle,
                        duplicate: false,
                        pattern: String::new(),
                    });
                    self.open_repo_dialog(ui, "lfs");
                }
            }
            Action::CompareRevisions => {
                if self.active_repo.is_some() {
                    self.compare = Some(CompareView::default());
                    self.open_repo_dialog(ui, "compare");
                }
            }
            Action::GitFlow => {
                if self.active_repo.is_some() {
                    self.gitflow_draft = Some(GitFlowDraft {
                        step: FlowStep::Start,
                        kind: GitFlowKind::Feature,
                        name: String::new(),
                        tag: String::new(),
                    });
                    self.open_repo_dialog(ui, "gitflow");
                }
            }
            Action::RepoLinks => {
                self.links_draft = Some(LinksDraft {
                    issue: self.prefs.issue_url_template.clone().unwrap_or_default(),
                    pr: self.prefs.pr_url_template.clone().unwrap_or_default(),
                });
                self.open_repo_dialog(ui, "links");
            }
            Action::CustomActions => {
                self.custom_actions_draft = Some(CustomActionsDraft {
                    actions: self.prefs.custom_actions.clone(),
                    name: String::new(),
                    command: String::new(),
                });
                self.open_repo_dialog(ui, "custom-actions");
            }
            Action::Workspaces => {
                self.workspace_draft = Some(WorkspaceDraft::default());
                ui.open_dialog("workspaces");
            }
        }
    }

    pub(super) fn spawn_maintenance_load(
        &mut self,
        waker: &Waker,
        root: PathBuf,
        include_ignored: bool,
    ) {
        let Some(draft) = self.maintenance.as_mut() else {
            return;
        };
        let request = request_id();
        draft.request = request;
        let sender = self.task_tx.clone();
        let waker = waker.clone();
        let defaults = self.git_defaults();
        let path = root.clone();
        read_budget::read(
            CancelToken::new(),
            move |token| {
                discover_git(defaults)
                    .and_then(|git| {
                        let git = git.with_cancel(token);
                        let info = git.open(&path)?;
                        git.maintenance_snapshot(&info, include_ignored)
                    })
                    .map_err(|error| error.to_string())
            },
            move |result| {
                let _ = sender.send(BackgroundResult::MaintenanceLoaded {
                    request,
                    root,
                    include_ignored,
                    result,
                });
                waker.wake();
            },
        );
    }

    pub(super) fn handle_shortcuts(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if ui.is_dialog_open("command-palette") || ui.is_dialog_open("preferences") {
            return;
        }
        if ui.shortcut_pressed(customize::key(&self.prefs, 1)) {
            self.open_palette(ui);
            return;
        }
        if ui.shortcut_pressed(customize::key(&self.prefs, 3)) {
            self.show_settings(ui, preferences::Section::General);
            return;
        }
        if ui.shortcut_pressed(customize::key(&self.prefs, 0)) {
            self.open_folder_form(ui);
            return;
        }
        if ui.shortcut_pressed(customize::key(&self.prefs, 4))
            && let Some(index) = self.active_repo
        {
            self.start_refresh(waker, index);
        }
        if self.page == Page::Welcome && ui.shortcut_pressed(customize::key(&self.prefs, 2)) {
            self.focus_search = true;
            return;
        }
        if ui.shortcut_pressed(customize::key(&self.prefs, 2))
            && let Some(index) = self.active_repo
        {
            self.show_repo(index);
            if let Some(repo) = self.active_repo.and_then(|n| self.repos.get_mut(n)) {
                repo.mode = RepoMode::History;
            }
            self.focus_search = true;
        }
    }

    pub(super) fn command_palette(&mut self, ui: &mut Ui<'_>, waker: &Waker) {
        if !ui.is_dialog_open("command-palette") {
            return;
        }
        let mut query = std::mem::take(&mut self.palette_query);
        let mut selected = self.palette_selected;
        let mut chosen = None;
        chrome::dialog(ui, "command-palette", t!("palette-title"), |ui| {
            // A frame may contain several repeats of the same key.
            let delta = ui
                .input()
                .keys
                .iter()
                .map(|key| match key {
                    Key::Down => 1,
                    Key::Up => -1,
                    _ => 0,
                })
                .sum();
            ui.take_key(Key::Down);
            ui.take_key(Key::Up);
            let enter = ui.take_key(Key::Enter);
            let input = gitrill_ui::theme::field(ui, |ui| {
                ui.text_input(&mut query)
                    .placeholder(t!("palette-placeholder"))
                    .autofocus()
                    .response()
            });
            let entries = self.palette_entries(&query);
            selected = Selection::resolve(&entries, self.palette_selected, delta);
            let Some(current) = selected else {
                chrome::empty(ui, I::Search, t!("palette-empty"));
                return;
            };
            let height = (entries.len() as f32 * PALETTE_ROW).min(320.0);
            // CPUI resolves scroll requests against the previous layout.
            // Don't clamp a restored row to the shorter filtered list.
            let list = ui.key((&query, entries.len()), |ui| {
                ui.list(entries.len())
                    .row_height(PALETTE_ROW)
                    .h(height)
                    .show(|ui, index| {
                        let entry = &entries[index];
                        let active = index == current.row;
                        if palette_row(ui, entry, active) {
                            chosen = Some(entry.action);
                        }
                    })
            });
            let submit = enter || input.submitted();
            if selected != self.palette_selected || input.changed() || delta != 0 {
                ui.scroll_to_row(&list, current.row);
            } else if submit {
                // The mouse may have scrolled the highlight out of sight.
                // Reveal it on Enter before accepting a command from that row.
                let top = current.row as f32 * PALETTE_ROW;
                if ui
                    .scroll_metrics(&list)
                    .is_some_and(|m| top >= m.offset && top + PALETTE_ROW <= m.offset + m.viewport)
                {
                    chosen = Some(current.action);
                } else {
                    ui.scroll_to_row(&list, current.row);
                }
            }
        });
        self.palette_query = query;
        self.palette_selected = selected;
        if let Some(action) = chosen {
            ui.close_dialog("command-palette");
            self.execute_action(ui, action, waker);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_tracks_actions_across_filters_wraps_and_command_changes() {
        let entries =
            [Action::Welcome, Action::Settings, Action::Workspaces].map(|action| PaletteEntry {
                action,
                label: String::new(),
                shortcut: None,
            });
        let first = Selection::resolve(&entries, None, 0);
        let last = Selection::resolve(&entries, first, -1);
        assert_eq!(last.unwrap().action, Action::Workspaces);
        assert_eq!(Selection::resolve(&entries, last, 1), first);
        assert_eq!(Selection::resolve(&entries, first, 5), last);
        let filtered = Selection::resolve(&entries[1..], last, 0);
        assert_eq!(filtered.unwrap().row, 1);
        assert_eq!(Selection::resolve(&entries, filtered, 0), last);
        assert_eq!(Selection::resolve(&entries[..2], last, 0), first);
        assert_eq!(Selection::resolve(&[], first, -1), None);
    }
}
