//! Searchable preferences, kept above the active workspace.
use super::*;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Section {
    General,
    Keys,
    Git,
    Auth,
    Actions,
    About,
}
use Section::*;
const SECTIONS: [(Section, &str, I, &str); 6] = [
    (
        General,
        "settings-general",
        I::Settings,
        "settings-interface",
    ),
    (Keys, "settings-keys", I::Keyboard, "settings-interface"),
    (Git, "settings-git-diff", I::GitBranch, "settings-tools"),
    (Auth, "settings-auth", I::Key, "settings-tools"),
    (Actions, "settings-actions", I::Prompt, "settings-tools"),
    (About, "settings-about", I::Info, "settings-app"),
];

/// Search translated labels and option names, never credential values or shell commands.
pub(super) fn matches(query: &str, key: &str, options: &[&str]) -> bool {
    query.is_empty()
        || t!(key).to_string().to_lowercase().contains(query)
        || options
            .iter()
            .any(|key| t!(*key).to_string().to_lowercase().contains(query))
}

pub(super) fn setting_row(ui: &mut Ui<'_>, key: &str, controls: impl FnOnce(&mut Ui<'_>)) {
    ui.row()
        .w_fill()
        .h(42)
        .items_center()
        .gap(8)
        .children(|ui| {
            ui.text(t!(key)).truncate().w_fill();
            controls(ui);
        });
}

pub(super) fn panel_color(theme: cpui::Theme) -> cpui::Color {
    if theme.is_dark() {
        theme.surface.mix(theme.foreground, 0.04)
    } else {
        theme.background
    }
}

fn category(ui: &mut Ui<'_>, key: &str, icon: I, active: bool) -> bool {
    use cpui::{Font, Rect};
    let font = Font::ui(13.);
    let y = crate::history::center_text(ui, font, 30.);
    let r = ui
        .canvas(Sizing::FILL, 30)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(t!(key))
        .keys(&[Key::Space, Key::Enter])
        .paint(|p| {
            let t = *p.theme();
            if active || p.response().hovered() {
                p.rounded(
                    Rect::new(0., 0., p.size().0, 30.),
                    8.,
                    panel_color(t).mix(t.foreground, if active { 0.10 } else { 0.05 }),
                );
            }
            p.icon(icon, Rect::new(8., 7., 16., 16.), t.foreground);
            p.text(font, (32., y), t!(key), t.foreground);
        });
    sidebar::activated(ui, &r)
}

fn card(ui: &mut Ui<'_>, title: &str, draw: impl FnOnce(&mut Ui<'_>)) {
    let t = ui.theme();
    let bg = panel_color(t);
    ui.column().w_fill().gap(6).pb(18).children(|ui| {
        ui.text(t!(title)).text_sm().muted();
        ui.column()
            .w_fill()
            .px(14)
            .py(4)
            .rounded_lg()
            .bg(bg)
            .children(draw);
    });
}

impl GitRillApp {
    pub(super) fn settings_dialog(&mut self, ui: &mut Ui<'_>) {
        let (w, h) = ui.window_size();
        let t = ui.theme();
        let side = panel_color(t);
        let mut close = false;
        chrome::dialog(ui, "preferences", t!("repo-settings"), |ui| {
            // Allow for the icon, label inset and padding on both sides of the sidebar.
            let sidebar = SECTIONS
                .iter()
                .map(|(_, key, _, _)| {
                    ui.font_system()
                        .measure(cpui::Font::ui(13.), &t!(*key).to_string())
                        .ceil()
                        + 60.
                })
                .fold(200_f32, f32::max);
            ui.overlay(cpui::Place::Center)
                .w(800_f32.min(w * 0.94))
                .h(734_f32.min(h * 0.88))
                .rounded_lg()
                .bg(t.surface)
                .shadow_lg()
                .children(|ui| {
                    ui.row().fill().children(|ui| {
                        // Square the inner edge only, leaving both outside corners rounded.
                        ui.column()
                            .w(t.radius_lg)
                            .mr(-t.radius_lg)
                            .offset(sidebar - t.radius_lg, 0)
                            .h_fill()
                            .bg(side)
                            .children(|_| {});
                        ui.column()
                            .w(sidebar)
                            .h_fill()
                            .rounded_lg()
                            .bg(side)
                            .px(10)
                            .gap(3)
                            .children(|ui| {
                                ui.row()
                                    .w_fill()
                                    .h(43)
                                    .px(8)
                                    .items_center()
                                    .gap(8)
                                    .children(|ui| {
                                        ui.icon(I::Settings);
                                        ui.text(t!("repo-settings")).font_semibold();
                                    });
                                let (search, _) = repo_fields::picker_row(ui, |ui| {
                                    repo_fields::search_input(
                                        ui,
                                        &mut self.home.settings_query,
                                        "settings-search",
                                        "settings-search",
                                        "search-clear-text",
                                        true,
                                    )
                                });
                                if ui.shortcut_pressed(customize::key(&self.prefs, 2)) {
                                    ui.focus(&search);
                                }
                                ui.row().h(4).children(|_| {});
                                ui.scroll()
                                    .fill()
                                    .scrollbar(cpui::Scrollbar::Auto)
                                    .children(|ui| {
                                        let mut previous = "";
                                        for (section, key, icon, group) in SECTIONS {
                                            if previous != group {
                                                ui.row().h(28).px(8).items_center().children(
                                                    |ui| {
                                                        ui.text(t!(group)).muted().text_sm();
                                                    },
                                                );
                                                previous = group;
                                            }
                                            let selected = self.home.settings == section
                                                && self.home.settings_query.trim().is_empty();
                                            if category(ui, key, icon, selected) {
                                                self.home.settings = section;
                                                self.home.settings_query.clear();
                                            }
                                        }
                                    });
                            });
                        ui.vertical_separator();
                        let query = self.home.settings_query.trim().to_lowercase();
                        ui.column().fill().children(|ui| {
                            ui.row()
                                .w_fill()
                                .h(48)
                                .pl(20)
                                .pr(12)
                                .gap(6)
                                .items_center()
                                .children(|ui| {
                                    ui.text(t!("repo-settings")).muted();
                                    ui.icon(I::ChevronRight);
                                    let label = if query.is_empty() {
                                        SECTIONS
                                            .iter()
                                            .find(|v| v.0 == self.home.settings)
                                            .unwrap()
                                            .1
                                    } else {
                                        "settings-search"
                                    };
                                    ui.text(t!(label));
                                    ui.spacer();
                                    close = tool_button(ui, "dialog-close", I::Close, false, false);
                                });
                            ui.key((self.home.settings, &query), |ui| {
                                ui.scroll()
                                    .fill()
                                    .scrollbar(cpui::Scrollbar::Auto)
                                    .children(|ui| {
                                        ui.column().w_fill().px(20).pb(12).children(|ui| {
                                            if let Some(key) = self.persistence.warning() {
                                                ui.alert(t!(key)).warning();
                                            }
                                            self.settings_results(ui, &query);
                                        });
                                    });
                            });
                        });
                    });
                });
        });
        self.history_dialog(ui);
        if close {
            ui.close_dialog("preferences");
        }
    }

    fn settings_results(&mut self, ui: &mut Ui<'_>, query: &str) {
        let mut run = None;
        let mut remove = None;
        let mut save = false;
        let mut found = false;
        for (section, title, _, group) in SECTIONS {
            if query.is_empty() && self.home.settings != section {
                continue;
            }
            let filter = if matches(query, title, &[group]) {
                ""
            } else {
                query
            };
            match section {
                General | Git => {
                    let general = section == General;
                    let display_filter = if matches(filter, "settings-display", &[]) {
                        ""
                    } else {
                        filter
                    };
                    let git_filter = if matches(filter, "settings-git", &[]) {
                        ""
                    } else {
                        filter
                    };
                    let language =
                        matches(filter, "language-label", &["settings-interface-language"])
                            || ["english", "简体中文", "繁體中文"]
                                .iter()
                                .any(|name| name.contains(filter));
                    let appearance = matches(
                        display_filter,
                        "appearance-label",
                        &["appearance-light", "appearance-dark", "appearance-system"],
                    );
                    let view = matches(
                        display_filter,
                        "settings-view",
                        &["diff-unified", "diff-split"],
                    );
                    let wrap = matches(
                        display_filter,
                        "settings-wrap",
                        &["code-wrap", "code-nowrap"],
                    );
                    let fetch = matches(git_filter, "settings-fetch", &["settings-fetch-hint"]);
                    let version = matches(
                        git_filter,
                        "settings-version",
                        &[
                            "git-program",
                            "language-system",
                            "git-custom",
                            "git-download",
                            "git-choose",
                        ],
                    );
                    let avatars = matches(
                        filter,
                        "avatar-source",
                        &[
                            "avatar-help",
                            "avatar-clear",
                            "avatar-reload",
                            "create-browse",
                            "settings-avatars",
                        ],
                    );
                    if language && general {
                        found = true;
                        card(ui, "language-label", |ui| {
                            setting_row(ui, "settings-interface-language", |ui| {
                                if gitrill_ui::theme::field(ui, |ui| {
                                    ui.select(
                                        &mut self.language,
                                        &[
                                            (
                                                LanguageChoice::System,
                                                t!("language-system").to_string().as_str(),
                                            ),
                                            (LanguageChoice::English, "English"),
                                            (LanguageChoice::Chinese, "简体中文"),
                                            (LanguageChoice::Traditional, "繁體中文"),
                                        ],
                                    )
                                    .changed()
                                }) {
                                    let tag = self.language.tag();
                                    self.prefs.language = (self.language != LanguageChoice::System)
                                        .then(|| tag.to_owned());
                                    ui.set_language(tag);
                                    save = true;
                                }
                            });
                        });
                    }
                    let (appearance, view, wrap) =
                        (appearance && general, view && !general, wrap && !general);
                    let dates = general
                        && matches(
                            display_filter,
                            "settings-date-format",
                            &["settings-clock-24h", "history-time"],
                        );
                    if appearance || dates || view || wrap {
                        found = true;
                        card(ui, "settings-display", |ui| {
                            if appearance {
                                setting_row(ui, "appearance-label", |ui| {
                                    let old = self.appearance;
                                    ui.segmented(&mut self.appearance).children(|s| {
                                        s.item(AppearancePreference::Light, t!("appearance-light"));
                                        s.item(AppearancePreference::Dark, t!("appearance-dark"));
                                        s.item(
                                            AppearancePreference::System,
                                            t!("appearance-system"),
                                        );
                                    });
                                    if self.appearance != old {
                                        self.prefs.appearance = self.appearance;
                                        ui.set_appearance(appearance_to_cpui(self.appearance));
                                        save = true;
                                    }
                                });
                            }
                            if dates {
                                if appearance {
                                    ui.separator();
                                }
                                setting_row(ui, "settings-date-format", |ui| {
                                    let options =
                                        Dates::new(&self.prefs).options(cpui::Date::today());
                                    save |= gitrill_ui::theme::field(ui, |ui| {
                                        ui.select(&mut self.prefs.date_format, &options)
                                            .w(224)
                                            .changed()
                                    });
                                    save |= ui
                                        .checkbox(
                                            &mut self.prefs.clock_24h,
                                            t!("settings-clock-24h"),
                                        )
                                        .changed();
                                });
                            }
                            if appearance && view {
                                ui.separator();
                            }
                            if view {
                                setting_row(ui, "settings-view", |ui| {
                                    let old = self.diff_single_column;
                                    ui.segmented(&mut self.diff_single_column).children(|s| {
                                        s.item(true, t!("diff-unified"));
                                        s.item(false, t!("diff-split"));
                                    });
                                    if self.diff_single_column != old {
                                        self.prefs.split_diff = !self.diff_single_column;
                                        save = true;
                                    }
                                });
                            }
                            if wrap {
                                if view || appearance {
                                    ui.separator();
                                }
                                setting_row(ui, "settings-wrap", |ui| {
                                    save |= ui
                                        .switch(&mut self.prefs.wrap_code, "")
                                        .aria_label(t!("settings-wrap"))
                                        .changed();
                                });
                            }
                        });
                    }
                    if !general && (fetch || version) {
                        found = true;
                        card(ui, "settings-git", |ui| {
                            if fetch {
                                ui.row()
                                    .w_fill()
                                    .py(7)
                                    .gap(10)
                                    .items_center()
                                    .children(|ui| {
                                        ui.column().w_fill().gap(3).children(|ui| {
                                            ui.text(t!("settings-fetch"));
                                            ui.text(t!("settings-fetch-hint"))
                                                .text_sm()
                                                .muted()
                                                .w_fill();
                                        });
                                        save |= ui
                                            .switch(&mut self.prefs.auto_fetch, "")
                                            .aria_label(t!("settings-fetch-hint"))
                                            .changed();
                                    });
                            }
                            if fetch && version {
                                ui.separator();
                            }
                            if version {
                                self.git_program_settings(ui);
                            }
                        });
                    }
                    if general && avatars {
                        found = true;
                        card(ui, "settings-avatars", |ui| {
                            save |= self.customize.folder(ui, &mut self.prefs);
                        });
                    }
                }
                Auth => {
                    if ![
                        "git-credentials-ssh-key",
                        "git-credentials-helper",
                        "git-credentials-signing-key",
                        "git-credentials-sign",
                    ]
                    .iter()
                    .any(|key| matches(filter, key, &[]))
                    {
                        continue;
                    }
                    found = true;
                    card(ui, title, |ui| {
                        let mut shown = false;
                        for (key, field) in [
                            ("git-credentials-ssh-key", &mut self.prefs.ssh_key),
                            ("git-credentials-helper", &mut self.prefs.credential_helper),
                            ("git-credentials-signing-key", &mut self.prefs.signing_key),
                        ] {
                            if !matches(filter, key, &[]) {
                                continue;
                            }
                            if shown {
                                ui.separator();
                            }
                            shown = true;
                            setting_row(ui, key, |ui| {
                                let mut value = field.clone().unwrap_or_default();
                                if gitrill_ui::theme::field(ui, |ui| {
                                    ui.text_input(&mut value)
                                        .aria_label(t!(key))
                                        .w(248)
                                        .changed()
                                }) {
                                    *field = (!value.is_empty()).then_some(value);
                                    save = true;
                                }
                            });
                        }

                        if matches(filter, "git-credentials-sign", &[]) {
                            if shown {
                                ui.separator();
                            }
                            setting_row(ui, "git-credentials-sign", |ui| {
                                save |= ui
                                    .switch(&mut self.prefs.sign_commits, "")
                                    .aria_label(t!("git-credentials-sign"))
                                    .changed();
                            });
                        }
                    });
                }
                Actions => {
                    let all = matches(
                        filter,
                        "action-custom-actions",
                        &[
                            "custom-action-add",
                            "settings-actions-add",
                            "settings-actions-help",
                            "custom-action-run",
                            "custom-action-remove",
                        ],
                    );

                    if !all
                        && !self
                            .prefs
                            .custom_actions
                            .iter()
                            .any(|a| a.name.to_lowercase().contains(filter))
                    {
                        continue;
                    }
                    found = true;
                    if all && self.prefs.custom_actions.is_empty() {
                        ui.column().w_fill().py(14).gap(12).children(|ui| {
                            ui.text(t!("settings-actions-help")).w_fill();
                            ui.text("git status --short --branch").mono().muted();
                            if ui
                                .button(t!("settings-actions-add"))
                                .icon(I::Plus)
                                .primary()
                                .clicked()
                            {
                                self.execute_action(ui, Action::CustomActions, &ui.waker());
                            }
                        });
                        continue;
                    }
                    card(ui, title, |ui| {
                        let mut shown = false;
                        for (index, a) in self.prefs.custom_actions.iter().enumerate() {
                            if !all && !a.name.to_lowercase().contains(filter) {
                                continue;
                            }
                            if shown {
                                ui.separator();
                            }
                            shown = true;
                            ui.row()
                                .w_fill()
                                .h(48)
                                .gap(14)
                                .items_center()
                                .children(|ui| {
                                    ui.column().w_fill().children(|ui| {
                                        ui.text(&a.name).font_semibold().truncate();
                                        ui.text(&a.command)
                                            .mono()
                                            .text_sm()
                                            .muted()
                                            .truncate()
                                            .tooltip(&a.command);
                                    });
                                    if tool_button(
                                        ui,
                                        "custom-action-run",
                                        I::Play,
                                        false,
                                        self.active_repo().is_none_or(|r| r.working.mutating),
                                    ) {
                                        run = Some(a.command.clone());
                                    }
                                    if tool_button(
                                        ui,
                                        "custom-action-remove",
                                        I::Trash,
                                        false,
                                        false,
                                    ) {
                                        remove = Some(index);
                                    }
                                });
                        }

                        if all
                            && ui
                                .button(t!("action-custom-actions"))
                                .ghost()
                                .icon(I::Plus)
                                .clicked()
                        {
                            self.execute_action(ui, Action::CustomActions, &ui.waker());
                        }
                    });
                }
                About => {
                    let info = matches(filter, "about-description", &["about-license"]);
                    let details =
                        !filter.is_empty() && matches(filter, "update-details", &["update-last"]);
                    let updates = details
                        || "github".contains(filter)
                        || "gh-proxy".contains(filter)
                        || matches(
                            filter,
                            "settings-updates",
                            &[
                                "about-updates",
                                "update-route",
                                "update-route-auto",
                                "update-privacy",
                                "update-auto",
                                "update-auto-hint",
                                "update-check",
                                "update-download",
                                "update-restart",
                                "update-recheck",
                            ],
                        );
                    let links = matches(
                        filter,
                        "about-links",
                        &[
                            "about-project",
                            "about-notice",
                            "about-third",
                            "about-license-link",
                        ],
                    );
                    let history = matches(filter, "update-history", &["update-installed"]);
                    found |= info || updates || links || history;
                    if info {
                        self.about_header(ui);
                    }
                    if updates {
                        card(ui, "about-updates", |ui| {
                            save |= self.update_settings(ui, details);
                        });
                    }
                    if history {
                        card(ui, "update-history", |ui| self.update_history(ui));
                    }
                    if links {
                        card(ui, "about-links", |ui| self.about_links(ui));
                    }
                    if info {
                        ui.column().w_fill().items_center().gap(4).children(|ui| {
                            ui.text(env!("GITRILL_COPYRIGHT")).text_sm().muted();
                            ui.text(t!("about-license")).text_sm().muted();
                        });
                    }
                }
                Keys => {
                    if customize::has_keys(filter) {
                        found = true;
                        card(ui, title, |ui| {
                            save |= self.customize.keys(ui, &mut self.prefs, filter);
                        });
                    }
                }
            }
        }
        if !found {
            chrome::empty(ui, I::Search, t!("settings-empty"));
        }
        let request = remove.map(|i| {
            (
                (i, self.prefs.custom_actions[i].clone()),
                self.prefs.custom_actions[i].name.clone(),
            )
        });
        if let Some((index, action)) = guard::confirm_change(ui, "review-settings-action", request)
            && self.prefs.custom_actions.get(index) == Some(&action)
        {
            self.prefs.custom_actions.remove(index);
            save = true;
        }
        if let Some(command) = run
            && let Some(repo) = self.active_repo()
        {
            self.run_custom_action(&ui.waker(), repo.path.clone(), command);
        }
        if save {
            self.save_preferences();
        }
    }
}
