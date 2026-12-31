use super::*;

#[test]
fn gitflow_dialog_initializes_starts_and_finishes_feature() {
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
    let open_gitflow = |harness: &mut Harness<GitRillApp>| {
        harness.shortcut(Shortcut::command('p'));
        assert!(
            wait_until(harness, |h| {
                h.find(Role::Dialog, "Command palette").is_some()
            }),
            "command palette should open"
        );
        harness.type_text("GitFlow");
        assert!(
            wait_until(harness, |h| {
                h.find(Role::Button, "GitFlow…").is_some()
            }),
            "GitFlow action should be listed"
        );
        harness.click(Role::Button, "GitFlow…");
        assert!(
            wait_until(harness, |h| { h.find(Role::Dialog, "GitFlow").is_some() }),
            "GitFlow dialog should open"
        );
    };
    open_gitflow(&mut harness);
    harness.click(Role::RadioButton, "Initialize");
    harness.click(Role::Button, "Initialize GitFlow");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("GitFlow initialized"))
        }),
        "GitFlow initialization should complete"
    );
    assert!(git_stdout(&repo, &["branch", "--list", "develop"]).contains("develop"));

    open_gitflow(&mut harness);
    harness.click(Role::TextInput, "Branch Name");
    harness.type_text("auth");
    harness.frame();
    harness.click(Role::Button, "Start Feature");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("GitFlow branch started"))
        }),
        "feature start should complete"
    );
    assert_eq!(
        git_stdout(&repo, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "feature/auth"
    );
    std::fs::write(repo.join("auth.txt"), "auth\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Add auth"]);

    open_gitflow(&mut harness);
    harness.click(Role::TextInput, "Branch Name");
    harness.type_text("auth");
    harness.frame();
    harness.click(Role::RadioButton, "Finish");
    harness.click(Role::Button, "Finish Feature");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("GitFlow branch finished"))
        }),
        "feature finish should complete"
    );
    assert_eq!(
        git_stdout(&repo, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "develop"
    );
    assert!(
        git_stdout(&repo, &["branch", "--list", "feature/auth"])
            .trim()
            .is_empty()
    );
    assert!(repo.join("auth.txt").exists());
}

#[test]
fn lfs_dialog_tracks_and_removes_patterns() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "base\n").unwrap();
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
    harness.type_text("Git LFS");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Git LFS…").is_some()
        }),
        "LFS action should be listed"
    );
    harness.click(Role::Button, "Git LFS…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Git LFS").is_some()
                && h.find(Role::Button, "Track Pattern").is_some()
        }),
        "LFS dialog should open"
    );
    harness.click(Role::TextInput, "Pattern");
    harness.type_text("*.psd");
    harness.frame();
    harness.click(Role::Button, "Track Pattern");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("LFS pattern tracked"))
        }),
        "tracking LFS pattern should complete"
    );
    assert!(
        std::fs::read_to_string(repo.join(".gitattributes"))
            .unwrap()
            .contains("*.psd filter=lfs")
    );

    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should reopen"
    );
    harness.type_text("Git LFS");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Git LFS…").is_some()
        }),
        "LFS action should be listed again"
    );
    harness.click(Role::Button, "Git LFS…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Git LFS").is_some()
                && h.find(Role::Button, "Remove *.psd").is_some()
        }),
        "LFS dialog should list the tracked pattern"
    );
    harness.click(Role::Button, "Remove *.psd");
    harness.click(Role::Button, "Confirm");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("LFS pattern removed"))
        }),
        "removing LFS pattern should complete"
    );
    assert!(
        !std::fs::read_to_string(repo.join(".gitattributes"))
            .unwrap_or_default()
            .contains("*.psd")
    );
}

#[test]
fn bisect_dialog_starts_and_resets() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    for index in 0..3 {
        std::fs::write(repo.join("file.txt"), format!("{index}\n")).unwrap();
        run_git(&repo, &["add", "."]);
        run_git(&repo, &["commit", "-m", &format!("Commit {index}")]);
    }

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Commit 2").is_some()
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
    harness.type_text("Git Bisect");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Git Bisect…").is_some()
        }),
        "bisect action should be listed"
    );
    harness.click(Role::Button, "Git Bisect…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Git Bisect").is_some()
                && h.find(Role::Button, "Start Bisect").is_some()
        }),
        "bisect dialog should show start"
    );
    harness.click(Role::Button, "Start Bisect");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Bisect started"))
        }),
        "bisect start should complete"
    );
    assert!(repo.join(".git/BISECT_START").exists());

    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should reopen"
    );
    harness.type_text("Git Bisect");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Git Bisect…").is_some()
        }),
        "bisect action should be listed again"
    );
    harness.click(Role::Button, "Git Bisect…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Git Bisect").is_some()
                && h.find(Role::Button, "Reset Bisect").is_some()
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("Bisect in progress"))
        }),
        "bisect dialog should show active state"
    );
    harness.click(Role::Button, "Reset Bisect");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Bisect reset"))
        }),
        "bisect reset should complete"
    );
    assert!(!repo.join(".git/BISECT_START").exists());
}

#[test]
fn statistics_dialog_shows_counts_and_contributors() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "First"]);
    std::fs::write(repo.join("b.txt"), "b\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Second"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Second").is_some()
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
    harness.type_text("Repository Statistics");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Repository Statistics…").is_some()
        }),
        "statistics action should be listed"
    );
    harness.click(Role::Button, "Repository Statistics…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Repository Statistics").is_some()
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("Commits: 2"))
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("Tracked files: 2"))
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("Test User"))
        }),
        "statistics dialog should show counts and contributors"
    );
}

#[test]
fn maintenance_dialog_cleans_untracked_and_restores_assume_unchanged() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("tracked.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("tracked.txt"), "changed\n").unwrap();
    std::fs::write(repo.join("scratch.txt"), "scratch\n").unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Local Changes").is_some()
        }),
        "repository should load"
    );
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "M tracked.txt").is_some()
        }),
        "modified file should be listed"
    );
    let tracked = harness.get(Role::Button, "M tracked.txt").center();
    harness.secondary_click_at(tracked);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Assume Unchanged").is_some()
        }),
        "change menu should offer assume unchanged"
    );
    harness.click(Role::MenuItem, "Assume Unchanged");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("File set to assume unchanged"))
        }),
        "assume unchanged should complete"
    );
    assert!(
        git_stdout(&repo, &["ls-files", "-v"])
            .lines()
            .any(|line| line.starts_with("h tracked.txt"))
    );

    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("Repository Maintenance");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Repository Maintenance…").is_some()
        }),
        "maintenance action should be listed"
    );
    harness.click(Role::Button, "Repository Maintenance…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Repository Maintenance").is_some()
                && h.find(Role::Button, "Clean selected files").is_some()
                && h.find(Role::Button, "Clear flag tracked.txt").is_some()
                && h.find(Role::CheckBox, "scratch.txt").is_some()
        }),
        "maintenance dialog should preview untracked and assumed-unchanged files"
    );
    harness.click(Role::CheckBox, "scratch.txt");
    harness.click(Role::Button, "Clean selected files");
    harness.click(Role::Button, "Confirm");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Untracked files cleaned"))
        }),
        "cleaning untracked files should complete"
    );
    assert!(!repo.join("scratch.txt").exists());

    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should reopen"
    );
    harness.type_text("Repository Maintenance");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Repository Maintenance…").is_some()
        }),
        "maintenance action should be listed again"
    );
    harness.click(Role::Button, "Repository Maintenance…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Repository Maintenance").is_some()
                && h.find(Role::Button, "Clear flag tracked.txt").is_some()
        }),
        "maintenance dialog should list the assumed-unchanged file"
    );
    harness.click(Role::Button, "Clear flag tracked.txt");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("File no longer assumed unchanged"))
        }),
        "restoring assume-unchanged should complete"
    );
    assert!(
        git_stdout(&repo, &["ls-files", "-v"])
            .lines()
            .all(|line| !line.starts_with('h'))
    );
    assert!(git_stdout(&repo, &["status", "--short"]).contains("tracked.txt"));

    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should reopen for GC"
    );
    harness.type_text("Run Git GC");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Run Git GC").is_some()
        }),
        "GC action should be listed"
    );
    harness.click(Role::Button, "Run Git GC");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Git GC complete"))
        }),
        "GC should complete"
    );
}

#[test]
fn history_dates_and_gitflow_fields_fit_in_each_language() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("tools");
    init_repo_with_history(&repo, "Main", "Feature");
    for (lang, filter, since, until, name, cancel) in [
        (
            "en-US",
            "Filter…",
            "Since",
            "Until",
            "Branch Name",
            "Cancel",
        ),
        ("zh-CN", "筛选…", "起始时间", "结束时间", "分支名称", "取消"),
        ("zh-TW", "篩選…", "起始時間", "結束時間", "分支名稱", "取消"),
    ] {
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
                GitRillApp::for_test_open(repo.clone()),
            );
            assert!(wait_until(&mut h, |h| h
                .find(Role::Button, filter)
                .is_some()));
            h.click(Role::Button, filter);
            let first = h.get(Role::TextInput, since).rect();
            let last = h.get(Role::TextInput, until).rect();
            assert_eq!(first.y, last.y);
            assert!(first.w >= 110. && last.w >= 110. && first.x + first.w < last.x);
            let footer = h.get(Role::Button, cancel).rect();
            assert!(footer.y + footer.h < height as f32);
            assert!(h.all(Role::TextInput).iter().all(|input| {
                let r = input.rect();
                r.y > 0. && r.y + r.h < footer.y
            }));
            h.click(Role::Button, cancel);
            h.shortcut(Shortcut::command('p'));
            h.type_text("GitFlow");
            assert!(wait_until(&mut h, |h| h
                .find(Role::Button, "GitFlow…")
                .is_some()));
            h.click(Role::Button, "GitFlow…");
            let kind = h.only(Role::ComboBox).rect();
            let branch = h.get(Role::TextInput, name).rect();
            let footer = h.get(Role::Button, cancel).rect();
            assert_eq!(kind.y, branch.y);
            assert!(kind.x + kind.w < branch.x);
            assert!((14.0..=36.0).contains(&(footer.y - branch.y - branch.h)));
            h.click(Role::Button, cancel);
        }
    }
}
