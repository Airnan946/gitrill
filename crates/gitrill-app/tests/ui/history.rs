use super::*;

#[test]
fn opens_repository_and_shows_history() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    run_git(&repo, &["init"]);
    run_git(&repo, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    let mut loaded = false;
    for _ in 0..500 {
        harness.frame();
        if harness.find(Role::Button, "Refresh").is_some()
            && harness.find(Role::Button, "All branches").is_some()
        {
            loaded = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(loaded, "repository snapshot should load in the background");
    assert!(harness.find(Role::Button, "Initial commit").is_some());
    assert!(harness.find(Role::Button, "main").is_some());
    assert!(harness.find(Role::Button, "● main").is_some());
    assert!(harness.find(Role::Button, "Local branches").is_some());
    assert!(harness.find(Role::Button, "Worktrees").is_some());
    harness.click(Role::Button, "Local Changes");
    // The file watcher refreshes the snapshot when the working tree changes.
    std::fs::write(repo.join("new.txt"), "untracked\n").unwrap();
    let mut refreshed = false;
    for _ in 0..500 {
        harness.frame();
        if harness.find(Role::Button, "U new.txt").is_some() {
            refreshed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(refreshed, "watcher should trigger a repository refresh");
}

#[test]
fn filters_history_through_sidebar_and_command_palette() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main only", "Feature only");

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Main only").is_some()
        }),
        "repository should load with all commits"
    );
    assert!(harness.find(Role::Button, "Feature only").is_some());

    // Open the command palette with the global shortcut and switch the sidebar to Branches.
    harness.shortcut(Shortcut::command('p'));
    assert!(harness.find(Role::Dialog, "Command palette").is_some());
    harness.type_text("Branches");
    assert!(harness.find(Role::Button, "Go to: Branches").is_some());
    harness.click(Role::Button, "Go to: Branches");

    // Clicking the feature branch filters history to that branch only.
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "○ feature")
            .is_some()),
        "branches sidebar should list feature"
    );
    harness.click(Role::Button, "○ feature");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "feature").is_some()
                && h.find(Role::Button, "Feature only").is_some()
                && h.find(Role::Button, "Main only").is_none()
        }),
        "filter should show only feature history"
    );

    // Clear restores the full history.
    harness.click(Role::Button, "Clear Filter / Search");
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "Main only")
            .is_some()),
        "clearing the filter restores all commits"
    );
}

#[test]
fn searches_commits_and_shows_commit_detail() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main only", "Feature only");

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Main only").is_some()
                && (h.find(Role::Button, "A main.txt").is_some()
                    || h.find(Role::Button, "A feature.txt").is_some())
        }),
        "repository and commit detail should load"
    );
    harness.click(Role::Button, "Main only");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "A main.txt").is_some()
        }),
        "commit detail should list changed files of the selected commit"
    );
    harness.click(Role::Button, "A main.txt");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Label, "main")
        .is_some()
        && h.find(Role::Dialog, "main.txt").is_none()));
    harness.click(Role::Button, "Expand file");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "main.txt").is_some()
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("main"))
        }),
        "clicking a commit file should show its diff content"
    );
    harness.key(cpui::Key::Escape);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "main.txt").is_none()
        }),
        "escape should close the commit file diff dialog"
    );

    harness.click(Role::TextInput, "Search commits…");
    harness.type_text("Feature");
    harness.key(cpui::Key::Enter);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Search: Feature").is_some()
                && h.find(Role::Button, "Feature only").is_some()
                && h.find(Role::Button, "Main only").is_none()
        }),
        "search should show only matching commits"
    );

    assert!(harness.find(Role::Button, "Clear").is_none());
    assert!(
        harness
            .find(Role::Button, "Clear Filter / Search")
            .is_none()
    );
    harness.click(Role::Button, "Clear search text");
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "Main only")
            .is_some()),
        "clearing search restores all commits"
    );
}

#[test]
fn failed_history_search_removes_stale_actions_and_offers_retry_after_no_hits() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main only", "Feature only");
    let mut h = Harness::new(GitRillApp::for_test_open(repo));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main only")
        .is_some()));
    h.click(Role::Button, "Search mode");
    h.click(Role::MenuItem, "Message");
    let submit = |h: &mut Harness<GitRillApp>, query: &str| {
        h.click(Role::TextInput, "Search commits…");
        h.shortcut(Shortcut::command('a'));
        h.type_text(query);
        h.key(cpui::Key::Enter);
    };
    submit(&mut h, "Main");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "A main.txt")
        .is_some()
        && h.find(Role::Button, "Feature only").is_none()));
    for invalid in ["[", "a["] {
        submit(&mut h, invalid);
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Retry")
            .is_some()));
        assert!(h.find(Role::Label, "History search failed").is_some());
        assert!(h.find(Role::Label, "No matching commits").is_none());
        assert!(h.find(Role::Button, "Main only").is_none());
        assert!(h.find(Role::Button, "A main.txt").is_none());
        h.click(Role::Button, "Retry");
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Retry")
            .is_some()));
        submit(&mut h, "no-hit");
        assert!(wait_until(&mut h, |h| h
            .find(Role::Label, "No matching commits")
            .is_some()));
        assert!(h.find(Role::Button, "Retry").is_none());
    }
    h.click(Role::Button, "Reset");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main only")
        .is_some()));
}

#[test]
fn commit_file_diff_jumps_to_line() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let mut content = String::new();
    for line in 1..=100 {
        if line == 90 {
            content.push_str("unique commit marker\n");
        }
        content.push_str(&format!("line {line}\n"));
    }
    std::fs::write(repo.join("big.rs"), content).unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Big file"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Big file").is_some() && h.find(Role::Button, "A big.rs").is_some()
        }),
        "commit detail should load"
    );
    harness.click(Role::Button, "A big.rs");
    harness.click(Role::Button, "Expand file");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "big.rs").is_some()
                && h.find(Role::Button, "Go to Line…").is_some()
        }),
        "commit file diff should load"
    );
    assert!(
        !harness
            .all(Role::Label)
            .iter()
            .any(|label| label.name() == Some("unique commit marker")),
        "far diff row should start outside the dialog viewport"
    );
    harness.click(Role::Button, "Go to Line…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Go to Line").is_some()
        }),
        "goto dialog should open above commit diff"
    );
    harness.click(Role::TextInput, "Line Number");
    harness.type_text("90");
    harness.frame();
    harness.click(Role::Button, "Go");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("unique commit marker"))
        }),
        "commit diff should scroll to the requested line"
    );
}

#[test]
fn compare_dialog_shows_changed_files_and_opens_diff() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "one\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("file.txt"), "two\n").unwrap();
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
    harness.type_text("Compare revisions");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Compare revisions…").is_some()
        }),
        "compare action should be listed"
    );
    harness.click(Role::Button, "Compare revisions…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Compare revisions").is_some()
                && h.find(Role::Button, "Compare").is_some()
        }),
        "compare dialog should open"
    );
    let base = harness.get(Role::TextInput, "Base").rect();
    for control in [
        harness.get(Role::TextInput, "Head").rect(),
        harness.get(Role::Button, "Swap revisions").rect(),
        harness.get(Role::Button, "Compare").rect(),
    ] {
        assert_eq!((base.y, base.h), (control.y, control.h));
    }
    harness.click(Role::TextInput, "Base");
    harness.type_text("HEAD~1");
    harness.click(Role::TextInput, "Head");
    harness.type_text("HEAD");
    harness.frame();
    harness.click(Role::Button, "Compare");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Compare revisions").is_some()
                && h.find(Role::Button, "M file.txt").is_some()
        }),
        "compare should list changed files"
    );
    let before = git_stdout(&repo, &["rev-parse", "HEAD~1"]);
    let after = git_stdout(&repo, &["rev-parse", "HEAD"]);
    assert!(has_label(
        &mut harness,
        &format!("{} → {}", &before[..12], &after[..12])
    ));
    harness.click(Role::TextInput, "Base");
    harness.shortcut(Shortcut::command('a'));
    harness.type_text("HEAD");
    harness.frame();
    assert!(harness.find(Role::Button, "M file.txt").is_none());
    assert!(has_label(&mut harness, "Compare again"));
    harness.click(Role::Button, "Compare");
    assert!(wait_until(&mut harness, |h| has_label(h, "No differences")));
    harness.click(Role::TextInput, "Base");
    harness.shortcut(Shortcut::command('a'));
    harness.type_text("HEAD~1");
    harness.click(Role::Button, "Compare");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "M file.txt")
        .is_some()));
    harness.click(Role::Button, "M file.txt");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Compare revisions").is_none()
                && h.find(Role::Dialog, "file.txt").is_some()
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("two"))
        }),
        "clicking a compared file should open its diff"
    );
}

#[test]
fn commit_file_dialog_shows_file_history_and_blame() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "one\ntwo\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("file.txt"), "changed\nchanged\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Second"]);

    let raw = git_stdout(&repo, &["log", "-1", "--format=%ci"]);
    let timestamp = raw[..16].replace('-', "/");
    let has_time = |h: &Harness<GitRillApp>| {
        h.all(Role::Label)
            .iter()
            .any(|label| label.name() == Some(timestamp.as_str()))
    };
    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Second").is_some()
        }),
        "repository should load"
    );
    harness.click(Role::Button, "Second");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "M file.txt").is_some()
        }),
        "commit detail should list the changed file"
    );
    harness.click(Role::Button, "M file.txt");
    harness.click(Role::Button, "Expand file");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Dialog, "file.txt")
        .is_some()
        && h.find(Role::RadioButton, "File History").is_some()
        && h.find(Role::RadioButton, "Blame").is_some()));
    harness.click(Role::RadioButton, "File History");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "Base")
        .is_some()
        && h.find(Role::Button, "Second").is_some()));
    assert_eq!(harness.all(Role::Dialog).len(), 1);
    assert!(has_time(&harness));
    harness.click(Role::RadioButton, "Blame");
    assert!(wait_until(&mut harness, |h| h
        .all(Role::Label)
        .iter()
        .any(|label| label.name() == Some("Test User"))
        && h.all(Role::Label)
            .iter()
            .any(|label| label.name() == Some("changed"))));
    harness.click(Role::Button, "2");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::TextInput, "Start Line")
        .is_some()
        && h.find(Role::Button, "Base").is_some()));
    harness.click(Role::Button, "Show");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "Second")
        .is_some()
        && h.find(Role::Button, "Base").is_some()));
    harness.click(Role::RadioButton, "File diff");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "Go to Line…")
        .is_some()));
    harness.click(Role::RadioButton, "Line History");
    assert!(has_time(&harness));
    harness.click(Role::Button, "Base");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Dialog, "file.txt")
        .is_none()
        && h.find(Role::Button, "A file.txt").is_some()));
    harness.click(Role::Button, "Expand file");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "Close")
        .is_some()));
    harness.click(Role::Button, "Close");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Dialog, "file.txt")
        .is_none()));
}

#[test]
fn filters_history_with_multiple_conditions() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main only", "Feature only");

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Main only").is_some()
                && h.find(Role::Button, "Feature only").is_some()
        }),
        "repository history should load"
    );
    harness.click(Role::Button, "Filter…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Filter History").is_some()
        }),
        "filter dialog should open"
    );
    assert_inline_buttons(
        &mut harness,
        "Branch / Tag / Revision",
        &["Choose branch or tag"],
    );
    harness.click(Role::TextInput, "Since");
    harness.type_text("2026-01-31");
    harness.click(Role::Button, "Cancel");
    harness.frame();
    assert!(harness.find(Role::Button, "Feature only").is_some());
    harness.click(Role::Button, "Filter…");
    harness.frame();
    assert!(
        harness
            .get(Role::TextInput, "Since")
            .node
            .value()
            .unwrap_or_default()
            .is_empty()
    );
    harness.click(Role::TextInput, "Message");
    harness.type_text("Main");
    harness.click(Role::TextInput, "Path");
    harness.type_text("main.txt");
    harness.click(Role::Button, "Apply");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Main, main.txt").is_some()
                && h.find(Role::Button, "Main only").is_some()
                && h.find(Role::Button, "Feature only").is_none()
        }),
        "multi-condition filter should restrict history"
    );
    harness.click(Role::Button, "Clear Filter / Search");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Main only").is_some()
                && h.find(Role::Button, "Feature only").is_some()
        }),
        "clearing the filter restores history"
    );
}

#[test]
fn inspector_switches_files_and_reads_the_selected_commit_tree() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src/stable.txt"), "unchanged snapshot\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "First snapshot"]);
    std::fs::write(repo.join("a.txt"), "first preview\n").unwrap();
    std::fs::write(repo.join("b.txt"), "second preview\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(
        &repo,
        &["commit", "-m", "Next snapshot", "-m", "Full message body"],
    );
    std::fs::write(repo.join("src/stable.txt"), "uncommitted\n").unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "first preview")
        .is_some()));
    assert!(h.find(Role::Button, "src/stable.txt").is_none());
    assert!(
        h.find(Role::Label, "+2").is_some(),
        "header should count all files in the commit"
    );
    h.click(Role::Button, "A b.txt");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "second preview")
        .is_some()
        && h.find(Role::Label, "first preview").is_none()));
    h.click(Role::Button, "Split");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Unified")
        .is_some()));
    h.click(Role::RadioButton, "Information");
    assert!(wait_until(&mut h, |h| h.all(Role::Label).iter().any(|l| l
        .name()
        .is_some_and(|n| n.contains("Full message body")))));
    h.click(Role::RadioButton, "File tree");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "src/stable.txt")
        .is_some()));
    h.click(Role::Button, "src");
    h.frame();
    assert!(h.find(Role::Button, "src/stable.txt").is_none());
    h.click(Role::Button, "src");
    h.frame();
    h.click(Role::Button, "src/stable.txt");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "unchanged snapshot")
        .is_some()));
    h.click(Role::Button, "First snapshot");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "src/stable.txt")
        .is_some()
        && h.find(Role::Button, "b.txt").is_none()
        && h.find(Role::Label, "unchanged snapshot").is_some()));
    h.click(Role::RadioButton, "Changed files");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "A src/stable.txt")
        .is_some()));
}

#[test]
fn history_scope_filters_without_checkout_and_header_switches_branch() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main work", "Topic work");
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main work")
        .is_some()));
    h.click(Role::Button, "All branches");
    h.click(Role::MenuItem, "feature");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Topic work")
        .is_some()
        && h.find(Role::Button, "Main work").is_none()));
    assert_eq!(
        git_stdout(&repo, &["branch", "--show-current"]).trim(),
        "main"
    );
    h.click(Role::Button, "Clear Filter / Search");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main work")
        .is_some()));
    h.click(Role::Button, "main");
    h.click(Role::MenuItem, "feature");
    assert_eq!(
        git_stdout(&repo, &["branch", "--show-current"]).trim(),
        "main"
    );
    h.click(Role::Button, "Switch branch");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "● feature")
        .is_some()));
    assert_eq!(
        git_stdout(&repo, &["branch", "--show-current"]).trim(),
        "feature"
    );
}

#[test]
fn history_scrolls_past_first_page_and_back() {
    use std::io::Write;
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    run_git(repo, &["init", "-b", "main"]);
    let mut import = Command::new("git")
        .current_dir(repo)
        .args(["fast-import", "--quiet"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = import.stdin.take().unwrap();
    for i in 0..1005 {
        let row = format!("row {i}");
        writeln!(stream,"commit refs/heads/main\ncommitter Example <test@example.com> {} +0000\ndata {}\n{}\nM 100644 inline note.txt\ndata {}\n{}\n",1700000000+i,row.len(),row,row.len(),row).unwrap();
    }
    drop(stream);
    assert!(import.wait().unwrap().success());
    run_git(repo, &["reset", "--hard", "HEAD"]);
    let git = gitrill_git::Git::discover().unwrap();
    let info = git.open(repo).unwrap();
    assert_eq!(
        git.file_history_page(&info, "note.txt", None, 200..202)
            .unwrap()[0]
            .subject,
        "row 804"
    );
    assert_eq!(
        git.line_history_page(&info, "note.txt", 1, 1, None, 200..202)
            .unwrap()[0]
            .subject,
        "row 804"
    );
    let mut h = Harness::new(GitRillApp::for_test_open(repo.to_owned()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "row 1004")
        .is_some()));
    for _ in 0..5 {
        h.frame();
    }
    let at = h.get(Role::Button, "row 1004").center();
    h.scroll_at(at, 0., 40000.);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "row 5")
        .is_some()));
    assert!(wait_until(&mut h, |h| {
        h.scroll_at(at, 0., 40000.);
        h.find(Role::Button, "row 0").is_some()
    }));
    h.click(Role::Button, "row 0");
    h.click(Role::Button, "Go to HEAD");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "row 1004")
        .is_some()));
    // A search with no hits in its first 1000 raw records must keep scanning.
    h.click(Role::TextInput, "Search commits…");
    h.type_text("row 0");
    h.key(cpui::Key::Enter);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "row 0")
        .is_some()
        && h.find(Role::Button, "row 1004").is_none()
        && has_label(h, "End of history")));
}

#[test]
fn p1_compare_two_commits_and_choose_tag() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Target commit", "Branch commit");
    run_git(&repo, &["tag", "release-test", "HEAD~1"]);
    let base = git_stdout(&repo, &["rev-parse", "HEAD~1"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Target commit")
        .is_some()));
    h.secondary_click(Role::Button, "Base commit");
    h.click(Role::MenuItem, "Set as comparison base");
    h.secondary_click(Role::Button, "Target commit");
    h.click(Role::MenuItem, &format!("Compare with {}", &base[..8]));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "A main.txt")
        .is_some()));
    h.click(Role::Button, "Swap revisions");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "D main.txt")
        .is_some()));
    h.click(Role::Button, "History");
    h.click(Role::Button, "Base commit");
    h.ctx.input.command = true;
    h.click(Role::Button, "Branch commit");
    h.ctx.input.command = false;
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "A feature.txt")
        .is_some()));
    h.click(Role::Button, "History");
    h.click(Role::Button, "Filter…");
    h.click(Role::Button, "Choose branch or tag");
    h.click(Role::MenuItem, "release-test");
    h.click(Role::Button, "Apply");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Target commit")
        .is_none()
        && h.find(Role::Button, "Base commit").is_some()));
}

#[test]
fn search_mode_changes_and_retries_keep_the_branch_until_explicit_reset() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Shared main", "Shared feature");
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "○ feature")
        .is_some()));
    h.click(Role::Button, "○ feature");
    let scoped = |h: &mut Harness<GitRillApp>| {
        h.find(Role::Button, "feature").is_some()
            && h.find(Role::Button, "Shared feature").is_some()
            && h.find(Role::Button, "Shared main").is_none()
    };
    assert!(wait_until(&mut h, scoped));
    h.click(Role::Button, "Search mode");
    h.click(Role::MenuItem, "Message");
    assert!(wait_until(&mut h, scoped));
    let submit = |h: &mut Harness<GitRillApp>, query: &str| {
        h.click(Role::TextInput, "Search commits…");
        h.shortcut(Shortcut::command('a'));
        if query.is_empty() {
            h.key(cpui::Key::Backspace);
        } else {
            h.type_text(query);
        }
        h.key(cpui::Key::Enter);
    };
    submit(&mut h, "Shared");
    assert!(wait_until(&mut h, |h| scoped(h)
        && h.find(Role::Button, "Base commit").is_none()));
    assert_inline_buttons(
        &mut h,
        "Search commits…",
        &["Clear search text", "Search mode", "Filter…"],
    );
    assert!(h.find(Role::Button, "Clear Filter / Search").is_none());
    h.click(Role::Button, "Clear search text");
    assert!(wait_until(&mut h, |h| scoped(h)
        && h.find(Role::Button, "Base commit").is_some()));
    assert_inline_buttons(
        &mut h,
        "Search commits…",
        &["Clear Filter / Search", "Search mode", "Filter…"],
    );
    assert!(h.find(Role::Button, "Clear search text").is_none());
    submit(&mut h, "[");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Retry")
        .is_some()));
    h.click(Role::Button, "Retry");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Retry")
        .is_some()));
    assert!(h.find(Role::Button, "feature").is_some());
    submit(&mut h, "");
    assert!(wait_until(&mut h, |h| scoped(h)
        && h.find(Role::Button, "Base commit").is_some()));
    assert_eq!(
        git_stdout(&repo, &["symbolic-ref", "HEAD"]).trim(),
        "refs/heads/main"
    );
    h.click(Role::Button, "Clear Filter / Search");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Shared main")
        .is_some()));
}

#[test]
fn sha_mode_accepts_full_sha256_and_unique_prefix() {
    let version = gitrill_git::Git::discover().unwrap().version();
    if (version.major, version.minor) < (2, 29) {
        return;
    }
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    run_git(dir.path(), &["init", "--object-format=sha256", "repo"]);
    init_repo_with_history(&repo, "Main SHA", "Feature SHA");
    let sha = git_stdout(&repo, &["rev-parse", "feature"]);
    let sha = sha.trim();
    assert_eq!(sha.len(), 64);
    let mut h = Harness::new(GitRillApp::for_test_open(repo));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main SHA")
        .is_some()));
    h.click(Role::Button, "Search mode");
    h.click(Role::MenuItem, "SHA");
    for value in [sha, &sha[..10]] {
        h.click(Role::TextInput, "Search commits…");
        h.shortcut(Shortcut::command('a'));
        h.type_text(value);
        h.key(cpui::Key::Enter);
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Feature SHA")
            .is_some()
            && h.find(Role::Button, "Main SHA").is_none()));
    }
}

#[test]
fn disambiguates_names_and_opens_author_search_from_changes() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let paths = ["team-a", "team-b"].map(|team| dir.path().join(team).join("api"));
    for (i, p) in paths.iter().enumerate() {
        init_repo_with_history(p, &format!("Team {i}"), "topic");
        run_git(p, &["branch", "release"]);
        run_git(p, &["tag", "release", "HEAD~1"]);
    }
    let branch = git_stdout(&paths[1], &["rev-parse", "HEAD"]);
    let tag = git_stdout(&paths[1], &["rev-parse", "HEAD~1"]);
    let mut h = Harness::new(GitRillApp::for_test_open_many(paths.to_vec()));
    h.resize(900, 600);
    let a = std::path::Path::new("team-a")
        .join("api")
        .display()
        .to_string();
    let b = std::path::Path::new("team-b")
        .join("api")
        .display()
        .to_string();
    assert!(wait_until(&mut h, |h| h.find(Role::Button, &a).is_some()
        || h.find(Role::Button, &b).is_some()));
    if h.find(Role::Button, &b).is_some() {
        h.click(Role::Button, &b);
        h.click(Role::MenuItem, &a);
        assert!(wait_until(&mut h, |h| h.find(Role::Button, &a).is_some()));
    }
    h.click(Role::Button, &a);
    h.click(Role::MenuItem, &b);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Team 1")
        .is_some()));
    h.click(Role::Button, "Compare revisions");
    h.frame();
    let at = h.all(Role::ComboBox)[0].center();
    h.click_at(at);
    assert!(
        h.find(
            Role::ListBoxOption,
            &format!("Branch release [{}]", &branch[..8])
        )
        .is_some()
    );
    h.click(Role::ListBoxOption, &format!("Tag release [{}]", &tag[..8]));
    assert!(wait_until(&mut h, |h| has_label(
        h,
        &format!("{} → {}", &tag[..12], &branch[..12])
    )));
    h.click(Role::Button, "Local Changes");
    h.shortcut(Shortcut::command('p'));
    h.type_text("Search Commits by Selected Author");
    h.frame();
    h.click(Role::Button, "Search Commits by Selected Author");
    assert!(wait_until(&mut h, |h| h
        .find(Role::TextInput, "Search commits…")
        .is_some()));
    h.click(Role::Button, "Clear search text");
    h.frame();
    assert!(h.find(Role::Button, "Clear Filter / Search").is_some());
}

#[test]
fn commit_information_keeps_message_together_and_navigates_to_parent() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("zh-CN");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    run_git(&repo, &["commit", "--allow-empty", "-m", "初始化项目"]);
    let parent = git_stdout(&repo, &["rev-parse", "HEAD"]);
    let message = "调整提交信息排版\n\n保留段落和缩进。\n\n  - 复制提交内容\n  - 跳转到父提交";
    run_git(&repo, &["commit", "--allow-empty", "-m", message]);
    let branch = format!("feature/{}layout", "commit-information-".repeat(7));
    run_git(&repo, &["branch", &branch]);
    let sha = git_stdout(&repo, &["rev-parse", "HEAD"]);
    for (width, height, scale, theme) in [
        (900, 600, 1., gitrill_ui::light()),
        (1280, 800, 2., gitrill_ui::dark()),
    ] {
        let mut h = Harness::with(
            cpui_test::Setup::new()
                .size(width, height)
                .scale(scale)
                .theme(theme),
            GitRillApp::for_test_open(repo.clone()),
        );
        assert!(wait_until(&mut h, |h| h
            .find(Role::RadioButton, "提交信息")
            .is_some()));
        h.click(Role::RadioButton, "提交信息");
        assert!(wait_until(&mut h, |h| h
            .find(Role::Label, message)
            .is_some()));
        h.settle();
        let header = h.get(Role::Label, sha.trim()).rect();
        let text = h.get(Role::Label, message).rect();
        let parents = h.get(Role::Label, "父提交").rect();
        let badge = h.get(Role::Label, &branch).rect();
        assert!(header.y + header.h <= text.y);
        assert!(text.y + text.h <= parents.y);
        assert!(badge.x + badge.w <= width as f32);
        assert_eq!(
            h.click(Role::Button, "复制提交 SHA").clipboard.as_deref(),
            Some(sha.trim())
        );
        h.scroll_at((text.x + 10., text.y + 10.), 0., 1000.);
        h.settle();
        h.click(Role::Button, &parent[..8]);
        assert!(wait_until(&mut h, |h| h
            .find(Role::Label, parent.trim())
            .is_some()
            && h.find(Role::Label, "初始化项目").is_some()
            && h.find(Role::Label, "父提交").is_none()
            && h.find(Role::Label, message).is_none()));
    }
}
