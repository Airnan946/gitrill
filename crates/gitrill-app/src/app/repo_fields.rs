//! Shared repository input fields and workspace placement.
use super::*;

pub(super) fn row<R>(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    draw: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    ui.row().w_fill().gap(10).items_center().children(|ui| {
        ui.text(label).text_sm().muted().w(108);
        draw(ui)
    })
}

pub(super) fn input(
    ui: &mut Ui<'_>,
    label: &'static str,
    value: &mut String,
    hint: Option<&'static str>,
) {
    row(ui, t!(label), |ui| {
        gitrill_ui::theme::field(ui, |ui| {
            let input = ui.text_input(value).w_fill().aria_label(t!(label));
            if let Some(key) = hint {
                input.placeholder(t!(key));
            }
        });
    });
}

pub(super) fn switch(ui: &mut Ui<'_>, value: &mut bool, label: &'static str) {
    row(ui, "", |ui| {
        ui.switch(value, t!(label));
    });
}

pub(super) fn value(ui: &mut Ui<'_>, label: &'static str, value: &str) {
    row(ui, t!(label), |ui| {
        ui.text(value).font_semibold().w_fill().tooltip(value);
    });
}

pub(super) fn swap_button(ui: &mut Ui<'_>) -> bool {
    ui.button(t!("nav-swap"))
        .icon(I::ArrowLeftRight)
        .icon_only()
        .ghost()
        .tooltip(t!("nav-swap"))
        .clicked()
}

pub(super) fn picker_row<R>(ui: &mut Ui<'_>, draw: impl FnOnce(&mut Ui<'_>) -> R) -> R {
    gitrill_ui::theme::field(ui, |ui| {
        let t = ui.theme();
        ui.row()
            .w_fill()
            .h(t.control_height)
            .pl(10)
            .pr(3)
            .gap(2)
            .items_center()
            .rounded(t.radius)
            .bg(t.surface)
            .hover(|s| s.ring(1, t.border_strong))
            .focus_within(|s| s.ring(1, t.accent))
            .children(draw)
    })
}

/// A search input and its optional clear button inside a picker row. Keep the
/// clear action separate from typing so history can submit it without a delay.
pub(super) fn search_input(
    ui: &mut Ui<'_>,
    query: &mut String,
    label: &'static str,
    placeholder: &'static str,
    clear: &'static str,
    autofocus: bool,
) -> (cpui::Response, bool) {
    // An unframed editor is only one line tall. Also focus it when clicking
    // the vertical padding, without taking clicks from the adjacent buttons.
    let height = ui.theme().control_height;
    let (input, area) = ui
        .row()
        .w_fill()
        .h(height)
        .items_center()
        .children_with_response(|ui| {
            ui.text_input(query)
                .unframed()
                .icon(I::Search)
                .aria_label(t!(label))
                .placeholder(t!(placeholder))
                .when(autofocus, |b| b.autofocus())
                .w_fill()
                .response()
        });
    let cleared = !query.is_empty() && tool_button(ui, clear, I::Close, false, false);
    if cleared {
        query.clear();
    }
    if cleared || area.clicked() {
        ui.focus(&input);
    }
    (input, cleared)
}

pub(super) fn directory(
    ui: &mut Ui<'_>,
    value: &mut String,
    key: &'static str,
    label: impl std::fmt::Display,
    autofocus: bool,
    readonly: bool,
) -> bool {
    picker_row(ui, |ui| {
        let input = ui.text_input(value).aria_label(&label).unframed().w_fill();
        let input = if readonly {
            input.read_only()
        } else if autofocus {
            input.autofocus()
        } else {
            input
        };
        let changed = input.changed();
        if tool_button(ui, "create-browse", I::FolderOpen, false, false) {
            let mut picker = FileDialog::open_folder().title(label.to_string());
            if !value.is_empty() {
                picker = picker.directory(PathBuf::from(value.as_str()));
            }
            ui.show_file_dialog(key, picker);
        }
        changed
    })
}

#[derive(Default, Clone)]
pub(super) struct Placement {
    // None selects the closest configured ancestor. An empty name explicitly clears membership.
    pub group: Option<String>,
}
impl Placement {
    pub fn select(&mut self, ui: &mut Ui<'_>, prefs: &Preferences) -> bool {
        let mut choices = vec![
            (None, t!("repo-auto").to_string()),
            (Some(String::new()), t!("library-default").to_string()),
        ];
        choices.extend(
            prefs
                .workspaces
                .iter()
                .map(|g| (Some(g.name.clone()), g.name.clone())),
        );
        gitrill_ui::theme::field(ui, |ui| {
            ui.select(&mut self.group, &choices).w_fill().changed()
        })
    }
    pub fn apply(self, prefs: &mut Preferences, root: &Path) {
        let selected = self.group.or_else(|| {
            prefs
                .workspaces
                .iter()
                .filter_map(|g| {
                    let dir = g.clone_dir.as_ref()?;
                    root.starts_with(dir)
                        .then_some((dir.components().count(), g.name.clone()))
                })
                .max_by_key(|(depth, _)| *depth)
                .map(|(_, name)| name)
        });
        if let Some(name) = selected {
            let index = prefs.workspaces.iter().position(|g| g.name == name);
            prefs.move_to_group(root, index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_group_uses_closest_parent_and_manual_choice_wins() {
        let mut prefs = Preferences::default();
        for dir in ["code", "code/work"] {
            prefs.workspaces.push(gitrill_state::WorkspaceGroup {
                name: dir.into(),
                clone_dir: Some(dir.into()),
                repos: vec![],
            });
        }
        let root = Path::new("code/work/demo");
        Placement::default().apply(&mut prefs, root);
        assert_eq!(prefs.workspaces[1].repos, [root]);
        Placement {
            group: Some("code".into()),
        }
        .apply(&mut prefs, root);
        assert_eq!(prefs.workspaces[0].repos, [root]);
        assert!(prefs.workspaces[1].repos.is_empty());
        Placement {
            group: Some(String::new()),
        }
        .apply(&mut prefs, root);
        assert!(prefs.workspaces.iter().all(|g| g.repos.is_empty()));
    }
}
