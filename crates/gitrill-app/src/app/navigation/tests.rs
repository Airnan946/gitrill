use super::super::*;
use cpui_test::{Harness, Role};
use std::time::Duration;

use crate::app::tests::install_translations;

fn repository(parent: &Path, name: &str) -> PathBuf {
    let root = parent.join(name);
    std::fs::create_dir(&root).unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    git(&root, &["commit", "--allow-empty", "-m", "Initial"]);
    root.canonicalize().unwrap()
}

// Pause delivery after a real snapshot read. Other results, such as detail
// reads from the current session, must still be allowed through.
fn held_open(app: &mut GitRillApp, path: &Path, waker: &Waker) -> BackgroundResult {
    app.start_open(waker.clone(), path.to_owned());
    loop {
        let result = app.task_rx.recv_timeout(Duration::from_secs(15)).unwrap();
        if matches!(&result, BackgroundResult::RepoLoaded {request_path, ..} if request_path == path)
        {
            return result;
        }
        app.handle_background(result, waker);
    }
}

#[test]
fn last_open_wins_in_both_completion_orders() {
    let tmp = tempfile::tempdir().unwrap();
    let a = repository(tmp.path(), "first");
    let b = repository(tmp.path(), "last");
    let w = Waker::new(|| {});
    for reverse in [true, false] {
        let mut app = GitRillApp::for_test();
        let first = held_open(&mut app, &a, &w);
        let last = held_open(&mut app, &b, &w);
        if reverse {
            app.handle_background(last, &w);
            app.handle_background(first, &w);
        } else {
            app.handle_background(first, &w);
            assert_eq!(app.page, Page::Welcome);
            app.handle_background(last, &w);
        }
        assert_eq!(app.active_repo().unwrap().path, b);
        assert_eq!(app.repos.len(), 1);
        assert_eq!(app.prefs.recent_repos.len(), 2);
        assert_eq!(app.prefs.recent_repos, &[b.clone(), a.clone()]);
    }
}

#[test]
fn late_opens_preserve_navigation_and_never_retarget_dialogs() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let a = repository(tmp.path(), "first");
    let b = repository(tmp.path(), "last");
    let w = Waker::new(|| {});
    let mut app = GitRillApp::for_test();
    let first = held_open(&mut app, &a, &w);
    app.handle_background(first, &w);
    app.prefs.custom_actions.push(CustomAction {
        name: "Probe".into(),
        command: "git rev-parse --show-toplevel > probe.txt".into(),
    });
    let mut h = Harness::new(app);
    let late = held_open(&mut h.app, &b, &w);
    h.click(Role::Button, "Welcome");
    h.app.handle_background(late, &w);
    h.frame();
    assert_eq!(h.app.page, Page::Welcome);
    h.click(Role::Button, "first");
    let late = held_open(&mut h.app, &a, &w);
    h.click(Role::Button, "first");
    h.click(Role::MenuItem, "last");
    h.app.handle_background(late, &w);
    wait_for_repo(&mut h, &b);

    for title in [
        "GitFlow",
        "Git Bisect",
        "Compare revisions",
        "Repository Statistics",
        "Custom Actions",
    ] {
        let other = if h.app.active_repo().unwrap().path == a {
            &b
        } else {
            &a
        };
        let late = held_open(&mut h.app, other, &w);
        h.shortcut(Shortcut::command('p'));
        h.type_text(title);
        h.click(Role::Button, &format!("{title}…"));
        assert!(h.find(Role::Dialog, title).is_some());
        h.app.handle_background(late, &w);
        h.frame();
        assert_eq!(h.app.active_repo().unwrap().path, *other);
        assert!(h.find(Role::Dialog, title).is_none(), "stale {title}");
    }
    // A new session at the same path also invalidates a draft.
    h.shortcut(Shortcut::command('p'));
    h.type_text("Custom Actions");
    h.click(Role::Button, "Custom Actions…");
    assert!(h.find(Role::Button, "Run Probe").is_some());
    let old = h.app.active_repo().unwrap().path.clone();
    h.app.close_repository();
    let reopened = held_open(&mut h.app, &old, &w);
    h.app.handle_background(reopened, &w);
    h.frame();
    assert!(h.find(Role::Button, "Run Probe").is_none());
    h.shortcut(Shortcut::command('p'));
    h.type_text("Custom Actions");
    h.click(Role::Button, "Custom Actions…");
    h.click(Role::Button, "Run Probe");
    for _ in 0..600 {
        h.frame();
        if h.app.writes.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let written = std::fs::read_to_string(old.join("probe.txt")).unwrap();
    assert_eq!(Path::new(written.trim()).canonicalize().unwrap(), old);
    assert!(!b.join("probe.txt").exists());
}

fn git(root: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{:?}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

#[test]
fn refreshed_head_never_retargets_amend_or_erases_drafts() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "amend");
    std::fs::write(root.join("note"), "one").unwrap();
    git(&root, &["add", "note"]);
    git(&root, &["commit", "-m", "Original", "-m", "Original body"]);
    std::fs::write(root.join("scratch"), "draft").unwrap();
    let old = git(&root, &["rev-parse", "HEAD"]);
    let w = Waker::new(|| {});
    let mut app = GitRillApp::for_test();
    let first = held_open(&mut app, &root, &w);
    app.handle_background(first, &w);
    app.repos[0].commit_message = "Regular draft".into();
    let mut h = Harness::new(app);
    for _ in 0..600 {
        h.frame();
        if h.app.repos[0].detail.detail.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    h.click(Role::Button, "Local Changes");
    h.click(Role::CheckBox, "Amend last commit");
    assert!(h.app.repos[0].commit_message.contains("Original body"));
    h.app.repos[0].commit_message = "My amend draft".into();
    std::fs::write(root.join("note"), "two").unwrap();
    git(&root, &["commit", "-am", "External", "-m", "New body"]);
    let new = git(&root, &["rev-parse", "HEAD"]);
    let refresh = held_open(&mut h.app, &root, &w);
    h.app.handle_background(refresh, &w);
    h.frame();
    let amend = h.get(Role::Button, "Amend");
    if !amend.node.is_disabled() {
        h.click(Role::Button, "Amend");
        for _ in 0..600 {
            h.frame();
            if h.app.writes.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), new);
    assert!(amend.node.is_disabled());
    assert_eq!(
        git(&root, &["show", "-s", "--format=%B"]),
        "External\n\nNew body"
    );
    assert_eq!(h.app.repos[0].commit_message, "My amend draft");
    for sha in [&old, &new] {
        assert!(
            h.all(Role::Label)
                .iter()
                .any(|l| l.name().is_some_and(|s| s.contains(&sha[..8])))
        );
    }
    h.click(Role::CheckBox, "Amend last commit");
    assert_eq!(h.app.repos[0].commit_message, "Regular draft");
    h.click(Role::CheckBox, "Amend last commit");
    h.app.repos[0].commit_message = "Reviewed new HEAD".into();
    h.frame();
    assert!(!h.get(Role::Button, "Amend").node.is_disabled());
    h.click(Role::Button, "Amend");
    for _ in 0..600 {
        h.frame();
        if h.app.writes.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        git(&root, &["show", "-s", "--format=%s"]),
        "Reviewed new HEAD"
    );
    assert!(h.app.repos[0].commit_message.is_empty());
}

#[test]
fn amend_requires_refresh_and_reselection_even_at_same_commit() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "amend-branch");
    std::fs::write(root.join("scratch"), "draft").unwrap();
    let mut app = GitRillApp::for_test();
    let w = Waker::new(|| {});
    let first = held_open(&mut app, &root, &w);
    app.handle_background(first, &w);
    let mut h = Harness::with(
        cpui_test::Setup::new()
            .size(900, 600)
            .theme(gitrill_ui::dark()),
        app,
    );
    h.click(Role::Button, "Local Changes");
    h.click(Role::CheckBox, "Amend last commit");
    h.app.repos[0].commit_message = "Untouched".into();

    let (id, _) = h.app.begin_load(&root, gitrill_state::RefreshScope::ALL);
    h.app.handle_background(
        BackgroundResult::RepoLoaded {
            request_path: root.clone(),
            request: id,
            result: Err(GitError::NotFound),
        },
        &w,
    );
    h.frame();
    assert!(h.get(Role::Button, "Amend").node.is_disabled());
    git(&root, &["checkout", "-b", "other"]);
    let refresh = held_open(&mut h.app, &root, &w);
    h.app.handle_background(refresh, &w);
    h.frame();
    assert!(h.get(Role::Button, "Amend").node.is_disabled());
    let button = "Use current HEAD and keep edits";
    assert!(h.get(Role::Button, button).rect().y < 570.);
    h.click(Role::Button, button);
    h.frame();
    assert!(!h.get(Role::Button, "Amend").node.is_disabled());
    assert_eq!(h.app.repos[0].commit_message, "Untouched");

    git(&root, &["checkout", "--orphan", "unborn"]);
    let refresh = held_open(&mut h.app, &root, &w);
    h.app.handle_background(refresh, &w);
    h.frame();
    assert!(h.get(Role::Button, button).node.is_disabled());
    assert!(h.get(Role::Button, "Amend").node.is_disabled());
    assert_eq!(h.app.repos[0].commit_message, "Untouched");
    h.click(Role::CheckBox, "Amend last commit");
    h.frame();
    assert!(h.find(Role::CheckBox, "Amend last commit").is_none());
}

#[test]
fn alias_snapshot_never_overwrites_newer_session_or_reopens_closed_repository() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "live");
    let folder = root.join("child");
    std::fs::create_dir(&folder).unwrap();
    let w = Waker::new(|| {});
    let mut app = GitRillApp::for_test();
    let first = held_open(&mut app, &root, &w);
    app.handle_background(first, &w);
    let old = held_open(&mut app, &folder, &w);
    std::fs::write(root.join("new"), "change").unwrap();
    let fresh = held_open(&mut app, &root, &w);
    app.handle_background(fresh, &w);
    app.handle_background(old, &w);
    assert!(
        app.repos[0]
            .snapshot
            .changes
            .iter()
            .any(|c| c.path == "new")
    );
    let late = held_open(&mut app, &folder, &w);
    app.close_repository();
    app.handle_background(late, &w);
    assert!(app.repos.is_empty());
}

#[test]
fn second_save_during_refresh_is_still_observed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "live");
    let mut app = GitRillApp::for_test();
    let w = Waker::new(|| {});
    let first = held_open(&mut app, &root, &w);
    app.handle_background(first, &w);
    app.start_refresh(&w, 0);
    assert!(app.repos[0].watcher.is_some());
    let pending = loop {
        let message = app.task_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        if matches!(&message, BackgroundResult::RepoLoaded { .. }) {
            break message;
        }
        app.handle_background(message, &w);
    };
    std::fs::write(root.join("second"), "edit").unwrap();
    app.handle_background(pending, &w);
    let history = app.repos[0].snapshot.commits.clone();
    let graph = app.repos[0].default_graph.clone();
    let start = std::time::Instant::now();
    loop {
        app.poll_background(&w);
        app.poll_watchers(&w);
        if app.repos[0]
            .snapshot
            .changes
            .iter()
            .any(|c| c.path == "second")
        {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(Arc::ptr_eq(&app.repos[0].snapshot.commits, &history));
    assert!(Arc::ptr_eq(&app.repos[0].default_graph, &graph));
    let full = gitrill_state::load_snapshot(&Git::discover().unwrap(), &root).unwrap();
    assert_eq!(app.repos[0].snapshot.changes, full.changes);
}

#[test]
fn unreadable_lfs_rules_never_look_empty_and_retry_reads_fresh_data() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "lfs");
    let w = Waker::new(|| {});
    let mut app = GitRillApp::for_test();
    let first = held_open(&mut app, &root, &w);
    app.handle_background(first, &w);
    let path = root.join(".gitattributes");
    std::fs::create_dir(&path).unwrap();
    let mut h = Harness::new(app);
    h.shortcut(Shortcut::command('p'));
    h.type_text("Git LFS");
    h.click(Role::Button, "Git LFS…");
    for _ in 0..600 {
        h.frame();
        assert!(h.find(Role::Label, "No LFS patterns").is_none());
        if h.find(Role::Button, "Retry").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, "*.bin filter=lfs\n").unwrap();
    h.click(Role::Button, "Retry");
    for _ in 0..600 {
        h.frame();
        if h.find(Role::Button, "Remove *.bin").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(h.find(Role::Button, "Remove *.bin").is_some());
    h.click(Role::TextInput, "Pattern");
    h.type_text("*.bin");
    assert!(h.get(Role::Button, "Track Pattern").node.is_disabled());
}

/// Run in isolation so an external process sampler can compare the same load
/// after closing the first tab and after the twentieth close.
#[test]
#[ignore = "twenty real repository sessions with idle sampling windows"]
fn repeated_repository_sessions_release_history_and_graph() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "cycle");
    let waker = Waker::new(|| {});
    let mut app = GitRillApp::for_test();
    let mut last_session = None;
    for cycle in 1..=20 {
        let loaded = held_open(&mut app, &root, &waker);
        app.handle_background(loaded, &waker);
        assert_eq!(app.repos.len(), 1);
        while app.repos[0].detail.loading {
            let message = app.task_rx.recv_timeout(Duration::from_secs(15)).unwrap();
            app.handle_background(message, &waker);
        }
        let repo = &app.repos[0];
        assert_ne!(Some(repo.session), last_session);
        last_session = Some(repo.session);
        assert!(repo.watcher.is_some());
        let commits = Arc::downgrade(&repo.snapshot.commits);
        let graph = Arc::downgrade(&repo.default_graph);
        app.close_repository();
        assert!(app.repos.is_empty() && app.active_repo.is_none());
        assert!(app.loading.is_empty() && app.home.opening.is_empty());
        assert!(app.writes.is_empty());
        assert!(commits.upgrade().is_none() && graph.upgrade().is_none());
        if matches!(cycle, 1 | 8 | 20) {
            std::thread::sleep(Duration::from_millis(400));
            println!("closed tabs={cycle} pid={}", std::process::id());
            std::thread::sleep(Duration::from_millis(800));
        }
    }
}

#[test]
fn a_late_lfs_warning_does_not_move_the_pressed_retry_button() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "lfs-retry");
    let w = Waker::new(|| {});
    std::fs::write(root.join(".gitattributes"), "*.bin filter=lfs\n").unwrap();
    for (width, height) in [(900, 600), (1280, 800)] {
        for (scale, theme) in [(1., gitrill_ui::light()), (2., gitrill_ui::dark())] {
            let mut app = GitRillApp::for_test();
            let first = held_open(&mut app, &root, &w);
            app.handle_background(first, &w);
            let mut h = Harness::with(
                cpui_test::Setup::new()
                    .size(width, height)
                    .scale(scale)
                    .theme(theme),
                app,
            );
            h.shortcut(Shortcut::command('p'));
            h.type_text("Git LFS");
            h.click(Role::Button, "Git LFS…");
            // Force the timing independently of whether Git LFS is installed.
            let draft = h.app.lfs_draft.as_mut().unwrap();
            draft.dependency = inspector::Read::Ready(());
            draft.patterns = inspector::Read::Failed("unreadable".into());
            h.frame();
            let center = h.get(Role::Button, "Retry").center();
            h.press_at(center);
            h.app.lfs_draft.as_mut().unwrap().dependency =
                inspector::Read::Failed("unavailable".into());
            h.frame();
            assert_eq!(h.get(Role::Button, "Retry").center(), center);
            h.release();
            for _ in 0..600 {
                h.frame();
                if h.find(Role::Button, "Remove *.bin").is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(h.find(Role::Button, "Remove *.bin").is_some());
        }
    }
}

#[test]
#[ignore = "20 temporary worktrees, 10 waves of 2,000 writes"]
fn multi_repo_refresh_burst() {
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let git = Git::discover().unwrap();
    let w = Waker::new(|| {});
    let mut app = GitRillApp::for_test();
    let mut histories = Vec::new();
    for n in 0..20 {
        let root = repository(tmp.path(), &format!("repo-{n}"));
        let snapshot = gitrill_state::load_snapshot(&git, &root).unwrap();
        let watcher = RepositoryWatcher::new(&snapshot.info, DEFAULT_DEBOUNCE).unwrap();
        histories.push(snapshot.commits.clone());
        app.repos.push(OpenRepo::new(snapshot, Some(watcher)));
    }
    for round in 0..10 {
        let name = format!("change-{round}.txt");
        for i in 0..2_000 {
            std::fs::write(app.repos[i % 20].path.join(&name), i.to_string()).unwrap();
        }
        let start = Instant::now();
        loop {
            app.poll_background(&w);
            app.poll_watchers(&w);
            if app.loading.is_empty()
                && app
                    .repos
                    .iter()
                    .all(|repo| repo.snapshot.changes.iter().any(|c| c.path == name))
            {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "missing refresh in round {round}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        println!(
            "burst round={round} ms={:.3}",
            start.elapsed().as_secs_f64() * 1000.
        );
        for (repo, commits) in app.repos.iter().zip(&histories) {
            assert!(repo.refresh_error.is_none());
            assert_eq!(repo.snapshot.changes.len(), round + 1);
            assert!(Arc::ptr_eq(&repo.snapshot.commits, commits));
        }
    }
    for repo in &app.repos {
        assert_eq!(
            repo.snapshot.changes,
            git.status(&repo.snapshot.info).unwrap()
        );
    }
}

#[test]
fn same_commit_branch_switch_during_working_refresh_gets_a_full_snapshot() {
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "checkout");
    let git_cli = Git::discover().unwrap();
    let snapshot = gitrill_state::load_snapshot(&git_cli, &root).unwrap();
    let head = snapshot.head.clone();
    let watcher = RepositoryWatcher::new(&snapshot.info, Duration::from_millis(30)).unwrap();
    let mut app = GitRillApp::for_test();
    app.repos.push(OpenRepo::new(snapshot, Some(watcher)));
    let w = Waker::new(|| {});
    let deadline = Instant::now() + Duration::from_secs(20);
    std::fs::write(root.join("scratch"), "edit").unwrap();
    let pending = loop {
        app.poll_watchers(&w);
        if let Ok(msg) = app.task_rx.recv_timeout(Duration::from_millis(10)) {
            if matches!(&msg, BackgroundResult::WorkingLoaded { result: Ok(_), .. }) {
                break msg;
            }
            app.handle_background(msg, &w);
        }
        assert!(Instant::now() < deadline, "no working-copy result");
    };
    git(&root, &["checkout", "-b", "other"]);
    app.handle_background(pending, &w);
    while app.repos[0].snapshot.branch.as_deref() != Some("other") {
        app.poll_watchers(&w);
        if let Ok(msg) = app.task_rx.recv_timeout(Duration::from_millis(10)) {
            app.handle_background(msg, &w);
        }
        assert!(Instant::now() < deadline, "branch change lost");
    }
    let snapshot = &app.repos[0].snapshot;
    assert_eq!(snapshot.head, head);
    assert_eq!(snapshot.changes, git_cli.status(&snapshot.info).unwrap());
}

#[test]
fn repository_menu_keeps_five_unique_opens_and_reopens_closed_repositories() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("settings");
    let mut app = GitRillApp::with_preferences_dir(None, None, Some(config.clone()));
    let w = Waker::new(|| {});
    let paths = ["tools", "docs", "mobile", "server", "client", "desktop"]
        .map(|name| repository(tmp.path(), name));
    for path in &paths {
        let read = held_open(&mut app, path, &w);
        app.handle_background(read, &w);
    }
    let mut h = Harness::with(
        cpui_test::Setup::new()
            .size(900, 600)
            .theme(gitrill_ui::dark()),
        app,
    );
    h.frame();
    h.click(Role::Button, "desktop");
    h.frame();
    let labels = h
        .all(Role::MenuItem)
        .iter()
        .take(5)
        .map(|item| item.name().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(labels, ["desktop", "client", "server", "mobile", "docs"]);
    assert!(h.find(Role::MenuItem, "tools").is_none());
    assert!(h.find(Role::MenuItem, "Other open repositories").is_none());
    let history = Arc::downgrade(&h.app.repos[0].snapshot.commits);
    h.app.repos[0].commit_message = "in progress".into();
    h.click(Role::MenuItem, "client");
    wait_for_repo(&mut h, &paths[4]);
    assert!(history.upgrade().is_none());
    assert!(h.app.repos[0].commit_message.is_empty());
    h.click(Role::Button, "client");
    h.click(Role::MenuItem, "desktop");
    wait_for_repo(&mut h, &paths[5]);
    assert_eq!(h.app.repos[0].commit_message, "in progress");
    h.click(Role::Button, "desktop");
    h.click(Role::MenuItem, "Close repository");
    h.frame();
    assert!(h.app.repos.is_empty());
    assert_eq!(h.app.page, Page::Welcome);
    assert!(h.app.active_repo.is_none());
    assert!(h.find(Role::TextInput, "Search name or path").is_some());
    drop(h);

    let mut app = GitRillApp::with_preferences_dir(None, None, Some(config));
    assert_eq!(
        app.prefs.recent_repos,
        [5, 4, 3, 2, 1].map(|i| paths[i].clone())
    );
    let read = held_open(&mut app, &paths[5], &w);
    app.handle_background(read, &w);
    let mut h = Harness::with(
        cpui_test::Setup::new()
            .size(1280, 800)
            .theme(gitrill_ui::light()),
        app,
    );
    h.frame();
    h.click(Role::Button, "desktop");
    h.click(Role::MenuItem, "server");
    wait_for_repo(&mut h, &paths[3]);
    let missing = tmp.path().canonicalize().unwrap().join("missing");
    let failed = held_open(&mut h.app, &missing, &w);
    h.app.handle_background(failed, &w);
    assert_eq!(h.app.active_repo().unwrap().path, paths[3]);
    assert_eq!(
        h.app.prefs.recent_repos,
        [3, 5, 4, 2, 1].map(|i| paths[i].clone())
    );
}

fn wait_for_repo(h: &mut Harness<GitRillApp>, path: &Path) {
    for _ in 0..500 {
        h.frame();
        if h.app.active_repo().is_some_and(|repo| repo.path == path) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.app.active_repo().unwrap().path, path);
    assert_eq!(h.app.repos.len(), 1);
}

#[test]
fn close_while_switching_cannot_restore_another_repository() {
    let tmp = tempfile::tempdir().unwrap();
    let a = repository(tmp.path(), "first");
    let b = repository(tmp.path(), "last");
    let w = Waker::new(|| {});
    let mut app = GitRillApp::for_test();
    let opened = held_open(&mut app, &a, &w);
    app.handle_background(opened, &w);
    let late = held_open(&mut app, &b, &w);
    app.close_repository();
    app.handle_background(late, &w);
    assert_eq!(app.page, Page::Welcome);
    assert!(app.repos.is_empty() && app.loading.is_empty());
    assert_eq!(app.prefs.recent_repos, [a]);
}

#[test]
fn deleted_repositories_are_pruned_at_startup_and_on_menu_open() {
    install_translations();
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    let a = repository(tmp.path(), "first");
    let b = repository(tmp.path(), "second");
    let c = repository(tmp.path(), "third");
    let w = Waker::new(|| {});
    let mut app = GitRillApp::with_preferences_dir(None, None, Some(config.clone()));
    for path in [&a, &b, &c] {
        let opened = held_open(&mut app, path, &w);
        app.handle_background(opened, &w);
    }
    drop(app);
    std::fs::remove_dir_all(&a).unwrap();
    let app = GitRillApp::with_preferences_dir(None, None, Some(config.clone()));
    let mut h = Harness::new(app);
    for _ in 0..150 {
        h.frame();
        if h.app.prefs.recent_repos.len() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.app.prefs.recent_repos, [c.clone(), b.clone()]);
    assert!(!h.app.library_index().paths.contains(&a));
    h.click(Role::Button, "third");
    wait_for_repo(&mut h, &c);
    std::fs::remove_dir_all(b.join(".git")).unwrap();
    h.click(Role::Button, "third");
    for _ in 0..150 {
        h.frame();
        if h.app.prefs.recent_repos.len() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(h.find(Role::MenuItem, "second").is_none());
    assert!(h.find(Role::MenuItem, "third").is_some());
    drop(h);
    let app = GitRillApp::with_preferences_dir(None, None, Some(config));
    assert_eq!(app.prefs.recent_repos, [c]);
    assert!(b.is_dir());
}

#[test]
fn history_checks_keep_bare_and_linked_repositories() {
    let tmp = tempfile::tempdir().unwrap();
    let root = repository(tmp.path(), "work");
    git(tmp.path(), &["init", "--bare", "bare"]);
    git(&root, &["worktree", "add", "--detach", "../linked"]);
    for path in [root, tmp.path().join("bare"), tmp.path().join("linked")] {
        assert!(!super::repository_missing(&path));
    }
}

#[test]
fn deleted_nested_repository_cannot_redirect_to_its_parent() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = repository(tmp.path(), "parent");
    let nested = repository(&parent, "nested");
    let w = Waker::new(|| {});
    let mut app = GitRillApp::for_test();
    let first = held_open(&mut app, &nested, &w);
    app.handle_background(first, &w);
    app.close_repository();
    std::fs::remove_dir_all(nested.join(".git")).unwrap();
    let stale = held_open(&mut app, &nested, &w);
    app.handle_background(stale, &w);
    assert!(app.repos.is_empty());
    assert_eq!(app.page, Page::Welcome);
    assert!(!app.prefs.recent_repos.contains(&parent));
}
