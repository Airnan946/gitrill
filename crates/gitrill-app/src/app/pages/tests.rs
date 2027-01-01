use super::*;
use std::io::Write;
use std::time::{Duration, Instant};

fn linear(count: usize, matching: usize) -> (tempfile::TempDir, GitRillApp) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    assert!(
        Command::new("git")
            .arg("init")
            .arg(root)
            .output()
            .unwrap()
            .status
            .success()
    );
    let cmd = || {
        let mut cmd = Command::new("git");
        cmd.current_dir(root);
        cmd
    };
    assert!(
        cmd()
            .args(["symbolic-ref", "HEAD", "refs/heads/main"])
            .status()
            .unwrap()
            .success()
    );
    let mut child = cmd()
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = child.stdin.take().unwrap();
    for i in 0..count {
        let row = if i < matching {
            format!("marker {i}")
        } else {
            format!("commit {i}")
        };
        writeln!(stream,"commit refs/heads/main\ncommitter Test <test@example.org> {} +0000\ndata {}\n{}\nM 100644 inline note.txt\ndata {}\n{}\n",1700000000+i,row.len(),row,row.len(),row).unwrap();
    }
    drop(stream);
    assert!(child.wait().unwrap().success());
    assert!(
        cmd()
            .args(["reset", "--hard", "-q", "HEAD"])
            .status()
            .unwrap()
            .success()
    );
    let mut app = GitRillApp::for_test();
    let snapshot = gitrill_state::load_snapshot(&Git::discover().unwrap(), root).unwrap();
    app.repos.push(OpenRepo::new(snapshot, None));
    (tmp, app)
}

fn search(app: &mut GitRillApp, query: &str) {
    app.repos[0].search_query = query.to_owned();
    app.apply_search(&Waker::new(|| {}), 0);
}

fn finish(app: &mut GitRillApp) {
    wait_for_page(app);
    assert!(app.repos[0].view.error.is_none());
}

fn wait_for_page(app: &mut GitRillApp) {
    while app.repos[0].view.loading {
        let msg = app.task_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        app.handle_background(msg, &Waker::new(|| {}));
    }
}

#[test]
fn failed_search_clears_the_selection_and_rejects_late_details_and_errors() {
    let (_tmp, mut app) = linear(10, 3);
    let waker = Waker::new(|| {});
    app.repos[0].search_method = Some(CommitSearchMethod::ByMessage);
    search(&mut app, "marker");
    finish(&mut app);
    let detail = app.task_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(detail, BackgroundResult::DetailLoaded { .. }));
    search(&mut app, "[");
    assert!(app.repos[0].commits().is_empty());
    app.handle_background(detail, &waker);
    wait_for_page(&mut app);
    let repo = &app.repos[0];
    assert!(repo.view.error.is_some());
    assert!(repo.commits().is_empty() && repo.graph().is_empty());
    assert!(repo.selected_commit.is_none());
    assert!(repo.detail.sha.is_none() && repo.detail.detail.is_none());
    app.load_page(&waker, 0, false);
    let stale = app.task_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(
        stale,
        BackgroundResult::ViewLoaded { result: Err(_), .. }
    ));
    search(&mut app, "commit 9");
    app.handle_background(stale, &waker);
    assert!(app.repos[0].view.loading && app.repos[0].view.error.is_none());
    finish(&mut app);
    assert_eq!(app.repos[0].commits()[0].subject, "commit 9");
}

#[test]
fn failed_append_keeps_a_retryable_prefix_but_failed_refresh_discards_it() {
    let (tmp, mut app) = linear(DEFAULT_LOG_LIMIT + 3, 0);
    let branch = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(tmp.path())
                .arg("branch")
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    branch(&["topic"]);
    let waker = Waker::new(|| {});
    app.apply_filter(
        &waker,
        0,
        Some(FilterRef {
            full_name: "refs/heads/topic".into(),
            ..Default::default()
        }),
    );
    finish(&mut app);
    let selected = app.repos[0].selected_commit().unwrap().sha.clone();
    branch(&["-d", "topic"]);
    app.load_page(&waker, 0, true);
    wait_for_page(&mut app);
    let repo = &app.repos[0];
    assert!(repo.view.error.is_some() && repo.view.more);
    assert_eq!(repo.view.cursor, DEFAULT_LOG_LIMIT);
    assert_eq!(repo.commits().len(), DEFAULT_LOG_LIMIT);
    assert_eq!(repo.graph().len(), DEFAULT_LOG_LIMIT);
    assert_eq!(repo.selected_commit().unwrap().sha, selected);
    branch(&["topic"]);
    app.load_page(&waker, 0, true);
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), DEFAULT_LOG_LIMIT + 3);
    assert_eq!(app.repos[0].commits().last().unwrap().subject, "commit 0");

    branch(&["-d", "topic"]);
    app.load_page(&waker, 0, false);
    wait_for_page(&mut app);
    let repo = &app.repos[0];
    assert!(repo.view.error.is_some() && !repo.view.more);
    assert_eq!(repo.view.cursor, 0);
    assert!(repo.commits().is_empty() && repo.graph().is_empty());
    assert!(repo.selected_commit.is_none() && repo.detail.sha.is_none());
}

#[test]
fn sparse_append_restarts_after_an_unmatched_tip_disappears() {
    let (tmp, mut app) = linear(2103, 1101);
    let w = Waker::new(|| {});
    search(&mut app, "marker");
    finish(&mut app);
    assert_eq!(app.repos[0].view.cursor, 2002);
    assert_eq!(app.repos[0].view.search_cache.reserved_bytes(), 0);
    // The visible boundary stays at marker 101, but its input offset moves.
    // The fixture has no watcher, so the append must detect this on its own.
    assert!(
        Command::new("git")
            .current_dir(tmp.path())
            .args(["update-ref", "HEAD", "HEAD~1"])
            .status()
            .unwrap()
            .success()
    );
    app.load_page(&w, 0, true);
    finish(&mut app);
    assert_eq!(app.repos[0].view.cursor, 2001);
    assert!(app.repos[0].view.more);
    app.load_page(&w, 0, true);
    finish(&mut app);
    let repo = &app.repos[0];
    assert_eq!(repo.view.cursor, 2102);
    assert!(!repo.view.more);
    assert_eq!(repo.commits().len(), 1101);
    for (n, row) in repo.commits().iter().enumerate() {
        assert_eq!(row.subject, format!("marker {}", 1100 - n));
    }
}

#[test]
fn sparse_search_followed_by_dense_matches_preserves_page_boundaries() {
    let (_tmp, mut app) = linear(2103, 1101);
    search(&mut app, "marker");
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), DEFAULT_LOG_LIMIT);
    assert_eq!(app.repos[0].view.cursor, 2002);
    assert!(app.repos[0].view.more);
    let color = app.repos[0].graph()[999].color;
    app.load_page(&Waker::new(|| {}), 0, true);
    finish(&mut app);
    let r = &app.repos[0];
    assert_eq!(r.commits().len(), 1101);
    assert_eq!(r.graph().len(), 1101);
    assert_eq!(r.graph()[999].color, color);
    assert_eq!(r.graph()[999].edge_count(), 1);
    assert_eq!(r.commits()[1000].subject, "marker 100");
    assert_eq!(r.view.cursor, 2103);
    assert!(!r.view.more);
    // Simulate a refresh after many more matches become visible. The cursor
    // counts input records, and must never be used as a result limit.
    app.repos[0].view.source = ViewSource::Search {
        query: "note.txt".into(),
        method: None,
    };
    app.load_page(&Waker::new(|| {}), 0, false);
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), 1101);
    assert_eq!(app.repos[0].view.cursor, 1101);
    assert!(app.repos[0].view.more);
}

#[test]
#[ignore = "10k linear commits and 128-lane graph application"]
fn page_performance() {
    let (_tmp, mut app) = linear(10000, 0);
    for _ in 0..3 {
        let started = Instant::now();
        search(&mut app, "no_hit_string");
        finish(&mut app);
        println!("10k no-hit with paths {:?}", started.elapsed());
        assert_eq!(app.repos[0].view.cursor, 10000);
        assert!(app.repos[0].commits().is_empty());
    }
    for _ in 0..3 {
        let commits: Vec<_> = (0..10000)
            .map(|n| Commit {
                sha: format!("{n:040x}"),
                parents: (n + 128 < 10000)
                    .then(|| format!("{:040x}", n + 128))
                    .into_iter()
                    .collect(),
                ..Default::default()
            })
            .collect();
        let page = Page {
            cache: Default::default(),
            graph: Arc::new(graph::layout(&commits)),
            commits: Arc::new(commits.into()),
            cursor: 10000,
            append: false,
            more: false,
            selected: Some(0),
        };
        let started = Instant::now();
        app.finish_page(0, Ok(PageResult::Loaded(page)), &Waker::new(|| {}));
        println!("10k x 128 UI apply {:?}", started.elapsed());
        assert_eq!(app.repos[0].graph().len(), 10000);
    }
}

#[test]
fn late_query_result_cannot_replace_a_new_query() {
    let (_tmp, mut app) = linear(20, 4);
    search(&mut app, "marker");
    let token = app.repos[0].view.token.clone().unwrap();
    let stale = app.task_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    search(&mut app, "COMMIT 17");
    assert!(token.is_cancelled());
    app.handle_background(stale, &Waker::new(|| {}));
    assert!(app.repos[0].view.loading);
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), 1);
    assert_eq!(app.repos[0].commits()[0].subject, "commit 17");
    assert_eq!(app.repos[0].graph().len(), 1);
}

#[test]
fn filename_author_and_sha_queries_resume_without_skipping_records() {
    let (_tmp, app) = linear(12, 0);
    let git = Git::discover().unwrap();
    let repo = &app.repos[0];
    let info = &repo.snapshot.info;
    let options = LogOptions {
        max_count: 12,
        ..Default::default()
    };
    for query in ["NOTE.txt", "test@EXAMPLE.org", "Test", "commit"] {
        let (first, n) = git
            .history_page_limited(info, &options, query, 0, 3)
            .unwrap();
        let (last, m) = git
            .history_page_limited(info, &options, query, n, 12)
            .unwrap();
        assert_eq!((first.len(), n, last.len(), m), (3, 3, 9, 9));
        assert!([first, last].concat().iter().eq(repo.commits().iter()));
    }
    let sha = &repo.commits()[7].sha;
    let (rows, n) = git.history_page_limited(info, &options, sha, 0, 1).unwrap();
    assert_eq!(n, 8);
    assert_eq!(rows[0].sha, *sha);
}

#[test]
fn append_keeps_selection_and_filtered_refresh_restores_the_visible_commit() {
    let (_tmp, mut app) = linear(1107, 0);
    let w = Waker::new(|| {});
    let request = Request::new(&app.repos[0], true);
    let previous = request.previous.unwrap();
    assert!(Arc::ptr_eq(
        &previous.commits,
        &app.repos[0].snapshot.commits
    ));
    assert!(Arc::ptr_eq(&previous.graph, &app.repos[0].default_graph));
    app.repos[0].selected_commit = Some(100);
    app.load_page(&w, 0, true);
    finish(&mut app);
    assert_eq!(app.repos[0].selected_commit, Some(100));
    assert_eq!(app.repos[0].graph().len(), 1107);
    assert!(std::ptr::eq(
        &previous.commits[0],
        &app.repos[0].commits()[0]
    ));
    assert_eq!(app.repos[0].graph()[999].edge_count(), 1);

    search(&mut app, "note.txt");
    finish(&mut app);
    app.load_page(&w, 0, true);
    finish(&mut app);
    app.repos[0].selected_commit = Some(1037);
    let old = app.repos[0].selected_commit().unwrap().sha.clone();
    app.load_page(&w, 0, false);
    finish(&mut app);
    assert_eq!(app.repos[0].selected_commit().unwrap().sha, old);
    assert_eq!(app.repos[0].commits().len(), 1107);
}

#[test]
#[ignore = "100k commits, sparse search and superseded scan"]
fn large_search() {
    let (_tmp, mut app) = linear(100000, 1);
    for query in [
        "no_hit_string",
        "marker",
        "missing_two",
        "MARKER",
        "missing_three",
        "marker",
    ] {
        let start = Instant::now();
        search(&mut app, query);
        finish(&mut app);
        println!(
            "100k {query} {:?} cache={}B",
            start.elapsed(),
            app.repos[0].view.search_cache.reserved_bytes()
        );
        assert_eq!(app.repos[0].view.cursor, 100000);
        assert_eq!(
            app.repos[0].commits().len(),
            usize::from(query.eq_ignore_ascii_case("marker"))
        );
    }
    let token = CancelToken::new();
    let git = Git::discover().unwrap().with_cancel(token.clone());
    let info = app.repos[0].snapshot.info.clone();
    let mut request = Request::new(&app.repos[0], false);
    // Always measure cancellation of a running Git walk, even if replay
    // of this same query can finish before the timer on a fast machine.
    request.cache = None;
    request.source = ViewSource::Search {
        query: "no_hit_string".into(),
        method: None,
    };
    let started = Instant::now();
    let cancel = token.clone();
    let job = thread::spawn(move || request.read(&git, &info, &cancel));
    thread::sleep(Duration::from_millis(25));
    token.cancel();
    let cancelled = Instant::now();
    assert!(job.join().unwrap().is_err());
    println!(
        "100k cancel after {:?}, worker exited in {:?}",
        cancelled - started,
        cancelled.elapsed()
    );
}

#[test]
#[ignore = "100k commits with two distant matches and a hidden parent chain"]
fn distant_history_matches() {
    let (_tmp, mut app) = linear(100_000, 1);
    let repo = &app.repos[0].snapshot.info;
    let tip = app.repos[0].commits()[0].sha.clone();
    let root = Git::discover()
        .unwrap()
        .command(&repo.root)
        .args(["rev-list", "--max-parents=0", "HEAD"])
        .run()
        .unwrap()
        .into_success()
        .unwrap();
    let visible = HashSet::from([tip.clone(), root.trim().to_owned()]);
    for _ in 0..3 {
        let now = Instant::now();
        let links = Git::discover()
            .unwrap()
            .with_cancel(CancelToken::new())
            .history_bridges(repo, &visible)
            .unwrap();
        println!("100k hidden chain {:?}", now.elapsed());
        assert_eq!(links[&tip], [root.trim()]);
    }
    // Both hits are one page apart, and the second page must bridge them.
    let result = Command::new("git")
        .current_dir(&repo.root)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "--allow-empty",
            "-m",
            "marker tip",
        ])
        .output()
        .unwrap();
    assert!(result.status.success());
    let start = Instant::now();
    search(&mut app, "marker");
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), 1);
    assert_eq!(app.repos[0].view.cursor, DEFAULT_LOG_LIMIT);
    assert!(app.repos[0].view.more);
    let first = start.elapsed();
    app.load_page(&Waker::new(|| {}), 0, true);
    finish(&mut app);
    let r = &app.repos[0];
    assert_eq!(r.commits().len(), 2);
    assert_eq!(r.commits()[1].sha, root.trim());
    assert_eq!(r.view.cursor, 100_001);
    assert_eq!(r.graph()[0].edge_count(), 1);
    println!("100k distant first {first:?} both {:?}", start.elapsed());
    search(&mut app, "full miss to populate search data");
    finish(&mut app);
    assert!(app.repos[0].view.search_cache.reserved_bytes() > 0);
    for _ in 0..3 {
        let start = Instant::now();
        search(&mut app, "marker");
        finish(&mut app);
        app.load_page(&Waker::new(|| {}), 0, true);
        finish(&mut app);
        let r = &app.repos[0];
        assert_eq!(r.commits().len(), 2);
        assert_eq!(r.view.cursor, 100_001);
        assert!(r.graph()[0].has_bridge());
        println!("100k warm distant both {:?}", start.elapsed());
    }
}

#[test]
fn direct_parent_shortcut_checks_all_merge_parents_but_not_the_page_tail() {
    let row = |id: &str, parents: &[&str]| Commit {
        sha: id.into(),
        parents: parents.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let mut commits = [
        row("tip", &["left", "right"]),
        row("left", &["right"]),
        row("right", &["older"]),
    ];
    let visible = commits.iter().map(|row| row.sha.clone()).collect();
    assert!(direct_parents_visible(commits.iter(), &visible));
    commits[0].parents[1] = "hidden".into();
    assert!(!direct_parents_visible(commits.iter(), &visible));
    commits[0].parents.clear();
    commits[1].parents[0] = "hidden".into();
    assert!(!direct_parents_visible(commits.iter(), &visible));
}

#[test]
fn cached_walk_pages_and_filtered_search_keeps_its_original_scope() {
    let (_tmp, mut app) = linear(2203, 0);
    search(&mut app, "first full miss");
    finish(&mut app);
    assert!(app.repos[0].view.search_cache.reserved_bytes() > 0);
    search(&mut app, "note.txt");
    finish(&mut app);
    for expected in [1000, 2000, 2203] {
        if expected > 1000 {
            app.load_page(&Waker::new(|| {}), 0, true);
            finish(&mut app);
        }
        let repo = &app.repos[0];
        assert_eq!(repo.commits().len(), expected);
        assert_eq!(repo.view.cursor, expected);
        assert_eq!(repo.view.more, expected < 2203);
        assert_eq!(
            repo.commits()[expected - 1].subject,
            format!("commit {}", 2203 - expected)
        );
    }
    let snapshot = app.repos[0].snapshot.clone();
    app.close_repository();
    app.repos.push(OpenRepo::new(snapshot, None));
    assert_eq!(app.repos[0].view.search_cache.reserved_bytes(), 0);
    search(&mut app, "second full miss");
    finish(&mut app);
    assert!(app.repos[0].view.search_cache.reserved_bytes() > 0);
    app.repos[0].filter_ref = Some(FilterRef {
        path: Some("not-present".into()),
        ..Default::default()
    });
    search(&mut app, "note.txt");
    finish(&mut app);
    assert!(app.repos[0].commits().is_empty());
    assert_eq!(app.repos[0].view.search_cache.reserved_bytes(), 0);
}

#[test]
fn changed_mailmap_between_cached_pages_replaces_stale_results() {
    let (tmp, mut app) = linear(1005, 0);
    search(&mut app, "no hits");
    finish(&mut app);
    search(&mut app, "test@example.org");
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), 1000);
    assert!(app.repos[0].view.search_cache.reserved_bytes() > 0);
    std::fs::write(
        tmp.path().join(".mailmap"),
        "Other <new@example.org> <test@example.org>\n",
    )
    .unwrap();
    app.load_page(&Waker::new(|| {}), 0, true);
    finish(&mut app);
    assert!(app.repos[0].commits().is_empty());
    assert_eq!(app.repos[0].view.cursor, 1005);
    assert!(!app.repos[0].view.more);
}

#[test]
fn empty_continuation_reuses_commits_and_layout() {
    let (_tmp, mut app) = linear(1_000, 0);
    let repo = &app.repos[0];
    let prior = repo.snapshot.commits.clone();
    let graph = repo.default_graph.clone();
    app.load_page(&Waker::new(|| {}), 0, true);
    finish(&mut app);
    let repo = &app.repos[0];
    assert!(!repo.history_more);
    assert!(Arc::ptr_eq(&prior, &repo.snapshot.commits));
    assert!(Arc::ptr_eq(&graph, &repo.default_graph));
}

mod field;

#[test]
fn moving_the_tip_by_a_full_page_reloads_instead_of_repeating_the_offset() {
    let (tmp, mut app) = linear(2000, 0);
    let git = Git::discover().unwrap();
    let info = &app.repos[0].snapshot.info;
    let expected = git.log(info, 2000).unwrap();
    let move_tip = |sha: &str| {
        git.command(tmp.path())
            .args(["update-ref", "HEAD", sha])
            .run()
            .unwrap()
            .into_success()
            .unwrap();
    };
    move_tip(&expected[1000].sha);
    let snapshot = gitrill_state::load_snapshot(&git, tmp.path()).unwrap();
    app.repos[0] = OpenRepo::new(snapshot, None);
    assert_eq!(app.repos[0].commits()[0].sha, expected[1000].sha);
    move_tip(&expected[0].sha);

    let w = Waker::new(|| {});
    app.load_page(&w, 0, true);
    finish(&mut app);
    while !app.loading.is_empty() {
        let msg = app.task_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        app.handle_background(msg, &w);
    }
    assert_eq!(app.repos[0].commits()[0].sha, expected[0].sha);
    assert!(app.repos[0].history_more);
    app.load_page(&w, 0, true);
    finish(&mut app);
    assert!(app.repos[0].commits().iter().eq(expected.iter()));
}

#[test]
fn a_main_page_window_cannot_hide_a_new_tip_or_limit_search() {
    let (tmp, mut app) = linear(3_200, 0);
    app.repos[0].view.search_cache = gitrill_git::HistoryCache::with_read_ahead();
    let w = Waker::new(|| {});
    app.load_page(&w, 0, true);
    finish(&mut app);
    let repo = &app.repos[0];
    assert_eq!(repo.commits().len(), 2000);
    assert!(repo.view.search_cache.reserved_bytes() > 0);
    search(&mut app, "commit 3199");
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), 1);
    assert_eq!(app.repos[0].view.cursor, 1000);
    app.clear_view(&w, 0);
    app.load_page(&w, 0, true);
    finish(&mut app);
    assert!(app.repos[0].view.search_cache.reserved_bytes() > 0);
    Git::discover()
        .unwrap()
        .command(tmp.path())
        .args(["update-ref", "HEAD", "HEAD~1"])
        .run()
        .unwrap()
        .into_success()
        .unwrap();
    app.load_page(&w, 0, true);
    finish(&mut app);
    while !app.loading.is_empty() {
        let msg = app.task_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        app.handle_background(msg, &w);
    }
    assert_eq!(app.repos[0].commits()[0].subject, "commit 3198");
    assert_eq!(app.repos[0].view.search_cache.reserved_bytes(), 0);
}
#[test]
fn a_mailmap_edit_before_the_first_append_replaces_old_identities() {
    let (tmp, mut app) = linear(1_100, 0);
    std::fs::write(
        tmp.path().join(".mailmap"),
        "Updated <new@example.org> <test@example.org>\n",
    )
    .unwrap();
    let w = Waker::new(|| {});
    app.load_page(&w, 0, true);
    finish(&mut app);
    while !app.loading.is_empty() {
        let msg = app.task_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        app.handle_background(msg, &w);
    }
    assert!(
        app.repos[0]
            .commits()
            .iter()
            .all(|row| row.author.name == "Updated")
    );
    app.load_page(&w, 0, true);
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), 1100);
    assert!(
        app.repos[0]
            .commits()
            .iter()
            .all(|row| row.committer.name == "Updated")
    );
}

#[test]
fn the_active_search_refreshes_when_mailmap_changes_without_moving_head() {
    let (tmp, mut app) = linear(1005, 0);
    let info = &app.repos[0].snapshot.info;
    app.repos[0].watcher =
        Some(gitrill_state::RepositoryWatcher::new(info, Duration::from_millis(30)).unwrap());
    search(&mut app, "test@example.org");
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), 1000);
    std::fs::write(
        tmp.path().join(".mailmap"),
        "Other <new@example.org> <test@example.org>\n",
    )
    .unwrap();
    let w = Waker::new(|| {});
    let deadline = Instant::now() + Duration::from_secs(10);
    while !app.repos[0].commits().is_empty() || app.repos[0].view.loading {
        assert!(Instant::now() < deadline, "active search did not refresh");
        app.poll_watchers(&w);
        if let Ok(msg) = app.task_rx.recv_timeout(Duration::from_millis(20)) {
            app.handle_background(msg, &w);
        }
    }
    assert_eq!(app.repos[0].view.cursor, 1005);
    assert_eq!(app.repos[0].snapshot.commits[0].author.name, "Other");
}

#[test]
fn cold_search_appends_reuse_only_a_verified_prefix_and_continue_after_it() {
    let (_tmp, mut app) = linear(8_123, 0);
    app.repos[0].view.search_cache = gitrill_git::HistoryCache::with_read_ahead();
    let w = Waker::new(|| {});
    search(&mut app, "note.txt");
    finish(&mut app);
    let first = app.repos[0].view.search_cache.reserved_bytes();
    assert!(first > 0);
    for page in 2..=9 {
        app.load_page(&w, 0, true);
        finish(&mut app);
        let repo = &app.repos[0];
        assert_eq!(repo.commits().len(), (page * DEFAULT_LOG_LIMIT).min(8123));
        assert_eq!(repo.view.cursor, repo.commits().len());
        assert_eq!(repo.view.more, page < 9);
        if page < 9 {
            assert!(repo.view.search_cache.reserved_bytes() > first);
        }
    }
    for (n, row) in app.repos[0].commits().iter().enumerate() {
        assert_eq!(row.subject, format!("commit {}", 8122 - n));
    }
}

#[test]
fn a_sparse_continuation_crosses_the_prefix_without_losing_a_match() {
    use gitrill_git::{HistoryCache, HistoryVisit};
    let (tmp, app) = linear(2_100, 0);
    let info = &app.repos[0].snapshot.info;
    let git = Git::discover().unwrap();
    let mut cache = HistoryCache::with_read_ahead();
    // Small, explicit windows make a boundary test independent of the clock.
    for skip in [0, 100] {
        let mut scanned = 0;
        cache
            .visit_page(&git, info, "note.txt", skip, 100, |_| {
                scanned += 1;
                if scanned == 100 {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })
            .unwrap();
        assert_eq!(scanned, 100);
    }
    let mut sparse = cache.clone();
    let mut scanned = 0;
    sparse
        .visit_page(&git, info, "commit 1299", 799, 100, |row| {
            scanned += 1;
            if let Some(commit) = row {
                assert_eq!(commit.subject, "commit 1299");
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .unwrap();
    assert_eq!(scanned, 2);
    // The last record can fill a page exactly. The caller will still
    // request an EOF probe, which belongs to the same history.
    let mut boundary = sparse.clone();
    let mut cursor = 801;
    boundary
        .visit_page(&git, info, "note.txt", cursor, 2100 - cursor, |_| {
            cursor += 1;
            if cursor == 2100 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .unwrap();
    assert_eq!(cursor, 2100);
    let mut changed = cache.clone();
    let mut during = cache.clone();
    let mut new_query = cache.clone();
    let mut ids = Vec::new();
    cache
        .visit_page(&git, info, "note.txt", 799, 100, |row| {
            ids.push(row.unwrap().subject);
            if ids.len() == 3 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .unwrap();
    assert_eq!(ids, ["commit 1300", "commit 1299", "commit 1298"]);
    let mut end = 0;
    new_query
        .visit_page(&git, info, "commit 0", 0, 100, |row| {
            end += usize::from(row.is_some());
            ControlFlow::Continue(())
        })
        .unwrap();
    assert_eq!(end, 1);
    let mut calls = 0;
    let state = during
        .visit_page(&git, info, "note.txt", 799, 100, |_| {
            calls += 1;
            if calls == 1 {
                std::fs::write(tmp.path().join(".mailmap"), "# new").unwrap();
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })
        .unwrap();
    assert!(matches!(state, HistoryVisit::Restart));
    let state = changed
        .visit_page(&git, info, "note.txt", 200, 100, |_| panic!("stale page"))
        .unwrap();
    assert!(matches!(state, HistoryVisit::Restart));
    // The sparse page crossed the prefix, so it holds only a cursor now.
    assert_eq!(sparse.reserved_bytes(), 0);
    let state = sparse
        .visit_page(&git, info, "commit 1299", 801, 100, |_| {
            panic!("stale cursor")
        })
        .unwrap();
    assert!(matches!(state, HistoryVisit::Restart));
    let state = boundary
        .visit_page(&git, info, "note.txt", cursor, 100, |_| panic!("stale EOF"))
        .unwrap();
    assert!(matches!(state, HistoryVisit::Restart));
}

#[test]
fn deep_path_batches_join_in_order_and_retry_serially_when_a_worker_disappears() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static STARTS: AtomicUsize = AtomicUsize::new(0);
    let (_tmp, mut app) = linear(7_500, 2);
    let git = Git::discover().unwrap();
    app.repos[0].view.source = ViewSource::Search {
        query: "marker".into(),
        method: None,
    };
    let repo = &app.repos[0];
    let mut request = Request::new(repo, false);
    request.cache.as_mut().unwrap().offer_search_workers(
        || true,
        |job| {
            STARTS.fetch_add(1, Ordering::Relaxed);
            job(); // Force the later range to finish before the first.
            true
        },
    );
    let run = |request: Request| {
        let PageResult::Loaded(page) = request
            .read(&git, &repo.snapshot.info, &CancelToken::new())
            .unwrap()
        else {
            panic!("unexpected refresh")
        };
        assert_eq!(page.cursor, 7500);
        assert!(!page.more);
        assert!(page.cache.reserved_bytes() > 0);
        assert_eq!(
            page.commits
                .iter()
                .map(|r| r.subject.as_str())
                .collect::<Vec<_>>(),
            ["marker 1", "marker 0"]
        );
        page
    };
    let ordered = run(request);
    assert_eq!(STARTS.load(Ordering::Relaxed), 1);
    let mut saturated = Request::new(repo, false);
    saturated
        .cache
        .as_mut()
        .unwrap()
        .offer_search_workers(|| false, |_| panic!("no spare capacity"));
    assert_eq!(run(saturated).cursor, ordered.cursor);

    let mut lost = Request::new(repo, false);
    lost.cache
        .as_mut()
        .unwrap()
        .offer_search_workers(|| true, |_| true);
    let retried = run(lost);
    assert!(retried.commits.iter().eq(ordered.commits.iter()));

    let mut cache = gitrill_git::HistoryCache::default();
    cache.offer_search_workers(|| true, |_| false);
    let mailmap = repo.path.join(".mailmap");
    let mut scanned = 0;
    let state = cache
        .visit_page(&git, &repo.snapshot.info, "marker", 0, 1000, |_| {
            scanned += 1;
            if scanned == 1001 {
                std::fs::write(&mailmap, "# changed").unwrap();
            }
            ControlFlow::Continue(())
        })
        .unwrap();
    assert!(matches!(state, gitrill_git::HistoryVisit::Restart));
    assert_eq!(cache.reserved_bytes(), 0);

    let token = CancelToken::new();
    let cancelled_git = git.with_cancel(token.clone());
    cache.offer_search_workers(|| true, |_| false);
    let mut scanned = 0;
    let result = cache.visit_page(
        &cancelled_git,
        &repo.snapshot.info,
        "marker",
        0,
        1000,
        |_| {
            scanned += 1;
            if scanned == 1001 {
                token.cancel();
            }
            ControlFlow::Continue(())
        },
    );
    assert!(matches!(result, Err(gitrill_git::GitError::Cancelled)));
    assert_eq!(scanned, 1001);
    assert_eq!(cache.reserved_bytes(), 0);
}

#[test]
fn a_full_snapshot_can_enable_read_ahead_only_on_an_explicit_main_append() {
    let (tmp, mut app) = linear(3200, 0);
    let git = Git::discover().unwrap();
    let repo = &mut app.repos[0];
    assert!(repo.snapshot.first_history_page.is_some());
    let larger = gitrill_state::load_snapshot_with_limit(&git, tmp.path(), 2000).unwrap();
    assert!(larger.first_history_page.is_none());
    let read = |repo: &OpenRepo| {
        let PageResult::Loaded(page) = Request::new(repo, true)
            .read(&git, &repo.snapshot.info, &CancelToken::new())
            .unwrap()
        else {
            panic!("expected page")
        };
        page
    };
    repo.snapshot.first_history_page = Some(Duration::from_millis(119));
    let fast = read(repo);
    assert_eq!(fast.cache.reserved_bytes(), 0);
    repo.snapshot.first_history_page = Some(Duration::from_millis(120));
    assert_eq!(repo.view.search_cache.reserved_bytes(), 0);
    let slow = read(repo);
    assert!(slow.cache.reserved_bytes() > 0);
    assert_eq!(slow.commits.len(), 2000);
    assert!(fast.commits.iter().eq(slow.commits.iter()));
}

#[test]
fn ordered_path_search_handles_exact_eof_and_an_early_stop_without_asking_for_helpers() {
    let (_dir, app) = linear(1_001, 1);
    let git = Git::discover().unwrap();
    let repo = &app.repos[0].snapshot.info;
    for (size, stop, count) in [
        (1000, true, 1000),
        (1000, false, 1001),
        (1001, false, 1001),
        (1002, false, 1001),
    ] {
        let mut cache = gitrill_git::HistoryCache::default();
        cache.offer_search_workers(|| true, |_| panic!("unneeded second range"));
        let mut hits = Vec::new();
        let mut scanned = 0;
        let state = cache
            .visit_page(&git, repo, "marker", 0, size, |row| {
                scanned += 1;
                if let Some(commit) = row {
                    hits.push(commit.subject);
                }
                if stop && scanned == size {
                    return ControlFlow::Break(());
                }
                ControlFlow::Continue(())
            })
            .unwrap();
        assert!(matches!(state, gitrill_git::HistoryVisit::Complete(_)));
        assert_eq!(scanned, count);
        if stop {
            assert!(hits.is_empty());
            assert!(!cache.is_linear());
        } else {
            assert_eq!(hits, ["marker 0"]);
            assert!(cache.is_linear());
        }
    }
}

#[test]
#[ignore = "builds 108k commits to exercise the real order window boundary"]
fn history_successor_preserves_overlap_after_rejection_loss_and_ref_changes() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static STARTS: AtomicUsize = AtomicUsize::new(0);
    let (tmp, app) = linear(108_000, 0);
    let info = &app.repos[0].snapshot.info;
    let git = Git::discover().unwrap();
    let read = |cache: &mut gitrill_git::HistoryCache, skip| {
        let rows = cache
            .overlapping_page(&git, info, skip, 1_001)
            .unwrap()
            .unwrap();
        assert_eq!(rows.len(), 1_001);
        for (n, row) in rows.iter().enumerate() {
            assert_eq!(row.subject, format!("commit {}", 107_999 - skip - n));
        }
        assert!(cache.reserved_bytes() <= 12 * 272 * 1024);
    };
    let mut base = gitrill_git::HistoryCache::with_read_ahead();
    read(&mut base, 999);
    let mut cache = base.clone();
    cache.offer_search_workers(
        || true,
        |job| {
            STARTS.fetch_add(1, Ordering::Relaxed);
            job();
            true
        },
    );
    read(&mut cache, 84_999);
    assert_eq!(STARTS.load(Ordering::Relaxed), 1);
    let mut stale = cache.clone();
    let mut other = cache.clone();
    read(&mut cache, 104_999);
    // A snapshot clone can race to consume the same receiver.
    read(&mut other, 104_999);
    for accepted in [true, false] {
        let mut lost = base.clone();
        if accepted {
            lost.offer_search_workers(|| true, |_| true);
        } else {
            lost.offer_search_workers(|| true, |_| false);
        }
        read(&mut lost, 84_999);
        read(&mut lost, 104_999);
    }
    std::fs::write(
        tmp.path().join(".mailmap"),
        "Other <other@example.org> <test@example.org>\n",
    )
    .unwrap();
    assert!(
        stale
            .overlapping_page(&git, info, 104_999, 1_001)
            .unwrap()
            .is_none()
    );
}

#[test]
fn ambiguous_commit_prefix_does_not_select_a_commit() {
    let (tmp, mut app) = linear(2000, 0);
    let ids = Command::new("git")
        .current_dir(tmp.path())
        .args(["rev-list", "HEAD"])
        .output()
        .unwrap();
    assert!(ids.status.success());
    let text = std::str::from_utf8(&ids.stdout).unwrap();
    let mut prefixes = std::collections::HashSet::new();
    let ambiguous = text
        .lines()
        .find(|sha| !prefixes.insert(&sha[..4]))
        .unwrap();
    app.repos[0].search_method = Some(CommitSearchMethod::BySha);
    search(&mut app, &ambiguous[..4]);
    finish(&mut app);
    assert!(app.repos[0].commits().is_empty());
    search(&mut app, ambiguous);
    finish(&mut app);
    assert_eq!(app.repos[0].selected_commit().unwrap().sha, ambiguous);
}

#[test]
fn advanced_search_pages_across_id_batches_without_loss_or_reordering() {
    let (_tmp, mut app) = linear(2420, 2050);
    app.repos[0].filter_ref = Some(FilterRef {
        author: Some("Test".into()),
        path: Some("note.txt".into()),
        ..Default::default()
    });
    app.repos[0].search_method = Some(CommitSearchMethod::ByMessage);
    search(&mut app, "marker");
    finish(&mut app);
    assert_eq!(app.repos[0].commits().len(), 1000);
    for count in [2000, 2050] {
        app.load_page(&Waker::new(|| {}), 0, true);
        finish(&mut app);
        assert_eq!(app.repos[0].commits().len(), count);
    }
    for (i, commit) in app.repos[0].commits().iter().enumerate() {
        assert_eq!(commit.subject, format!("marker {}", 2049 - i));
    }
}
