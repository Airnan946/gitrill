//! A single virtualized outline. Only rebuild when refs, search or expansion change.
use std::collections::{BTreeSet, HashSet};

use crate::workspace::SidebarSection as Group;
use cpui::{Font, IconName, Key, Rect, Response, Sizing, Ui};
use gitrill_state::RepoSnapshot;

#[derive(Debug)]
pub enum Row {
    Group(Group, usize, bool),
    Folder(String, usize, bool),
    Item(Group, usize, usize),
}

#[derive(Debug)]
pub struct Outline {
    pub query: String,
    collapsed: HashSet<String>,
    pub rows: Vec<Row>,
    pub remote_branches: usize,
    pub empty: bool,
    pub jump: Option<Group>,
    pub focus: Option<Group>,
}

impl Default for Outline {
    fn default() -> Self {
        Self {
            query: String::new(),
            collapsed: [Group::Tags, Group::Worktrees, Group::Submodules]
                .into_iter()
                .map(|g| g.label_key().to_owned())
                .collect(),
            rows: Vec::new(),
            remote_branches: 0,
            empty: false,
            jump: None,
            focus: None,
        }
    }
}

impl Outline {
    pub fn reveal(&mut self, group: Group) {
        self.query.clear();
        self.collapsed.remove(group.label_key());
        self.jump = Some(group);
        self.focus = Some(group);
        self.rows.clear();
    }

    pub fn toggle(&mut self, key: String) {
        if !self.query.trim().is_empty() {
            return;
        }
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        self.rows.clear();
    }

    pub fn prepare(&mut self, snapshot: &RepoSnapshot, pins: Option<&BTreeSet<String>>) {
        if !self.rows.is_empty() {
            return;
        }
        self.empty = false;
        self.remote_branches = 0;
        let query = self.query.trim().to_lowercase();
        let matches = |s: &str| query.is_empty() || s.to_lowercase().contains(&query);
        let mut group = |kind: Group, items: Vec<usize>| {
            let open = !query.is_empty() || !self.collapsed.contains(kind.label_key());
            self.rows.push(Row::Group(kind, items.len(), open));
            if open {
                self.rows
                    .extend(items.into_iter().map(|i| Row::Item(kind, i, 0)));
            }
        };
        let indices = |names: Vec<&str>| {
            names
                .into_iter()
                .enumerate()
                .filter_map(|(i, s)| matches(s).then_some(i))
                .collect::<Vec<_>>()
        };
        let pinned = snapshot
            .branches
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                (pins.is_some_and(|p| p.contains(&b.full_name)) && matches(&b.name)).then_some(i)
            })
            .collect::<Vec<_>>();
        if self.focus == Some(Group::Stashes) {
            group(
                Group::Stashes,
                indices(snapshot.stashes.iter().map(|s| s.subject()).collect()),
            );
            self.empty = !query.is_empty() && self.rows.len() == 1;
            return;
        }
        if query.is_empty() && !pinned.is_empty() {
            group(Group::Pinned, pinned);
        }
        if self.focus == Some(Group::Changes) {
            let changes = indices(snapshot.changes.iter().map(|c| c.path.as_str()).collect());
            group(Group::Changes, changes);
        }
        let mut locals = Vec::new();
        let mut remotes = std::collections::BTreeMap::<&str, Vec<usize>>::new();
        for (i, b) in snapshot.branches.iter().enumerate() {
            if !query.is_empty() && !matches(&b.friendly_name()) {
                continue;
            }
            if let Some(remote) = b.remote.as_deref() {
                remotes.entry(remote).or_default().push(i);
            } else {
                locals.push(i);
            }
        }
        // Only move a top-level branch. Moving a single nested child would split its folder.
        locals.sort_by_key(|&i| {
            let b = &snapshot.branches[i];
            !(b.is_current && !b.name.contains('/'))
        });
        let local_open = !query.is_empty() || !self.collapsed.contains(Group::Branches.label_key());
        self.rows
            .push(Row::Group(Group::Branches, locals.len(), local_open));
        if local_open {
            self.branches(snapshot, &locals, 0);
        }
        let open = !query.is_empty() || !self.collapsed.contains(Group::Remotes.label_key());
        let remote_count = snapshot
            .remotes
            .iter()
            .filter(|r| matches(&r.name) || remotes.contains_key(r.name.as_str()))
            .count();
        self.remote_branches = remotes.values().map(Vec::len).sum();
        self.rows
            .push(Row::Group(Group::Remotes, remote_count, open));
        if open {
            for (i, r) in snapshot.remotes.iter().enumerate() {
                let children = remotes.remove(r.name.as_str()).unwrap_or_default();
                if !matches(&r.name) && children.is_empty() {
                    continue;
                }
                self.rows.push(Row::Item(Group::Remotes, i, 0));
                if self.remote_open(&r.name) {
                    self.branches(snapshot, &children, 1);
                }
            }
            for children in remotes.values() {
                self.branches(snapshot, children, 0);
            }
        }
        for (kind, items) in [
            (
                Group::Tags,
                indices(snapshot.tags.iter().map(|t| t.name.as_str()).collect()),
            ),
            (
                Group::Worktrees,
                indices(snapshot.worktrees.iter().map(|w| w.path.as_str()).collect()),
            ),
            (
                Group::Submodules,
                indices(
                    snapshot
                        .submodules
                        .iter()
                        .map(|s| s.path.as_str())
                        .collect(),
                ),
            ),
        ] {
            let open = !self.collapsed.contains(kind.label_key())
                || (!query.is_empty() && !items.is_empty());
            self.rows.push(Row::Group(kind, items.len(), open));
            if open {
                self.rows
                    .extend(items.into_iter().map(|i| Row::Item(kind, i, 0)));
            }
        }
        self.empty = !query.is_empty() && !self.rows.iter().any(|r| matches!(r, Row::Item(..)));
    }

    fn branches(&mut self, snapshot: &RepoSnapshot, indices: &[usize], base: usize) {
        let mut seen = HashSet::new();
        'branch: for &i in indices {
            let b = &snapshot.branches[i];
            let mut depth = base;
            for (slash, _) in b.name.match_indices('/') {
                let key = &b.full_name[..b.full_name.len() - b.name.len() + slash];
                let open = !self.query.trim().is_empty() || !self.collapsed.contains(key);
                if seen.insert(key) {
                    self.rows.push(Row::Folder(key.into(), depth, open));
                }
                if !open {
                    continue 'branch;
                }
                depth += 1;
            }
            self.rows.push(Row::Item(Group::Branches, i, depth));
        }
    }

    pub fn remote_open(&self, name: &str) -> bool {
        !self.query.trim().is_empty() || !self.collapsed.contains(&format!("refs/remotes/{name}"))
    }
}

pub fn icon(group: Group) -> IconName {
    match group {
        Group::Pinned => IconName::Pin,
        Group::Changes => IconName::FileDiff,
        Group::Branches => IconName::GitBranch,
        Group::Remotes => IconName::Cloud,
        Group::Tags => IconName::Tag,
        Group::Stashes => IconName::Layers,
        Group::Worktrees => IconName::Worktree,
        Group::Submodules => IconName::Modules,
    }
}

pub fn activated(ui: &Ui<'_>, r: &Response) -> bool {
    r.clicked() || ui.key_pressed_on(r, Key::Space) || ui.key_pressed_on(r, Key::Enter)
}

// Inset only the paint layer. The content retains the full hit area and
// graph lanes can run to the exact boundary of adjacent history rows.
pub fn highlighted_row<R>(
    ui: &mut Ui<'_>,
    active: bool,
    content: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    const X: f32 = 6.;
    const Y: f32 = 1.;
    let t = ui.theme();
    let row = ui.row().fill().items_center();
    let row = if active {
        row.bg(selected_background(&t))
    } else {
        row.hover(|s| s.bg(t.surface.mix(t.foreground, 0.055)))
    };
    row.mx(X)
        .my(Y)
        .rounded(7)
        .children(|ui| ui.column().fill().mx(-X).my(-Y).children(content))
}

pub fn selected_background(theme: &cpui::Theme) -> cpui::Color {
    theme.surface.mix(
        gitrill_ui::theme::selection_ink(theme),
        if theme.is_dark() { 0.20 } else { 0.14 },
    )
}

fn tree_row<'u, 'a>(ui: &'u mut Ui<'a>, active: bool) -> cpui::Container<'u, 'a> {
    let theme = ui.theme();
    let row = ui.row().w_fill().items_center();
    if active {
        row.bg(theme.background.mix(theme.accent, 0.14))
    } else {
        row.hover(|s| s.bg(theme.background.mix(theme.accent, 0.07)))
    }
}

pub fn compact_folder(ui: &mut Ui<'_>, label: &str, name: &str, closed: bool) -> Response {
    tree_row(ui, false).h(24).rounded(3).children(|ui| {
        disclosure_row(
            ui,
            label,
            name,
            if closed {
                IconName::Folder
            } else {
                IconName::FolderOpen
            },
            !closed,
            false,
            (0., 24.),
        )
    })
}

/// Left-aligned outline control with the full accessible name, even if clipped.
pub fn item(
    ui: &mut Ui<'_>,
    name: impl std::fmt::Display,
    text: &str,
    icon: IconName,
    active: bool,
) -> Response {
    tree_row(ui, active)
        .h(30)
        .rounded(3)
        .children(|ui| tree_item(ui, name, text, icon, active, 0.))
}

pub fn tree_item(
    ui: &mut Ui<'_>,
    name: impl std::fmt::Display,
    text: &str,
    icon: IconName,
    active: bool,
    indent: f32,
) -> Response {
    let height = 30.;
    let text_y = crate::history::center_text(ui, Font::ui(13.), height);
    ui.canvas(Sizing::FILL, height)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(name)
        .keys(&[Key::Enter, Key::Space])
        .paint(|p| {
            let theme = p.theme();
            let color = if active {
                gitrill_ui::theme::selection_ink(theme)
            } else {
                theme.foreground
            };
            let muted = if active || icon == IconName::Check {
                gitrill_ui::theme::selection_ink(theme)
            } else {
                theme.muted_foreground
            };
            p.icon(
                icon,
                Rect::new(indent + 4., (height - 14.) / 2., 14.0, 14.0),
                muted,
            );
            p.text(
                if active {
                    Font::ui(13.).bold()
                } else {
                    Font::ui(13.)
                },
                (indent + 24., text_y),
                text,
                color,
            );
        })
}

pub fn disclosure(
    ui: &mut Ui<'_>,
    name: impl std::fmt::Display,
    text: &str,
    icon: IconName,
    indent: f32,
    open: bool,
    heading: bool,
) -> Response {
    disclosure_row(ui, name, text, icon, open, heading, (indent, 30.))
}

fn disclosure_row(
    ui: &mut Ui<'_>,
    name: impl std::fmt::Display,
    text: &str,
    icon: IconName,
    open: bool,
    heading: bool,
    (indent, height): (f32, f32),
) -> Response {
    let text_y = crate::history::center_text(ui, Font::ui(13.), height);
    ui.canvas(Sizing::FILL, height)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(name)
        .keys(&[Key::Enter, Key::Space])
        .paint(|p| {
            let theme = *p.theme();
            p.icon(
                if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                Rect::new(indent + 2., (height - 14.) / 2., 14.0, 14.0),
                theme.muted_foreground,
            );
            p.icon(
                icon,
                Rect::new(indent + 19., (height - 14.) / 2., 14.0, 14.0),
                theme.muted_foreground,
            );
            let font = Font::ui(13.);
            p.text(
                if heading { font.bold() } else { font },
                (indent + 39., text_y),
                text,
                theme.foreground,
            );
        })
}
