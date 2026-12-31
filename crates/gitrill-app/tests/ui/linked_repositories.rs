use super::*;

#[test]
fn submodules_can_be_deinitialized_and_initialized() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("child");
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&child);
    std::fs::write(child.join("lib.txt"), "child\n").unwrap();
    run_git(&child, &["add", "."]);
    run_git(&child, &["commit", "-m", "Child initial"]);
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "parent\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Parent initial"]);
    for path in ["libs/child", "libs/sibling"] {
        run_git(
            &repo,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                child.to_str().unwrap(),
                path,
            ],
        );
    }
    run_git(&repo, &["commit", "-m", "Add submodule"]);
    run_git(&repo, &["submodule", "deinit", "--", "libs/sibling"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Add submodule").is_some()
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
    harness.type_text("Submodules");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Submodules").is_some()
        }),
        "Submodules action should be listed"
    );
    harness.click(Role::Button, "Go to: Submodules");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "libs/child (Clean)").is_some()
                && h.find(Role::Button, "Add Submodule…").is_some()
        }),
        "submodule should be listed"
    );

    harness.click(Role::Button, "Add Submodule…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Add Submodule").is_some()
        }),
        "add submodule dialog should open"
    );
    harness.click(Role::Button, "Cancel");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Add Submodule").is_none()
        }),
        "cancel should close add submodule dialog"
    );

    let submodule = harness.get(Role::Button, "libs/child (Clean)").center();
    harness.secondary_click_at(submodule);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Update Submodule").is_some()
                && h.find(Role::MenuItem, "Update Submodules Recursively")
                    .is_some()
                && h.find(Role::MenuItem, "Sync Submodule URL").is_some()
                && h.find(Role::MenuItem, "Initialize Submodule").is_some()
                && h.find(Role::MenuItem, "Deinitialize Submodule").is_some()
                && h.find(Role::MenuItem, "Copy URL").is_some()
        }),
        "submodule menu should be shown"
    );
    harness.click(Role::MenuItem, "Deinitialize Submodule");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Deinitialize submodule?").is_some()
        }),
        "deinit should ask for confirmation"
    );
    harness.click(Role::Button, "Deinitialize");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "libs/child (Not initialized)")
                .is_some()
        }),
        "confirmed deinit should mark the submodule uninitialized"
    );

    let submodule = harness
        .get(Role::Button, "libs/child (Not initialized)")
        .center();
    harness.secondary_click_at(submodule);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Initialize Submodule").is_some()
        }),
        "submodule menu should reopen"
    );
    harness.click(Role::MenuItem, "Initialize Submodule");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Submodule initialized"))
        }),
        "initialize should complete"
    );
    let registered = git_stdout(
        &repo,
        &[
            "config",
            "--local",
            "--name-only",
            "--get-regexp",
            "^submodule.*url$",
        ],
    );
    assert_eq!(registered.trim(), "submodule.libs/child.url");

    let submodule = harness
        .get(Role::Button, "libs/child (Not initialized)")
        .center();
    harness.secondary_click_at(submodule);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Sync Submodule URL").is_some()
        }),
        "submodule menu should offer sync"
    );
    harness.click(Role::MenuItem, "Sync Submodule URL");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Submodule URL synced"))
        }),
        "sync should complete"
    );

    let submodule = harness
        .get(Role::Button, "libs/child (Not initialized)")
        .center();
    harness.secondary_click_at(submodule);
    harness.click(Role::MenuItem, "Update Submodules Recursively");
    assert!(wait_until(&mut harness, |h| {
        h.find(Role::Button, "libs/child (Clean)").is_some()
    }));
    assert!(!repo.join("libs/sibling/lib.txt").exists());
    let file = repo.join("libs/child/lib.txt");
    std::fs::write(&file, "local edit\n").unwrap();
    assert!(wait_until(&mut harness, |h| {
        h.find(Role::Button, "libs/child (Modified)").is_some()
    }));
    let submodule = harness.get(Role::Button, "libs/child (Modified)").center();
    harness.secondary_click_at(submodule);
    harness.click(Role::MenuItem, "Deinitialize Submodule");
    harness.click(Role::Button, "Deinitialize");
    assert!(wait_until(&mut harness, |h| {
        h.all(Role::Label).iter().any(|label| {
            label
                .name()
                .is_some_and(|s| s.contains("Cannot deinitialize"))
        })
    }));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "local edit\n");
}

#[test]
fn worktrees_can_be_added_locked_unlocked_and_removed() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "a\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    let linked = dir.path().join("wt");

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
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
    harness.type_text("Worktrees");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Worktrees").is_some()
        }),
        "Worktrees action should be listed"
    );
    harness.click(Role::Button, "Go to: Worktrees");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Add Worktree…").is_some()
        }),
        "worktrees section should offer adding"
    );
    harness.click(Role::Button, "Add Worktree…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Add Worktree").is_some()
        }),
        "worktree dialog should open"
    );
    harness.click(Role::TextInput, "Path");
    harness.type_text(linked.to_str().unwrap());
    harness.click(Role::TextInput, "Branch");
    harness.type_text("linked-branch");
    assert!(wait_until(&mut harness, |h| !h
        .get(Role::Button, "Add")
        .node
        .is_disabled()));
    harness.click(Role::Button, "Add");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "wt linked-branch").is_some()
        }),
        "new worktree should appear in the sidebar"
    );
    assert!(linked.exists());

    let worktree = harness.get(Role::Button, "wt linked-branch").center();
    harness.secondary_click_at(worktree);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Lock Worktree").is_some()
        }),
        "worktree menu should offer lock"
    );
    harness.click(Role::MenuItem, "Lock Worktree");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Worktree locked"))
        }),
        "locking should report completion"
    );

    let worktree = harness.get(Role::Button, "wt linked-branch").center();
    harness.secondary_click_at(worktree);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Unlock Worktree").is_some()
        }),
        "locked worktree menu should offer unlock"
    );
    harness.click(Role::MenuItem, "Unlock Worktree");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Worktree unlocked"))
        }),
        "unlocking should report completion"
    );

    let worktree = harness.get(Role::Button, "wt linked-branch").center();
    harness.secondary_click_at(worktree);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Remove Worktree").is_some()
        }),
        "worktree menu should offer remove"
    );
    harness.click(Role::MenuItem, "Remove Worktree");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Remove worktree?").is_some()
        }),
        "remove worktree should confirm"
    );
    harness.click(Role::Button, "Remove");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "wt linked-branch").is_none()
        }),
        "confirmed removal should remove the worktree"
    );
    assert!(!linked.exists());
}
