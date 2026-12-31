use super::*;

#[test]
fn archive_and_format_patch_dialogs_create_files() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "content\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Archive base"]);
    let archive = dir.path().join("out.zip");
    let patch = dir.path().join("out.patch");

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Archive base").is_some()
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
    harness.type_text("Create Archive");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Create Archive…").is_some()
        }),
        "Create Archive action should be listed"
    );
    harness.click(Role::Button, "Create Archive…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Create Archive").is_some()
        }),
        "archive dialog should open"
    );
    harness.click(Role::TextInput, "Output File");
    harness.type_text(archive.to_str().unwrap());
    assert!(wait_until(&mut harness, |h| !h
        .get(Role::Button, "Create")
        .node
        .is_disabled()));
    harness.click(Role::Button, "Create");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Archive created"))
        }),
        "archive creation should report completion"
    );
    assert!(std::fs::read(&archive).unwrap().starts_with(b"PK"));

    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should reopen"
    );
    harness.type_text("Format Patch");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Format Patch…").is_some()
        }),
        "Format Patch action should be listed"
    );
    harness.click(Role::Button, "Format Patch…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Format Patch").is_some()
        }),
        "format patch dialog should open"
    );
    harness.click(Role::TextInput, "Output File");
    harness.type_text(patch.to_str().unwrap());
    assert!(wait_until(&mut harness, |h| !h
        .get(Role::Button, "Create")
        .node
        .is_disabled()));
    harness.click(Role::Button, "Create");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Patch file created"))
        }),
        "format patch creation should report completion"
    );
    assert!(
        std::fs::read_to_string(&patch)
            .unwrap()
            .contains("Subject: [PATCH] Archive base")
    );
}

#[test]
fn patch_probe_retries_a_long_path_at_both_sizes_and_scales() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main", "Other");
    cpui::i18n::set_language("zh-CN");
    for (width, height) in [(900, 600), (1280, 800)] {
        for (scale, theme) in [(1., gitrill_ui::light()), (2., gitrill_ui::dark())] {
            let patch = dir
                .path()
                .join(format!("{}-{width}-{scale}.patch", "项目 补丁 ".repeat(10)));
            let mut h = Harness::with(
                cpui_test::Setup::new()
                    .size(width, height)
                    .scale(scale)
                    .theme(theme),
                GitRillApp::for_test_open(repo.clone()),
            );
            assert!(wait_until(&mut h, |h| h
                .find(Role::Button, "Main")
                .is_some()));
            h.shortcut(Shortcut::command('p'));
            h.type_text("应用补丁");
            h.click(Role::Button, "应用补丁…");
            h.click(Role::TextInput, "补丁文件");
            h.type_text(patch.to_str().unwrap());
            assert!(wait_until(&mut h, |h| h
                .find(Role::Button, "重试")
                .is_some()));
            assert!(h.get(Role::Button, "应用").node.is_disabled());
            std::fs::write(&patch, "sample").unwrap();
            h.click(Role::Button, "重试");
            assert!(wait_until(&mut h, |h| !h
                .get(Role::Button, "应用")
                .node
                .is_disabled()));
            h.key(cpui::Key::Escape);
            assert!(wait_until(&mut h, |h| h
                .find(Role::TextInput, "补丁文件")
                .is_none()));
        }
    }
    cpui::i18n::set_language("en-US");
}

#[test]
fn apply_patch_dialog_applies_mailbox_patch() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "base\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("file.txt"), "feature\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Feature patch"]);
    let patch = dir.path().join("feature.patch");
    std::fs::write(
        &patch,
        git_stdout(&repo, &["format-patch", "-1", "--stdout"]),
    )
    .unwrap();
    run_git(&repo, &["reset", "--hard", "HEAD~1"]);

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
    harness.type_text("Apply Patch");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Apply Patch…").is_some()
        }),
        "Apply Patch action should be listed"
    );
    harness.click(Role::Button, "Apply Patch…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Apply Patch").is_some()
        }),
        "apply patch dialog should open"
    );
    harness.click(Role::TextInput, "Patch File");
    harness.type_text(patch.to_str().unwrap());
    assert!(wait_until(&mut harness, |h| !h
        .get(Role::Button, "Apply")
        .node
        .is_disabled()));
    harness.click(Role::Button, "Apply");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Mailbox patches applied"))
        }),
        "patch application should report completion"
    );
    assert_eq!(
        git_stdout(&repo, &["log", "-1", "--format=%s"]).trim(),
        "Feature patch"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("file.txt")).unwrap(),
        "feature\n"
    );
}

#[test]
fn archive_picker_keeps_draft_and_requires_explicit_overwrite() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("repo");
    init_repo_with_history(&root, "Main", "Other");
    let out = d
        .path()
        .join("long path with spaces ".repeat(7).trim_end())
        .join("file.zip");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(&out, "keep").unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(root));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main")
        .is_some()));
    h.shortcut(Shortcut::command('p'));
    h.type_text("Create Archive");
    h.click(Role::Button, "Create Archive…");
    let (id, dialog) = h.click(Role::Button, "Browse…").file_dialog.unwrap();
    assert_eq!(dialog.kind, cpui::FileDialogKind::SaveFile);
    #[cfg(unix)]
    let id = {
        // A regular file cannot serve as an output directory. An existence
        // check alone also returns false for ENOTDIR.
        h.ctx.input.file_dialog = Some((id, vec![out.join("nested.zip")]));
        assert!(wait_until(&mut h, |h| {
            has_label(h, "Choose a writable file path")
                || !h.get(Role::Button, "Create").node.is_disabled()
        }));
        assert!(h.get(Role::Button, "Create").node.is_disabled());
        h.click(Role::Button, "Browse…").file_dialog.unwrap().0
    };
    h.ctx.input.file_dialog = Some((id, vec![out.clone()]));
    assert!(wait_until(&mut h, |h| h
        .find(Role::CheckBox, "Overwrite existing file")
        .is_some()));
    h.click(Role::Button, "Create");
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");
    h.click(Role::CheckBox, "Overwrite existing file");
    h.click(Role::Button, "Create");
    assert!(wait_until(&mut h, |h| has_label(h, "Archive created")));
    assert!(std::fs::read(out).unwrap().starts_with(b"PK"));
}
