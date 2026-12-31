use super::*;

#[test]
fn commit_menu_creates_branch_and_tag_at_commit() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "one\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    let base_sha = git_stdout(&repo, &["rev-parse", "HEAD"]);
    std::fs::write(repo.join("file.txt"), "two\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Second"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Base").is_some()
                && h.find(Role::Button, "Second").is_some()
        }),
        "repository history should load"
    );
    let base = harness.get(Role::Button, "Base").center();
    harness.secondary_click_at(base);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Copy Abbreviated SHA").is_some()
                && h.find(Role::MenuItem, "Checkout Commit").is_some()
                && h.find(Role::MenuItem, "Create Branch at Commit…").is_some()
                && h.find(Role::MenuItem, "Create Tag at Commit…").is_some()
        }),
        "commit menu should offer the expanded actions"
    );
    harness.click(Role::MenuItem, "Create Branch at Commit…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Create Branch").is_some()
        }),
        "create branch dialog should open"
    );
    harness.click(Role::TextInput, "Name");
    harness.type_text("from-commit");
    harness.frame();
    harness.click(Role::Button, "Create");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Branch created and checked out"))
        }),
        "branch creation should complete"
    );
    assert_eq!(git_stdout(&repo, &["rev-parse", "from-commit"]), base_sha);

    let base = harness.get(Role::Button, "Base").center();
    harness.secondary_click_at(base);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Create Tag at Commit…").is_some()
        }),
        "commit menu should reopen"
    );
    harness.click(Role::MenuItem, "Create Tag at Commit…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Create Tag").is_some()
        }),
        "create tag dialog should open"
    );
    harness.click(Role::TextInput, "Name");
    harness.type_text("v-from-commit");
    harness.frame();
    harness.click(Role::Button, "Create");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Tag created"))
        }),
        "tag creation should complete"
    );
    assert_eq!(git_stdout(&repo, &["rev-parse", "v-from-commit"]), base_sha);
}

#[test]
fn renames_branch_and_checks_out_remote_branch_via_sidebar() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "a\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    run_git(&repo, &["branch", "feature"]);
    let head = git_stdout(&repo, &["rev-parse", "HEAD"]);
    run_git(&repo, &["remote", "add", "origin", "."]);
    run_git(
        &repo,
        &[
            "update-ref",
            "refs/remotes/origin/remote-feature",
            head.trim(),
        ],
    );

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
    harness.type_text("Branches");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Branches").is_some()
        }),
        "Branches action should be listed"
    );
    harness.click(Role::Button, "Go to: Branches");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "○ feature").is_some()
                && h.find(Role::Button, "○ origin/remote-feature").is_some()
        }),
        "local and remote branches should be listed"
    );

    let feature = harness.get(Role::Button, "○ feature").center();
    harness.secondary_click_at(feature);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Rename Branch…").is_some()
        }),
        "branch menu should offer rename"
    );
    harness.click(Role::MenuItem, "Rename Branch…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Rename Branch").is_some()
        }),
        "rename dialog should open"
    );
    harness.click(Role::TextInput, "New Name");
    harness.type_text("renamed");
    harness.frame();
    harness.click(Role::Button, "Rename");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "○ renamed").is_some()
                && h.find(Role::Button, "○ feature").is_none()
        }),
        "branch should be renamed"
    );
    assert!(git_stdout(&repo, &["branch"]).contains("renamed"));

    let remote_branch = harness
        .get(Role::Button, "○ origin/remote-feature")
        .center();
    harness.secondary_click_at(remote_branch);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Checkout").is_some()
        }),
        "remote branch menu should offer checkout"
    );
    harness.click(Role::MenuItem, "Checkout");
    assert!(harness.find(Role::Dialog, "Switch branch").is_some());
    harness.click(Role::Button, "Switch branch");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "● remote-feature").is_some()
        }),
        "remote branch checkout should create a local tracking branch"
    );
    assert_eq!(
        git_stdout(&repo, &["branch", "--show-current"]).trim(),
        "remote-feature"
    );

    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("Remotes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Remotes").is_some()
        }),
        "Remotes action should be listed"
    );
    harness.click(Role::Button, "Go to: Remotes");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Button).iter().any(|button| {
                button
                    .name()
                    .is_some_and(|name| name.starts_with("origin ("))
            })
        }),
        "remote should be listed"
    );
    let remote = harness
        .all(Role::Button)
        .into_iter()
        .find(|button| {
            button
                .name()
                .is_some_and(|name| name.starts_with("origin ("))
        })
        .unwrap()
        .center();
    harness.secondary_click_at(remote);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Push (Force with Lease)").is_some()
        }),
        "remote menu should offer force-with-lease push"
    );
}

#[test]
fn branches_and_tags_can_be_managed_from_sidebar() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "a\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    run_git(&repo, &["branch", "feature"]);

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
    harness.type_text("Branches");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Branches").is_some()
        }),
        "Branches action should be listed"
    );
    harness.click(Role::Button, "Go to: Branches");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "○ feature").is_some()
                && h.find(Role::Button, "● main").is_some()
                && h.find(Role::Button, "New Branch…").is_some()
        }),
        "branches should be listed"
    );

    let feature = harness.get(Role::Button, "○ feature").center();
    harness.secondary_click_at(feature);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Checkout").is_some()
        }),
        "branch context menu should offer checkout"
    );
    harness.click(Role::MenuItem, "Checkout");
    assert!(harness.find(Role::Dialog, "Switch branch").is_some());
    harness.click(Role::Button, "Switch branch");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "● feature").is_some()
        }),
        "checkout should switch the current branch"
    );

    harness.click(Role::Button, "New Branch…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Create Branch").is_some()
        }),
        "create branch dialog should open"
    );
    harness.click(Role::TextInput, "Name");
    harness.type_text("topic");
    harness.frame();
    harness.click(Role::Button, "Create");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "● topic").is_some()
        }),
        "new branch should be created and checked out"
    );
    assert_eq!(
        git_stdout(&repo, &["branch", "--show-current"]).trim(),
        "topic"
    );

    let feature = harness.get(Role::Button, "○ feature").center();
    harness.secondary_click_at(feature);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Delete Branch").is_some()
        }),
        "branch context menu should offer delete"
    );
    harness.click(Role::MenuItem, "Delete Branch");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Delete branch?").is_some()
        }),
        "delete branch should ask for confirmation"
    );
    harness.click(Role::Button, "Delete");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "○ feature").is_none()
        }),
        "confirmed deletion should remove the branch"
    );

    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("Tags");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Tags").is_some()
        }),
        "Tags action should be listed"
    );
    harness.click(Role::Button, "Go to: Tags");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "New Tag…").is_some()
        }),
        "tags section should offer tag creation"
    );
    harness.click(Role::Button, "New Tag…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Create Tag").is_some()
        }),
        "create tag dialog should open"
    );
    harness.click(Role::TextInput, "Name");
    harness.type_text("v1");
    harness.frame();
    harness.click(Role::Button, "Create");
    assert!(
        wait_until(&mut harness, |h| { h.find(Role::Button, "v1").is_some() }),
        "new tag should appear in the sidebar"
    );
    assert!(git_stdout(&repo, &["tag"]).contains("v1"));

    let tag = harness.get(Role::Button, "v1").center();
    harness.secondary_click_at(tag);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Delete Tag").is_some()
        }),
        "tag context menu should offer delete"
    );
    harness.click(Role::MenuItem, "Delete Tag");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Delete tag?").is_some()
        }),
        "delete tag should ask for confirmation"
    );
    harness.click(Role::Button, "Delete");
    assert!(
        wait_until(&mut harness, |h| { h.find(Role::Button, "v1").is_none() }),
        "confirmed deletion should remove the tag"
    );
}

#[test]
fn browse_pin_and_filter_branch_folders() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tree");
    init_repo_with_history(&path, "Main work", "Topic work");
    run_git(&path, &["branch", "-m", "feature", "feat/topic"]);
    run_git(&path, &["tag", "v1"]);
    let mut h = Harness::new(GitRillApp::for_test_open(path));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "○ feat/topic")
        .is_some()));
    assert!(h.find(Role::Button, "v1").is_none());
    h.click(Role::Button, "Tags");
    h.frame();
    assert!(h.find(Role::Button, "v1").is_some());
    h.click(Role::Button, "feat");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "○ feat/topic")
        .is_none()));
    h.click(Role::TextInput, "Filter branches or tags");
    h.type_text("topic");
    h.frame();
    assert!(h.find(Role::Button, "○ feat/topic").is_some());
    h.type_text("missing");
    h.frame();
    assert!(has_label(&mut h, "No matching references"));
    assert_inline_buttons(
        &mut h,
        "Filter branches or tags",
        &["Clear reference filter"],
    );
    h.click(Role::Button, "Clear reference filter");
    h.frame();
    assert!(h.find(Role::Button, "○ feat/topic").is_none());
    h.click(Role::Button, "feat");
    h.frame();
    h.secondary_click_at(h.get(Role::Button, "○ feat/topic").center());
    h.click(Role::MenuItem, "Pin Branch");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Pinned")
        .is_some()));
    h.click(Role::Button, "Pinned");
    h.frame();
    h.click(Role::TextInput, "Filter branches or tags");
    h.type_text("topic");
    h.frame();
    assert!(h.find(Role::Button, "v1").is_none());
    assert!(h.find(Role::Button, "○ feat/topic").is_some());
    h.click(Role::Button, "○ feat/topic");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main work")
        .is_none()));
    h.click(Role::Button, "Go to HEAD");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "A main.txt")
        .is_some()));
}

#[test]
fn delete_branch_rechecks_the_tip_before_removing_it() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("review");
    init_repo_with_history(&repo, "Local", "Feature");
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "○ feature")
        .is_some()));
    let center = h.get(Role::Button, "○ feature").center();
    h.secondary_click_at(center);
    h.click(Role::MenuItem, "Delete Branch");
    assert!(h.find(Role::Dialog, "Delete branch?").is_some());
    run_git(&repo, &["branch", "-f", "feature", "HEAD"]);
    h.click(Role::Button, "Delete");
    assert!(wait_until(&mut h, |h| has_label(h, "Target changed")));
    assert_eq!(
        git_stdout(&repo, &["rev-parse", "feature"]),
        git_stdout(&repo, &["rev-parse", "HEAD"])
    );
}

#[test]
fn switch_dialog_can_change_target_before_confirmation() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let d = tempfile::tempdir().unwrap();
    let repo = d.path().join("repo");
    init_repo_with_history(&repo, "Main", "Other");
    run_git(&repo, &["branch", "alternative"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main")
        .is_some()));
    h.click(Role::Button, "main");
    h.click(Role::MenuItem, "feature");
    h.frame();
    let chooser = h.all(Role::ComboBox)[0].center();
    h.click_at(chooser);
    h.click(Role::ListBoxOption, "alternative");
    assert_eq!(
        git_stdout(&repo, &["branch", "--show-current"]).trim(),
        "main"
    );
    h.click(Role::Button, "Switch branch");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "● alternative")
        .is_some()));
}

#[test]
fn checkout_tag_dialog_does_not_overwrite_a_file_after_tag_removal() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let file = repo.join("release");
    std::fs::write(&file, "base").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    run_git(&repo, &["tag", "release"]);
    std::fs::write(&file, "keep").unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Initial commit")
        .is_some()));
    h.shortcut(Shortcut::command('p'));
    h.type_text("Tags");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Go to: Tags")
        .is_some()));
    h.click(Role::Button, "Go to: Tags");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "release")
        .is_some()));
    let tag = h.get(Role::Button, "release").center();
    h.secondary_click_at(tag);
    h.click(Role::MenuItem, "Checkout Tag");
    assert!(h.find(Role::Dialog, "Checkout Commit").is_some());
    run_git(&repo, &["tag", "-d", "release"]);
    h.click(Role::Button, "Checkout Commit");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "release")
        .is_none()));
    assert_eq!(std::fs::read(file).unwrap(), b"keep");
    assert_eq!(
        git_stdout(&repo, &["branch", "--show-current"]).trim(),
        "main"
    );
}

#[test]
fn ordinary_commit_replay_can_be_cancelled_without_writing() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main", "Side");
    let before = git_stdout(&repo, &["rev-parse", "HEAD"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main")
        .is_some()
        && h.find(Role::Button, "Side").is_some()));
    for (row, action) in [("Side", "Cherry-pick Commit"), ("Main", "Revert Commit")] {
        h.secondary_click_at(h.get(Role::Button, row).center());
        assert!(wait_until(&mut h, |h| h
            .find(Role::MenuItem, action)
            .is_some_and(|item| !item.node.is_disabled())));
        h.click(Role::MenuItem, action);
        assert!(wait_until(&mut h, |h| h
            .find(Role::Dialog, action)
            .is_some()
            && has_label(h, row)));
        h.click(Role::Button, "Cancel");
        assert!(wait_until(&mut h, |h| h
            .find(Role::Dialog, action)
            .is_none()));
        assert_eq!(git_stdout(&repo, &["rev-parse", "HEAD"]), before);
        assert!(git_stdout(&repo, &["status", "--porcelain"]).is_empty());
    }
}

#[test]
fn reset_keeps_its_hit_target_while_replay_actions_become_available() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main", "Side");
    let before = git_stdout(&repo, &["rev-parse", "HEAD"]);
    for (w, h, theme) in [
        (900, 600, gitrill_ui::dark()),
        (1280, 800, gitrill_ui::light()),
    ] {
        let mut h = Harness::with(
            cpui_test::Setup::new().size(w, h).theme(theme),
            GitRillApp::for_test_open(repo.clone()),
        );
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Side")
            .is_some()));
        h.click(Role::Button, "Side");
        h.secondary_click_at(h.get(Role::Button, "Side").center());
        let at = h.get(Role::MenuItem, "Reset to Commit…").center();
        h.press_at(at);
        assert!(wait_until(&mut h, |h| h
            .find(Role::MenuItem, "Revert Commit")
            .is_some_and(|item| !item.node.is_disabled())));
        assert_eq!(h.get(Role::MenuItem, "Reset to Commit…").center(), at);
        h.release();
        assert!(wait_until(&mut h, |h| h
            .find(Role::Dialog, "Reset Branch")
            .is_some()));
        h.key(cpui::Key::Escape);
        assert_eq!(git_stdout(&repo, &["rev-parse", "HEAD"]), before);
    }
}
