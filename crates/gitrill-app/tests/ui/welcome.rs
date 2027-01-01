use super::*;

#[test]
fn welcome_opens_disposable_example_and_navigates_views() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let mut h = Harness::new(GitRillApp::for_test());
    h.click(Role::Button, "Open sample repository");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Highlight matches in search results")
        .is_some()));
    h.click(Role::Button, "Compare revisions");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Swap revisions")
        .is_some()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "A src/NotesList.tsx")
        .is_some()));
    h.click(Role::Button, "Swap revisions");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "D src/NotesList.tsx")
        .is_some()));
    h.click(Role::Button, "Settings");
    assert!(h.find(Role::Dialog, "Settings").is_some());
    h.click(Role::Button, "Close");
    assert!(h.find(Role::Button, "D src/NotesList.tsx").is_some());
    h.click(Role::Button, "Stashes");
    assert!(wait_until(&mut h, |h| h.all(Role::Button).iter().any(
        |b| b
            .name()
            .is_some_and(|s| s.contains("Polish the editor toolbar"))
    )));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "M src/editor.css")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    h.click(Role::Button, "Local Changes menu");
    h.click(Role::MenuItem, "Discard all changes");
    assert!(h.find(Role::Dialog, "Discard all changes").is_some());
    h.key(cpui::Key::Escape);
    assert!(h.find(Role::Button, "Local Changes menu").is_some());
    h.click(Role::Button, "Welcome");
    assert!(h.find(Role::Button, "CloudNotes").is_some());
}

#[test]
fn welcome_has_open_repository_action() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let mut h = Harness::new(GitRillApp::for_test());
    assert!(h.find(Role::Button, "Open Repository…").is_some());
    assert!(
        h.find(Role::Heading, "Open your first repository")
            .is_some()
    );
    h.click(Role::Button, "Keyboard shortcuts");
    assert!(h.find(Role::Dialog, "Settings").is_some());
    h.click(Role::Button, "Close");
    assert!(
        h.find(Role::Heading, "Open your first repository")
            .is_some()
    );
}

#[test]
fn switches_recent_repositories_from_the_header() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first-repo");
    let second = dir.path().join("second-repo");
    init_repo_with_history(&first, "First main subject", "First feature subject");
    init_repo_with_history(&second, "Second main subject", "Second feature subject");

    let mut harness = Harness::new(GitRillApp::for_test_open_many(vec![first, second]));
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "Refresh")
        .is_some()));
    harness.click(Role::Button, "Welcome");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "first-repo").is_some()
                && h.find(Role::Button, "second-repo").is_some()
        }),
        "both repositories should be in the library"
    );

    harness.click(Role::Button, "first-repo");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "First main subject").is_some()
        }),
        "first repository should show its history"
    );
    harness.click(Role::Button, "first-repo");
    harness.click(Role::MenuItem, "second-repo");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Second main subject").is_some()
        }),
        "second repository should show its history"
    );
}

#[test]
fn workspaces_dialog_groups_repositories_on_welcome_page() {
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
    harness.type_text("Manage groups");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Manage groups…").is_some()
        }),
        "workspaces action should be listed"
    );
    harness.click(Role::Button, "Manage groups…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Manage groups").is_some()
        }),
        "workspaces dialog should open"
    );
    harness.click(Role::TextInput, "Group name");
    harness.type_text("CloudNotes-Integration-Verification-Release-Review-Team-0");
    harness.frame();
    harness.click(Role::Button, "Move current repository to group");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Moved to group"))
                && h.find(
                    Role::Button,
                    "View CloudNotes-Integration-Verification-Release-Review-Team-0",
                )
                .is_some()
                && h.find(
                    Role::Button,
                    "Delete CloudNotes-Integration-Verification-Release-Review-Team-0",
                )
                .is_some()
        }),
        "workspace should be created with the current repository"
    );
    harness.resize(900, 600);
    harness.frame();
    let r = harness
        .get(
            Role::Button,
            "Delete CloudNotes-Integration-Verification-Release-Review-Team-0",
        )
        .rect();
    assert!(r.x + r.w <= 706., "{r:?}");
    harness.click(
        Role::Button,
        "View CloudNotes-Integration-Verification-Release-Review-Team-0",
    );
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Manage groups").is_none()
        }),
        "workspaces dialog should close"
    );
    let canonical = std::fs::canonicalize(&repo).unwrap();
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Change group for repo (currently CloudNotes-Integration-Verification-Release-Review-Team-0)")
                .is_some()
                && h.find(
                    Role::Button,
                    canonical.file_name().unwrap().to_str().unwrap(),
                )
                .is_some()
        }),
        "welcome page should show the workspace group"
    );
}

#[cfg(unix)]
#[test]
fn initialize_readme_rejects_a_dangling_link_before_creating_git_metadata() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("new project");
    std::fs::create_dir(&dest).unwrap();
    let link = dest.join("README.md");
    let outside = dir.path().join("outside");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    let mut h = Harness::new(GitRillApp::for_test());
    h.click(Role::Button, "Initialize Repository…");
    h.click(Role::CheckBox, "Create README.md and initial commit");
    h.click(Role::TextInput, "Destination folder");
    h.type_text(dest.to_str().unwrap());
    h.frame();
    h.click(Role::Button, "Initialize");
    assert!(wait_until(&mut h, |h| {
        dest.join(".git").exists() || h.find(Role::TextInput, "Destination folder").is_some()
    }));
    assert!(!dest.join(".git").exists());
    assert!(link.is_symlink());
    assert!(!outside.exists());
    h.click(Role::CheckBox, "Create README.md and initial commit");
    h.click(Role::Button, "Initialize");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Refresh")
        .is_some()));
    assert!(dest.join(".git").is_dir());
    assert!(link.is_symlink());
    assert!(!outside.exists());
}

#[test]
fn welcome_initializes_and_clones_local_repositories() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    init_repo_with_history(&source, "Main work", "Topic work");
    for clone in [false, true] {
        let mut h = Harness::new(GitRillApp::for_test());
        let dest = dir.path().join(if clone {
            "copy with spaces"
        } else {
            "new project"
        });
        h.click(
            Role::Button,
            if clone {
                "Clone Repository…"
            } else {
                "Initialize Repository…"
            },
        );
        if clone {
            h.click(Role::TextInput, "Repository URL or local path");
            h.type_text(source.to_str().unwrap());
            h.click(Role::TextInput, "Branch (optional)");
            h.type_text("feature");
        }
        if !clone {
            h.click(Role::CheckBox, "Create README.md and initial commit");
        }
        if clone {
            h.click(Role::TextInput, "Parent folder");
            h.type_text(dir.path().to_str().unwrap());
            h.click(Role::TextInput, "Local name");
            h.type_text("copy with spaces");
            h.click(Role::TextInput, "Extra options");
            h.type_text("--single-branch --no-tags");
        } else {
            h.click(Role::TextInput, "Destination folder");
            h.type_text(dest.to_str().unwrap());
        }
        h.frame();
        h.click(Role::Button, if clone { "Clone" } else { "Initialize" });
        assert!(
            wait_until(&mut h, |h| h.find(Role::Button, "Refresh").is_some()),
            "created repository should open"
        );
        assert!(dest.join(".git").is_dir());
        if !clone {
            assert_eq!(
                git_stdout(&dest, &["branch", "--show-current"]).trim(),
                "main"
            );
            assert_eq!(
                std::fs::read_to_string(dest.join("README.md")).unwrap(),
                "# new project\n"
            );
            assert_eq!(
                git_stdout(&dest, &["log", "-1", "--format=%s"]).trim(),
                "Initial commit"
            );
        }
        if clone {
            assert!(h.find(Role::Button, "Topic work").is_some());
            assert_eq!(
                git_stdout(&dest, &["config", "remote.origin.tagOpt"]).trim(),
                "--no-tags"
            );
            assert_eq!(
                git_stdout(&dest, &["branch", "--show-current"]).trim(),
                "feature"
            );
        }
    }
}

#[test]
fn welcome_retry_opens_a_previously_missing_repository() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("newrepo");
    let mut h = Harness::new(GitRillApp::for_test_open(root.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Dialog, "Could not open repository")
        .is_some()));
    init_repo_with_history(&root, "Recovered work", "Topic work");
    h.click(Role::Button, "Retry");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Recovered work")
        .is_some()));
}

#[test]
fn welcome_forgets_last_open_repository_without_deleting_files() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("desknotes");
    init_repo_with_history(&root, "Main work", "Topic work");
    let head = git_stdout(&root, &["rev-parse", "HEAD"]);
    let mut h = Harness::new(GitRillApp::for_test_open(root.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main work")
        .is_some()));
    h.click(Role::Button, "Welcome");
    h.click(Role::Button, "More actions");
    h.click(Role::MenuItem, "Remove from repository list");
    h.click(Role::Button, "Cancel");
    assert!(h.find(Role::Button, "desknotes").is_some());
    h.click(Role::Button, "More actions");
    h.click(Role::MenuItem, "Remove from repository list");
    h.click(Role::Button, "Confirm");
    h.frame();
    assert!(h.find(Role::Button, "desknotes").is_none());
    assert!(
        h.find(Role::Heading, "Open your first repository")
            .is_some()
    );
    assert_eq!(git_stdout(&root, &["rev-parse", "HEAD"]), head);
}

#[test]
fn welcome_manages_favorites_groups_and_search() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("desknotes");
    init_repo_with_history(&root, "Main work", "Topic work");
    let mut h = Harness::new(GitRillApp::for_test_open(root.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Main work")
        .is_some()));
    h.frame();
    let refs = h.get(Role::TextInput, "Filter branches or tags").rect();
    let compare = h.get(Role::Button, "Compare revisions").rect();
    h.click(Role::Button, "Welcome");
    h.frame();
    let search = h.get(Role::TextInput, "Search name or path").rect();
    let all = h.get(Role::Button, "All repositories").rect();
    let favorites = h.get(Role::Button, "Favorites").rect();
    assert_eq!(all.y + all.h / 2., 27.);
    assert_eq!(all.y, favorites.y);
    assert!(all.x + all.w <= favorites.x);
    assert_eq!(favorites.x + favorites.w, compare.x + compare.w);
    assert!(favorites.y + favorites.h < search.y);
    assert_eq!(
        (search.x, search.y, search.w, search.h),
        (refs.x, refs.y, refs.w, refs.h)
    );
    let open = h.get(Role::Button, "Open Repository…").rect();
    assert!(search.x + search.w < open.x);
    assert_eq!(favorites.y + favorites.h / 2., open.y + open.h / 2.);
    for action in [
        "Scan for repositories",
        "Clone Repository…",
        "Initialize Repository…",
    ] {
        let rect = h.get(Role::Button, action).rect();
        assert_eq!(rect.y + rect.h / 2., open.y + open.h / 2.);
        assert!(rect.x + rect.w <= open.x);
    }
    let empty_star = h.get(Role::Button, "Add to favorites").rect();
    h.click(Role::Button, "Add to favorites");
    h.settle();
    let filled_star = h.get(Role::Button, "Remove from favorites").rect();
    assert_eq!(empty_star, filled_star);
    assert_eq!(filled_star.w, filled_star.h);
    h.click(Role::Button, "Favorites");
    assert!(h.find(Role::Button, "desknotes").is_some());
    h.click(Role::Button, "Remove from favorites");
    assert!(h.find(Role::Button, "desknotes").is_none());
    h.click(Role::Button, "All repositories");
    h.click(Role::Button, "New group");
    h.click(Role::TextInput, "Group name");
    h.type_text("Desktop");
    h.click(
        Role::CheckBox,
        &root.canonicalize().unwrap().display().to_string(),
    );
    h.click(Role::Button, "New group");
    assert!(h.find(Role::Button, "Desktop").is_some());
    assert!(h.find(Role::Button, "desknotes").is_some());
    h.shortcut(Shortcut::command('f'));
    h.type_text("missing-folder");
    assert!(h.find(Role::Button, "desknotes").is_none());
    assert_inline_buttons(&mut h, "Search name or path", &["Clear search text"]);
    h.click(Role::Button, "Clear search text");
    h.frame();
    assert!(h.find(Role::Button, "desknotes").is_some());
}

#[test]
fn welcome_folder_picker_retry_drop_and_selected_scan() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for name in ["first", "second", "third"] {
        init_repo_with_history(&root.join(name), &format!("Work {name}"), "Other");
    }
    let mut h = Harness::new(GitRillApp::for_test());
    h.click(Role::Button, "Open Repository…");
    h.click(Role::TextInput, "Local path");
    h.type_text(root.to_str().unwrap());
    h.click(Role::Button, "Open repository");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Retry")
        .is_some()));
    let (id, dialog) = h.click(Role::Button, "Choose folder").file_dialog.unwrap();
    assert_eq!(dialog.kind, cpui::FileDialogKind::OpenFolder);
    h.ctx.input.file_dialog = Some((id, vec![root.join("first")]));
    h.frame();
    h.click(Role::Button, "Open repository");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Work first")
        .is_some()));
    h.click(Role::Button, "Welcome");
    let (id, dialog) = h
        .click(Role::Button, "Scan for repositories")
        .file_dialog
        .unwrap();
    assert_eq!(dialog.kind, cpui::FileDialogKind::OpenFolder);
    h.ctx.input.file_dialog = Some((id, vec![root.clone()]));
    let third = root.join("third");
    assert!(wait_until(&mut h, |h| h
        .find(Role::CheckBox, third.to_str().unwrap())
        .is_some()));
    let (_, dialog) = h.click(Role::Button, "Choose folder").file_dialog.unwrap();
    assert_eq!(dialog.kind, cpui::FileDialogKind::OpenFolder);
    h.click(Role::CheckBox, third.to_str().unwrap());
    h.click(Role::Button, "Add selected");
    h.frame();
    assert!(h.find(Role::Button, "second").is_some());
    assert!(h.find(Role::Button, "third").is_none());
    h.ctx.input.dropped = vec![third];
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Work third")
        .is_some()));
}

#[test]
fn welcome_trust_is_session_only_unless_checked() {
    // Exercise Git ownership protection in an isolated child, never the user's global config.
    if std::env::var_os("GITRILL_TEST_OWNER_ROOT").is_none() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["session", "persistent"] {
            let root = tmp.path().join(name);
            init_repo_with_history(&root, name, "Other");
            std::fs::create_dir(root.join("nested")).unwrap();
        }
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "welcome::welcome_trust_is_session_only_unless_checked",
            ])
            .env("GITRILL_TEST_OWNER_ROOT", tmp.path())
            .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", tmp.path().join("config"))
            .status()
            .unwrap();
        assert!(status.success());
        // The harness also exits successfully when an exact filter matches no tests.
        assert!(tmp.path().join("config").is_file());
        return;
    }
    let tmp = std::path::PathBuf::from(std::env::var_os("GITRILL_TEST_OWNER_ROOT").unwrap());
    let config = tmp.join("config");
    assert_eq!(std::env::var_os("GIT_CONFIG_GLOBAL").unwrap(), config);
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    for name in ["session", "persistent"] {
        let root = tmp.join(name).canonicalize().unwrap();
        let mut h = Harness::new(GitRillApp::for_test_open(root.join("nested")));
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Trust and open")
            .is_some()));
        if name == "persistent" {
            h.click(Role::CheckBox, "Always trust this directory");
        }
        h.click(Role::Button, "Trust and open");
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Refresh")
            .is_some()));
        assert_eq!(
            std::fs::read_to_string(&config)
                .unwrap_or_default()
                .contains(&gitrill_git::normalize_safe_directory(&root)),
            name == "persistent"
        );
        let mut fresh = Harness::new(GitRillApp::for_test_open(root));
        assert!(wait_until(&mut fresh, |h| h
            .find(
                Role::Button,
                if name == "session" {
                    "Trust and open"
                } else {
                    "Refresh"
                }
            )
            .is_some()));
    }
}

#[test]
fn welcome_clone_cancel_keeps_draft_for_retry() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source");
    init_repo_with_history(&source, "After retry", "Other");
    let dest = tmp.path().join("copy");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut h = Harness::new(GitRillApp::for_test());
    h.click(Role::Button, "Clone Repository…");
    h.click(Role::TextInput, "Repository URL or local path");
    h.type_text(&format!("git://{}/slow", listener.local_addr().unwrap()));
    h.click(Role::TextInput, "Parent folder");
    h.type_text(tmp.path().to_str().unwrap());
    h.click(Role::TextInput, "Local name");
    h.type_text("copy");
    h.click(Role::Button, "Clone");
    let mut stream = None;
    assert!(wait_until(&mut h, |_| {
        stream = listener.accept().ok();
        stream.is_some()
    }));
    h.click(Role::Button, "Cancel clone");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Clone")
        .is_some()));
    assert!(!dest.exists());
    h.click(Role::TextInput, "Repository URL or local path");
    h.shortcut(Shortcut::command('a'));
    h.type_text(source.to_str().unwrap());
    h.click(Role::Button, "Clone");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "After retry")
        .is_some()));
    assert!(dest.join(".git").is_dir());
}

#[test]
fn welcome_auto_groups_open_and_clone_with_inferred_name() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let parent = root.join("projects");
    let source = root.join("demo");
    init_repo_with_history(&source, "Origin commit", "Topic");
    init_repo_with_history(&parent.join("local"), "Local commit", "Topic");
    let mut h = Harness::new(GitRillApp::for_test_open(source.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Origin commit")
        .is_some()));
    h.click(Role::Button, "Welcome");
    h.click(Role::Button, "New group");
    h.click(Role::TextInput, "Group name");
    h.type_text("Projects");
    h.click(Role::TextInput, "Clone folder");
    h.type_text(parent.to_str().unwrap());
    h.click(Role::Button, "New group");
    h.click(Role::Button, "Open Repository…");
    h.type_text(parent.join("local").to_str().unwrap());
    h.click(Role::Button, "Open repository");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Local commit")
        .is_some()));
    h.click(Role::Button, "Welcome");
    h.click(Role::Button, "Projects");
    assert!(h.find(Role::Button, "local").is_some());
    h.click(Role::Button, "Clone Repository…");
    h.type_text(source.to_str().unwrap());
    h.click(Role::Button, "Clone");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Origin commit")
        .is_some()));
    assert!(parent.join("demo/.git").is_dir());
    h.click(Role::Button, "Welcome");
    h.click(Role::Button, "Projects");
    assert!(h.find(Role::Button, "demo").is_some());
    assert!(h.find(Role::Button, "local").is_some());
}

#[test]
fn welcome_switches_groups_from_the_repository_row() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("notes");
    init_repo_with_history(&root, "Notes commit", "Topic");
    let mut h = Harness::new(GitRillApp::for_test_open(root));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Notes commit")
        .is_some()));
    h.click(Role::Button, "Welcome");
    h.click(Role::Button, "Default group");
    assert!(h.find(Role::Button, "notes").is_some());
    h.click(Role::Button, "New group");
    h.click(Role::TextInput, "Group name");
    h.type_text("Personal");
    h.click(Role::Button, "New group");
    h.click(Role::Button, "All repositories");
    h.click(
        Role::Button,
        "Change group for notes (currently Default group)",
    );
    h.click(Role::MenuItem, "Personal");
    h.click(Role::Button, "Default group");
    assert!(h.find(Role::Button, "notes").is_none());
    h.click(Role::Button, "Personal");
    h.click(Role::Button, "Change group for notes (currently Personal)");
    h.click(Role::MenuItem, "Default group");
    h.click(Role::Button, "Default group");
    assert!(h.find(Role::Button, "notes").is_some());
    h.click(
        Role::Button,
        "Change group for notes (currently Default group)",
    );
    h.click(Role::MenuItem, "Personal");
    h.click(Role::Button, "Manage groups");
    h.click(Role::Button, "Delete Personal");
    h.click(Role::Button, "Confirm");
    h.click(Role::Button, "Cancel");
    h.click(Role::Button, "Default group");
    assert!(h.find(Role::Button, "Personal").is_none());
    assert!(
        h.find(
            Role::Button,
            "Change group for notes (currently Default group)"
        )
        .is_some()
    );
}
