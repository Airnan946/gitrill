use super::*;

fn init_merge(repo: &Path) {
    init_repo_with_history(repo, "Main", "Side");
    run_git(repo, &["config", "user.name", "Test User"]);
    run_git(repo, &["config", "user.email", "test@example.com"]);
    run_git(repo, &["config", "commit.gpgsign", "false"]);
    run_git(repo, &["merge", "--no-commit", "--no-ff", "feature"]);
    std::fs::write(repo.join("merge.txt"), "resolved line\n").unwrap();
    run_git(repo, &["add", "merge.txt"]);
    run_git(repo, &["commit", "-m", "Joined"]);
}

fn open_repo(repo: &Path, lang: &str) -> Harness<GitRillApp> {
    gitrill_app::translations::install();
    cpui::i18n::set_language(lang);
    let setup = if lang == "en-US" {
        cpui_test::Setup::new()
            .size(1280, 800)
            .theme(gitrill_ui::light())
    } else {
        cpui_test::Setup::new()
            .size(900, 600)
            .theme(gitrill_ui::dark())
    };
    let mut h = Harness::with(setup, GitRillApp::for_test_open(repo.to_path_buf()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Joined")
        .is_some()));
    h
}

fn open_dialog(h: &mut Harness<GitRillApp>, action: &str, review: &str) {
    h.secondary_click_at(h.get(Role::Button, "Joined").center());
    assert!(wait_until(h, |h| h
        .find(Role::MenuItem, action)
        .is_some_and(|item| !item.node.is_disabled())));
    h.click(Role::MenuItem, action);
    assert!(wait_until(h, |h| h.find(Role::Dialog, action).is_some()
        && h.find(Role::Button, review).is_some()));
    assert!(h.get(Role::Button, review).node.is_disabled());
    assert!(h.find(Role::Button, action).is_none());
}

fn preview(h: &mut Harness<GitRillApp>, parent: &str, file: &str, review: &str) {
    assert!(wait_until(h, |h| h.find(Role::Button, parent).is_some()));
    h.click(Role::Button, parent);
    assert!(wait_until(h, |h| h.find(Role::Button, file).is_some()
        && !h.get(Role::Button, review).node.is_disabled()));
}

fn review(h: &mut Harness<GitRillApp>, button: &str, action: &str) {
    h.click(Role::Button, button);
    assert!(wait_until(h, |h| h.find(Role::Dialog, action).is_some()
        && h.find(Role::Button, action)
            .is_some_and(|item| !item.node.is_disabled())
        && h.find(Role::Button, button).is_none()));
}

fn assert_clean_at(repo: &Path, head: &str) {
    assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]), head);
    assert!(git_stdout(repo, &["status", "--porcelain"]).is_empty());
}

fn assert_applied(repo: &Path, before: &str, expected_tree: &str) {
    assert_eq!(git_stdout(repo, &["log", "-1", "--format=%P"]), before);
    assert_eq!(
        git_stdout(repo, &["rev-parse", "HEAD^{tree}"]),
        expected_tree
    );
    assert_eq!(git_stdout(repo, &["write-tree"]), expected_tree);
    assert!(git_stdout(repo, &["status", "--porcelain"]).is_empty());
}

#[test]
fn filtered_merge_can_switch_parents_and_cherry_pick_relative_to_second() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_merge(repo);
    run_git(repo, &["checkout", "feature"]);
    let before = git_stdout(repo, &["rev-parse", "HEAD"]);
    let merge = git_stdout(repo, &["rev-parse", "main"]);
    let expected = git_stdout(repo, &["rev-parse", "main^{tree}"]);
    let mut h = open_repo(repo, "en-US");

    // The path-filtered history does not show the parents.
    h.click(Role::Button, "Search mode");
    h.click(Role::MenuItem, "Path");
    h.click(Role::TextInput, "Search commits…");
    h.type_text("merge.txt");
    h.key(cpui::Key::Enter);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Joined")
        .is_some()
        && h.find(Role::Button, "Main").is_none()
        && h.find(Role::Button, "Search: merge.txt").is_some()));

    let action = "Cherry-pick Commit";
    open_dialog(&mut h, action, "Review");
    preview(&mut h, "Parent 1", "A feature.txt", "Review");
    assert!(h.find(Role::Button, "A main.txt").is_none());
    h.click(Role::Button, "A merge.txt");
    assert!(wait_until(&mut h, |h| has_label(h, "resolved line")));
    preview(&mut h, "Parent 2", "A main.txt", "Review");
    assert!(h.find(Role::Button, "A feature.txt").is_none());
    let direction = format!("{} → {}", &before[..12], &merge[..12]);
    assert!(has_label(&mut h, &direction));
    review(&mut h, "Review", action);
    assert!(has_label(&mut h, &direction));
    assert!(has_label(
        &mut h,
        &format!("Parent 2 [{}] Side", &before[..12])
    ));
    assert!(has_label(
        &mut h,
        &format!("Apply to feature [{}]", &before[..8])
    ));
    h.click(Role::Button, "Cancel");
    assert!(wait_until(&mut h, |h| h.all(Role::Dialog).is_empty()));
    assert_clean_at(repo, &before);

    open_dialog(&mut h, action, "Review");
    preview(&mut h, "Parent 2", "A main.txt", "Review");
    review(&mut h, "Review", action);
    h.click(Role::Button, action);
    assert!(wait_until(&mut h, |h| has_label(h, "Cherry-picked")));
    assert_applied(repo, &before, &expected);
    assert_eq!(
        std::fs::read_to_string(repo.join("merge.txt"))
            .unwrap()
            .trim_end(),
        "resolved line"
    );
}

#[test]
fn revert_previews_deletions_and_restores_first_parent_tree() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_merge(repo);
    let before = git_stdout(repo, &["rev-parse", "HEAD"]);
    let parent = git_stdout(repo, &["rev-parse", "HEAD^1"]);
    let expected = git_stdout(repo, &["rev-parse", "HEAD^1^{tree}"]);
    let mut h = open_repo(repo, "zh-CN");
    open_dialog(&mut h, "还原提交", "复核");
    preview(&mut h, "父提交 1", "D feature.txt", "复核");
    assert!(h.find(Role::Button, "D merge.txt").is_some());
    let direction = format!("{} → {}", &before[..12], &parent[..12]);
    assert!(has_label(&mut h, &direction));
    review(&mut h, "复核", "还原提交");
    assert!(has_label(&mut h, &direction));
    assert!(has_alert(&h, "影响今后再次合并"));
    h.click(Role::Button, "还原提交");
    assert!(wait_until(&mut h, |h| has_label(h, "已还原提交")));
    assert_applied(repo, &before, &expected);
    assert!(!repo.join("feature.txt").exists());
    assert!(!repo.join("merge.txt").exists());
}

#[test]
fn third_parent_of_an_octopus_merge_can_be_previewed_and_cancelled() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_repo_with_history(repo, "Main", "Side");
    run_git(repo, &["checkout", "-b", "third", "HEAD^"]);
    std::fs::write(repo.join("other"), "other\n").unwrap();
    run_git(repo, &["add", "."]);
    run_git(repo, &["commit", "-m", "Other"]);
    run_git(repo, &["checkout", "main"]);
    run_git(
        repo,
        &["merge", "--no-ff", "-m", "Joined", "feature", "third"],
    );
    run_git(repo, &["checkout", "third"]);
    let before = git_stdout(repo, &["rev-parse", "HEAD"]);
    let mut h = open_repo(repo, "zh-CN");
    open_dialog(&mut h, "摘取提交", "复核");
    preview(&mut h, "父提交 3", "A main.txt", "复核");
    assert!(h.find(Role::Button, "A feature.txt").is_some());
    assert!(h.find(Role::Button, "A other").is_none());
    h.key(cpui::Key::Escape);
    assert!(wait_until(&mut h, |h| h.all(Role::Dialog).is_empty()));
    assert_clean_at(repo, &before);
}

#[test]
fn shallow_merge_blocks_review_when_parents_cannot_be_verified() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_merge(repo);
    let before = git_stdout(repo, &["rev-parse", "HEAD"]);
    std::fs::write(repo.join(".git/shallow"), &before).unwrap();
    assert!(
        git_stdout(repo, &["log", "-1", "--format=%P"])
            .trim()
            .is_empty()
    );
    let mut h = open_repo(repo, "zh-TW");
    for action in ["摘取提交", "還原提交"] {
        open_dialog(&mut h, action, "複核");
        assert!(wait_until(&mut h, |h| has_label(
            h,
            "無法核對合併提交的父提交"
        )));
        assert!(h.get(Role::Button, "複核").node.is_disabled());
        h.key(cpui::Key::Escape);
        assert!(wait_until(&mut h, |h| h.all(Role::Dialog).is_empty()));
    }
    assert_clean_at(repo, &before);
}

#[test]
fn going_back_and_selecting_an_empty_delta_disables_review_again() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_repo_with_history(repo, "Main", "Side");
    run_git(
        repo,
        &["merge", "--no-ff", "-s", "ours", "-m", "Joined", "feature"],
    );
    run_git(repo, &["checkout", "feature"]);
    let before = git_stdout(repo, &["rev-parse", "HEAD"]);
    let mut h = open_repo(repo, "en-US");
    open_dialog(&mut h, "Cherry-pick Commit", "Review");
    preview(&mut h, "Parent 2", "A main.txt", "Review");
    review(&mut h, "Review", "Cherry-pick Commit");
    h.click(Role::Button, "Back");
    h.frame();
    h.click(Role::Button, "Parent 1");
    assert!(wait_until(&mut h, |h| has_label(
        h,
        "No changes relative to this parent."
    )));
    assert!(h.get(Role::Button, "Review").node.is_disabled());
    assert!(h.find(Role::Button, "A main.txt").is_none());
    assert!(h.find(Role::Button, "Cherry-pick Commit").is_none());
    assert_clean_at(repo, &before);
}

#[test]
fn changed_head_invalidates_a_reviewed_merge_revert() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_merge(repo);
    let mut h = open_repo(repo, "en-US");
    open_dialog(&mut h, "Revert Commit", "Review");
    preview(&mut h, "Parent 1", "D feature.txt", "Review");
    review(&mut h, "Review", "Revert Commit");
    assert!(has_label(&mut h, "Parent 1 ["));

    run_git(
        repo,
        &["commit", "--allow-empty", "-m", "Head moved elsewhere"],
    );
    let moved = git_stdout(repo, &["rev-parse", "HEAD"]);
    h.click(Role::Button, "Revert Commit");
    // Either the watcher or the write guard may observe the new HEAD first.
    assert!(wait_until(&mut h, |h| has_label(h, "HEAD changed")
        || has_label(h, "Target changed")
        || has_alert(h, "Target changed")));
    assert_clean_at(repo, &moved);
    assert_eq!(
        std::fs::read_to_string(repo.join("feature.txt"))
            .unwrap()
            .trim_end(),
        "feature"
    );
}

#[test]
fn picking_the_current_merge_shows_the_diff_but_cannot_leave_an_empty_pick() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_merge(repo);
    let before = git_stdout(repo, &["rev-parse", "HEAD"]);
    let mut h = open_repo(repo, "en-US");
    open_dialog(&mut h, "Cherry-pick Commit", "Review");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Parent 1")
        .is_some()));
    h.click(Role::Button, "Parent 1");
    assert!(wait_until(&mut h, |h| has_label(h, "HEAD already matches")
        && h.find(Role::Button, "A merge.txt").is_some()));
    h.click(Role::Button, "A merge.txt");
    assert!(wait_until(&mut h, |h| has_label(h, "resolved line")));
    assert!(h.get(Role::Button, "Review").node.is_disabled());
    assert!(h.find(Role::Button, "Cherry-pick Commit").is_none());
    h.key(cpui::Key::Escape);
    assert!(wait_until(&mut h, |h| h.all(Role::Dialog).is_empty()));
    assert_clean_at(repo, &before);
    assert!(!repo.join(".git/CHERRY_PICK_HEAD").exists());
}
