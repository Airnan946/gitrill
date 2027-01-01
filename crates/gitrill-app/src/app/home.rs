//! The start screen, repository library and preferences share a single chrome.
use super::*;
use inspector::Read;
mod library;
use library::{Library, Shown};

#[derive(Default, PartialEq, Clone)]
enum Filter {
    #[default]
    All,
    Favorites,
    DefaultGroup,
    Group(String),
}
pub(super) struct Home {
    library: std::cell::OnceCell<Arc<Library>>,
    shown: Option<Shown>,
    art: Bitmap,
    filter: Filter,
    query: String,
    group: String,
    group_dir: String,
    placement: repo_fields::Placement,
    pub(super) placements: HashMap<PathBuf, repo_fields::Placement>,
    members: BTreeSet<PathBuf>,
    pub trusted: BTreeSet<PathBuf>,
    always_trust: bool,
    open_path: String,
    scan_root: PathBuf,
    open_error: Option<(PathBuf, GitError)>,
    pub opening: HashSet<PathBuf>,
    pub(super) git: git_program::ProgramSettings,
    sample: Read<tempfile::TempDir>,
    scan: Read<gitrill_git::ScanOutcome>,
    checked: Vec<bool>,
    pub(super) settings: preferences::Section,
    pub(super) settings_query: String,
}
impl Home {
    pub fn failed(&mut self, root: PathBuf, error: GitError) {
        self.placement = self.placements.remove(&root).unwrap_or_default();
        self.always_trust = false;
        self.open_path = match &error {
            GitError::UnsafeDirectory { path, .. } => path,
            _ => &root,
        }
        .display()
        .to_string();
        self.open_error = Some((root, error));
    }

    pub fn new() -> Self {
        Self {
            library: Default::default(),
            shown: None,
            art: Bitmap::from_png(include_bytes!("../../assets/folder@2x.png"))
                .expect("bundled folder icon"),
            filter: Filter::All,
            query: String::new(),
            group: String::new(),
            group_dir: String::new(),
            placement: Default::default(),
            placements: Default::default(),
            members: BTreeSet::new(),
            opening: HashSet::new(),
            trusted: Default::default(),
            always_trust: false,
            open_path: String::new(),
            scan_root: Default::default(),
            open_error: None,
            git: Default::default(),
            sample: Read::Idle,
            scan: Read::Idle,
            checked: vec![],
            settings: preferences::Section::General,
            settings_query: String::new(),
        }
    }
    pub fn is_sample(&self, root: &Path) -> bool {
        matches!(&self.sample, Read::Ready(temp) if root.starts_with(temp.path()))
    }
}
impl GitRillApp {
    pub(super) fn show_group(&mut self, group: Option<String>) {
        self.navigation.destination = None;
        self.page = Page::Welcome;
        self.home.query.clear();
        self.home.filter = group.map_or(Filter::DefaultGroup, Filter::Group);
    }

    pub(super) fn poll_home(&mut self, ui: &mut Ui<'_>) {
        self.poll_git_program(ui);
        self.poll_recent(ui);
        if matches!(self.home.sample, Read::Pending(_)) {
            self.home.sample.poll();
            match &self.home.sample {
                Read::Ready(t) => self.start_open(ui.waker(), t.path().join("CloudNotes")),
                Read::Failed(e) => self.error = Some(e.clone()),
                _ => {}
            }
        }
        if let Some(root) = ui
            .file_dialog_result("scan-root")
            .and_then(|p| p.first().cloned())
        {
            let defaults = self.git_defaults();
            self.home.scan_root = root.clone();
            self.home.checked.clear();
            self.home.scan.cancellable(&ui.waker(), move |token| {
                discover_git(defaults)
                    .map(|git| {
                        gitrill_git::scan_repositories(
                            &git.with_cancel(token),
                            &root,
                            gitrill_git::DEFAULT_SCAN_DEPTH,
                        )
                    })
                    .map_err(|e| e.to_string())
            });
            ui.open_dialog("scan");
        }
        if matches!(self.home.scan, Read::Pending(_)) {
            self.home.scan.poll();
            if let Read::Ready(scan) = &self.home.scan {
                self.home.checked = vec![true; scan.repositories.len()];
            }
        }
    }
    pub(super) fn current_group_dir(&self) -> Option<&Path> {
        if let Filter::Group(name) = &self.home.filter {
            return self
                .prefs
                .workspaces
                .iter()
                .find(|g| &g.name == name)?
                .clone_dir
                .as_deref();
        }
        None
    }
    fn title_bar(&mut self, ui: &mut Ui<'_>, sidebar: Option<f32>, total: usize) {
        let mut selected = self.home.filter.clone();
        let leading = |ui: &mut Ui<'_>, _: &mut chrome::Header| {
            ui.row()
                .pl(if cfg!(target_os = "macos") { 12. } else { 6. })
                .children(|ui| {
                    ui.text(APP_NAME).font_semibold();
                });
            chrome::nav_group(ui, |ui| {
                for (filter, key, icon, count) in [
                    (Filter::All, "library-all", I::Folders, total),
                    (
                        Filter::Favorites,
                        "library-stars",
                        I::Star,
                        self.prefs.favorites.len(),
                    ),
                ] {
                    if chrome::nav_button(ui, key, icon, Some(count), selected == filter, false) {
                        selected = filter;
                    }
                }
            });
        };
        let title = match &self.home.filter {
            Filter::All => t!("library-all").to_string(),
            Filter::Favorites => t!("library-stars").to_string(),
            Filter::DefaultGroup => t!("library-default").to_string(),
            Filter::Group(name) => name.clone(),
        };
        let mut action = None;
        chrome::title_row(ui, sidebar, leading, |ui, width, _| {
            if sidebar.is_some() {
                if width > 340. {
                    ui.row().pl(6).w_fill().children(|ui| {
                        ui.text(title).font_semibold().truncate().w_fill();
                    });
                } else {
                    ui.spacer();
                }
                let scan = ui
                    .button(t!("library-scan"))
                    .icon(I::FileSearch)
                    .ghost()
                    .tooltip(t!("library-scan"));
                if (if width < 880. { scan.icon_only() } else { scan }).clicked() {
                    ui.show_file_dialog(
                        "scan-root",
                        FileDialog::open_folder().title(t!("library-scan").to_string()),
                    );
                }
                action = Self::start_buttons(ui, false, width, !self.home.opening.is_empty());
            } else {
                ui.spacer();
            }
        });
        self.home.filter = selected;
        self.start_action(ui, action);
    }
    pub(super) fn has_library(&self) -> bool {
        !self.prefs.recent_repos.is_empty()
            || !self.prefs.default_repos.is_empty()
            || self.prefs.workspaces.iter().any(|g| !g.repos.is_empty())
            || !self.prefs.favorites.is_empty()
            || !self.repos.is_empty()
    }
    fn start_buttons(ui: &mut Ui<'_>, large: bool, width: f32, opening: bool) -> Option<usize> {
        let compact = width < 760.;
        let controls = [
            ("welcome-open", I::FolderOpen),
            ("create-clone", I::Download),
            ("create-init", I::FolderPlus),
        ];
        let mut clicked = None;
        for n in if large { [0, 1, 2] } else { [1, 2, 0] } {
            let (key, icon) = controls[n];
            let button = ui.button(t!(key)).icon(icon);
            let button = if large {
                button.large()
            } else if compact {
                button.icon_only().tooltip(t!(key))
            } else {
                button
            };
            let button = if n == 0 {
                button.primary().loading(opening)
            } else {
                button.ghost()
            };
            if button.clicked() {
                clicked = Some(n);
            }
        }
        clicked
    }
    fn start_action(&mut self, ui: &mut Ui<'_>, action: Option<usize>) {
        if let Some(n) = action {
            if n == 0 {
                self.open_folder_form(ui);
            } else {
                self.open_create(ui, n == 1);
            }
        }
    }
    pub(super) fn welcome(&mut self, ui: &mut Ui<'_>, sidebar: Option<f32>) {
        let library = self.library_index();
        if let Filter::Group(name) = &self.home.filter
            && !self.prefs.workspaces.iter().any(|g| &g.name == name)
        {
            self.home.filter = Filter::All;
        }
        self.title_bar(ui, sidebar, library.paths.len());
        if sidebar.is_some() {
            self.library(ui, &library);
            return;
        }
        let theme = ui.theme();
        let drag = ui.files_hovering();
        let bg = if drag {
            theme.surface.mix(theme.accent, 0.08)
        } else {
            theme.surface
        };
        ui.column()
            .fill()
            .mx(chrome::EDGE)
            .rounded(theme.radius_lg)
            .bg(bg)
            .items_center()
            .justify_center()
            .pb(40)
            .gap(8)
            .children(|ui| {
                ui.image(&self.home.art).size(294, 133);
                ui.heading(t!("start-title")).text_size(21);
                ui.text(if drag {
                    t!("start-drop")
                } else {
                    t!("start-hint")
                })
                .muted();
                ui.row()
                    .mt(12)
                    .p(3)
                    .gap(2)
                    .rounded(10)
                    .bg(theme.muted)
                    .children(|ui| {
                        let action =
                            Self::start_buttons(ui, true, 0., !self.home.opening.is_empty());
                        self.start_action(ui, action);
                    });
                let links = theme.with_accent(gitrill_ui::theme::selection_ink(&theme));
                if ui.with_theme(links, |ui| {
                    ui.button(t!("start-demo"))
                        .icon_end(I::ArrowRight)
                        .link()
                        .loading(matches!(self.home.sample, Read::Pending(_)))
                        .clicked()
                }) {
                    self.open_sample(ui);
                }
                if let Some(e) = &self.error {
                    ui.alert(e).danger();
                }
            });
    }
    pub(super) fn open_sample(&mut self, ui: &mut Ui<'_>) {
        match &self.home.sample {
            Read::Ready(temp) => self.start_open(ui.waker(), temp.path().join("CloudNotes")),
            Read::Pending(_) => {}
            _ => self
                .home
                .sample
                .create_sample(&ui.waker(), self.prefs.git_program.clone()),
        }
    }
    fn library(&mut self, ui: &mut Ui<'_>, library: &Library) {
        let theme = ui.theme();
        let mut open = None;
        let mut update = None;
        let mut group = false;
        let width = self.nav_width;
        let panes = ui.row().fill().px(chrome::EDGE).gap(chrome::SPLIT);
        panes.children(|ui| {
            ui.column().w(width).h_fill().p(10).gap(2).children(|ui| {
                let (query, _) = repo_fields::picker_row(ui, |ui| {
                    repo_fields::search_input(ui, &mut self.home.query, "library-search", "library-search", "search-clear-text", false)
                });
                if std::mem::take(&mut self.focus_search) {
                    ui.focus(&query);
                }
                let (add, manage) = group_header(ui);
                group = add;
                if manage {
                    self.execute_action(ui, Action::Workspaces, &ui.waker());
                }
                ui.scroll().fill().children(|ui| {
                    let count = library.ungrouped;
                    if chrome::nav_row(
                        ui,
                        &t!("library-default"),
                        I::Folder,
                        Some(count),
                        self.home.filter == Filter::DefaultGroup,
                    ) {
                        self.home.filter = Filter::DefaultGroup;
                    }
                    for workspace in &self.prefs.workspaces {
                        let active =
                            matches!(&self.home.filter, Filter::Group(name) if name == &workspace.name);
                        if chrome::nav_row(
                            ui,
                            &workspace.name,
                            I::Folder,
                            Some(workspace.repos.len()),
                            active,
                        ) {
                            self.home.filter = Filter::Group(workspace.name.clone());
                        }
                    }
                });
            });
            ui.column().fill().px(10).children(|ui| {
                ui.column().fill().children(|ui| {
                    let shown = self.home.visible_rows(library, &self.prefs);
                    if shown.is_empty() {
                        chrome::empty(ui, I::Search, t!("library-empty"));
                        return;
                    }
                    ui.list(shown.len()).fill().row_height(56).show(|ui, i| {
                        let row = shown[i];
                        let p = &library.paths[row];
                        let name = p.file_name().unwrap_or_default().to_string_lossy();
                        let star = self.prefs.favorites.contains(p);
                        let sample = self.home.is_sample(p);
                        ui.column().fill().children(|ui| {
                            ui.row()
                                .w_fill()
                                .h(52)
                                .pr(6)
                                .rounded(8)
                                .hover(|s| s.bg(theme.muted))
                                .gap(10)
                                .items_center()
                                .children(|ui| {
                                    let r = ui
                                        .canvas(Sizing::FILL, 52)
                                        .aria_role(cpui::accesskit::Role::Button)
                                        .aria_label(&name)
                                        .keys(&[Key::Enter, Key::Space])
                                        .paint(|c| {
                                            c.rounded(
                                                cpui::Rect::new(6., 9., 34., 34.),
                                                7.,
                                                theme.surface.mix(theme.accent, 0.12),
                                            );
                                            c.icon(
                                                I::Folder,
                                                cpui::Rect::new(14., 17., 18., 18.),
                                                gitrill_ui::theme::selection_ink(&theme),
                                            );
                                            c.text(
                                                cpui::Font::ui(13.).bold(),
                                                (52., 6.),
                                                &name,
                                                theme.foreground,
                                            );
                                            c.text(
                                                cpui::Font::ui(12.),
                                                (52., 27.),
                                                if sample {
                                                    t!("sample-temp").to_string()
                                                } else {
                                                    p.display().to_string()
                                                },
                                                theme.muted_foreground,
                                            );
                                        });
                                    ui.tooltip(&r, p.display());
                                    if sidebar::activated(ui, &r) {
                                        open = Some(p.clone());
                                    }
                                    if !sample
                                        && let Some(action) = group_picker(ui, &self.prefs, library.groups[row], &name)
                                    {
                                        update = Some((p.clone(), action));
                                    }
                                    if !sample && favorite_button(ui, star) {
                                        update = Some((p.clone(), LibraryAction::Star));
                                    }
                                    let button = chrome::more_button(ui, "repo-more", false);
                                    ui.dropdown_menu(&button).children(|ui| {
                                        if ui
                                            .menu_item(t!("library-remove"))
                                            .icon(I::Close)
                                            .clicked()
                                        {
                                            update = Some((p.clone(), LibraryAction::Forget));
                                        }
                                    });
                                });
                        });
                    });
                });
            });
        });
        let forget = if matches!(update, Some((_, LibraryAction::Forget))) {
            update.take().map(|(path, _)| {
                let message = format!("{}\n{}", path.display(), t!("review-forget-note"));
                (path, message)
            })
        } else {
            None
        };
        if let Some(path) = guard::confirm_change(ui, "review-forget", forget) {
            update = Some((path, LibraryAction::Forget));
        }
        if let Some((path, action)) = update {
            self.home.invalidate_library();
            match action {
                LibraryAction::Star => {
                    if !self.prefs.favorites.remove(&path) {
                        self.prefs.favorites.insert(path);
                    }
                }
                LibraryAction::NewGroup => {
                    group = true;
                    self.home.members.insert(path);
                }
                LibraryAction::Move(dest) => {
                    self.prefs.move_to_group(&path, dest);
                }
                LibraryAction::Forget => {
                    // Remove the entry from every collection and leave files on disk.
                    if self.repos.iter().any(|r| r.path == path) {
                        self.close_repository();
                    } else if self.home.opening.remove(&path)
                        && let Some(load) = self.loading.remove(&path)
                    {
                        load.token.cancel();
                    }
                    self.prefs.default_repos.remove(&path);
                    self.prefs.recent_repos.retain(|p| p != &path);
                    self.forget_recent_state(&path);
                    self.prefs.favorites.remove(&path);
                    self.home.placements.remove(&path);
                    for workspace in &mut self.prefs.workspaces {
                        workspace.repos.retain(|p| p != &path);
                    }
                    if !self.has_library() {
                        self.home.filter = Filter::All;
                        self.home.query.clear();
                    }
                }
            }
            self.save_preferences();
        }
        if group {
            ui.open_dialog("group");
        }
        if let Some(p) = open {
            self.open_or_switch(ui.waker(), p);
        }
    }
    pub(super) fn open_folder_form(&mut self, ui: &mut Ui<'_>) {
        self.home.open_error = None;
        self.home.open_path.clear();
        self.home.placement = Default::default();
        self.home.always_trust = false;
        ui.open_dialog("open-folder");
    }

    fn folder_dialog(&mut self, ui: &mut Ui<'_>) {
        if self.home.open_error.is_some() && !ui.is_dialog_open("open-folder") {
            ui.open_dialog("open-folder");
        }
        if !ui.is_dialog_open("open-folder") {
            return;
        }
        let home = &mut self.home;
        if let Some(path) = ui
            .file_dialog_result("open-repo")
            .and_then(|paths| paths.first())
        {
            home.open_path = path.display().to_string();
            home.open_error = None;
            home.always_trust = false;
        }
        let mut submit = false;
        let mut cancel = false;
        chrome::dialog(
            ui,
            "open-folder",
            if home.open_error.is_some() {
                t!("open-failed")
            } else {
                t!("open-title")
            },
            |ui| {
                ui.column().w_fill().gap(12).children(|ui| {
                    let trust =
                        matches!(home.open_error, Some((_, GitError::UnsafeDirectory { .. })));
                    if let Some((_, error)) = &home.open_error {
                        if trust {
                            ui.alert(t!("open-untrusted")).warning();
                        } else if matches!(error, GitError::NotRepository(reason) if reason.contains("not a git repository")) {
                            ui.alert(t!("open-missing")).danger();
                        } else {
                            ui.text(error).w_fill().line_clamp(4).muted();
                        }
                    }
                    repo_fields::row(ui, t!("open-local"), |ui| {
                        if repo_fields::directory(
                            ui, &mut home.open_path, "open-repo", t!("open-local"), true, trust,
                        ) {
                            home.open_error = None;
                        }
                    });
                    repo_fields::row(ui, t!("repo-group"), |ui| {
                        home.placement.select(ui, &self.prefs);
                    });
                    if trust {
                        ui.checkbox(&mut home.always_trust, t!("open-always"));
                        if home.always_trust {
                            ui.text(t!("open-global")).text_sm().muted().w_fill();
                        }
                    }
                    chrome::dialog_actions(ui, |ui| {
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        submit = ui
                            .button(if trust {
                                t!("open-trust")
                            } else if home.open_error.is_some() {
                                t!("diff-retry")
                            } else {
                                t!("open-submit")
                            })
                            .primary()
                            .disabled(home.open_path.trim().is_empty())
                            .clicked();
                    });
                });
            },
        );
        if submit
            || cancel
            || ui.input().keys.contains(&Key::Escape)
            || ui.dialog_dismissed("open-folder")
        {
            ui.close_dialog("open-folder");
            let error = home.open_error.take();
            if submit {
                if let Some((root, GitError::UnsafeDirectory { path, .. })) = error {
                    if !self.loading.contains_key(&root) {
                        home.placements
                            .insert(root.clone(), std::mem::take(&mut home.placement));
                        home.opening.insert(root.clone());
                        self.navigation.destination = Some(root.clone());
                        let permanent = if home.always_trust {
                            Some(path)
                        } else {
                            home.trusted.insert(path);
                            None
                        };
                        self.spawn_repo_load(ui.waker(), root.clone(), root, permanent);
                    }
                } else {
                    let path = PathBuf::from(&home.open_path);
                    let placement = std::mem::take(&mut home.placement);
                    self.open_placed(ui.waker(), path, placement);
                }
            }
        }
    }

    pub(super) fn home_dialogs(&mut self, ui: &mut Ui<'_>) {
        self.folder_dialog(ui);
        if ui.is_dialog_open("group") {
            if let Some(path) = ui
                .file_dialog_result("group-folder")
                .and_then(|paths| paths.first())
            {
                self.home.group_dir = path.display().to_string();
            }
            let library = self.library_index();
            let paths = &library.regular;
            let mut save = false;
            let mut cancel = false;
            chrome::dialog(ui, "group", t!("library-group"), |ui| {
                ui.column().w_fill().gap(12).children(|ui| {
                    repo_fields::row(ui, t!("workspaces-name"), |ui| {
                        gitrill_ui::theme::field(ui, |ui| {
                            ui.text_input(&mut self.home.group)
                                .aria_label(t!("workspaces-name"))
                                .placeholder(t!("workspaces-name"))
                                .w_fill()
                                .autofocus();
                        });
                    });
                    repo_fields::row(ui, t!("repo-default-dir"), |ui| {
                        repo_fields::directory(
                            ui,
                            &mut self.home.group_dir,
                            "group-folder",
                            t!("repo-default-dir"),
                            false,
                            false,
                        );
                    });
                    ui.list(paths.len())
                        .row_height(32)
                        .w(Sizing::Grow(1.0))
                        .h((paths.len() as f32 * 32.).min(210.))
                        .show(|ui, i| {
                            let p = &library.paths[paths[i]];
                            let mut enabled = self.home.members.contains(p);
                            if ui.checkbox(&mut enabled, p.display()).changed() {
                                if enabled {
                                    self.home.members.insert(p.clone());
                                } else {
                                    self.home.members.remove(p);
                                }
                            }
                        });
                    let name = self.home.group.trim();
                    chrome::dialog_actions(ui, |ui| {
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        save = ui
                            .button(t!("library-group"))
                            .primary()
                            .disabled(
                                name.is_empty()
                                    || name == t!("library-default").to_string()
                                    || (!self.home.group_dir.trim().is_empty()
                                        && !Path::new(self.home.group_dir.trim()).is_absolute())
                                    || self.prefs.workspaces.iter().any(|g| g.name == name),
                            )
                            .clicked();
                    });
                });
            });
            if save {
                let name = self.home.group.trim().to_owned();
                let members = std::mem::take(&mut self.home.members);
                self.prefs.default_repos.retain(|p| !members.contains(p));
                for group in &mut self.prefs.workspaces {
                    group.repos.retain(|p| !members.contains(p));
                }
                self.prefs.workspaces.push(gitrill_state::WorkspaceGroup {
                    name: name.clone(),
                    clone_dir: (!self.home.group_dir.trim().is_empty()).then(|| {
                        let dir = PathBuf::from(self.home.group_dir.trim());
                        dir.canonicalize().unwrap_or(dir)
                    }),
                    repos: members.into_iter().collect(),
                });
                self.home.filter = Filter::Group(name);
                self.home.invalidate_library();
                self.save_preferences();
            }
            if save || cancel || ui.dialog_dismissed("group") {
                self.home.group.clear();
                self.home.group_dir.clear();
                self.home.members.clear();
                ui.close_dialog("group");
            }
        }
        if ui.is_dialog_open("scan") {
            let mut save = false;
            let mut cancel = false;
            chrome::dialog(ui, "scan", t!("library-scan"), |ui| {
                ui.column().w_fill().gap(12).children(|ui| {
                    repo_fields::picker_row(ui, |ui| {
                        ui.text(self.home.scan_root.display())
                            .text_sm()
                            .w_fill()
                            .line_clamp(2)
                            .tooltip(self.home.scan_root.display());
                        if tool_button(ui, "create-browse", I::FolderOpen, false, false) {
                            ui.show_file_dialog(
                                "scan-root",
                                FileDialog::open_folder().title(t!("library-scan").to_string()),
                            );
                        }
                    });
                    match &self.home.scan {
                        Read::Ready(scan) => {
                            ui.text(t!("scan-found", count = scan.repositories.len()))
                                .font_semibold();
                            if !scan.untrusted.is_empty() {
                                ui.alert(t!("scan-skipped", count = scan.untrusted.len()))
                                    .warning();
                            }
                            if scan.repositories.is_empty() {
                                ui.text(t!("library-empty"));
                            }
                            ui.list(scan.repositories.len())
                                .h((scan.repositories.len() as f32 * 32.).min(260.))
                                .row_height(32)
                                .show(|ui, i| {
                                    ui.checkbox(
                                        &mut self.home.checked[i],
                                        scan.repositories[i].display(),
                                    );
                                });
                        }
                        Read::Failed(e) => {
                            ui.alert(e).danger();
                        }
                        _ => {
                            ui.spinner();
                        }
                    }
                    chrome::dialog_actions(ui, |ui| {
                        ui.spacer();
                        cancel = ui.button(t!("action-cancel")).ghost().clicked();
                        save = ui
                            .button(t!("library-import"))
                            .primary()
                            .disabled(
                                !matches!(self.home.scan, Read::Ready(_))
                                    || !self.home.checked.contains(&true),
                            )
                            .clicked();
                    });
                });
            });
            if save && let Read::Ready(scan) = &self.home.scan {
                for (p, checked) in scan.repositories.iter().zip(&self.home.checked) {
                    if *checked && !self.home.is_sample(p) {
                        self.prefs.import_repository(p);
                    }
                }
                self.home.filter = Filter::All;
                self.home.query.clear();
                self.home.invalidate_library();
                self.save_preferences();
            }
            if save || cancel || ui.dialog_dismissed("scan") {
                self.home.scan = Read::Idle;
                ui.close_dialog("scan");
            }
        }
    }
    pub(super) fn show_settings(&mut self, ui: &mut Ui<'_>, tab: preferences::Section) {
        self.home.git.open(&self.prefs.git_program);
        self.updates.history_expanded = false;
        self.home.settings = tab;
        self.home.settings_query.clear();
        self.customize.reset_key_draft();
        self.open_repo_dialog(ui, "preferences");
    }

    pub(super) fn poll_auto_fetch(&mut self, ui: &mut Ui<'_>) {
        use std::time::Duration;
        let period = Duration::from_secs(300);
        if !self.prefs.auto_fetch || self.repos.is_empty() {
            self.next_fetch = None;
            return;
        }
        let now = ui.elapsed();
        let due = *self.next_fetch.get_or_insert(now + period);
        if now < due {
            ui.request_repaint_after(due - now);
            return;
        }
        self.next_fetch = Some(now + period);
        ui.request_repaint_after(period);
        let roots: Vec<_> = self
            .repos
            .iter()
            .filter(|r| {
                !r.working.mutating
                    && !r.snapshot.operation.is_active()
                    && r.snapshot.remotes.iter().any(|m| !m.disable_auto_fetch)
            })
            .map(|r| r.path.clone())
            .collect();
        for root in roots {
            let defaults = self.git_defaults();
            self.spawn_write(
                &ui.waker(),
                &root,
                t!("settings-fetch").to_string(),
                None,
                writes::Feedback::Background,
                move |info| discover_git(defaults).and_then(|g| g.auto_fetch(info)),
            );
        }
    }

    pub(super) fn status_bar(&mut self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        ui.row()
            .w_fill()
            .px(16)
            .h(29)
            .gap(8)
            .items_center()
            .children(|ui| {
                ui.with_theme(
                    cpui::Theme {
                        foreground: theme.muted_foreground,
                        ..theme
                    },
                    |ui| self.update_button(ui, true),
                );
                ui.row().h(14).children(|ui| ui.vertical_separator());
                match &self.home.git.current {
                    Read::Ready(git) => {
                        ui.text(format!("Git {}", git.version())).muted().text_sm();
                    }
                    Read::Failed(e) => {
                        if ui
                            .button(t!("git-unavailable"))
                            .small()
                            .ghost()
                            .tooltip(e)
                            .clicked()
                        {
                            self.show_settings(ui, preferences::Section::Git);
                        }
                    }
                    _ => {
                        ui.text("Git").text_sm().muted();
                    }
                }
                let repo = self.page == Page::Repository;
                if repo && let Some(r) = self.active_repo() {
                    ui.row().h(14).children(|ui| ui.vertical_separator());
                    ui.icon(I::GitBranch)
                        .size(14)
                        .text_color(theme.muted_foreground);
                    ui.text(chrome::clipped(
                        r.snapshot.branch.as_deref().unwrap_or("HEAD"),
                        if ui.window_size().0 < 1050. { 12 } else { 22 },
                    ))
                    .tooltip(r.snapshot.branch.as_deref().unwrap_or("HEAD"))
                    .muted()
                    .text_sm();
                    if !r.snapshot.changes.is_empty() || r.mode != RepoMode::WorkingCopy {
                        ui.row().h(14).children(|ui| ui.vertical_separator());
                        if r.snapshot.changes.is_empty() {
                            ui.text(t!("nav-clean")).muted().text_sm();
                        } else {
                            ui.text(format!(
                                "{} {}",
                                t!("nav-changes"),
                                r.snapshot.changes.len()
                            ))
                            .muted()
                            .text_sm();
                        }
                    }
                    if let Some(write) = self.writes.get(&r.path) {
                        ui.spinner();
                        ui.text(&write.label).text_sm().muted().truncate();
                    } else if let Some(error) = &r.working.mutation_error {
                        ui.text(error)
                            .text_sm()
                            .text_color(theme.danger)
                            .truncate()
                            .tooltip(error);
                    }
                    if self.home.is_sample(&r.path) {
                        ui.text(t!("sample-temp"))
                            .text_sm()
                            .text_color(theme.warning);
                    }
                }
                self.create_status(ui);
                if let Some(e) = &self.error {
                    ui.text(e).truncate().text_color(theme.danger).text_sm();
                }
                ui.spacer();
                // CPUI sizes icons from the button font and tooltips from font_size_sm.
                // Use regular buttons here so the shared tooltip size stays unchanged.
                let icons = cpui::Theme {
                    foreground: theme.muted_foreground,
                    font_size: 16.,
                    control_height: 24.,
                    ..theme
                };
                ui.with_theme(icons, |ui| {
                    let button = |ui: &mut Ui<'_>, key: &'static str, icon: I| {
                        let label = t!(key);
                        ui.button(&label)
                            .icon(icon)
                            .icon_only()
                            .ghost()
                            .tooltip(&label)
                            .clicked()
                    };
                    if button(ui, "settings-keys", I::Keyboard) {
                        self.show_settings(ui, preferences::Section::Keys);
                    }
                    if button(ui, "nav-commands", I::Terminal) {
                        self.open_palette(ui);
                    }
                    if button(ui, "repo-settings", I::Settings) {
                        self.show_settings(ui, preferences::Section::General);
                    }
                });
            });
    }
}
fn group_header(ui: &mut Ui<'_>) -> (bool, bool) {
    ui.row()
        .w_fill()
        .mt(10)
        .h(32)
        .px(6)
        .items_center()
        .children(|ui| {
            ui.text(t!("library-groups")).text_sm().muted();
            ui.spacer();
            let add = tool_button(ui, "library-group", I::Plus, false, false);
            let manage = tool_button(ui, "workspaces-title", I::Settings, false, false);
            (add, manage)
        })
}

fn favorite_button(ui: &mut Ui<'_>, starred: bool) -> bool {
    let label = if starred {
        "library-unstar"
    } else {
        "library-star"
    };
    let size = ui.theme().control_height_sm;
    let response = ui
        .canvas(size, size)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(t!(label))
        .keys(&[Key::Space, Key::Enter])
        .paint(|p| {
            let theme = *p.theme();
            if p.response().hovered() {
                p.rounded(
                    cpui::Rect::new(0., 0., size, size),
                    theme.radius,
                    theme.muted,
                );
            }
            let center = size / 2.;
            let icon = theme.font_size_sm + 2.;
            let inset = center - icon / 2.;
            let ink = if starred {
                theme.accent
            } else {
                theme.foreground
            };
            if starred {
                // Fill inside the same outline so toggling never changes the silhouette.
                let mut path = cpui::Path::new();
                for i in 0..10 {
                    let angle = i as f32 * std::f32::consts::PI / 5.;
                    let radius = icon * if i % 2 == 0 { 0.39 } else { 0.19 };
                    let x = center + radius * angle.sin();
                    let y = center - radius * angle.cos();
                    if i == 0 {
                        path.move_to(x, y);
                    } else {
                        path.line_to(x, y);
                    }
                }
                path.close();
                p.fill_path(&path, cpui::FillRule::NonZero, ink);
            }
            p.icon(I::Star, cpui::Rect::new(inset, inset, icon, icon), ink);
        });
    ui.tooltip(&response, t!(label));
    sidebar::activated(ui, &response)
}

fn group_picker(
    ui: &mut Ui<'_>,
    prefs: &Preferences,
    current: Option<usize>,
    name: &str,
) -> Option<LibraryAction> {
    let default = t!("library-default").to_string();
    let label = current.map_or(default.as_str(), |i| prefs.workspaces[i].name.as_str());
    let switch = ui
        .button(chrome::clipped(label, 16))
        .aria_label(t!("library-switch", repo = name, group = label))
        .small()
        .ghost()
        .icon_end(I::ChevronDown)
        .tooltip(label)
        .response();
    let mut action = None;
    ui.dropdown_menu(&switch).children(|ui| {
        let groups = std::iter::once((None, default.as_str())).chain(
            prefs
                .workspaces
                .iter()
                .enumerate()
                .map(|(i, g)| (Some(i), g.name.as_str())),
        );
        for (dest, label) in groups {
            if ui
                .menu_item(label)
                .icon(if current == dest { I::Check } else { I::Folder })
                .clicked()
                && current != dest
            {
                action = Some(LibraryAction::Move(dest));
            }
        }
        ui.menu_separator();
        if ui
            .menu_item(t!("library-group"))
            .icon(I::FolderPlus)
            .clicked()
        {
            action = Some(LibraryAction::NewGroup);
        }
    });
    action
}

enum LibraryAction {
    NewGroup,
    Star,
    Move(Option<usize>),
    Forget,
}

#[cfg(test)]
mod tests;
