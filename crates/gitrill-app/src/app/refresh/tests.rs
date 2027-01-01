use super::*;
use cpui_test::Harness;
use std::time::Duration;

fn git(root: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .current_dir(root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgSign=false"
            ])
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

fn open(app: &mut GitRillApp, root: &Path) {
    let snapshot = gitrill_state::load_snapshot(&Git::discover().unwrap(), root).unwrap();
    // No watcher can compensate for a dropped manual refresh.
    let mut repo = OpenRepo::new(snapshot, None);
    repo.session = request_id();
    app.repos.push(repo);
    app.show_repo(0);
}

fn fixture() -> (tempfile::TempDir, GitRillApp, PathBuf) {
    crate::translations::install_for_tests();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "Initial"]);
    let mut app = GitRillApp::for_test();
    open(&mut app, &root);
    (tmp, app, root)
}

fn receive(app: &GitRillApp) -> BackgroundResult {
    app.task_rx.recv_timeout(Duration::from_secs(15)).unwrap()
}

// Hold a real read after Git returns, before the main thread consumes it.
fn hold_working(app: &mut GitRillApp, w: &Waker) -> BackgroundResult {
    let batch = Arc::new(WorkingBatch {
        defaults: app.git_defaults(),
        git: Default::default(),
    });
    app.refresh_working(w, 0, batch);
    let result = receive(app);
    assert!(matches!(
        &result,
        BackgroundResult::WorkingLoaded { result: Ok(_), .. }
    ));
    result
}

#[test]
fn repeated_f5_during_working_read_loads_external_tag_and_file_once() {
    let (_tmp, mut app, root) = fixture();
    let w = Waker::new(|| {});
    git(&root, &["tag", "external"]);
    std::fs::write(root.join("scratch"), "edit").unwrap();
    let result = hold_working(&mut app, &w);
    let local = app.loading[&root].id;
    let mut h = Harness::new(app);
    for _ in 0..3 {
        h.shortcut(Shortcut::parse("f5").unwrap());
        assert_eq!(h.app.loading[&root].id, local);
    }
    h.app.handle_background(result, &w);
    assert!(
        h.app.loading.contains_key(&root),
        "F5 was lost after the working read"
    );
    let full = h.app.loading[&root].id;
    assert_ne!(full, local);
    let result = receive(&h.app);
    assert!(matches!(
        &result,
        BackgroundResult::RepoLoaded { result: Ok(_), .. }
    ));
    h.shortcut(Shortcut::parse("f5").unwrap());
    assert_eq!(h.app.loading[&root].id, full);
    h.app.handle_background(result, &w);
    assert!(h.app.loading.is_empty());
    let snapshot = &h.app.repos[0].snapshot;
    let cli = Git::discover().unwrap();
    assert_eq!(snapshot.tags, cli.tags(&snapshot.info).unwrap());
    assert_eq!(snapshot.tags[0].name, "external");
    assert_eq!(snapshot.changes, cli.status(&snapshot.info).unwrap());
    assert_eq!(snapshot.changes[0].path, "scratch");
}

#[test]
fn late_working_read_cannot_upgrade_or_consume_a_reopened_sessions_read() {
    let (_tmp, mut app, root) = fixture();
    let w = Waker::new(|| {});
    let previous_session = app.repos[0].session;
    let old = hold_working(&mut app, &w);
    app.start_refresh(&w, 0);
    let token = app.loading[&root].token.clone();
    app.close_repository();
    assert!(token.is_cancelled());
    open(&mut app, &root);
    std::fs::write(root.join("new"), "edit").unwrap();
    let fresh = hold_working(&mut app, &w);
    let id = app.loading[&root].id;
    app.handle_background(old, &w);
    app.apply_working(
        &w,
        id,
        root.clone(),
        previous_session,
        Err(GitError::Cancelled),
    );
    assert_eq!(app.loading[&root].id, id);
    assert_eq!(app.loading[&root].required, RefreshScope::WORKING_COPY);
    app.handle_background(fresh, &w);
    assert!(app.loading.is_empty());
    assert_eq!(app.repos[0].snapshot.changes[0].path, "new");
}

#[test]
fn post_write_snapshot_replaces_pending_f5_and_ignores_late_working_read() {
    let (_tmp, mut app, root) = fixture();
    let w = Waker::new(|| {});
    std::fs::write(root.join("staged"), "change").unwrap();
    let old = hold_working(&mut app, &w);
    let token = app.loading[&root].token.clone();
    app.start_refresh(&w, 0);
    app.spawn_mutation(&w, 0, MutationKind::Stage, |git, info| {
        git.stage_paths(info, &["staged".into()])
    });
    let done = receive(&app);
    assert!(matches!(
        &done,
        BackgroundResult::WriteDone { result: Ok(()), .. }
    ));
    app.handle_background(done, &w);
    assert!(token.is_cancelled());
    let id = app.loading[&root].id;
    assert_eq!(app.loading[&root].required, RefreshScope::ALL);
    app.handle_background(old, &w);
    app.start_refresh(&w, 0);
    assert_eq!(app.loading[&root].id, id);
    assert!(app.repos[0].working.mutating);
    let snapshot = receive(&app);
    app.handle_background(snapshot, &w);
    assert!(!app.repos[0].working.mutating);
    assert!(app.loading.is_empty());
    assert!(app.writes.is_empty());
    let current = &app.repos[0].snapshot;
    assert_eq!(
        current.changes,
        Git::discover().unwrap().status(&current.info).unwrap()
    );
    assert_ne!(current.changes[0].index, ChangeState::None);
}

#[test]
fn a_pending_open_and_f5_share_one_full_refresh_even_after_local_failure() {
    let (_tmp, mut app, root) = fixture();
    let w = Waker::new(|| {});
    let (id, _) = app.begin_load(&root, RefreshScope::WORKING_COPY);
    app.page = Page::Welcome;
    app.start_open(w.clone(), root.clone());
    assert_eq!(app.loading[&root].required, RefreshScope::ALL);
    app.start_refresh(&w, 0);
    app.apply_working(
        &w,
        id,
        root.clone(),
        app.repos[0].session,
        Err(GitError::Cancelled),
    );
    assert_ne!(app.loading[&root].id, id);
    let result = receive(&app);
    app.handle_background(result, &w);
    assert_eq!(app.page, Page::Repository);
    assert_eq!(app.repos.len(), 1);
    assert!(app.home.opening.is_empty());
    assert!(app.loading.is_empty());
}
