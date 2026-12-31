use super::*;

#[test]
fn conflict_editor_resolves_and_stages_conflicted_file() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("conflict.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    run_git(&repo, &["checkout", "-b", "other"]);
    std::fs::write(repo.join("conflict.txt"), "other\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Other change"]);
    run_git(&repo, &["checkout", "main"]);
    std::fs::write(repo.join("conflict.txt"), "main\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Main change"]);
    let merge = Command::new("git")
        .current_dir(&repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "user.name=Test User",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "merge",
            "other",
        ])
        .output()
        .unwrap();
    assert!(!merge.status.success(), "merge should conflict");

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Local Changes").is_some()
        }),
        "repository should load"
    );
    for (width, height) in [(1280, 800), (900, 600)] {
        harness.resize(width, height);
        harness.shortcut(Shortcut::command('p'));
        harness.frame();
        harness.type_text("GitFlow");
        harness.frame();
        harness.click(Role::Button, "GitFlow…");
        harness.frame();
        assert!(has_alert(&harness, "Complete or abort"));
        assert!(
            harness
                .get(Role::Button, "Start Feature")
                .node
                .is_disabled()
        );
        for (step, panel) in [("Start", 428.), ("Finish", 428.), ("Initialize", 352.)] {
            harness.click(Role::RadioButton, step);
            harness.frame();
            harness.frame();
            let r = harness.get(Role::Button, "Cancel").rect();
            assert!(r.y + r.h <= (height as f32 + panel) * 0.5, "{step} {r:?}");
        }
        harness.key(cpui::Key::Escape);
        harness.frame();
    }
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Resolve Conflict…").is_some()
        }),
        "conflicted change should offer resolution"
    );
    assert!(harness.find(Role::Button, "Hunk and line tools").is_none());
    assert!(harness.find(Role::Button, "Stage Hunk").is_none());
    harness.click(Role::Button, "Resolve Conflict…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Resolve Conflict").is_some()
                && h.find(Role::Button, "Keep right").is_some()
                && h.find(Role::Button, "View common base").is_some()
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("Incoming"))
        }),
        "conflict editor should list the 3-way stages and conflict hunk"
    );
    harness.click(Role::Button, "View common base");
    harness.frame();
    assert!(has_label(&mut harness, "Common base (read-only)"));
    let r = harness
        .get(Role::MultilineTextInput, "Resolved Content")
        .rect();
    assert!(r.h >= 140., "{r:?}");
    assert!(
        harness
            .get(Role::Button, "Save and stage")
            .node
            .is_disabled()
    );
    harness.click(Role::Button, "Hide common base");
    harness.frame();
    harness.settle();
    assert!(
        harness
            .get(Role::MultilineTextInput, "Resolved Content")
            .node
            .value()
            .unwrap()
            .contains("Unresolved conflict 1")
    );
    harness.click(Role::Button, "Edit manually");
    harness.settle();
    assert!(
        harness
            .get(Role::MultilineTextInput, "Resolved Content")
            .node
            .value()
            .unwrap()
            .contains("<<<<<<<")
    );
    harness.click(Role::Button, "Back to preview");
    harness.settle();
    let left = harness.get(Role::Button, "Keep left").rect();
    let right = harness.get(Role::Button, "Keep right").rect();
    assert!((right.x - left.x).abs() < 1. && left.y + left.h <= right.y);
    assert!((right.x + right.w * 0.5 - 450.).abs() < 2.);
    let unresolved = std::fs::read_to_string(repo.join("conflict.txt")).unwrap();
    harness.click(Role::Button, "Keep left");
    harness.settle();
    assert_eq!(
        harness
            .get(Role::MultilineTextInput, "Resolved Content")
            .node
            .value(),
        Some("main\n")
    );
    harness.click(Role::Button, "Undo choice");
    harness.settle();
    harness.click(Role::Button, "Edit manually");
    harness.settle();
    assert_eq!(
        harness
            .get(Role::MultilineTextInput, "Resolved Content")
            .node
            .value(),
        Some(unresolved.as_str())
    );
    harness.click(Role::Button, "Back to preview");
    harness.click(Role::Button, "Keep both");
    harness.settle();
    assert_eq!(
        harness
            .get(Role::MultilineTextInput, "Resolved Content")
            .node
            .value(),
        Some("main\nother\n")
    );
    harness.click(Role::Button, "Cancel");
    assert_eq!(
        std::fs::read_to_string(repo.join("conflict.txt")).unwrap(),
        unresolved
    );
    assert!(!git_stdout(&repo, &["ls-files", "-u"]).is_empty());
    harness.resize(1280, 800);
    harness.click(Role::Button, "Resolve Conflict…");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "Keep right")
        .is_some()));
    harness.click(Role::Button, "Keep right");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Keep right").is_none()
                && h.find(Role::Button, "Save and stage").is_some()
        }),
        "choosing a side should remove the conflict marker"
    );
    harness.click(Role::Button, "Save and stage");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Conflict resolved"))
        }),
        "staging the resolution should report completion"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("conflict.txt")).unwrap(),
        "other\n"
    );
    assert_eq!(
        git_stdout(&repo, &["diff", "--cached", "--name-only"]).trim(),
        "conflict.txt"
    );
    harness.click(Role::Button, "Continue");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Label, "Operation continued")
        .is_some()));
    assert!(!repo.join(".git/MERGE_HEAD").exists());
    assert_eq!(
        git_stdout(&repo, &["log", "-1", "--format=%P"])
            .split_whitespace()
            .count(),
        2
    );
}

#[test]
fn interactive_rebase_dialog_drops_commits() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("base.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("keep.txt"), "keep\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Keep"]);
    std::fs::write(repo.join("drop.txt"), "drop\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Drop me"]);
    let drop_sha = git_stdout(&repo, &["rev-parse", "HEAD"]).trim().to_owned();
    let drop_short = &drop_sha[..8];

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Base").is_some()
                && h.find(Role::Button, "Keep").is_some()
                && h.find(Role::Button, "Drop me").is_some()
        }),
        "repository history should load"
    );
    harness.click(Role::Button, "Keep");
    harness.frame();
    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("Interactive Rebase");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Interactive Rebase…").is_some()
        }),
        "Interactive Rebase action should be listed"
    );
    harness.click(Role::Button, "Interactive Rebase…");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Dialog, "Interactive Rebase")
        .is_some()
        && h.all(Role::Button)
            .iter()
            .filter(|b| b.name() == Some("Pick"))
            .count()
            == 2));
    let pick = harness
        .all(Role::Button)
        .into_iter()
        .filter(|b| b.name() == Some("Pick"))
        .nth(1)
        .unwrap()
        .center();
    harness.click_at(pick);
    harness.click(Role::MenuItem, "Drop");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "Drop")
        .is_some()));
    harness.click(Role::Button, &format!("Move Up {drop_short}"));
    harness.click(Role::Button, &format!("Move Down {drop_short}"));
    harness.click(Role::Button, "Start Rebase");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Rebased"))
        }),
        "interactive rebase should complete"
    );
    assert_eq!(
        git_stdout(&repo, &["log", "--format=%s"])
            .lines()
            .collect::<Vec<_>>(),
        vec!["Keep", "Base"]
    );
    assert!(!repo.join("drop.txt").exists());
}

#[test]
fn undo_last_commit_dialog_removes_commit_and_keeps_staged() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("base.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("second.txt"), "second\n").unwrap();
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
    harness.type_text("Undo Last Commit");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Undo Last Commit…").is_some()
        }),
        "undo action should be listed"
    );
    harness.click(Role::Button, "Undo Last Commit…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Undo last commit?").is_some()
        }),
        "undo confirmation should open"
    );
    harness.click(Role::Button, "Undo Commit");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Last commit undone"))
        }),
        "undo should complete"
    );
    assert_eq!(
        git_stdout(&repo, &["log", "--format=%s"])
            .lines()
            .collect::<Vec<_>>(),
        vec!["Base"]
    );
    assert_eq!(
        git_stdout(&repo, &["diff", "--cached", "--name-only"]).trim(),
        "second.txt"
    );
}

#[test]
fn merges_branch_and_resets_from_commit_menu() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("base.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    run_git(&repo, &["checkout", "-b", "feature"]);
    std::fs::write(repo.join("feature.txt"), "feature\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Feature change"]);
    run_git(&repo, &["checkout", "main"]);
    std::fs::write(repo.join("main.txt"), "main\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Main change"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Main change").is_some()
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
        }),
        "feature branch should be listed"
    );
    let feature = harness.get(Role::Button, "○ feature").center();
    harness.secondary_click_at(feature);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Merge into Current").is_some()
                && h.find(Role::MenuItem, "Merge (No Fast-Forward)").is_some()
        }),
        "branch menu should offer merge"
    );
    harness.click(Role::MenuItem, "Merge into Current");
    assert!(harness.find(Role::Dialog, "Merge branch").is_some());
    let local = git_stdout(&repo, &["rev-parse", "main"]);
    let source = git_stdout(&repo, &["rev-parse", "feature"]);
    let current = harness.get(Role::Label, "main").rect();
    let from = harness.get(Role::Label, "feature").rect();
    assert_eq!(current.x, from.x);
    assert!(current.y < from.y);
    for (branch, head) in [(current, &local), (from, &source)] {
        let sha = harness.get(Role::Label, &head[..12]).rect();
        assert!(branch.x + branch.w < sha.x);
        assert!((branch.y + branch.h / 2. - sha.y - sha.h / 2.).abs() < 1.);
    }
    harness.click(Role::Button, "Merge branch");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Merged"))
        }),
        "merge should report completion"
    );
    assert!(repo.join("feature.txt").exists());

    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Main change").is_some()
        }),
        "commit list should refresh after merge"
    );
    let main_change = harness.get(Role::Button, "Main change").center();
    harness.secondary_click_at(main_change);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Reset to Commit…").is_some()
        }),
        "commit menu should offer reset"
    );
    harness.click(Role::MenuItem, "Reset to Commit…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Reset Branch").is_some()
        }),
        "reset dialog should open"
    );
    assert!(harness.find(Role::Label, local.trim()).is_some());
    let options = ["Soft", "Mixed", "Hard"].map(|name| harness.get(Role::RadioButton, name).rect());
    for pair in options.windows(2) {
        assert_eq!(pair[0].y, pair[1].y);
        assert!((pair[0].w - pair[1].w).abs() < 1.);
        let gap = pair[1].x - pair[0].x - pair[0].w;
        assert!((0.0..=6.0).contains(&gap), "{pair:?}");
    }
    assert!(harness.all(Role::Alert).is_empty());
    harness.click(Role::RadioButton, "Soft");
    harness.key(cpui::Key::Right);
    assert_eq!(harness.focused().unwrap().name(), Some("Mixed"));
    harness.key(cpui::Key::Right);
    harness.frame();
    assert_eq!(harness.focused().unwrap().name(), Some("Hard"));
    assert!(repo.join("feature.txt").exists());
    let warning = harness.only(Role::Alert).rect();
    assert!(warning.y + warning.h < harness.get(Role::Button, "Reset").rect().y);
    harness.click(Role::Button, "Reset");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Reset complete"))
        }),
        "reset should report completion"
    );
    assert!(!repo.join("feature.txt").exists());
    assert_eq!(
        git_stdout(&repo, &["log", "-1", "--format=%s"]).trim(),
        "Main change"
    );
}

#[test]
fn conflicted_merge_shows_banner_and_aborts() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("conflict.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    run_git(&repo, &["branch", "conflict"]);
    std::fs::write(repo.join("conflict.txt"), "main\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Main side"]);
    run_git(&repo, &["checkout", "conflict"]);
    std::fs::write(repo.join("conflict.txt"), "feature\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Feature side"]);
    run_git(&repo, &["checkout", "main"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Main side").is_some()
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
            h.find(Role::Button, "○ conflict").is_some()
        }),
        "conflict branch should be listed"
    );
    let conflict = harness.get(Role::Button, "○ conflict").center();
    harness.secondary_click_at(conflict);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Merge into Current").is_some()
                && h.find(Role::MenuItem, "Merge (No Fast-Forward)").is_some()
        }),
        "branch menu should offer merge"
    );
    harness.click(Role::MenuItem, "Merge into Current");
    assert!(harness.find(Role::Dialog, "Merge branch").is_some());
    harness.click(Role::Button, "Merge branch");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Label, "Merge in progress").is_some()
                && h.find(Role::Button, "Abort").is_some()
        }),
        "conflicted merge should show the operation banner"
    );
    harness.click(Role::Button, "Abort");
    assert!(
        harness
            .find(Role::Dialog, "Abort current operation?")
            .is_some()
    );
    harness.click(Role::Button, "Cancel");
    assert!(repo.join(".git/MERGE_HEAD").exists());
    harness.click(Role::Button, "Abort");
    harness.click(Role::Button, "Confirm abort");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Label, "Merge in progress").is_none()
                && h.all(Role::Label)
                    .iter()
                    .any(|label| label.name() == Some("Operation aborted"))
        }),
        "abort should clear the operation banner"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("conflict.txt")).unwrap(),
        "main\n"
    );
    assert!(
        git_stdout(&repo, &["status", "--porcelain"])
            .trim()
            .is_empty()
    );
}

#[test]
fn undo_and_reset_reject_head_changes_between_review_and_submit() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("review");
    init_repo_with_history(&repo, "Reviewed change", "Other");
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Reviewed change")
        .is_some()));
    let expected = git_stdout(&repo, &["rev-parse", "HEAD"]);
    h.shortcut(Shortcut::command('p'));
    h.type_text("Undo Last Commit");
    h.click(Role::Button, "Undo Last Commit…");
    assert!(h.find(Role::Label, &expected[..12]).is_some());
    let branch = h.get(Role::Label, "main").rect();
    let summary = h.get(Role::Label, "Reviewed change").rect();
    assert_eq!(branch.x, summary.x);
    assert!(branch.y + branch.h < summary.y);
    h.click(Role::Button, "Cancel");
    assert_eq!(git_stdout(&repo, &["rev-parse", "HEAD"]), expected);
    h.shortcut(Shortcut::command('p'));
    h.type_text("Undo Last Commit");
    h.click(Role::Button, "Undo Last Commit…");
    run_git(&repo, &["commit", "--allow-empty", "-m", "External change"]);
    h.click(Role::Button, "Undo Commit");
    assert!(wait_until(&mut h, |h| has_label(h, "HEAD changed")
        && h.find(Role::Button, "External change").is_some()));
    let target = h.get(Role::Button, "Reviewed change").center();
    h.secondary_click_at(target);
    h.click(Role::MenuItem, "Reset to Commit…");
    h.click(Role::RadioButton, "Hard");
    run_git(
        &repo,
        &["commit", "--allow-empty", "-m", "New external change"],
    );
    std::fs::write(repo.join("main.txt"), "still here").unwrap();
    h.click(Role::Button, "Reset");
    assert!(wait_until(&mut h, |h| has_label(
        h,
        "git reset (review): Branch or HEAD changed"
    ) && h
        .find(Role::Button, "New external change")
        .is_some()));
    assert_eq!(
        std::fs::read_to_string(repo.join("main.txt")).unwrap(),
        "still here"
    );
    assert_eq!(git_stdout(&repo, &["rev-parse", "HEAD~2"]), expected);
}

#[test]
fn binary_conflict_warns_about_deletion_before_staging_in_each_language() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_repo_for_working_copy(repo);
    std::fs::write(repo.join("asset"), [0, 1]).unwrap();
    run_git(repo, &["add", "asset"]);
    run_git(repo, &["commit", "-m", "Add asset"]);
    run_git(repo, &["checkout", "-b", "other"]);
    run_git(repo, &["rm", "asset"]);
    run_git(repo, &["commit", "-m", "Delete asset"]);
    run_git(repo, &["checkout", "main"]);
    std::fs::write(repo.join("asset"), [0, 2]).unwrap();
    run_git(repo, &["commit", "-am", "Modify asset"]);
    let merge = Command::new("git")
        .current_dir(repo)
        .args(["merge", "other"])
        .output()
        .unwrap();
    assert!(!merge.status.success());
    let before = git_stdout(repo, &["ls-files", "-u"]);
    assert_eq!(before.lines().count(), 2);

    for (lang, warning, width, height, theme) in [
        ("zh-CN", "暂存时也会删除", 900, 600, gitrill_ui::dark()),
        ("zh-TW", "暫存時也會刪除", 1280, 800, gitrill_ui::light()),
        (
            "en-US",
            "staging will delete",
            900,
            600,
            gitrill_ui::light(),
        ),
    ] {
        cpui::i18n::set_language(lang);
        let mut h = Harness::with(
            cpui_test::Setup::new()
                .size(width as f32, height as f32)
                .theme(theme),
            GitRillApp::for_test_open(repo.to_path_buf()),
        );
        let local = cpui::t!("repo-mode-working").to_string();
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, &local)
            .is_some()));
        h.click(Role::Button, &local);
        let resolve = cpui::t!("conflict-resolve").to_string();
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, &resolve)
            .is_some()));
        h.click(Role::Button, &resolve);
        assert!(wait_until(&mut h, |h| has_alert(h, warning)), "{lang}");
        for (side, outcome) in [
            ("conflict-ours", "conflict-keep"),
            ("conflict-theirs", "conflict-delete"),
        ] {
            let label = format!("{} ({})", cpui::t!(side), cpui::t!(outcome));
            assert!(h.find(Role::RadioButton, &label).is_some(), "{label}");
        }
        let save = h.get(Role::Button, &cpui::t!("conflict-save").to_string());
        assert!(save.node.is_disabled());
        // wide_dialog paints the 310 px panel in a centered overlay outside the modal shell.
        let bottom = (height as f32 + 310.) / 2.;
        assert!(
            save.rect().y + save.rect().h <= bottom,
            "{lang}: {:?}",
            save.rect()
        );
        h.click(Role::Button, &cpui::t!("action-cancel").to_string());
        assert_eq!(git_stdout(repo, &["ls-files", "-u"]), before);
        assert_eq!(std::fs::read(repo.join("asset")).unwrap(), [0, 2]);
    }
    cpui::i18n::set_language("en-US");
}

#[test]
fn long_merge_refs_wrap_without_hiding_the_confirmation() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("merge");
    init_repo_with_history(&repo, "Main", "Feature");
    let prefix = "release-跨平台-application-integration-accessibility-verification-";
    let local = format!("{prefix}stable");
    let source = format!("{prefix}candidate");
    run_git(&repo, &["branch", "-m", "main", &local]);
    run_git(&repo, &["branch", "-m", "feature", &source]);
    let before = git_stdout(&repo, &["show-ref"]);
    for (lang, menu, submit) in [
        ("en-US", "Merge into Current", "Merge branch"),
        ("zh-CN", "合并到当前分支", "合并分支"),
        ("zh-TW", "合併到目前分支", "合併分支"),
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
            let branch = format!("○ {source}");
            assert!(wait_until(&mut h, |h| h
                .find(Role::Button, &branch)
                .is_some()));
            h.secondary_click_at(h.get(Role::Button, &branch).center());
            h.click(Role::MenuItem, menu);
            let current = h.get(Role::Label, &local).rect();
            let from = h.get(Role::Label, &source).rect();
            let button = h.get(Role::Button, submit).rect();
            assert!(current.h > 24. && from.h > 24.);
            assert!(current.y + current.h < from.y);
            assert!(from.y + from.h < button.y && button.y + button.h < height as f32);
            h.key(cpui::Key::Escape);
            assert!(h.find(Role::Dialog, submit).is_none());
        }
    }
    assert_eq!(git_stdout(&repo, &["show-ref"]), before);
}

#[test]
fn reset_mode_is_exclusive_and_cancelling_hard_preserves_the_worktree() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("review");
    init_repo_with_history(&repo, "Main", "Other");
    let before = git_stdout(&repo, &["rev-parse", "HEAD"]);
    std::fs::write(repo.join("main.txt"), "unsaved edits").unwrap();
    for (lang, menu, reset, cancel) in [
        ("en-US", "Reset to Commit…", "Reset", "Cancel"),
        ("zh-CN", "重置到该提交…", "重置", "取消"),
        ("zh-TW", "重置到該提交…", "重置", "取消"),
    ] {
        cpui::i18n::set_language(lang);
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
                .find(Role::Button, "Base commit")
                .is_some()));
            h.secondary_click_at(h.get(Role::Button, "Base commit").center());
            h.click(Role::MenuItem, menu);
            for mode in ["Mixed", "Hard", "Soft", "Hard"] {
                if mode != "Mixed" {
                    h.click(Role::RadioButton, mode);
                }
                h.frame();
                let selected: Vec<_> = h
                    .all(Role::RadioButton)
                    .into_iter()
                    .filter(|e| e.node.toggled() == Some(cpui::accesskit::Toggled::True))
                    .map(|e| e.name().unwrap().to_string())
                    .collect();
                assert_eq!(selected, [mode]);
                assert_eq!(!h.all(Role::Alert).is_empty(), mode == "Hard");
                let button = h.get(Role::Button, reset).rect();
                assert!(button.y + button.h < height as f32);
                if mode == "Hard" {
                    let alert = h.only(Role::Alert).rect();
                    assert!(alert.y + alert.h < button.y);
                }
            }
            h.click(Role::Button, cancel);
            assert_eq!(git_stdout(&repo, &["rev-parse", "HEAD"]), before);
            assert_eq!(
                std::fs::read_to_string(repo.join("main.txt")).unwrap(),
                "unsaved edits"
            );
        }
    }
}

#[test]
fn conflict_navigation_keeps_choices_in_the_draft_until_staged() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("zh-CN");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let version = |limit, restore| {
        let content = format!(
            "[search]\nlimit = {limit}\n\n[ui]\nlayout = \"compact\"\nfont_size = 14\nwrap = true\n\n[workspace]\nrestore_tabs = {restore}\n"
        );
        std::fs::write(repo.join("settings.toml"), content).unwrap();
        run_git(&repo, &["add", "settings.toml"]);
        run_git(&repo, &["commit", "-m", &format!("Limit {limit}")]);
    };
    version(10, "\"auto\"");
    run_git(&repo, &["checkout", "-b", "feature/search"]);
    version(30, "false");
    run_git(&repo, &["checkout", "main"]);
    version(15, "true");
    let merge = Command::new("git")
        .current_dir(&repo)
        .args(["merge", "feature/search"])
        .output()
        .unwrap();
    assert!(!merge.status.success());

    let mut h = Harness::with(
        cpui_test::Setup::new()
            .size(1280, 800)
            .theme(gitrill_ui::dark()),
        GitRillApp::for_test_open(repo.clone()),
    );
    let local = cpui::t!("repo-mode-working").to_string();
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, &local)
        .is_some()));
    h.click(Role::Button, &local);
    let resolve = cpui::t!("conflict-resolve").to_string();
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, &resolve)
        .is_some()));
    h.click(Role::Button, &resolve);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "保留左侧")
        .is_some()));
    h.settle();
    h.click(Role::Button, "下一个冲突");
    h.settle();
    h.click(Role::Button, "保留右侧");
    h.settle();
    assert!(h.get(Role::Button, "保存并暂存").node.is_disabled());
    h.click(Role::Button, "保留左侧");
    h.settle();
    let result = h.get(Role::MultilineTextInput, "解决后的内容");
    let result = result.node.value().unwrap();
    assert!(result.contains("limit = 15") && result.contains("restore_tabs = false"));
    assert!(!result.contains("待处理") && !result.contains("<<<<<<<"));
    for _ in 0..2 {
        h.click(Role::Button, "撤销上次选择");
        h.settle();
    }
    assert!(h.find(Role::Button, "上一个冲突").is_some());
    assert!(h.get(Role::Button, "保存并暂存").node.is_disabled());
    h.click(Role::Button, &cpui::t!("action-cancel").to_string());
    assert!(!git_stdout(&repo, &["ls-files", "-u"]).is_empty());
}
