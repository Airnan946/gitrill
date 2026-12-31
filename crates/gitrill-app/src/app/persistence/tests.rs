use super::*;
use crate::app::tests::install_translations;
use cpui_test::{Harness, Role};

#[test]
fn scan_keeps_all_selected_repositories_across_restart() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let paths = (0..21)
        .map(|n| {
            let p = tmp.path().join(format!("repo{n:02}"));
            assert!(
                Command::new("git")
                    .arg("init")
                    .arg(&p)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
            p.canonicalize().unwrap()
        })
        .collect::<Vec<_>>();
    let dir = root.join("config");
    let mut app = GitRillApp::with_preferences_dir(None, None, Some(dir.clone()));
    app.prefs.workspaces.push(gitrill_state::WorkspaceGroup {
        name: "Work".into(),
        repos: vec![paths[15].clone()],
        ..Default::default()
    });
    app.prefs.favorites.insert(paths[3].clone());
    let mut h = Harness::new(app);
    for _ in 0..2 {
        let (id, _) = h
            .click(Role::Button, "Scan for repositories")
            .file_dialog
            .unwrap();
        h.ctx.input.file_dialog = Some((id, vec![root.clone()]));
        for _ in 0..600 {
            h.frame();
            if !h.all(Role::CheckBox).is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!h.all(Role::CheckBox).is_empty());
        h.click(Role::Button, "Add selected");
        h.frame();
    }
    drop(h);
    let restarted = GitRillApp::with_preferences_dir(None, None, Some(dir));
    assert_eq!(restarted.prefs.recent_repos.len(), 20);
    assert_eq!(restarted.library_index().paths.len(), 21);
    assert_eq!(restarted.prefs.workspaces[0].repos, [paths[15].clone()]);
    assert!(!restarted.prefs.default_repos.contains(&paths[15]));
    assert!(restarted.prefs.favorites.contains(&paths[3]));
    assert!(restarted.prefs.default_repos.contains(&paths[0]));
}

#[test]
fn corrupt_preferences_are_preserved_and_saving_is_blocked() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("preferences.json");
    std::fs::write(&file, b"{bad data").unwrap();
    let mut app = GitRillApp::with_preferences_dir(None, None, Some(tmp.path().to_owned()));
    assert_eq!(app.persistence.warning(), Some(READ_FAILED));
    app.prefs.auto_fetch = true;
    app.schedule_save(Some("toast-git-credentials-saved"));
    assert_eq!(app.pending_toast, Some(t!(READ_FAILED).to_string()));
    drop(app);
    assert_eq!(std::fs::read(file).unwrap(), b"{bad data");
}

#[test]
fn failed_save_never_claims_success_and_retry_preserves_input() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("config");
    let mut h = Harness::new(GitRillApp::with_preferences_dir(
        None,
        None,
        Some(dir.clone()),
    ));
    std::fs::write(&dir, "not a directory").unwrap();
    h.shortcut(Shortcut::command('p'));
    h.type_text("SSH & Credentials");
    h.click(Role::Button, "SSH & Credentials…");
    h.click(Role::TextInput, "Signing Key");
    h.type_text("test-key");
    h.click(Role::Button, "Save");
    for _ in 0..600 {
        h.frame();
        assert!(h.find(Role::Label, "Credential settings saved").is_none());
        if h.app.persistence.failed {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.app.persistence.warning(), Some(WRITE_FAILED));
    assert_eq!(std::fs::read_to_string(&dir).unwrap(), "not a directory");
    std::fs::remove_file(&dir).unwrap();
    h.app.schedule_save(Some("toast-git-credentials-saved"));
    for _ in 0..600 {
        h.frame();
        if h.find(Role::Label, "Credential settings saved").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(h.find(Role::Label, "Credential settings saved").is_some());
    assert_eq!(h.app.persistence.warning(), None);
    assert_eq!(
        Preferences::try_load_from(&dir)
            .unwrap()
            .signing_key
            .as_deref(),
        Some("test-key")
    );
}

#[test]
fn typing_coalesces_and_exit_flushes_the_latest_revision_after_a_pending_write() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_owned();
    let mut h = Harness::new(GitRillApp::with_preferences_dir(
        None,
        None,
        Some(dir.clone()),
    ));
    for n in 0..128 {
        h.app.prefs.signing_key = Some(format!("key-{n}"));
        h.app.save_preferences();
    }
    assert!(h.app.persistence.due.is_some());
    assert!(h.app.persistence.writing.is_none());
    h.app.persistence.due = Some(Instant::now());
    h.frame();
    assert!(h.app.persistence.writing.is_some());
    h.app.prefs.signing_key = Some("last edit".into());
    h.app.save_preferences();
    drop(h);
    assert_eq!(
        Preferences::try_load_from(&dir)
            .unwrap()
            .signing_key
            .as_deref(),
        Some("last edit")
    );
}

#[test]
fn abrupt_exit_during_debounce_leaves_last_saved_preferences_intact() {
    const CHILD: &str = "GITRILL_TEST_ABRUPT_EXIT";
    if let Some(dir) = std::env::var_os(CHILD) {
        let mut app = GitRillApp::with_preferences_dir(None, None, Some(PathBuf::from(dir)));
        assert_eq!(app.prefs.language.as_deref(), Some("zh-TW"));
        app.prefs.language = Some("zh-CN".to_owned());
        app.save_preferences();
        std::process::exit(17);
    }
    let tmp = tempfile::tempdir().unwrap();
    let saved = Preferences {
        language: Some("zh-TW".into()),
        ..Default::default()
    };
    saved.save_to(tmp.path()).unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "app::persistence::tests::abrupt_exit_during_debounce_leaves_last_saved_preferences_intact"])
        .env(CHILD, tmp.path())
        .output().unwrap().status;
    assert_eq!(status.code(), Some(17));
    assert_eq!(Preferences::try_load_from(tmp.path()).unwrap(), saved);
}
