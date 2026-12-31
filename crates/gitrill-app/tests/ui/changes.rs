use super::*;

fn has_change_toggle(h: &Harness<GitRillApp>) -> bool {
    h.all(Role::CheckBox)
        .iter()
        .any(|e| e.name() == Some("Select change"))
}

#[test]
fn working_copy_stages_unstages_discards_and_commits() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "one\n").unwrap();
    run_git(&repo, &["add", "file.txt"]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    std::fs::write(repo.join("file.txt"), "one\ntwo\n").unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Initial commit").is_some()
        }),
        "repository history should load"
    );

    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Stage File").is_some() && has_change_toggle(h)
        }),
        "working copy should select the change and load its diff"
    );
    harness.hover(Role::Button, "M file.txt");
    harness.settle();
    let row = harness.get(Role::Button, "M file.txt").rect();
    assert_eq!(row.h, 24.);
    let body = harness
        .get(Role::MultilineTextInput, "Description (optional)")
        .rect();
    let all = harness.get(Role::Button, "Stage All").rect();
    // The editor and section header have 10 and 6 px padding respectively.
    assert_eq!(row.x, body.x - 6.);
    assert_eq!(row.x + row.w, all.x + all.w + 2.);
    let discard = harness.get(Role::Button, "Discard File file.txt").rect();
    let stage = harness.get(Role::Button, "Stage File file.txt").rect();
    assert!(discard.x + discard.w <= stage.x && stage.x + stage.w <= row.x + row.w);
    harness.click(Role::Button, "Stage File file.txt");
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "Unstage File")
            .is_some()),
        "file should reload as staged"
    );
    assert_eq!(git_stdout(&repo, &["show", ":file.txt"]), "one\ntwo\n");

    harness.click(Role::Button, "Unstage File");
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "Stage File")
            .is_some()),
        "file should unstage back to the working tree"
    );

    harness.click(Role::Button, "Discard File");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Discard changes?").is_some()
                && h.find(Role::Button, "Discard").is_some()
        }),
        "discarding should ask for confirmation"
    );
    harness.click(Role::Button, "Discard");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|element| element.name() == Some("Working tree clean"))
        }),
        "confirmed discard should clean the working copy"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("file.txt")).unwrap(),
        "one\n"
    );

    std::fs::write(repo.join("file.txt"), "one\nthree\n").unwrap();
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Stage File").is_some() && has_change_toggle(h)
        }),
        "watcher should refresh the modified file and its diff"
    );
    harness.click(Role::Button, "Stage File");
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "Unstage File")
            .is_some()),
        "second change should stage"
    );
    harness.click(Role::TextInput, "Commit message");
    harness.type_text("Second commit");
    harness.frame();
    harness.click(Role::Button, "Commit");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|element| element.name() == Some("Working tree clean"))
        }),
        "commit should refresh the working copy to clean"
    );
    assert_eq!(
        git_stdout(&repo, &["log", "-1", "--format=%s"]).trim(),
        "Second commit"
    );

    harness.click(Role::Button, "History");
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "Second commit")
            .is_some()),
        "history should include the new commit after switching modes"
    );
}

#[test]
fn working_copy_jumps_to_line_in_diff() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let original: String = (1..=100).map(|line| format!("line {line}\n")).collect();
    std::fs::write(repo.join("big.rs"), original).unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    let modified: String = (1..=100)
        .map(|line| {
            if line == 90 {
                format!("unique marker line\nline {line}\n")
            } else {
                format!("line {line}\n")
            }
        })
        .collect();
    std::fs::write(repo.join("big.rs"), modified).unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Base").is_some()
        }),
        "repository should load"
    );
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            has_change_toggle(h) && h.find(Role::Button, "Go to Line…").is_some()
        }),
        "working copy diff should load"
    );
    assert!(has_label(&mut harness, "unique marker line"));
    harness.click(Role::Button, "Expand entire file");
    harness.settle();
    assert!(
        !harness
            .all(Role::Label)
            .iter()
            .any(|label| label.name() == Some("unique marker line")),
        "far diff row should start outside the viewport"
    );
    assert!(harness.find(Role::Button, "Hunk and line tools").is_none());
    assert!(harness.find(Role::Button, "Next Hunk").is_none());
    harness.shortcut(Shortcut::command('g'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Go to Line").is_some()
        }),
        "goto dialog should open"
    );
    harness.click(Role::TextInput, "Line Number");
    harness.type_text("90");
    harness.frame();
    harness.click(Role::Button, "Go");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("unique marker line"))
        }),
        "jump should scroll the target diff row into view"
    );
}

#[test]
fn working_copy_stages_a_selected_hunk() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "a\nb\nc\n").unwrap();
    run_git(&repo, &["add", "file.txt"]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    std::fs::write(repo.join("file.txt"), "A\nb\nc\nd\n").unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Initial commit").is_some()
        }),
        "repository should load"
    );
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Label, "1/2").is_some()
                && has_change_toggle(h)
                && h.find(Role::Button, "Split").is_some()
        }),
        "two change blocks should load in the unstaged diff"
    );
    harness.click(Role::Button, "Split");
    harness.click(Role::Button, "Unified");
    harness.frame();
    harness.settle();
    harness.click(Role::Button, "Next Hunk");
    harness.settle();
    assert!(harness.find(Role::Label, "2/2").is_some());
    harness.click(Role::Button, "Prev Hunk");
    harness.hover(Role::Label, "A");
    harness.settle();
    harness.click(Role::Button, "Stage");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Next Hunk").is_none()
                && git_stdout(&repo, &["show", ":file.txt"]) == "A\nb\nc\n"
        }),
        "only the first hunk should be staged, leaving the second unstaged"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("file.txt")).unwrap(),
        "A\nb\nc\nd\n"
    );
}

#[test]
fn working_copy_context_menu_acts_on_selected_change() {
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

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Initial commit").is_some()
        }),
        "repository should load"
    );
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "M file.txt").is_some() && has_change_toggle(h)
        }),
        "working copy diff should load"
    );
    let row = harness.get(Role::Button, "M file.txt").center();
    harness.secondary_click_at(row);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Stage File").is_some()
        }),
        "context menu should offer stage file"
    );
    harness.click(Role::MenuItem, "Stage File");
    assert!(
        wait_until(&mut harness, |h| h
            .find(Role::Button, "Unstage File")
            .is_some()),
        "context menu stage should stage the selected file"
    );

    let row = harness.get(Role::Button, "M file.txt").center();
    harness.secondary_click_at(row);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Copy Path").is_some()
        }),
        "context menu should offer copy path"
    );
    harness.click(Role::MenuItem, "Copy Path");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Copied"))
        }),
        "copy path should show the copied toast"
    );
}

#[test]
fn working_copy_switches_changes_list_and_tree() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(repo.join("src/app.txt"), "a\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    std::fs::write(repo.join("src/app.txt"), "A\n").unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Initial commit").is_some()
        }),
        "repository should load"
    );
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "M src/app.txt").is_some()
                && h.find(Role::Button, "Tree").is_some()
                && has_change_toggle(h)
        }),
        "list mode should show the full change path"
    );
    let field = "Filter changed files…";
    assert_inline_buttons(&mut harness, field, &["Tree"]);
    let toggle = harness.get(Role::Button, "Tree").rect();
    let input = harness.get(Role::TextInput, field).rect();
    harness.click_at((input.x + 12., input.y - 3.));
    harness.type_text("missing");
    harness.frame();
    assert!(harness.find(Role::Button, "M src/app.txt").is_none());
    assert_inline_buttons(&mut harness, field, &["Clear", "Tree"]);
    assert_eq!(harness.get(Role::Button, "Tree").rect(), toggle);
    harness.click(Role::Button, "Clear");
    harness.frame();
    assert_eq!(harness.focused().unwrap().name(), Some(field));
    assert!(harness.find(Role::Button, "M src/app.txt").is_some());
    harness.click(Role::Button, "Tree");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "▾ src (1)").is_some()
                && h.find(Role::Button, "M app.txt").is_some()
        }),
        "tree mode should group changes under their directory"
    );
    harness.click(Role::Button, "▾ src (1)");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "▸ src (1)").is_some()
                && h.find(Role::Button, "M app.txt").is_none()
        }),
        "collapsing a directory should hide its files"
    );
    harness.click(Role::Button, "▸ src (1)");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "M app.txt").is_some()
        }),
        "expanding a directory should restore its files"
    );
    harness.click(Role::Button, "List");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "M src/app.txt").is_some()
        }),
        "list mode should restore full paths"
    );
}

#[test]
fn working_copy_prefills_commit_template() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("template.txt"), "Template subject\n").unwrap();
    std::fs::write(repo.join("file.txt"), "one\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    run_git(&repo, &["config", "commit.template", "template.txt"]);
    std::fs::write(repo.join("file.txt"), "two\n").unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Initial commit").is_some()
        }),
        "repository should load"
    );
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::TextInput, "Commit message").is_some()
        }),
        "commit panel should appear"
    );
    assert_eq!(
        harness.get(Role::TextInput, "Commit message").node.value(),
        Some("Template subject")
    );
    let input = harness.get(Role::TextInput, "Commit message").rect();
    let button = harness.get(Role::Button, "Type").rect();
    let body = harness
        .get(Role::MultilineTextInput, "Description (optional)")
        .rect();
    assert!(button.x >= input.x + input.w && button.x + button.w < body.x + body.w);
    harness.click(Role::Button, "Type");
    harness.click(Role::MenuItem, "feat");
    harness.frame();
    assert_eq!(
        harness.get(Role::TextInput, "Commit message").node.value(),
        Some("feat: Template subject")
    );
}

#[test]
fn stage_and_unstage_all_in_partial_working_copy() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main work", "Topic work");
    std::fs::write(repo.join("base.txt"), "staged\n").unwrap();
    run_git(&repo, &["add", "base.txt"]);
    std::fs::write(repo.join("base.txt"), "unstaged\n").unwrap();
    std::fs::write(repo.join("new.txt"), "new\n").unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    h.resize(1280, 800);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Local Changes")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .all(Role::Button)
        .iter()
        .filter(|e| e.name() == Some("M base.txt"))
        .count()
        == 2));
    let row = h
        .all(Role::Button)
        .into_iter()
        .find(|e| e.name() == Some("M base.txt"))
        .unwrap()
        .center();
    h.click_at(row);
    assert!(wait_until(&mut h, |h| h
        .find(Role::RadioButton, "Staged")
        .is_some()));
    h.click(Role::RadioButton, "Staged");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Unstage File")
        .is_some()));
    h.click(Role::RadioButton, "Unstaged");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Stage File")
        .is_some()));
    assert_eq!(git_stdout(&repo, &["show", ":base.txt"]), "staged\n");
    assert_eq!(
        std::fs::read_to_string(repo.join("base.txt")).unwrap(),
        "unstaged\n"
    );
    h.click(Role::Button, "Stage All");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "A new.txt")
        .is_some()));
    assert_eq!(git_stdout(&repo, &["show", ":base.txt"]), "unstaged\n");
    h.click(Role::Button, "Unstage All");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "U new.txt")
        .is_some()));
    assert!(git_stdout(&repo, &["diff", "--cached", "--name-only"]).is_empty());
}

#[test]
fn p1_drag_stage_and_unstage_only_the_dragged_path() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Target", "Topic");
    for f in ["literal[1].txt", "literal1.txt"] {
        std::fs::write(repo.join(f), f).unwrap();
    }
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Local Changes")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "U literal[1].txt")
        .is_some()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "Loading diff…")
        .is_none()));
    let from = h.get(Role::Button, "U literal[1].txt").center();
    let to = h.get(Role::Button, "Staged").center();
    h.drag_at(from, to);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "A literal[1].txt")
        .is_some()));
    assert_eq!(
        git_stdout(&repo, &["diff", "--cached", "--name-only"]),
        "literal[1].txt\n"
    );
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "Loading diff…")
        .is_none()));
    let from = h.get(Role::Button, "A literal[1].txt").center();
    let to = h.get(Role::Button, "Unstaged").center();
    h.drag_at(from, to);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "U literal[1].txt")
        .is_some()));
    assert!(git_stdout(&repo, &["diff", "--cached", "--name-only"]).is_empty());
}

#[test]
fn p1_range_toggle_filter_and_rename_are_scoped_to_selection() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    for file in ["a.txt", "b.txt", "c.md", "d.md", "old"] {
        std::fs::write(repo.join(file), file).unwrap();
    }
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    run_git(&repo, &["mv", "old", "new"]);
    std::fs::write(repo.join("a.txt"), "in index").unwrap();
    run_git(&repo, &["add", "a.txt"]);
    for file in ["a.txt", "b.txt", "c.md", "d.md"] {
        std::fs::write(repo.join(file), "in tree").unwrap();
    }
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    h.resize(1280, 900);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Local Changes")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "R new")
        .is_some()));
    h.click(Role::Button, "M b.txt");
    h.ctx.input.shift = true;
    h.click(Role::Button, "M d.md");
    h.ctx.input.shift = false;
    h.frame();
    assert!(h.find(Role::Button, "Stage selected (3)").is_some());
    h.ctx.input.command = true;
    h.click(Role::Button, "M c.md");
    h.ctx.input.command = false;
    h.frame();
    assert!(h.find(Role::Button, "Stage selected (2)").is_some());
    h.click(Role::TextInput, "Filter changed files…");
    h.type_text(".txt");
    h.click(Role::Button, "Stage selected (1)");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Unstage File b.txt")
        .is_some()));
    assert_eq!(git_stdout(&repo, &["show", ":a.txt"]), "in index");
    assert_eq!(git_stdout(&repo, &["show", ":b.txt"]), "in tree");
    assert_eq!(git_stdout(&repo, &["show", ":d.md"]), "d.md");
    h.click(Role::TextInput, "Filter changed files…");
    h.shortcut(Shortcut::command('a'));
    h.key(cpui::Key::Backspace);
    h.click(Role::Button, "Unstage File new");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "U new")
        .is_some()));
    assert_eq!(
        git_stdout(&repo, &["diff", "--cached", "--name-only"]),
        "a.txt\nb.txt\n"
    );
}

#[test]
fn confirmed_discard_preserves_edits_made_while_dialog_was_open() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let file = repo.join("file.txt");
    std::fs::write(&file, "base").unwrap();
    run_git(&repo, &["add", "file.txt"]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    std::fs::write(&file, "edit").unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Initial commit")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Discard File")
        .is_some()));
    h.click(Role::Button, "Discard File");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Discard")
        .is_some()));
    std::fs::write(&file, "keep").unwrap();
    h.click(Role::Button, "Discard");
    assert!(wait_until(&mut h, |h| h.all(Role::Label).iter().any(
        |label| label
            .name()
            .is_some_and(|s| s.contains("Refresh and review"))
    )));
    assert_eq!(std::fs::read(file).unwrap(), b"keep");
}

#[test]
fn working_copy_reloads_hidden_diff_and_rejects_stale_hunk() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let file = repo.join("file.txt");
    std::fs::write(&file, "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "base commit"]);
    std::fs::write(&file, "old edit\n").unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "base commit")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| has_change_toggle(h)));
    h.click(Role::Button, "History");
    std::fs::write(&file, "fresh edit\n").unwrap();
    run_git(&repo, &["commit", "--allow-empty", "-m", "new snapshot"]);
    h.click(Role::Button, "Refresh");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "new snapshot")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .all(Role::Label)
        .iter()
        .any(|l| l.name() == Some("fresh edit"))
        && has_change_toggle(h)));
    h.hover(Role::Label, "fresh edit");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Stage")
        .is_some()));
    std::fs::write(&file, "later edit\n").unwrap();
    h.click(Role::Button, "Stage");
    assert!(wait_until(&mut h, |h| h.all(Role::Label).iter().any(|l| l
        .name()
        .is_some_and(|s| s.contains("select lines again")))));
    assert_eq!(git_stdout(&repo, &["show", ":file.txt"]), "base\n");
    assert_eq!(std::fs::read(file).unwrap(), b"later edit\n");
}

#[test]
fn filter_invalidates_preview_and_scopes_writes() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    init_repo_for_working_copy(repo);
    for f in ["a.txt", "b.txt"] {
        std::fs::write(repo.join(f), "base").unwrap();
    }
    run_git(repo, &["add", "."]);
    run_git(repo, &["commit", "-m", "base"]);
    let head = git_stdout(repo, &["rev-parse", "HEAD"]);
    for f in ["a.txt", "b.txt"] {
        std::fs::write(repo.join(f), "changed").unwrap();
    }
    let mut h = Harness::new(GitRillApp::for_test_open(repo.to_path_buf()));
    h.resize(900, 600);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Local Changes")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "M a.txt")
        .is_some()));
    h.click(Role::Button, "M a.txt");
    h.click(Role::TextInput, "Filter changed files…");
    h.type_text("b.txt");
    h.settle();
    assert!(has_label(&mut h, "1 / 2"));
    for button in ["Stage File", "Discard File", "Go to Line…"] {
        assert!(h.find(Role::Button, button).is_none());
    }
    h.type_text("-none");
    h.settle();
    assert!(has_label(&mut h, "0 / 2"));
    assert!(h.find(Role::Button, "Stage File").is_none());
    h.shortcut(Shortcut::command('a'));
    h.key(cpui::Key::Backspace);
    h.settle();
    assert!(h.find(Role::Button, "Stage File").is_none());
    h.click(Role::Button, "M b.txt");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Stage File")
        .is_some()));
    h.click(Role::Button, "Stage File");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Unstage File b.txt")
        .is_some()));
    assert_eq!(
        git_stdout(repo, &["diff", "--cached", "--name-only"]).trim(),
        "b.txt"
    );
    assert_eq!(git_stdout(repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        std::fs::read_to_string(repo.join("a.txt")).unwrap(),
        "changed"
    );
}

#[test]
fn double_click_toggles_only_the_clicked_file() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main work", "Topic work");
    for name in ["base.txt", "main.txt"] {
        std::fs::write(repo.join(name), "updated\n").unwrap();
    }
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main work")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "M main.txt")
        .is_some()));
    h.click(Role::Button, "M base.txt");
    assert_eq!(git_stdout(&repo, &["diff", "--cached", "--name-only"]), "");
    h.double_click(Role::Button, "M main.txt");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Unstage File")
        .is_some()));
    assert_eq!(
        git_stdout(&repo, &["diff", "--cached", "--name-only"]),
        "main.txt\n"
    );
    h.double_click(Role::Button, "M main.txt");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Stage File")
        .is_some()));
    assert_eq!(git_stdout(&repo, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(
        git_stdout(&repo, &["diff", "--name-only"]),
        "base.txt\nmain.txt\n"
    );
}

#[test]
fn hover_single_unterminated_lf_line_highlights_and_stages_the_target() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let path = repo.join("NOTICE");
    std::fs::write(repo.join(".gitattributes"), "NOTICE text eol=lf\n").unwrap();
    std::fs::write(&path, "first\nmiddle\nlast\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(&path, "first\nmiddle\nlast\n新增").unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    h.resize(900, 600);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Base")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "新增")
        .is_some()));
    h.hover(Role::Label, "last");
    h.settle();
    let (x, y) = h.get(Role::Label, "新增").center();
    let sample = |h: &Harness<GitRillApp>, y: f32| {
        let image = h.snapshot();
        image.pixels[y as usize * image.width as usize + (x + 50.) as usize]
    };
    let before = (sample(&h, y), sample(&h, y - 24.));
    h.hover(Role::Label, "新增");
    h.settle();
    assert_ne!(sample(&h, y), before.0);
    assert_eq!(sample(&h, y - 24.), before.1);
    let start = h.get(Role::Label, "新增").rect().x;
    h.drag_at((start, y), (start + 55., y));
    h.secondary_click_at((start + 10., y));
    h.settle();
    assert!(h.find(Role::Button, "Stage").is_none());
    assert_eq!(
        h.click(Role::MenuItem, "Copy").clipboard.as_deref(),
        Some("新增")
    );
    h.click_at((start, y - 24.));
    h.settle();
    h.hover(Role::Label, "新增");
    h.settle();
    h.click(Role::Button, "Stage");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Unstage File")
        .is_some()));
    assert_eq!(
        git_stdout(&repo, &["show", ":NOTICE"]),
        "first\nmiddle\nlast\n新增"
    );
}

#[test]
fn hover_actions_target_the_pointed_hunk_without_opening_tools() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let path = repo.join("file.txt");
    std::fs::write(&path, "first\ncontext\nlast\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(&path, "start\ncontext\nend\n").unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    h.resize(900, 600);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Base")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h.find(Role::Label, "end").is_some()));
    h.hover(Role::Label, "context");
    assert!(h.find(Role::Button, "Stage").is_none());
    h.hover(Role::Label, "end");
    h.frame();
    h.click(Role::Button, "Stage");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "last")
        .is_none()
        && h.find(Role::Label, "start").is_some()));
    assert_eq!(
        git_stdout(&repo, &["show", ":file.txt"]),
        "first\ncontext\nend\n"
    );
    h.click(Role::Button, "Split");
    h.hover(Role::Label, "start");
    h.frame();
    h.click(Role::Button, "Discard");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Dialog, "Discard changes?")
        .is_some()));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "start\ncontext\nend\n"
    );
    h.click(Role::Button, "Discard");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Unstage File")
        .is_some()
        && h.find(Role::Label, "last").is_some()));
    h.hover(Role::Label, "end");
    h.frame();
    h.click(Role::Button, "Unstage");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Stage File")
        .is_some()));
    assert_eq!(git_stdout(&repo, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "first\ncontext\nend\n"
    );
}

#[test]
fn clean_working_copy_has_one_centered_message_and_a_history_action() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("clean");
    init_repo_with_history(&repo, "Main", "Other");
    run_git(&repo, &["commit", "--allow-empty", "-m", "Empty commit"]);
    for (lang, changes, clean, back, empty) in [
        (
            "en-US",
            "Local Changes",
            "Working tree clean",
            "Back",
            "No files changed in this commit",
        ),
        (
            "zh-CN",
            "本地更改",
            "工作区无更改",
            "返回",
            "此提交未更改文件",
        ),
        (
            "zh-TW",
            "本地變更",
            "工作區無變更",
            "返回",
            "此提交未變更檔案",
        ),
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
                .find(Role::Button, "Empty commit")
                .is_some()));
            h.click(Role::Button, "Empty commit");
            assert!(wait_until(&mut h, |h| h.find(Role::Label, empty).is_some()));
            h.click(Role::Button, changes);
            let msg = h.get(Role::Label, clean).rect();
            let action = h.get(Role::Button, back).rect();
            assert!(msg.y + msg.h < action.y);
            assert!((msg.x + msg.w / 2. - action.x - action.w / 2.).abs() < 1.);
            assert!(h.find(Role::Heading, clean).is_none());
            h.click(Role::Button, back);
            assert!(h.find(Role::Button, "Empty commit").is_some());
        }
    }
}

#[test]
fn checked_lines_use_the_floating_bar_and_context_menu() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let file = repo.join("file.txt");
    std::fs::write(&file, "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(&file, "base\nalpha\nbravo\ncharlie\n").unwrap();
    let mut h = Harness::with(
        cpui_test::Setup::new()
            .size(900, 600)
            .theme(gitrill_ui::dark()),
        GitRillApp::for_test_open(repo.clone()),
    );
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Base")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| has_label(h, "charlie")));
    let check = |h: &mut Harness<GitRillApp>, line: &str| {
        let (_, y) = h.get(Role::Label, line).center();
        let at = h
            .all(Role::CheckBox)
            .into_iter()
            .find(|e| e.name() == Some("Select change") && (e.center().1 - y).abs() < 4.)
            .unwrap()
            .center();
        h.click_at(at);
        h.settle();
    };
    check(&mut h, "alpha");
    check(&mut h, "charlie");
    assert!(h.find(Role::Button, "Stage").is_none());
    h.resize(1280, 800);
    cpui::i18n::set_language("zh-CN");
    h.settle();
    let line_actions = h.get(Role::Button, "暂存所选行").rect();
    assert!(line_actions.y > h.get(Role::Label, "charlie").rect().y);
    assert!(h.get(Role::Button, "清除选行").rect().x < 1280.);
    cpui::i18n::set_language("en-US");
    h.resize(900, 600);
    h.settle();
    h.click(Role::Button, "Clear line selection");
    h.settle();
    assert!(h.find(Role::Button, "Stage Lines").is_none());
    check(&mut h, "alpha");
    check(&mut h, "charlie");
    // Text selection has priority over the row menu, without losing checked changes.
    let text = h.get(Role::Label, "bravo").rect();
    let y = text.y + text.h / 2.;
    h.drag_at((text.x, y), (text.x + text.w + 5., y));
    h.secondary_click_at((text.x + 5., y));
    h.settle();
    assert!(h.find(Role::MenuItem, "Stage Lines").is_none());
    assert_eq!(
        h.click(Role::MenuItem, "Copy").clipboard.as_deref(),
        Some("bravo")
    );
    h.click_at((text.x, y));
    h.settle();
    let point = h.get(Role::Label, "alpha").center();
    h.secondary_click_at(point);
    h.settle();
    assert!(h.find(Role::MenuItem, "Stage Lines").is_some());
    h.click(Role::MenuItem, "Discard Lines");
    h.settle();
    assert!(h.find(Role::Dialog, "Discard changes?").is_some());
    h.click(Role::Button, "Cancel");
    h.settle();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "base\nalpha\nbravo\ncharlie\n"
    );
    h.click(Role::Button, "Stage Lines");
    // Staged lines remain visible as context on either side of the unstaged line.
    assert!(wait_until(&mut h, |h| has_label(h, "bravo")
        && h.find(Role::Button, "Stage Lines").is_none()
        && h.all(Role::CheckBox)
            .iter()
            .filter(|e| e.name() == Some("Select change"))
            .count()
            == 1));
    assert_eq!(
        git_stdout(&repo, &["show", ":file.txt"]),
        "base\nalpha\ncharlie\n"
    );
    if h.find(Role::RadioButton, "Staged").is_some() {
        h.click(Role::RadioButton, "Staged");
    } else {
        h.click(Role::Button, "Switch to Staged");
    }
    assert!(wait_until(&mut h, |h| has_label(h, "charlie")
        && !has_label(h, "bravo")));
    h.click(Role::Button, "Split");
    h.settle();
    check(&mut h, "charlie");
    assert!(h.find(Role::Button, "Unstage Lines").is_some());
    assert!(h.find(Role::Button, "Discard Lines").is_none());
    let point = h.get(Role::Label, "charlie").center();
    h.secondary_click_at(point);
    h.settle();
    assert!(h.find(Role::MenuItem, "Discard Lines").is_none());
    h.click(Role::MenuItem, "Unstage Lines");
    assert!(wait_until(&mut h, |h| has_label(h, "alpha")
        && !has_label(h, "charlie")));
    assert_eq!(git_stdout(&repo, &["show", ":file.txt"]), "base\nalpha\n");
}

#[test]
fn only_hovered_or_checked_changes_show_gutter_boxes() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let file = repo.join("file.txt");
    std::fs::write(&file, "context\nold\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(&file, "context\nnew\nextra\n").unwrap();
    for (width, height, theme, split) in [
        (900, 600, gitrill_ui::light(), false),
        (1280, 800, gitrill_ui::dark(), true),
    ] {
        let mut h = Harness::with(
            cpui_test::Setup::new().size(width, height).theme(theme),
            GitRillApp::for_test_open(repo.clone()),
        );
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Base")
            .is_some()));
        h.click(Role::Button, "Local Changes");
        assert!(wait_until(&mut h, |h| has_label(h, "extra")));
        if split {
            h.click(Role::Button, "Split");
        }
        h.settle();
        let context = h
            .all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some("context"))
            .unwrap()
            .center();
        h.move_to(context);
        h.settle();
        // Hidden controls retain their accessibility and keyboard targets. Check
        // actual pixels in the gutter instead of just counting accessible nodes.
        let gutter = h
            .all(Role::CheckBox)
            .into_iter()
            .find(|e| e.name() == Some("Select change"))
            .unwrap()
            .center()
            .0;
        let shown = |h: &Harness<GitRillApp>, name: &str| {
            let (_, y) = h.get(Role::Label, name).center();
            let image = h.snapshot();
            let pixel =
                |x: f32, y: f32| image.pixels[y as usize * image.width as usize + x as usize];
            let bg = pixel(gutter, y - 10.);
            (-9..=9).any(|dy| (-9..=9).any(|dx| pixel(gutter + dx as f32, y + dy as f32) != bg))
        };
        let pos = h.get(Role::Label, "new").center();
        assert!(!shown(&h, "new") && !shown(&h, "extra"));
        h.hover(Role::Label, "new");
        h.settle();
        assert!(shown(&h, "new") && !shown(&h, "extra"));
        if !split {
            assert!(!shown(&h, "old"));
        }
        assert_eq!(pos, h.get(Role::Label, "new").center());
        h.click_at((gutter, pos.1));
        h.hover(Role::Label, "extra");
        h.settle();
        assert!(shown(&h, "new") && shown(&h, "extra"));
        h.move_to(context);
        h.settle();
        assert!(shown(&h, "new") && !shown(&h, "extra"));
        h.click_at((gutter, pos.1));
        h.move_to(context);
        h.settle();
        assert!(!shown(&h, "new") && !shown(&h, "extra"));
    }
}
