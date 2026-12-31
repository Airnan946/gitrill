use super::*;

#[test]
fn translation_files_are_consistent() {
    let problems = gitrill_app::translations::translations().check();
    assert!(problems.is_empty(), "translation problems: {problems:#?}");
}

#[test]
fn repository_title_bar_groups_actions_and_opens_preferences() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("WWWWWWWWWWWWWWWWWWWWWWWW");
    init_repo_with_history(&repo, "Main work", "Topic work");
    run_git(&repo, &["branch", "-m", "WWWWWWWWWWWWWWWWWWWWWWWW"]);
    run_git(&repo, &["remote", "add", "origin", "../remote.git"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Push")
        .is_some()));
    // Simulate the space left by the Windows caption buttons on other hosts.
    for width in [
        if cfg!(target_os = "macos") { 800 } else { 900 },
        960,
        1100,
        1280,
    ] {
        h.resize(width, 600);
        h.frame();
        let mut home = Harness::new(GitRillApp::for_test());
        home.resize(width, 600);
        home.frame();
        for name in ["Commands", "Settings"] {
            let a = home.find(Role::Button, name).unwrap().rect();
            let b = h.find(Role::Button, name).unwrap().rect();
            assert!(b.y >= 570. && b.x > width as f32 - 110., "{name}: {b:?}");
            assert_eq!(
                (a.x, a.y, a.w, a.h),
                (b.x, b.y, b.w, b.h),
                "{name} at {width}"
            );
        }
        let welcome = h.find(Role::Button, "Welcome").unwrap().rect();
        let mut end = welcome.x + welcome.w;
        for name in ["History", "Local Changes", "Stashes", "Compare revisions"] {
            let rect = h.find(Role::Button, name).unwrap().rect();
            assert!(rect.x >= end && rect.y + rect.h <= 48., "{name}: {rect:?}");
            assert_eq!(rect.y + rect.h / 2., 27.);
            end = rect.x + rect.w;
        }
        for name in ["Refresh", "Fetch", "Pull", "Push", "Create", "More actions"] {
            let rect = h.find(Role::Button, name).unwrap().rect();
            assert!(rect.x >= end && rect.y + rect.h <= 48., "{name}: {rect:?}");
            assert_eq!(rect.h, 32., "{name}");
            assert!((rect.y - 11.).abs() <= 0.5, "{name}: {rect:?}");
            end = rect.x + rect.w;
        }
        if cfg!(target_os = "macos") {
            assert!(h.find(Role::Button, "Minimize").is_none());
        } else {
            for name in ["Minimize", "Maximize", "Close"] {
                let rect = h.find(Role::Button, name).unwrap().rect();
                let welcome = home.find(Role::Button, name).unwrap().rect();
                assert_eq!((rect.x, rect.y), (welcome.x, welcome.y));
                assert_eq!((rect.w, rect.h, rect.y), (30., 32., 11.));
                assert!(rect.x >= end, "{name}: {rect:?}");
                end = rect.x + rect.w;
            }
            assert_eq!(end, width as f32 - 10.);
        }
        assert!(end <= width as f32);
        let more = h.find(Role::Button, "More actions").unwrap().rect();
        let add = h.find(Role::Button, "Create").unwrap().rect();
        assert_eq!((more.y, more.w, more.h), (add.y, add.w, add.h));
        h.click(Role::Button, "More actions");
        assert!(h.find(Role::MenuItem, "Repository Statistics…").is_some());
        h.key(cpui::Key::Escape);
        h.click(Role::Button, "Commands");
        assert!(h.find(Role::Dialog, "Command palette").is_some());
        h.key(cpui::Key::Escape);
        h.click(Role::Button, "Settings");
        assert!(h.find(Role::Dialog, "Settings").is_some());
        h.click(Role::Button, "Close");
        assert!(h.find(Role::Button, "Refresh").is_some());
    }
}

#[test]
fn open_dialog_keyboard_focus_and_scaled_translations() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    for (lang, open, path) in [
        ("en-US", "Open Repository…", "Local path"),
        ("zh-CN", "打开本地仓库", "本地路径"),
        ("zh-TW", "開啟本地儲存庫", "本地路徑"),
    ] {
        cpui::i18n::set_language(lang);
        for (scale, theme) in [(1., gitrill_ui::light()), (2., gitrill_ui::dark())] {
            let mut h = Harness::with(
                cpui_test::Setup::new()
                    .size(900, 600)
                    .scale(scale)
                    .theme(theme),
                GitRillApp::for_test(),
            );
            h.click(Role::Button, open);
            h.settle();
            let input = h.get(Role::TextInput, path);
            assert_eq!(h.focused().unwrap().id, input.id);
            h.type_text(&"long-folder-name/".repeat(32));
            h.key(cpui::Key::Tab);
            assert_ne!(h.focused().unwrap().id, input.id);
            h.key(cpui::Key::Escape);
            h.settle();
            assert!(h.find(Role::TextInput, path).is_none());
            assert_eq!(
                h.focused()
                    .and_then(|e| e.name().map(String::from))
                    .as_deref(),
                Some(open)
            );
        }
    }
}

#[test]
fn preferences_colors_are_stable_with_motion_enabled() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    for theme in [gitrill_ui::dark(), gitrill_ui::light()] {
        let mut h = Harness::with(
            cpui_test::Setup::new()
                .size(1000, 700)
                .theme(theme)
                .motion(true),
            GitRillApp::for_test(),
        );
        // Sample the scrim, sidebar, content background and first card away from controls.
        let colors = |h: &Harness<GitRillApp>| {
            let image = h.snapshot();
            [(45, 100), (160, 520), (840, 125), (500, 163)]
                .map(|(x, y)| image.pixels[y * image.width as usize + x])
        };
        h.settle();
        let closed = colors(&h);
        h.shortcut(Shortcut::command(','));
        let open = colors(&h);
        assert_ne!(open, closed);
        assert!(h.find(Role::Dialog, "Settings").is_some());
        for _ in 0..16 {
            h.advance(Duration::from_millis(16));
            assert_eq!(
                colors(&h),
                open,
                "preferences backgrounds changed after opening"
            );
        }
        h.key(cpui::Key::Escape);
        assert_eq!(colors(&h), closed, "preferences left a fading overlay");
    }
}

#[test]
fn popup_surfaces_are_stable_with_motion_enabled() {
    struct Popups(bool);
    impl cpui::App for Popups {
        fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
            // Contrast makes even a brief leak of the backdrop observable.
            ui.column()
                .fill()
                .p(30)
                .gap(12)
                .bg(cpui::Color::hex(0x32679b))
                .children(|ui| {
                    let menu = ui.button("Menu").response();
                    ui.dropdown_menu(&menu).children(|ui| {
                        ui.menu_item("First");
                        ui.menu_item("Second");
                    });
                    let target = ui.button("Context").response();
                    ui.context_menu(&target).children(|ui| {
                        ui.menu_item("First");
                        ui.menu_item("Second");
                    });
                    gitrill_ui::theme::field(ui, |ui| {
                        ui.select(&mut self.0, &[(false, "First"), (true, "Second")])
                            .w(200);
                    });
                    for key in ["Dialog", "Confirm"] {
                        if ui.button(key).clicked() {
                            ui.open_dialog(key);
                        }
                    }
                    ui.dialog("Dialog").title("Dialog").children(|ui| {
                        ui.text("Details");
                    });
                    ui.alert_dialog("Confirm", "Confirm")
                        .description("Details")
                        .confirmed();
                });
        }
    }

    for theme in [gitrill_ui::light(), gitrill_ui::dark()] {
        for kind in ["Menu", "Context", "Select", "Dialog", "Confirm"] {
            let mut h = Harness::with(
                cpui_test::Setup::new().theme(theme).motion(true),
                Popups(false),
            );
            h.settle();
            let closed = h.snapshot().pixels.clone();
            match kind {
                "Context" => h.secondary_click(Role::Button, kind),
                "Select" => h.click_at(h.only(Role::ComboBox).center()),
                _ => h.click(Role::Button, kind),
            };
            // Probe the empty right edge, away from text and hover feedback.
            let rect = match kind {
                "Dialog" | "Confirm" => h.only(Role::Dialog).rect(),
                "Select" => h.get(Role::ListBoxOption, "Second").rect(),
                _ => h.get(Role::MenuItem, "Second").rect(),
            };
            let at = (rect.y + rect.h / 2.) as usize * h.snapshot().width as usize
                + (rect.x + rect.w - 12.) as usize;
            let open = h.snapshot().pixels[at];
            assert_ne!(open, closed[at], "{kind} did not appear immediately");
            for _ in 0..16 {
                h.advance(Duration::from_millis(16));
                assert_eq!(h.snapshot().pixels[at], open, "{kind} changed color");
            }
            h.key(cpui::Key::Escape);
            assert_eq!(
                h.snapshot().pixels[at],
                closed[at],
                "{kind} left a fading layer"
            );
        }
    }
}

#[test]
fn reference_highlights_cover_indentation_and_trailing_actions() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    init_repo_with_history(tmp.path(), "Main only", "Feature only");
    let mut h = Harness::new(GitRillApp::for_test_open(tmp.path().to_owned()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "○ feature")
        .is_some()));
    h.frame();
    let header = h.get(Role::Button, "Local branches").rect();
    let add = h.get(Role::Button, "New Branch…").rect();
    let branch = h.get(Role::Button, "○ feature").rect();
    let sample = |h: &Harness<GitRillApp>, row: cpui::Rect| {
        let image = h.snapshot();
        let y = (row.y + row.h / 2.) as usize;
        [header.x + 8., header.x + header.w - 5., add.x + add.w + 2.]
            .map(|x| image.pixels[y * image.width as usize + x as usize])
    };
    let edge = |h: &Harness<GitRillApp>, row: cpui::Rect| {
        let image = h.snapshot();
        let y = (row.y + row.h / 2.) as usize;
        image.pixels[y * image.width as usize + header.x as usize + 2]
    };
    let idle = sample(&h, header);
    h.hover(Role::Button, "New Branch…");
    h.frame();
    let hovered = sample(&h, header);
    assert_ne!(hovered[0], idle[0]);
    assert_eq!(hovered, [hovered[0]; 3]);
    assert_eq!(edge(&h, header), idle[0]);
    h.move_to((header.x + 3., branch.y + branch.h / 2.));
    h.frame();
    assert_eq!(sample(&h, branch), hovered);
    h.click(Role::Button, "○ feature");
    h.leave();
    h.frame();
    let selected = sample(&h, branch);
    assert_ne!(selected[0], idle[0]);
    assert_eq!(selected, [selected[0]; 3]);
    assert_eq!(edge(&h, branch), idle[0]);
}

#[test]
fn command_palette_reveals_the_action_that_enter_runs() {
    use cpui::Key;
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    for (lang, title, first, last, group) in [
        (
            "en-US",
            "Command palette",
            "Open Repository…",
            "Manage groups…",
            "Manage groups",
        ),
        ("zh-CN", "命令面板", "打开仓库…", "管理分组…", "管理分组"),
    ] {
        cpui::i18n::set_language(lang);
        for (width, height) in [(900, 600), (1280, 800)] {
            for (scale, theme) in [(1., gitrill_ui::light()), (2., gitrill_ui::dark())] {
                let mut h = Harness::with(
                    cpui_test::Setup::new()
                        .size(width, height)
                        .scale(scale)
                        .theme(theme),
                    GitRillApp::for_test(),
                );
                h.shortcut(Shortcut::command('p'));
                h.settle();
                assert!(h.find(Role::Dialog, title).is_some());
                assert!(h.find(Role::Button, last).is_none());
                h.key(Key::Up);
                h.settle();
                let bottom = h.get(Role::Button, last).rect();
                let panel = h.get(Role::Dialog, title).rect();
                assert!(bottom.y >= panel.y && bottom.y + bottom.h <= panel.y + panel.h);
                h.key(Key::Down);
                h.settle();
                assert!(h.find(Role::Button, first).is_some());
                assert!(h.find(Role::Button, last).is_none());

                for _ in 0..15 {
                    h.key(Key::Down);
                }
                h.settle();
                assert!(h.find(Role::Button, last).is_some());
                h.type_text(group);
                assert!(h.find(Role::Button, last).is_some());
                h.shortcut(Shortcut::command('a'));
                h.key(Key::Backspace);
                h.settle();
                assert!(h.find(Role::Button, last).is_some());
                h.key(Key::Enter);
                h.settle();
                assert!(h.find(Role::Dialog, group).is_some());
            }
        }
    }
}

#[test]
fn command_palette_allows_mouse_scrolling_without_running_an_invisible_action() {
    use cpui::Key;
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let mut h = Harness::new(GitRillApp::for_test());
    h.shortcut(Shortcut::command('p'));
    h.settle();
    let at = h.get(Role::Button, "Go to Welcome").center();
    h.scroll_at(at, 0., 1000.);
    h.settle();
    assert!(h.find(Role::Button, "Manage groups…").is_some());
    h.key(Key::Enter);
    h.settle();
    assert!(h.find(Role::Dialog, "Command palette").is_some());
    assert!(h.find(Role::Button, "Manage groups…").is_none());
    h.type_text("no such command");
    h.key(Key::Enter);
    assert!(h.find(Role::Dialog, "Command palette").is_some());
    h.shortcut(Shortcut::command('a'));
    h.type_text("SSH");
    h.settle();
    h.key(Key::Enter);
    h.settle();
    assert!(h.find(Role::Dialog, "SSH & Credentials").is_some());
}

#[test]
fn localized_copy_preserves_user_text_and_distinguishes_git_actions() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let query = "fix {sha} \u{00b7} src/文件";
    for (lang, one, many, revert, undo, search) in [
        (
            "en-US",
            "1 repository",
            "2 repositories",
            "Revert Commit",
            "Undo Commit",
            "Search: ",
        ),
        (
            "zh-CN",
            "1 个仓库",
            "2 个仓库",
            "还原提交",
            "撤销上次提交",
            "搜索：",
        ),
        (
            "zh-TW",
            "1 個儲存庫",
            "2 個儲存庫",
            "還原提交",
            "撤銷上次提交",
            "搜尋：",
        ),
    ] {
        assert!(cpui::i18n::set_language(lang));
        let stale = cpui::t!("stale-checkout").to_string();
        assert!(
            stale.contains("HEAD")
                && stale.contains(match lang {
                    "zh-CN" => "刷新",
                    "zh-TW" => "重新整理",
                    _ => "Refresh",
                })
        );
        assert_eq!(cpui::t!("workspaces-count", count = 1).to_string(), one);
        assert_eq!(cpui::t!("workspaces-count", count = 2).to_string(), many);
        assert_eq!(cpui::t!("commit-revert").to_string(), revert);
        assert_eq!(cpui::t!("undo-commit-confirm").to_string(), undo);
        assert_eq!(
            cpui::t!("repo-searching", query = query).to_string(),
            format!("{search}{query}")
        );
        assert_eq!(
            cpui::t!("links-issue-placeholder").to_string(),
            "https://host/issues/{branch}/{sha}"
        );
        assert_eq!(
            cpui::t!("links-pr-placeholder").to_string(),
            "https://host/pulls/{branch}"
        );
        assert!(
            !cpui::t!("submodule-branch-placeholder")
                .to_string()
                .contains("main")
        );
    }
    cpui::i18n::set_language("en-US");
}

#[test]
fn repository_forms_align_labels_inputs_pickers_and_options() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("示例");
    init_repo_with_history(&repo, "Main", "Feature");
    for (lang, branch, add, name, start, ssh) in [
        (
            "en-US",
            "New Branch…",
            "Add Remote…",
            "Name",
            "Start Point",
            "SSH Key",
        ),
        (
            "zh-CN",
            "新建分支…",
            "添加远端…",
            "名称",
            "起点",
            "SSH 密钥",
        ),
        (
            "zh-TW",
            "新建分支…",
            "添加遠端…",
            "名稱",
            "起點",
            "SSH 密鑰",
        ),
    ] {
        cpui::i18n::set_language(lang);
        for (w, height, scale, theme) in [
            (900, 600, 1.5, gitrill_ui::light()),
            (1280, 800, 2., gitrill_ui::dark()),
        ] {
            let mut h = Harness::with(
                cpui_test::Setup::new()
                    .size(w, height)
                    .scale(scale)
                    .theme(theme),
                GitRillApp::for_test_open(repo.clone()),
            );
            for (action, last) in [(branch, start), (add, ssh)] {
                assert!(wait_until(&mut h, |h| h
                    .find(Role::Button, action)
                    .is_some()));
                h.click(Role::Button, action);
                let input = h.get(Role::TextInput, name).rect();
                let label = h.get(Role::Label, name).rect();
                assert!(label.x + label.w < input.x);
                assert!((label.y + label.h / 2. - input.y - input.h / 2.).abs() < 1.);
                let end = h.get(Role::TextInput, last).rect();
                assert!(end.y >= input.y + input.h);
                assert!((input.x..=input.x + 12.).contains(&end.x));
                let option = h.only(Role::Switch).rect();
                assert_eq!(option.x, input.x);
                assert!(end.y + end.h < option.y && option.y + option.h < height as f32);
                h.click(Role::TextInput, name);
                h.type_text(&"long-name".repeat(24));
                h.key(cpui::Key::Tab);
                assert_ne!(h.focused().unwrap().id, h.get(Role::TextInput, name).id);
                h.key(cpui::Key::Escape);
                assert!(h.find(Role::TextInput, name).is_none());
            }
        }
    }
}

#[test]
fn focused_inputs_paint_a_single_border_with_no_outer_halo() {
    #[derive(Default)]
    struct Fields {
        name: String,
        notes: String,
    }
    impl cpui::App for Fields {
        fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
            ui.column().fill().p(24).gap(18).children(|ui| {
                gitrill_ui::theme::field(ui, |ui| {
                    ui.text_input(&mut self.name).aria_label("Name").w_fill();
                });
                gitrill_ui::theme::field(ui, |ui| {
                    ui.textarea(&mut self.notes)
                        .aria_label("Notes")
                        .w_fill()
                        .h(72);
                });
            });
        }
    }
    for theme in [gitrill_ui::light(), gitrill_ui::dark()] {
        for scale in [1., 2.] {
            let mut h = Harness::with(
                cpui_test::Setup::new()
                    .size(320, 200)
                    .theme(theme)
                    .scale(scale),
                Fields::default(),
            );
            h.settle();
            let idle = h.snapshot().pixels.clone();
            for (role, label) in [
                (Role::TextInput, "Name"),
                (Role::MultilineTextInput, "Notes"),
            ] {
                let field = h.get(role, label).rect();
                h.key(cpui::Key::Tab);
                h.settle();
                assert_eq!(h.focused().unwrap().name(), Some(label));
                let image = h.snapshot();
                let x = ((field.x + field.w / 2.) * scale) as usize;
                let y = (field.y * scale) as usize;
                let at = |dy| (y + dy) * image.width as usize + x;
                for offset in 1..=3 * scale as usize {
                    let i = (y - offset) * image.width as usize + x;
                    assert_eq!(image.pixels[i], idle[i], "{label} halo at -{offset}");
                }
                assert_ne!(image.pixels[at(0)], idle[at(0)], "{label} missing focus");
                assert_eq!(image.pixels[at(scale as usize)], idle[at(scale as usize)]);
            }
        }
    }
}

#[test]
fn status_button_tooltips_match_the_toolbar() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let dir = tempfile::tempdir().unwrap();
    init_repo_with_history(dir.path(), "Main work", "Topic work");
    for (lang, width, height, scale, theme) in [
        ("zh-CN", 900, 600, 1., gitrill_ui::light()),
        ("en-US", 1280, 800, 2., gitrill_ui::dark()),
    ] {
        cpui::i18n::set_language(lang);
        let mut h = Harness::with(
            cpui_test::Setup::new()
                .size(width, height)
                .scale(scale)
                .theme(theme),
            GitRillApp::for_test_open(dir.path().to_owned()),
        );
        let refresh = cpui::t!("repo-refresh").to_string();
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Main work")
            .is_some()));
        let tooltip_height = |h: &mut Harness<GitRillApp>, label: &str| {
            h.hover(Role::Button, label);
            h.advance(Duration::from_millis(800));
            h.frame();
            h.all(Role::Tooltip)
                .first()
                .expect("visible tooltip")
                .rect()
                .h
        };
        let reference = tooltip_height(&mut h, &refresh);
        assert!(reference > 0.);
        for key in ["settings-keys", "nav-commands", "repo-settings"] {
            let label = cpui::t!(key).to_string();
            let rect = h.get(Role::Button, &label).rect();
            assert_eq!((rect.w, rect.h), (24., 24.));
            assert_eq!(tooltip_height(&mut h, &label), reference, "{lang} {key}");
        }
    }
}
