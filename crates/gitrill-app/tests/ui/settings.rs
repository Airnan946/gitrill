use super::*;

#[test]
fn custom_actions_dialog_adds_and_runs_command() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("base.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Base").is_some()
        }),
        "repository should load"
    );
    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("Custom Actions");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Custom Actions…").is_some()
        }),
        "custom actions action should be listed"
    );
    harness.click(Role::Button, "Custom Actions…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Custom Actions").is_some()
        }),
        "custom actions dialog should open"
    );
    harness.click(Role::TextInput, "Name");
    harness.type_text("CloudNotes-Linux-Distribution-Review-0");
    harness.click(Role::TextInput, "Command");
    harness.type_text("echo hi> custom.txt");
    harness.frame();
    harness.click(Role::Button, "Add");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Run CloudNotes-Linux-Distribution-Review-0")
                .is_some()
        }),
        "added action should be listed"
    );
    harness.resize(900, 600);
    harness.frame();
    let r = harness
        .get(
            Role::Button,
            "Remove CloudNotes-Linux-Distribution-Review-0",
        )
        .rect();
    assert!(r.x + r.w <= 706., "{r:?}");
    harness.click(Role::Button, "Run CloudNotes-Linux-Distribution-Review-0");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Custom action finished"))
        }),
        "custom action should finish"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("custom.txt")).unwrap(),
        if cfg!(windows) { "hi\r\n" } else { "hi\n" }
    );
}

#[test]
fn links_dialog_previews_and_saves_templates() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("base.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    let sha = git_stdout(&repo, &["rev-parse", "HEAD"]).trim().to_owned();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Base").is_some()
        }),
        "repository should load"
    );
    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("Issue / PR Links");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Issue / PR Links…").is_some()
        }),
        "links action should be listed"
    );
    harness.click(Role::Button, "Issue / PR Links…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Issue / PR Links").is_some()
        }),
        "links dialog should open"
    );
    harness.click(Role::TextInput, "Issue URL Template");
    harness.type_text("https://example.com/issues/{branch}/{sha}");
    harness.click(Role::TextInput, "PR URL Template");
    harness.type_text("https://example.com/pulls/{branch}");
    let issue_preview = format!("Issue: https://example.com/issues/main/{sha}");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some(issue_preview.as_str()))
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("PR: https://example.com/pulls/main"))
        }),
        "links dialog should preview expanded URLs"
    );
    harness.click(Role::Button, "Copy Issue Link");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Link copied"))
        }),
        "copying issue link should report completion"
    );
    harness.click(Role::Button, "Save");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Link templates saved"))
        }),
        "saving link templates should complete"
    );
}

#[test]
fn signed_commit_uses_credentials_settings() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("signing_key");
    let generated = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .output();
    let Ok(output) = generated else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let public_key = key.with_extension("pub");
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    run_git(&repo, &["config", "gpg.format", "ssh"]);
    std::fs::write(repo.join("file.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("file.txt"), "changed\n").unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Base").is_some()
        }),
        "repository should load"
    );
    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("SSH & Credentials");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "SSH & Credentials…").is_some()
        }),
        "credentials action should be listed"
    );
    harness.click(Role::Button, "SSH & Credentials…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "SSH & Credentials").is_some()
        }),
        "credentials dialog should open"
    );
    harness.click(Role::TextInput, "Signing Key");
    harness.type_text(public_key.to_str().unwrap());
    harness.click(Role::Switch, "Sign commits (-S)");
    harness.frame();
    harness.click(Role::Button, "Save");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Credential settings saved"))
        }),
        "credentials should save"
    );
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Stage File").is_some()
        }),
        "working copy should load"
    );
    harness.click(Role::Button, "Stage File");
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "Unstage File")
            .is_some()),
        "file should stage"
    );
    harness.click(Role::TextInput, "Commit message");
    harness.type_text("Signed commit");
    harness.frame();
    harness.click(Role::Button, "Commit");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Working tree clean"))
        }),
        "signed commit should complete"
    );
    assert_eq!(
        git_stdout(&repo, &["log", "-1", "--format=%s"]).trim(),
        "Signed commit"
    );
    assert!(
        git_stdout(&repo, &["cat-file", "commit", "HEAD"])
            .contains("gpgsig -----BEGIN SSH SIGNATURE")
    );
}

#[test]
fn git_credentials_dialog_saves_preferences() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let mut harness = Harness::new(GitRillApp::for_test());
    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("SSH & Credentials");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "SSH & Credentials…").is_some()
        }),
        "credentials action should be listed"
    );
    harness.click(Role::Button, "SSH & Credentials…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "SSH & Credentials").is_some()
        }),
        "credentials dialog should open"
    );
    harness.click(Role::TextInput, "Default SSH Key");
    harness.type_text("/tmp/id_ed25519");
    harness.click(Role::TextInput, "Credential Helper");
    harness.type_text("osxkeychain");
    harness.frame();
    harness.click(Role::Button, "Save");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "SSH & Credentials").is_none()
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("Credential settings saved"))
        }),
        "saving credentials should close the dialog and report completion"
    );
}

#[test]
fn settings_runs_and_removes_action_and_auto_fetches_on_timer() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("repo");
    let remote = d.path().join("upstream");
    init_repo_with_history(&root, "Main", "Other");
    init_repo_with_history(&remote, "Upstream", "Remote topic");
    run_git(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let mut h = Harness::new(GitRillApp::for_test_open(root.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main")
        .is_some()));
    h.shortcut(Shortcut::command('p'));
    h.type_text("Custom Actions");
    h.click(Role::Button, "Custom Actions…");
    h.click(Role::TextInput, "Name");
    h.type_text("Test");
    h.click(Role::TextInput, "Command");
    h.type_text("echo pass > check.txt");
    h.click(Role::Button, "Add");
    h.key(cpui::Key::Escape);
    h.click(Role::Button, "Settings");
    h.click(Role::Button, "Git and diffs");
    assert!(has_label(&mut h, "Git version"));
    h.click(Role::Switch, "Check remotes every 5 minutes");
    h.frame();
    h.click(Role::Button, "Custom actions");
    h.click(Role::Button, "Run");
    assert!(wait_until(&mut h, |h| has_label(
        h,
        "Custom action finished"
    )));
    assert!(root.join("check.txt").is_file());
    h.click(Role::Button, "Remove");
    h.click(Role::Button, "Confirm");
    h.frame();
    assert!(h.find(Role::Button, "Run").is_none());
    assert!(git_stdout(&root, &["branch", "-r"]).is_empty());
    h.advance(Duration::from_secs(301));
    assert!(wait_until(&mut h, |_| root
        .join(".git/refs/remotes/origin/main")
        .exists()));
}

#[test]
fn preferences_are_modal_and_restore_the_selected_tab_after_a_child_dialog() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let mut h = Harness::new(GitRillApp::for_test());
    h.resize(900, 600);
    h.shortcut(Shortcut::command(','));
    h.settle();
    let rect = h.get(Role::Dialog, "Settings").rect();
    assert!(rect.x > 0. && rect.y > 0. && rect.w < 900. && rect.h < 600.);
    h.shortcut(Shortcut::command('p'));
    assert!(h.find(Role::Dialog, "Command palette").is_none());
    h.click(Role::Button, "Authentication and signing");
    h.click(Role::TextInput, "Signing Key");
    h.type_text("test-key");
    h.click(Role::Button, "Custom actions");
    assert!(has_label(&mut h, "git status --short --branch"));
    h.click(Role::Button, "Add custom action");
    h.settle();
    assert!(h.find(Role::Dialog, "Custom Actions").is_some());
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(h.find(Role::Dialog, "Settings").is_some());
    assert!(h.find(Role::Button, "Add custom action").is_some());
    h.click_at((48., 150.));
    h.settle();
    assert!(h.find(Role::Dialog, "Settings").is_none());
    h.click(Role::Button, "Settings");
    h.click(Role::Button, "Git and diffs");
    assert!(has_label(&mut h, "Git version"));
    h.click(Role::Button, "Authentication and signing");
    assert_eq!(
        h.get(Role::TextInput, "Signing Key").node.value(),
        Some("test-key")
    );
}

#[test]
fn preferences_search_filters_across_sections_and_keeps_edits() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let mut h = Harness::new(GitRillApp::for_test());
    h.resize(900, 600);
    h.click(Role::Button, "Settings");
    h.settle();
    let search = |h: &mut Harness<GitRillApp>, query: &str| {
        h.click(Role::TextInput, "Search settings");
        h.shortcut(Shortcut::command('a'));
        h.type_text(query);
        h.frame();
    };
    search(&mut h, "  KEY  ");
    assert!(h.find(Role::TextInput, "Default SSH Key").is_some());
    assert!(h.find(Role::TextInput, "Open Repository…").is_some());
    assert!(!has_label(&mut h, "Git version"));
    search(&mut h, "credential");
    h.click(Role::TextInput, "Credential Helper");
    h.type_text("test-value");
    search(&mut h, "test-value");
    assert!(has_label(&mut h, "No matching settings"));
    h.click(Role::Button, "Authentication and signing");
    assert_eq!(
        h.get(Role::TextInput, "Credential Helper").node.value(),
        Some("test-value")
    );
    search(&mut h, "dark");
    assert!(has_label(&mut h, "Appearance"));
    assert!(h.find(Role::TextInput, "Signing Key").is_none());
    h.shortcut(Shortcut::command('a'));
    h.key(cpui::Key::Backspace);
    h.frame();
    assert!(h.find(Role::TextInput, "Signing Key").is_some());
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(h.find(Role::Dialog, "Settings").is_none());
}

#[test]
fn settings_rebinds_shortcuts_rejects_duplicates_and_resets() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let mut h = Harness::new(GitRillApp::for_test());
    h.click(Role::Button, "Keyboard shortcuts");
    let replace = |h: &mut Harness<GitRillApp>, text: &str| {
        h.click(Role::TextInput, "Open Repository…");
        h.shortcut(Shortcut::command('a'));
        h.type_text(text);
        h.frame();
    };
    replace(&mut h, "mod-p");
    assert!(h.get(Role::Button, "Save").node.is_disabled());
    replace(&mut h, "mod-shift-j");
    h.click(Role::Button, "Save");
    h.key(cpui::Key::Escape);
    h.frame();
    h.shortcut(Shortcut::command('o'));
    assert!(h.find(Role::Dialog, "Open repository").is_none());
    h.shortcut(Shortcut::command('j').shift());
    h.frame();
    assert!(h.find(Role::Dialog, "Open repository").is_some());
    h.key(cpui::Key::Escape);
    h.frame();
    h.click(Role::Button, "Keyboard shortcuts");
    h.click(Role::Button, "Reset defaults");
    h.click(Role::Button, "Confirm");
    h.key(cpui::Key::Escape);
    h.frame();
    h.shortcut(Shortcut::command('o'));
    h.frame();
    assert!(h.find(Role::Dialog, "Open repository").is_some());
}

#[test]
fn avatar_folder_loads_and_falls_back_when_offline() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("test@example.com.png"), RED_PNG).unwrap();
    let mut h = Harness::new(GitRillApp::for_test());
    h.shortcut(Shortcut::command(','));
    h.frame();
    let (id, dialog) = h.click(Role::Button, "Choose folder").file_dialog.unwrap();
    assert_eq!(dialog.kind, cpui::FileDialogKind::OpenFolder);
    h.ctx.input.file_dialog = Some((id, vec![tmp.path().to_owned()]));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Reload avatars")
        .is_some()));
    tmp.close().unwrap();
    h.click(Role::Button, "Reload avatars");
    assert!(wait_until(&mut h, |h| h.all(Role::Alert).iter().any(
        |alert| alert.node.value() == Some("Cannot read the avatar folder. Showing initials.")
    )));
    h.click(Role::Button, "Use initials");
    h.click(Role::Button, "Confirm");
    h.frame();
    assert!(h.find(Role::Button, "Reload avatars").is_none());
}

#[test]
fn settings_scrolls_to_keyboard_focus_and_keeps_close_visible() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    for lang in ["zh-CN", "zh-TW", "en-US"] {
        cpui::i18n::set_language(lang);
        let mut h = Harness::new(GitRillApp::for_test());
        h.resize(900, 600);
        h.shortcut(Shortcut::command(','));
        h.frame();
        let browse = cpui::t!("create-browse").to_string();
        let close = cpui::t!("dialog-close").to_string();
        let top = h.get(Role::Button, &close).rect().y;
        let mut reached = false;
        for _ in 0..36 {
            h.key(cpui::Key::Tab);
            h.frame();
            if h.focused().is_some_and(|x| x.name() == Some(&browse)) {
                reached = true;
                break;
            }
        }
        assert!(reached, "{lang}");
        h.frame();
        let r = h.get(Role::Button, &browse).rect();
        assert!(r.y > top && r.y + r.h <= 565., "{lang} {r:?}");
        assert_eq!(h.get(Role::Button, &close).rect().y, top);
        h.hold_shift(true);
        h.key(cpui::Key::Tab);
        h.hold_shift(false);
        h.frame();
        assert!(h.focused().is_some_and(|x| x.name() != Some(&browse)));
        h.key(cpui::Key::Escape);
    }
}

#[test]
fn language_defaults_to_system_and_can_be_restored() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let system = cpui::i18n::language();
    cpui::i18n::set_language("en-US");
    let mut h = Harness::new(GitRillApp::for_test());
    h.shortcut(Shortcut::command(','));
    h.settle();
    let picker = h.all(Role::ComboBox)[0].center();
    assert_eq!(h.all(Role::ComboBox)[0].node.value(), Some("Follow system"));
    h.click_at(picker);
    h.click(Role::ListBoxOption, "简体中文");
    h.settle();
    assert!(has_label(&mut h, "界面语言"));
    h.click_at(h.all(Role::ComboBox)[0].center());
    h.click(Role::ListBoxOption, "跟随系统");
    h.settle();
    assert_eq!(cpui::i18n::language(), system);
}

#[test]
fn updates_and_about_work_offline_in_all_locales() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    for lang in ["en-US", "zh-CN", "zh-TW"] {
        cpui::i18n::set_language(lang);
        for (w, height, scale, theme) in [
            (900, 600, 1., gitrill_ui::light()),
            (1280, 800, 2., gitrill_ui::dark()),
        ] {
            let mut h = Harness::with(
                cpui_test::Setup::new()
                    .size(w, height)
                    .scale(scale)
                    .theme(theme),
                GitRillApp::for_test(),
            );
            let tr = |key: &str| cpui::t!(key).to_string();
            h.settle();
            let key = h.get(Role::Button, &tr("settings-keys")).rect();
            assert_eq!((key.w, key.h), (24., 24.));
            let status = format!(
                "GitRill v{} · {}",
                env!("CARGO_PKG_VERSION"),
                tr("update-check")
            );
            let check = h.get(Role::Button, &status).rect();
            assert!(check.x < key.x && check.y >= height as f32 - 29.);
            h.click(Role::Button, &tr("repo-settings"));
            assert!(h.find(Role::Button, &tr("settings-updates")).is_none());
            h.click(Role::Button, &tr("settings-about"));
            assert!(has_label(&mut h, "Copyright © 2026 GitRill contributors"));
            h.settle();
            let name = h.get(Role::Label, "GitRill").rect();
            let arch = match std::env::consts::ARCH {
                "aarch64" => "arm64",
                "x86_64" => "x64",
                _ => "unsupported",
            };
            let version = cpui::t!(
                "about-version",
                version = env!("CARGO_PKG_VERSION"),
                arch = arch
            );
            let version = h.get(Role::Label, &version.to_string()).rect();
            assert!((name.x + name.w * 0.5 - version.x - version.w * 0.5).abs() < 2.);
            let toggle = h.get(Role::Switch, &tr("update-auto")).rect();
            let view = format!("{} v{}", tr("about-view"), env!("CARGO_PKG_VERSION"));
            let history = h.get(Role::Button, &view).rect();
            assert!(name.y < version.y && version.y < toggle.y && toggle.y < history.y);
            assert!(has_label(&mut h, &tr("update-auto-hint")));
            assert!(h.find(Role::Button, &tr("about-project")).is_some());
            h.click(Role::Switch, &tr("update-auto"));
            assert!(has_label(&mut h, &tr("update-installed")));
            assert!(has_label(&mut h, &tr("update-route")));
            h.click_at(h.all(Role::ComboBox)[0].center());
            assert_eq!(h.all(Role::ListBoxOption).len(), 3);
            h.click(Role::ListBoxOption, "gh-proxy");
            h.settle();
            assert_eq!(h.all(Role::ComboBox)[0].node.value(), Some("gh-proxy"));
            h.click(Role::TextInput, &tr("settings-search"));
            h.type_text(&tr("update-history"));
            h.settle();
            h.click(Role::Button, &view);
            h.settle();
            let title = format!("{} · v{}", tr("update-history"), env!("CARGO_PKG_VERSION"));
            assert!(h.find(Role::Dialog, &title).is_some());
            h.key(cpui::Key::Escape);
            h.settle();
            assert!(h.find(Role::Dialog, &title).is_none());
            h.click(Role::Button, &tr("settings-about"));
            assert!(has_label(&mut h, &tr("settings-updates")));
            assert_eq!(
                h.get(Role::Switch, &tr("update-auto")).node.toggled(),
                Some(cpui::accesskit::Toggled::False)
            );
            h.click(Role::TextInput, &tr("settings-search"));
            h.type_text(&tr("update-route"));
            h.settle();
            assert!(has_label(&mut h, &tr("update-route")));
            h.click(Role::Button, &tr("settings-about"));
            assert!(has_label(&mut h, &tr("update-route")));
        }
    }
}

#[test]
fn date_settings_update_the_graph_and_details_without_reloading() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("demo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    run_git(&repo, &["add", "."]);
    let status = Command::new("git")
        .current_dir(&repo)
        .env("GIT_COMMITTER_DATE", "2024-09-28T23:45:07+0530")
        .env("GIT_AUTHOR_DATE", "2024-09-28T23:45:07+0530")
        .args(["commit", "-qm", "fix(ui): 优化日期时间显示"])
        .status()
        .unwrap();
    assert!(status.success());
    for (w, height, theme, lang) in [
        (900, 600, gitrill_ui::light(), "zh-CN"),
        (1280, 800, gitrill_ui::dark(), "en-US"),
        (1280, 800, gitrill_ui::light(), "zh-TW"),
    ] {
        cpui::i18n::set_language(lang);
        let mut h = Harness::with(
            cpui_test::Setup::new().size(w, height).theme(theme),
            GitRillApp::for_test_open(repo.clone()),
        );
        assert!(wait_until(&mut h, |h| h
            .find(Role::Label, "2024/09/28 23:45")
            .is_some()));
        let tr = |key| cpui::t!(key).to_string();
        h.hover(Role::Label, "2024/09/28 23:45");
        h.advance(Duration::from_millis(800));
        h.frame();
        assert!(!h.all(Role::Tooltip).is_empty());
        h.click(Role::RadioButton, &tr("history-info"));
        h.shortcut(Shortcut::command(','));
        h.settle();
        let combo = h
            .all(Role::ComboBox)
            .into_iter()
            .find(|item| item.node.value().is_some_and(|v| v.ends_with("yyyy/MM/dd")))
            .unwrap();
        let at = combo.center();
        h.click_at(at);
        h.settle();
        if w == 1280 {
            assert_eq!(h.all(Role::ListBoxOption).len(), 11);
        }
        let option = h
            .all(Role::ListBoxOption)
            .into_iter()
            .find(|item| item.name().is_some_and(|s| s.ends_with("dd.MM.yyyy")))
            .unwrap();
        h.click_at(option.center());
        h.click(Role::CheckBox, &tr("settings-clock-24h"));
        h.key(cpui::Key::Escape);
        h.settle();
        let graph = h.get(Role::Label, "28.09.2024 11:45 PM").rect();
        let details = h.get(Role::Label, "28.09.2024 11:45:07 PM +0530").rect();
        assert!(graph.y < details.y && graph.x + graph.w <= w as f32);
        h.click(Role::Button, &tr("history-filter-button"));
        h.click(Role::TextInput, &tr("history-filter-since"));
        h.type_text("27.09.2024");
        h.click(Role::Button, &tr("history-filter-apply"));
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "27.09.2024")
            .is_some()
            && h.find(Role::Label, "28.09.2024 11:45 PM").is_some()));
    }
}
