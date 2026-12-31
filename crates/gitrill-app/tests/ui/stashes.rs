use super::*;

#[test]
fn stash_can_be_created_applied_popped_and_dropped() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "a\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    std::fs::write(repo.join("file.txt"), "b\n").unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Initial commit").is_some()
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
    harness.type_text("Stashes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Stashes").is_some()
        }),
        "Stashes action should be listed"
    );
    harness.click(Role::Button, "Go to: Stashes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Stash Changes…").is_some()
        }),
        "stash section should offer stashing"
    );
    harness.click(Role::Button, "Stash Changes…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Stash Changes").is_some()
        }),
        "stash dialog should open"
    );
    harness.click(Role::TextInput, "Message");
    harness.type_text("wip");
    harness.frame();
    harness.click(Role::Button, "Stash");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Button).iter().any(|button| {
                button
                    .name()
                    .is_some_and(|name| name.starts_with("stash@{0}") && name.contains("wip"))
            })
        }),
        "stash should appear in the sidebar"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("file.txt")).unwrap(),
        "a\n"
    );

    let stash_center = harness
        .all(Role::Button)
        .into_iter()
        .find(|button| {
            button
                .name()
                .is_some_and(|name| name.starts_with("stash@{0}"))
        })
        .unwrap()
        .center();
    harness.secondary_click_at(stash_center);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Apply").is_some()
        }),
        "stash context menu should offer apply"
    );
    harness.click(Role::MenuItem, "Apply");
    harness.click(Role::Button, "Apply");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Stash applied"))
        }),
        "apply should report completion"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("file.txt")).unwrap(),
        "b\n"
    );
    run_git(&repo, &["checkout", "--", "file.txt"]);

    let stash_center = harness
        .all(Role::Button)
        .into_iter()
        .find(|button| {
            button
                .name()
                .is_some_and(|name| name.starts_with("stash@{0}"))
        })
        .unwrap()
        .center();
    harness.secondary_click_at(stash_center);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Pop").is_some()
        }),
        "stash context menu should offer pop"
    );
    harness.click(Role::MenuItem, "Pop");
    harness.click(Role::Button, "Pop");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Stash popped"))
                && !h.all(Role::Button).iter().any(|button| {
                    button
                        .name()
                        .is_some_and(|name| name.starts_with("stash@{0}"))
                })
        }),
        "pop should apply and remove the stash"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("file.txt")).unwrap(),
        "b\n"
    );

    std::fs::write(repo.join("file.txt"), "c\n").unwrap();
    harness.click(Role::Button, "Stash Changes…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Stash Changes").is_some()
        }),
        "stash dialog should reopen"
    );
    harness.click(Role::Button, "Stash");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Button).iter().any(|button| {
                button
                    .name()
                    .is_some_and(|name| name.starts_with("stash@{0}"))
            })
        }),
        "second stash should appear"
    );
    let stash_center = harness
        .all(Role::Button)
        .into_iter()
        .find(|button| {
            button
                .name()
                .is_some_and(|name| name.starts_with("stash@{0}"))
        })
        .unwrap()
        .center();
    harness.secondary_click_at(stash_center);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Drop Stash").is_some()
        }),
        "stash context menu should offer drop"
    );
    harness.click(Role::MenuItem, "Drop Stash");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Drop stash?").is_some()
        }),
        "drop stash should confirm"
    );
    harness.click(Role::Button, "Drop");
    assert!(
        wait_until(&mut harness, |h| {
            !h.all(Role::Button).iter().any(|button| {
                button
                    .name()
                    .is_some_and(|name| name.starts_with("stash@{0}"))
            })
        }),
        "confirmed drop should remove the stash"
    );
}

#[test]
fn drop_does_not_remove_a_renumbered_stash() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("review");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("note"), "base").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("note"), "one").unwrap();
    run_git(&repo, &["stash", "push", "-m", "first"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Base")
        .is_some()));
    h.shortcut(Shortcut::command('p'));
    h.type_text("Stashes");
    h.click(Role::Button, "Go to: Stashes");
    let center = h
        .all(Role::Button)
        .iter()
        .find(|b| b.name().is_some_and(|name| name.starts_with("stash@{0}")))
        .unwrap()
        .center();
    h.secondary_click_at(center);
    h.click(Role::MenuItem, "Drop Stash");
    assert!(has_label(&mut h, "first"));
    std::fs::write(repo.join("note"), "two").unwrap();
    run_git(&repo, &["stash", "push", "-m", "second"]);
    let before = git_stdout(&repo, &["stash", "list", "--format=%H"]);
    h.click(Role::Button, "Drop");
    assert!(wait_until(&mut h, |h| has_label(h, "Stash list changed")));
    assert_eq!(git_stdout(&repo, &["stash", "list", "--format=%H"]), before);
}

#[test]
fn p1_stashes_must_be_confirmed_before_clearing() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Target", "Topic");
    for body in ["one", "two"] {
        std::fs::write(repo.join("base.txt"), body).unwrap();
        run_git(&repo, &["stash", "push", "-m", body]);
    }
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Target")
        .is_some()));
    h.click(Role::Button, "Stashes");
    h.click(Role::Button, "Clear stashes…");
    h.click(Role::Button, "Cancel");
    assert_eq!(git_stdout(&repo, &["stash", "list"]).lines().count(), 2);
    h.click(Role::Button, "Clear stashes…");
    h.click(Role::Button, "Clear all stashes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Clear stashes…")
        .is_none()));
    assert!(git_stdout(&repo, &["stash", "list"]).is_empty());
}

#[test]
fn untracked_only_stash_requires_opt_in_and_previews_saved_content() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    for (width, height, theme, lang, stashes, create, include, submit, source, expand) in [
        (
            900,
            600,
            gitrill_ui::dark(),
            "zh-CN",
            "贮藏",
            "贮藏变更…",
            "包含未跟踪文件",
            "贮藏",
            "未跟踪",
            "展开文件",
        ),
        (
            1280,
            800,
            gitrill_ui::light(),
            "en-US",
            "Stashes",
            "Stash Changes…",
            "Include untracked files",
            "Stash",
            "Untracked",
            "Expand file",
        ),
    ] {
        cpui::i18n::set_language(lang);
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        init_repo_with_history(&repo, "Target", "Other");
        std::fs::write(repo.join("new.txt"), "saved message\n").unwrap();
        let mut h = Harness::with(
            cpui_test::Setup::new().size(width, height).theme(theme),
            GitRillApp::for_test_open(repo.clone()),
        );
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Target")
            .is_some()));
        h.click(Role::Button, stashes);
        h.click(Role::Button, create);
        assert!(h.get(Role::Button, submit).node.is_disabled());
        assert!(has_label(&mut h, source));
        assert!(git_stdout(&repo, &["stash", "list"]).is_empty());
        h.click(Role::Switch, include);
        h.frame();
        assert!(!h.get(Role::Button, submit).node.is_disabled());
        h.click(Role::Button, submit);
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "U new.txt")
            .is_some()
            && has_label(h, "saved message")));
        assert!(h.find(Role::Label, source).is_some());
        assert!(!repo.join("new.txt").exists());
        assert_eq!(
            git_stdout(&repo, &["show", "stash@{0}^3:new.txt"]).trim(),
            "saved message"
        );
        h.click(Role::Button, expand);
        assert!(wait_until(&mut h, |h| h
            .find(Role::Dialog, "new.txt")
            .is_some()
            && has_label(h, "saved message")));
        h.key(cpui::Key::Escape);
        h.click(Role::Button, create);
        assert!(h.get(Role::Button, submit).node.is_disabled());
        h.click(Role::Switch, include);
        h.frame();
        assert!(h.get(Role::Button, submit).node.is_disabled());
    }
}

#[test]
fn mixed_stash_previews_tracked_and_untracked_files_separately() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Target", "Topic");
    std::fs::write(repo.join("base.txt"), "tracked message\n").unwrap();
    std::fs::write(repo.join("new.txt"), "saved message\n").unwrap();
    std::fs::write(repo.join("payload.bin"), [0, 255, 0]).unwrap();
    run_git(&repo, &["stash", "push", "-u"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Target")
        .is_some()));
    h.click(Role::Button, "Stashes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "M base.txt")
        .is_some()
        && has_label(h, "tracked message")));
    h.click(Role::Button, "U new.txt");
    assert!(wait_until(&mut h, |h| has_label(h, "saved message")));
    h.click(Role::Button, "U payload.bin");
    assert!(wait_until(&mut h, |h| h
        .find(Role::RadioButton, "New")
        .is_some()
        || has_label(h, "New")));
}

#[test]
fn missing_stash_tree_reports_incomplete_preview_and_allows_retry() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Target", "Topic");
    std::fs::write(repo.join("new.txt"), "saved message\n").unwrap();
    run_git(&repo, &["stash", "push", "-u"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Target")
        .is_some()));
    // Temporarily hide only the third parent's tree in this disposable repo.
    let tree = git_stdout(&repo, &["rev-parse", "stash@{0}^3^{tree}"]);
    let (prefix, object) = tree.trim().split_at(2);
    let path = repo.join(".git/objects").join(prefix).join(object);
    let saved = dir.path().join("hidden-tree");
    std::fs::rename(&path, &saved).unwrap();
    h.click(Role::Button, "Stashes");
    assert!(wait_until(&mut h, |h| has_label(
        h,
        "Incomplete stash preview"
    )));
    assert!(!has_label(&mut h, "No differences"));
    std::fs::rename(saved, path).unwrap();
    h.click(Role::Button, "Retry");
    assert!(wait_until(&mut h, |h| has_label(h, "saved message")));
}
