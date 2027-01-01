//! Repository controls shared by history and the working copy.
use super::*;

fn brand(ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.canvas(115, 32)
        .pointer_events_none()
        .aria_label(APP_NAME)
        .paint(|p| {
            p.icon(
                I::GitBranch,
                cpui::Rect::new(4., 5., 21., 21.),
                theme.accent,
            );
            p.text(
                cpui::Font::ui(15.).bold(),
                (31., 6.),
                APP_NAME,
                theme.foreground,
            );
        });
}

// The header and the panes share a backdrop, including across the draggable split.
pub(super) const EDGE: f32 = 6.;
pub(super) const SPLIT: f32 = 5.; // CPUI resizable handle
pub(super) const MIN_NAV: f32 = 260.;
const CAPTION_WIDTH: f32 = 30.;
const CAPTIONS: f32 = if cfg!(target_os = "macos") {
    0.
} else {
    3. * CAPTION_WIDTH + EDGE + 4.
};

pub(super) fn workspace(ui: &mut Ui<'_>, sidebar: Option<f32>, content: impl FnOnce(&mut Ui<'_>)) {
    let theme = ui.theme();
    ui.stack().fill().children(|ui| {
        ui.row().fill().px(EDGE).pt(EDGE).gap(SPLIT).children(|ui| {
            if let Some(width) = sidebar {
                ui.column()
                    .w(width)
                    .h_fill()
                    .rounded(theme.radius_lg)
                    .bg(theme.surface)
                    .children(|_| {});
            }
            ui.column()
                .fill()
                .rounded(theme.radius_lg)
                .bg(theme.surface)
                .children(|_| {});
        });
        ui.column().fill().pb(EDGE).children(content);
    });
}

// The top gutter is part of the 48-point title bar.
const TITLE_HEIGHT: f32 = 48.;

fn header_insets(ui: &Ui<'_>) -> TitleBarInsets {
    let mut insets = ui.title_bar_insets();
    #[cfg(target_os = "macos")]
    // Center the native lights in the visible area below the top gutter.
    if let Some(native) = macos::header_insets(ui, TITLE_HEIGHT + EDGE) {
        insets = native;
    }
    insets.height = TITLE_HEIGHT;
    insets
}

pub(super) fn title_row(
    ui: &mut Ui<'_>,
    sidebar: Option<f32>,
    leading: impl FnOnce(&mut Ui<'_>, &mut Header),
    content: impl FnOnce(&mut Ui<'_>, f32, &mut Header),
) -> Header {
    let mut result = Header::default();
    let insets = header_insets(ui);

    // The icon button already has inner padding on the traffic-light side.
    let left = if sidebar.is_some() {
        (insets.left - 12.).max(EDGE + 6.)
    } else {
        insets.left.max(12. + EDGE)
    };
    let start = sidebar.map_or(left + 115., |w| EDGE + w + SPLIT);
    let width = ui.window_size().0 - start - CAPTIONS - EDGE;
    // Keep the right-hand controls fixed when the sidebar appears.
    let gap = if ui.window_size().0 - CAPTIONS < 900. {
        3
    } else {
        6
    };
    ui.row()
        .w_fill()
        .h(insets.height)
        .drag_window()
        .gap(0)
        .children(|ui| {
            ui.row()
                .w(start)
                .h_fill()
                .pt(EDGE)
                .pl(left)
                .items_center()
                .children(|ui| {
                    if sidebar.is_some() {
                        leading(ui, &mut result);
                    } else {
                        brand(ui);
                    }
                });
            ui.row()
                .w_fill()
                .h(insets.height)
                .pt(EDGE)
                .pl(10)
                .pr(if cfg!(target_os = "macos") {
                    insets.right.max(12. + EDGE)
                } else {
                    4.
                })
                .items_center()
                .gap(gap)
                .children(|ui| {
                    content(ui, width, &mut result);
                });
            if !cfg!(target_os = "macos") {
                caption_buttons(ui);
            }
        });
    result
}

fn caption_buttons(ui: &mut Ui<'_>) {
    let maximized = ui.window_maximized();
    let toggle = if maximized {
        ("window-restore", I::WindowRestore)
    } else {
        ("window-maximize", I::WindowMaximize)
    };
    ui.row()
        .w(CAPTIONS)
        .h_fill()
        .pt(EDGE)
        .items_center()
        .gap(0)
        .children(|ui| {
            for (key, icon) in [
                ("window-minimize", I::Minus),
                toggle,
                ("window-close", I::Close),
            ] {
                let label = t!(key);
                // Let the button handle input and Windows Snap Layouts. The painted
                // layer must never intercept the underlying button's hit testing.
                ui.stack().size(CAPTION_WIDTH, 32).children(|ui| {
                    let button = ui
                        .button("")
                        .w(CAPTION_WIDTH)
                        .link() // Transparent in every state, including hover and press.
                        .aria_label(&label)
                        .tab_stop(false)
                        .tooltip(&label)
                        .when(icon == toggle.1, |b| b.maximize_button())
                        .response();
                    ui.canvas(CAPTION_WIDTH, 32)
                        .pointer_events_none()
                        .paint(|p| {
                            let theme = *p.theme();
                            let ink = if button.hovered() || button.pressed() {
                                let bg = if icon == I::Close {
                                    cpui::Color::hex(0xd83c43)
                                } else {
                                    theme.surface.mix(
                                        theme.foreground,
                                        if button.pressed() { 0.18 } else { 0.11 },
                                    )
                                };
                                p.rounded(cpui::Rect::new(1., 2., 28., 28.), theme.radius, bg);
                                if icon == I::Close {
                                    cpui::Color::hex(0xffffff)
                                } else {
                                    theme.foreground
                                }
                            } else {
                                theme.muted_foreground
                            };
                            match icon {
                                I::Minus => p.line((10., 16.), (20., 16.), 1.25, ink),
                                I::Close => {
                                    p.line((10.5, 11.5), (19.5, 20.5), 1.25, ink);
                                    p.line((10.5, 20.5), (19.5, 11.5), 1.25, ink);
                                }
                                _ => p.icon(icon, cpui::Rect::new(7.5, 8.5, 15., 15.), ink),
                            }
                        });
                    if button.clicked() {
                        match icon {
                            I::Minus => ui.minimize_window(),
                            I::Close => ui.request_close(),
                            _ => ui.set_window_maximized(!maximized),
                        }
                    }
                });
            }
        });
}

#[derive(Default)]
pub(super) struct Header {
    pub mode: Option<RepoMode>,
    pub tool: Option<Action>,
    pub sync: Option<RemoteOp>,
    pub checkout: Option<String>,
    pub refresh: bool,
    pub close: bool,
    pub check_recent: bool,
    pub switch: Option<PathBuf>,
}

pub(super) fn header(
    ui: &mut Ui<'_>,
    sidebar: f32,
    repo: &OpenRepo,
    recent: &[PathBuf],
    loading: bool,
    events: &mut refs::Actions,
) -> Header {
    let snapshot = &repo.snapshot;
    let bare = snapshot.info.bare;
    let leading = |ui: &mut Ui<'_>, result: &mut Header| navigation(ui, repo, result);
    title_row(ui, Some(sidebar), leading, |ui, width, result| {
        let compact = width < 820.;
        // Budget the two dropdown labels together, leaving room to drag the window.
        let branch = snapshot
            .branch
            .clone()
            .unwrap_or_else(|| t!("repo-detached").to_string());
        let repo_name = repo_label(recent, &repo.path);
        let budget = (width - if compact { 465. } else { 655. }).clamp(72., 360.);
        let font = cpui::Font::ui(ui.theme().font_size);
        let measure = |s: &str| ui.font_system().measure(font, s);
        let repo_width = measure(&repo_name);
        let branch_width = measure(&branch);
        let name_width = (budget - branch_width.min(budget * 0.5)).min(repo_width);
        let name = toolbar_label(&repo_name, name_width, measure);
        let branch_label = toolbar_label(&branch, budget - name_width, measure);
        let folder = ui
            .button(name)
            .aria_label(&repo_name)
            .icon(I::Folder)
            .icon_end(I::ChevronDown)
            .ghost()
            .tooltip(repo.path.display())
            .when(width < 580., |b| b.icon_only())
            .response();
        result.check_recent = folder.clicked();
        ui.dropdown_menu(&folder).children(|ui| {
            let current = repo.path.as_path();
            for path in recent {
                if ui
                    .menu_item(repo_label(recent, path))
                    .icon(if path == current {
                        I::Check
                    } else {
                        I::History
                    })
                    .tooltip(path.display())
                    .clicked()
                    && path != current
                {
                    result.switch = Some(path.clone());
                }
            }
            if !recent.is_empty() {
                ui.menu_separator();
            }
            if ui.menu_item(t!("library-title")).icon(I::Folders).clicked() {
                result.tool = Some(Action::Welcome);
            }
            if ui.menu_item(t!("nav-open")).icon(I::FolderOpen).clicked() {
                result.tool = Some(Action::OpenRepository);
            }
            if ui
                .menu_item(t!("action-workspaces"))
                .icon(I::Folders)
                .clicked()
            {
                result.tool = Some(Action::Workspaces);
            }
            if ui.menu_item(t!("repo-close")).icon(I::Close).clicked() {
                result.close = true;
            }
        });
        let menu = ui
            .button(branch_label)
            .aria_label(&branch)
            .ghost()
            .icon(I::GitBranch)
            .icon_end(I::ChevronDown)
            .tooltip(&branch)
            .when(width < 500., |b| b.icon_only())
            .response();
        ui.dropdown_menu(&menu).children(|ui| {
            for b in snapshot
                .branches
                .iter()
                .filter(|b| b.is_local && !b.is_detached_head)
            {
                if ui
                    .menu_item(&b.name)
                    .icon(if b.is_current { I::Check } else { I::GitBranch })
                    .disabled(bare || b.is_current || b.has_worktree())
                    .clicked()
                {
                    result.checkout = Some(b.name.clone());
                }
            }
            ui.menu_separator();
            if ui.menu_item(t!("branch-create")).icon(I::Plus).clicked() {
                events.open_branch_create = true;
            }
        });
        result.refresh = ui
            .button(t!("repo-refresh"))
            .icon(I::Refresh)
            .icon_only()
            .tooltip(t!("repo-refresh"))
            .ghost()
            .loading(loading)
            .clicked();
        ui.spacer();
        let ahead = snapshot
            .branches
            .iter()
            .find(|b| b.is_current)
            .map_or(0, |b| b.ahead);
        if snapshot.remotes.is_empty() {
            let connect = ui
                .button(t!("remote-connect"))
                .ghost()
                .icon(I::Cloud)
                .tooltip(t!("remote-connect"));
            if connect.when(compact, |b| b.icon_only()).clicked() {
                events.open_remote_add = true;
            }
        } else {
            for (key, icon, op) in [
                ("remote-fetch", I::DownloadLine, RemoteOp::Fetch),
                ("remote-pull", I::ArrowDown, RemoteOp::Pull),
                ("remote-push", I::ArrowUp, RemoteOp::Push),
            ] {
                let mut label = t!(key).to_string();
                if op == RemoteOp::Push && ahead > 0 {
                    label.push_str(&format!(" {ahead}"));
                }
                let b = ui.button(&label).icon(icon).tooltip(&label).disabled(
                    repo.working.mutating
                        || snapshot.remotes.is_empty()
                        || (op != RemoteOp::Fetch && (bare || snapshot.branch.is_none())),
                );
                let b = if op == RemoteOp::Push && ahead > 0 {
                    b.primary()
                } else {
                    b.ghost()
                };
                if (if compact { b.icon_only() } else { b }).clicked() {
                    result.sync = Some(op);
                }
            }
        }
        divider(ui);
        let add = ui
            .button(t!("repo-add"))
            .icon(I::Plus)
            .icon_only()
            .ghost()
            .tooltip(t!("repo-add"))
            .response();
        ui.dropdown_menu(&add).children(|ui| {
            for (label, icon, flag, disabled) in [
                (
                    "toolbar-branch",
                    I::GitBranch,
                    &mut events.open_branch_create,
                    false,
                ),
                ("tag-create", I::Tag, &mut events.open_tag_create, false),
                (
                    "toolbar-stash",
                    I::Archive,
                    &mut events.open_stash_create,
                    bare,
                ),
                ("remote-add", I::Cloud, &mut events.open_remote_add, false),
                (
                    "worktree-create",
                    I::Worktree,
                    &mut events.open_worktree_create,
                    false,
                ),
                (
                    "submodule-add",
                    I::Modules,
                    &mut events.open_submodule_add,
                    bare,
                ),
            ] {
                if ui
                    .menu_item(t!(label))
                    .icon(icon)
                    .disabled(disabled)
                    .clicked()
                {
                    *flag = true;
                }
            }
        });
        let more = more_button(ui, "repo-more", false);
        ui.dropdown_menu(&more).children(|ui| {
            for (label, icon, action, disabled) in [
                (
                    "action-statistics",
                    I::Table,
                    Action::RepositoryStatistics,
                    false,
                ),
                (
                    "action-compare",
                    I::GitCompare,
                    Action::CompareRevisions,
                    false,
                ),
                ("action-apply-patch", I::FileDiff, Action::ApplyPatch, bare),
                (
                    "action-maintenance",
                    I::Settings,
                    Action::GitMaintenance,
                    bare,
                ),
                (
                    "action-create-archive",
                    I::Archive,
                    Action::CreateArchive,
                    false,
                ),
                ("action-gitflow", I::GitFork, Action::GitFlow, bare),
                ("action-lfs", I::Package, Action::GitLfs, bare),
                ("action-bisect", I::Bug, Action::GitBisect, bare),
                (
                    "action-custom-actions",
                    I::Play,
                    Action::CustomActions,
                    bare,
                ),
            ] {
                if ui
                    .menu_item(t!(label))
                    .icon(icon)
                    .disabled(disabled)
                    .clicked()
                {
                    result.tool = Some(action);
                }
            }
        });
    })
}

fn divider(ui: &mut Ui<'_>) {
    ui.row().px(3).h(20).children(|ui| ui.vertical_separator());
}

// CPUI's More uses three stroke-width dots. At 14–15 px they nearly disappear.
// Rasterize at 4x so the normal button slot can downsample for each display scale.
fn more_icon(ink: cpui::Color) -> Bitmap {
    let mut pixels = Vec::with_capacity(60 * 60 * 4);
    let rgb = [ink.r, ink.g, ink.b].map(|c| (c * 255.).round() as u8);
    for y in 0..60 {
        for x in 0..60 {
            let dx = (x % 20) as f32 + 0.5 - 10.;
            let dy = y as f32 + 0.5 - 30.;
            let coverage = (6. - dx.hypot(dy)).clamp(0., 1.);
            pixels.extend_from_slice(&rgb);
            pixels.push((coverage * ink.a * 255.).round() as u8);
        }
    }
    Bitmap::from_rgba(60, 60, pixels).unwrap()
}

pub(super) fn more_button(ui: &mut Ui<'_>, key: &'static str, small: bool) -> cpui::Response {
    use std::sync::LazyLock;
    static LIGHT: LazyLock<Bitmap> = LazyLock::new(|| more_icon(gitrill_ui::light().foreground));
    static DARK: LazyLock<Bitmap> = LazyLock::new(|| more_icon(gitrill_ui::dark().foreground));
    let icon = if ui.theme().is_dark() {
        &*DARK
    } else {
        &*LIGHT
    };
    ui.button(t!(key))
        .icon(icon)
        .when(small, |b| b.small())
        .icon_only()
        .ghost()
        .tooltip(t!(key))
        .response()
}

fn repo_label(recent: &[PathBuf], path: &Path) -> String {
    let mut label = path.file_name().map(Path::new).unwrap_or(path);
    let mut parent = path.parent();
    while recent
        .iter()
        .any(|other| other != path && other.ends_with(label))
    {
        let Some(dir) = parent else { break };
        let Some(base) = dir.parent() else {
            return path.display().to_string();
        };
        label = path.strip_prefix(base).unwrap_or(path);
        parent = Some(base);
    }
    label.display().to_string()
}
fn toolbar_label(s: &str, max: f32, measure: impl Fn(&str) -> f32) -> String {
    if measure(s) <= max {
        return s.into();
    }
    let mut text = String::new();
    for c in s.chars() {
        text.push(c);
        if measure(&text) + measure("…") > max {
            text.pop();
            break;
        }
    }
    text.push('…');
    text
}

pub(super) fn clipped(s: &str, max: usize) -> String {
    clip_with(s, max, |_| 1)
}

fn clip_with(s: &str, max: usize, ascii_width: impl Fn(char) -> usize) -> String {
    let mut used = 0;
    for (i, c) in s.char_indices() {
        used += if c.is_ascii() { ascii_width(c) } else { 2 };
        if used > max {
            return format!("{}…", &s[..i]);
        }
    }
    s.to_owned()
}

fn navigation(ui: &mut Ui<'_>, repo: &OpenRepo, result: &mut Header) {
    if ui
        .button(t!("nav-welcome"))
        .icon(I::Home)
        .icon_only()
        .ghost()
        .tooltip(t!("library-title"))
        .clicked()
    {
        result.tool = Some(Action::Welcome);
    }
    nav_group(ui, |ui| {
        for (key, icon, count, target) in [
            ("repo-mode-history", I::History, None, RepoMode::History),
            (
                "repo-mode-working",
                I::FileDiff,
                Some(repo.snapshot.changes.len()),
                RepoMode::WorkingCopy,
            ),
            (
                "repo-stashes",
                I::Archive,
                Some(repo.snapshot.stashes.len()),
                RepoMode::Stashes,
            ),
            ("nav-compare", I::GitCompare, None, RepoMode::Compare),
        ] {
            if repo.snapshot.info.bare && count.is_some() {
                continue;
            }
            let dot = count.is_some_and(|n| n > 0);
            if nav_button(ui, key, icon, count, repo.mode == target, dot) {
                result.mode = Some(target);
            }
        }
    });
}

pub(super) fn nav_group(ui: &mut Ui<'_>, buttons: impl FnOnce(&mut Ui<'_>)) {
    ui.spacer();
    let theme = ui.theme();
    ui.row()
        .p(2)
        .mr(SPLIT + 8.)
        .rounded(9)
        .bg(theme.surface.mix(theme.foreground, 0.05))
        .gap(0)
        .children(buttons);
}

pub(super) fn nav_button(
    ui: &mut Ui<'_>,
    key: &'static str,
    icon: I,
    count: Option<usize>,
    active: bool,
    dot: bool,
) -> bool {
    let theme = ui.theme();
    let label = t!(key);
    let hint = match count {
        Some(n) => format!("{label} ({n})"),
        None => label.to_string(),
    };
    let button = ui
        .canvas(30, 26)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(&label)
        .aria_description(&hint)
        .keys(&[Key::Enter, Key::Space])
        .paint(|p| {
            let r = p.response();
            if active || r.hovered() || r.pressed() {
                let fill = if active && !theme.is_dark() {
                    theme.surface
                } else {
                    theme.surface.mix(
                        theme.foreground,
                        if active || r.pressed() { 0.14 } else { 0.09 },
                    )
                };
                p.rounded(cpui::Rect::new(0., 0., 30., 26.), 7., fill);
            }
            let ink = if active || r.hovered() {
                theme.foreground
            } else {
                theme.muted_foreground
            };
            p.icon(icon, cpui::Rect::new(6., 4., 18., 18.), ink);
            if dot {
                p.rounded(
                    cpui::Rect::new(22., 2., 5., 5.),
                    2.5,
                    gitrill_ui::theme::selection_ink(&theme),
                );
            }
        });
    ui.tooltip(&button, &hint);
    sidebar::activated(ui, &button)
}

#[derive(Default)]
pub(super) struct Search {
    pub head: bool,
    pub clear: bool,
    pub filter: bool,
    pub submit: bool,
    pub changed: bool,
    pub focused: bool,
}

pub(super) fn empty(ui: &mut Ui<'_>, icon: I, message: impl std::fmt::Display) {
    empty_panel(ui, |ui| empty_message(ui, icon, message));
}

pub(super) fn empty_panel(ui: &mut Ui<'_>, draw: impl FnOnce(&mut Ui<'_>)) {
    ui.column()
        .fill()
        .px(16)
        .items_center()
        .justify_center()
        .gap(10)
        .children(draw);
}

pub(super) fn empty_message(ui: &mut Ui<'_>, icon: I, message: impl std::fmt::Display) {
    let theme = ui.theme();
    ui.icon(icon).size(24).text_color(if icon == I::Check {
        theme.success
    } else {
        theme.muted_foreground
    });
    ui.text(message)
        .w_fill()
        .text_align(cpui::Align::Center)
        .muted();
}

pub(super) fn search_label(method: CommitSearchMethod) -> &'static str {
    match method {
        CommitSearchMethod::ByMessage => "repo-search-message",
        CommitSearchMethod::ByAuthor => "repo-search-author",
        CommitSearchMethod::BySha => "repo-search-sha",
        CommitSearchMethod::ByPath => "repo-search-path",
        CommitSearchMethod::ByContent => "repo-search-content",
    }
}
pub(super) fn search(
    ui: &mut Ui<'_>,
    repo: &OpenRepo,
    search_query: &mut String,
    search_method: &mut Option<CommitSearchMethod>,
    focus_search: bool,
    dates: Dates,
    events: &mut refs::Actions,
) -> Search {
    let mut action = Search::default();
    let width = ui.available_width();
    ui.column().w_fill().px(10).py(8).gap(4).children(|ui| {
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            let filter_title = |filter: &FilterRef| {
                if (filter.since.is_some() || filter.until.is_some())
                    && let Some(display) = dates.filter_draft(filter).to_filter_ref()
                {
                    return clipped(&display.label, 20);
                }
                clipped(&filter.label, 20)
            };
            let title = match &repo.view.source {
                ViewSource::All => t!("history-all").to_string(),
                ViewSource::Filter(filter) => filter_title(filter),
                ViewSource::Search { .. } if repo.filter_ref.is_some() => {
                    filter_title(repo.filter_ref.as_ref().unwrap())
                }
                ViewSource::Search { query, .. } => {
                    clipped(&t!("repo-searching", query = query).to_string(), 20)
                }
            };
            let scope = ui
                .button(&title)
                .icon_end(I::ChevronDown)
                .ghost()
                .tooltip(&title)
                .response();
            ui.dropdown_menu(&scope).children(|ui| {
                if ui.menu_item(t!("history-all")).icon(I::History).clicked() {
                    action.clear = true;
                }
                ref_choices(ui, repo, |r| {
                    events.sidebar_action = Some(SidebarAction::Filter(r))
                });
            });
            action.head = ui
                .button(t!("history-head"))
                .icon(I::Locate)
                .icon_only()
                .ghost()
                .disabled(!repo.default_graph.iter().any(|r| r.head))
                .tooltip(t!("history-head"))
                .clicked();
            let mode = search_method.map(|m| t!(search_label(m)).to_string());
            let placeholder = if mode.is_some() || width < 800. {
                "repo-search-placeholder"
            } else {
                "search-any"
            };
            let draw_search = |ui: &mut Ui<'_>| {
                let (input, cleared) = repo_fields::search_input(
                    ui,
                    search_query,
                    "repo-search-placeholder",
                    placeholder,
                    "search-clear-text",
                    false,
                );
                action.changed = input.changed();
                action.focused = input.focused();
                action.submit = cleared || input.submitted();
                // Clearing text restores the active scope. Once the text is
                // empty, use the same slot to reset the remaining filters.
                if !cleared
                    && search_query.is_empty()
                    && (repo.filter_ref.is_some() || search_method.is_some())
                    && tool_button(ui, "action-clear", I::Close, false, false)
                {
                    action.clear = true;
                    ui.focus(&input);
                }
                if focus_search {
                    ui.focus(&input);
                }
                let menu = ui
                    .button(mode.as_deref().unwrap_or(""))
                    .aria_label(t!("search-mode"))
                    .icon(I::ChevronDown)
                    .ghost()
                    .small()
                    .when(mode.is_none(), |b| b.icon_only())
                    .tooltip(t!("search-mode"))
                    .response();
                action.filter = tool_button(ui, "history-filter-button", I::Filter, false, false);
                menu
            };
            let menu = ui.key("history-search-input", |ui| {
                ui.row().w_fill().justify_end().children(|ui| {
                    ui.row()
                        .w_fill()
                        .max_w(440)
                        .children(|ui| repo_fields::picker_row(ui, draw_search))
                })
            });
            let methods = CommitSearchMethod::ALL.map(|m| (m, t!(search_label(m))));
            ui.dropdown_menu(&menu).children(|ui| {
                if ui
                    .menu_item(t!("search-any"))
                    .icon(if search_method.is_none() {
                        I::Check
                    } else {
                        I::Search
                    })
                    .clicked()
                {
                    *search_method = None;
                    action.submit = true;
                }
                for (method, label) in methods {
                    if ui
                        .menu_item(label)
                        .icon(if *search_method == Some(method) {
                            I::Check
                        } else {
                            I::Search
                        })
                        .clicked()
                    {
                        *search_method = Some(method);
                        action.submit = true;
                    }
                }
            });
        });
        if let Some(error) = &repo.view.error {
            ui.alert(error.as_str()).danger();
        }
        if repo.view.loading && !repo.view.appending {
            ui.row().gap(6).items_center().children(|ui| {
                ui.spinner();
                ui.text(t!("repo-loading-search")).muted();
            });
        }
    });

    action
}
pub(super) fn nav_row(
    ui: &mut Ui<'_>,
    label: &(impl std::fmt::Display + ?Sized),
    icon: I,
    count: Option<usize>,
    active: bool,
) -> bool {
    use cpui::{Font, Rect};
    let r = ui
        .canvas(Sizing::FILL, 34)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(label)
        .keys(&[Key::Space, Key::Enter])
        .paint(|p| {
            let theme = *p.theme();
            let fg = if active {
                gitrill_ui::theme::selection_ink(&theme)
            } else {
                theme.foreground
            };
            let w = p.size().0;
            if p.response().hovered() || active {
                p.rounded(
                    Rect::new(0., 0., w, 34.),
                    6.,
                    theme
                        .surface
                        .mix(theme.accent, if active { 0.15 } else { 0.07 }),
                );
            }
            p.icon(icon, Rect::new(10., 9., 16., 16.), fg);
            let font = Font::ui(13.);
            let font = if active { font.bold() } else { font };
            let reserve = count.map_or(8., |n| 30. + p.measure(Font::ui(12.), &n.to_string()));
            let name = file_rows::fit(p, font, &label.to_string(), w - 36. - reserve, true);
            p.text(font, (36., 8.), name, fg);
            if let Some(n) = count {
                let text = n.to_string();
                let font = Font::ui(12.);
                let len = p.measure(font, &text);
                p.rounded(
                    Rect::new(w - len - 20., 8., len + 12., 18.),
                    9.,
                    theme.background.mix(fg, 0.08),
                );
                p.text(font, (w - len - 14., 10.), text, fg);
            }
        });
    ui.tooltip(&r, label);
    sidebar::activated(ui, &r)
}

// CPUI uses the same border token for panels and controls. Scope the change
// to the panel so focus rings, checkboxes and nested content keep their contrast.
fn panel_theme(ui: &Ui<'_>) -> cpui::Theme {
    let mut theme = ui.theme();
    theme.border = theme.surface;
    theme.border_strong = theme.surface;
    theme
}

pub(super) fn dialog(
    ui: &mut Ui<'_>,
    key: &'static str,
    title: impl std::fmt::Display,
    body: impl FnOnce(&mut Ui<'_>),
) {
    let controls = ui.theme();
    ui.with_theme(panel_theme(ui), |ui| {
        ui.dialog(key)
            .title(title)
            .children(|ui| ui.with_theme(controls, body));
    });
}

pub(super) fn review_panel<R>(
    ui: &mut Ui<'_>,
    min_height: f32,
    body: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    let theme = ui.theme();
    ui.column()
        .w_fill()
        .min_h(min_height)
        .p(12)
        .gap(8)
        .rounded(theme.radius)
        .bg(theme.background)
        .children(body)
}

pub(super) fn review_row(ui: &mut Ui<'_>, label: &'static str, draw: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().gap(12).items_center().children(|ui| {
        ui.text(t!(label)).text_sm().muted().w(100);
        draw(ui);
    });
}

pub(super) fn review_subject(ui: &mut Ui<'_>, subject: &str) {
    if !subject.is_empty() {
        review_row(ui, "review-subject", |ui| {
            ui.text(subject).w_fill().line_clamp(3).tooltip(subject);
        });
    }
}

pub(super) fn review_ref(ui: &mut Ui<'_>, label: &'static str, name: &str, head: Option<&str>) {
    review_row(ui, label, |ui| {
        ui.text(name).w_fill().font_semibold().tooltip(name);
        if let Some(sha) = head {
            ui.text(sha.get(..12).unwrap_or(sha))
                .mono()
                .text_sm()
                .muted()
                .tooltip(sha);
        }
    });
}

/// The wide dialog header already provides most of the space above the form.
pub(super) fn tool_body(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    ui.column()
        .fill()
        .px(16)
        .pt(4)
        .pb(16)
        .gap(10)
        .children(body);
}

pub(super) fn dialog_actions(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().items_center().pt(6).gap(8).children(body);
}

pub(super) fn danger_alert(
    ui: &mut Ui<'_>,
    key: &'static str,
    title: impl std::fmt::Display,
    description: impl std::fmt::Display,
    confirm: impl std::fmt::Display,
) -> bool {
    ui.with_theme(panel_theme(ui), |ui| {
        ui.alert_dialog(key, title)
            .description(description)
            .cancel(t!("action-cancel"))
            .confirm(confirm)
            .danger()
            .confirmed()
    })
}

/// CPUI's native dialog provides modal input, focus restoration and Escape.
/// A centered layer inside it lets wide tools use more than the default 512 px.
pub(super) fn wide_dialog(
    ui: &mut Ui<'_>,
    key: &'static str,
    name: impl std::fmt::Display,
    title: impl std::fmt::Display,
    size: (f32, f32),
    body: impl FnOnce(&mut Ui<'_>),
) -> bool {
    let (w, h) = ui.window_size();
    let theme = ui.theme();
    let mut close = false;
    dialog(ui, key, name, |ui| {
        ui.overlay(cpui::Place::Center)
            .w(size.0.min(w * 0.94))
            .h(size.1.min(h * 0.88))
            .rounded_lg()
            .bg(theme.surface)
            .shadow_lg()
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .px(16)
                    .h(48)
                    .items_center()
                    .children(|ui| {
                        ui.text(title).text_size(14).font_semibold();
                        ui.spacer();
                        close = tool_button(ui, "dialog-close", I::Close, false, false);
                    });
                body(ui);
            });
    });
    if close {
        ui.close_dialog(key);
    }
    close || ui.dialog_dismissed(key)
}

pub(super) fn operation_banner(
    ui: &mut Ui<'_>,
    repo: &OpenRepo,
    mode: &mut RepoMode,
) -> Option<(RepoOperation, bool)> {
    let op = repo.snapshot.operation;
    if !op.is_active() {
        return None;
    }
    let key = operation_label(op);
    let conflicts = repo.working.counts.conflicts;
    let theme = ui.theme();
    let mut action = None;
    ui.row()
        .h(44)
        .w_fill()
        .px(14)
        .items_center()
        .gap(8)
        .bg(theme.surface.mix(theme.warning, 0.13))
        .children(|ui| {
            ui.icon(I::Warning);
            ui.text(t!(key)).font_semibold().truncate();
            if conflicts > 0 {
                ui.text(conflicts).muted();
                if *mode != RepoMode::WorkingCopy
                    && ui.button(t!("operation-review")).small().link().clicked()
                {
                    *mode = RepoMode::WorkingCopy;
                }
            }
            ui.spacer();
            if ui
                .button(t!("operation-abort"))
                .disabled(repo.working.mutating)
                .ghost()
                .small()
                .clicked()
            {
                action = Some((op, true));
            }
            if ui
                .button(t!("operation-continue"))
                .primary()
                .small()
                .disabled(repo.working.mutating || conflicts > 0)
                .clicked()
            {
                action = Some((op, false));
            }
        });
    ui.separator();
    action
}

pub(super) fn operation_label(op: RepoOperation) -> &'static str {
    match op {
        RepoOperation::Merge => "operation-merge",
        RepoOperation::Rebase => "operation-rebase",
        RepoOperation::CherryPick => "operation-cherry-pick",
        RepoOperation::Revert => "operation-revert",
        RepoOperation::ApplyMailbox => "operation-apply-mailbox",
        RepoOperation::None => unreachable!(),
    }
}

pub(super) fn ref_choices(ui: &mut Ui<'_>, repo: &OpenRepo, mut choose: impl FnMut(FilterRef)) {
    for (index, (full_name, label)) in revisions::reference_choices(repo).into_iter().enumerate() {
        let tag = index >= repo.snapshot.branches.len();
        if index == repo.snapshot.branches.len() && index > 0 {
            ui.menu_separator();
        }
        if ui
            .menu_item(&label)
            .icon(if tag { I::Tag } else { I::GitBranch })
            .clicked()
        {
            choose(FilterRef {
                label,
                full_name,
                ..Default::default()
            });
        }
    }
}
