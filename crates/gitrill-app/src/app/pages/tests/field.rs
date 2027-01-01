//! Opt-in read-only comparison against a complete log from a disposable copy.
//! Print timings and counts only. The reference walk is outside the timers.
use super::*;

struct Row {
    id: String,
    merge: bool,
    readme: bool,
}

fn reference(log: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for line in log.lines() {
        if let Some((id, fields)) = line.split_once('\0') {
            rows.push(Row {
                id: id.to_owned(),
                merge: fields.to_lowercase().contains("merge"),
                readme: fields.to_lowercase().contains("readme"),
            });
        } else if let Some(row) = rows.last_mut() {
            let path = line.to_lowercase();
            row.merge |= path.contains("merge");
            row.readme |= path.contains("readme");
        }
    }
    rows
}

#[test]
fn reference_keeps_one_row_per_commit_and_includes_paths() {
    let rows = reference("aa\0Name\0mail\0Merge\n\nREADME.md\ndoc/README\nbb\0A\0B\0C\n");
    assert_eq!(rows.len(), 2);
    assert!(rows[0].merge && rows[0].readme);
    assert!(!rows[1].merge && !rows[1].readme);
}

fn measured(app: &mut GitRillApp, start: Instant, case: &str, number: usize) {
    let mut apply = Duration::ZERO;
    while app.repos[0].view.loading {
        let message = app.task_rx.recv_timeout(Duration::from_secs(120)).unwrap();
        let page = matches!(message, BackgroundResult::ViewLoaded { .. });
        let begin = Instant::now();
        app.handle_background(message, &Waker::new(|| {}));
        if page {
            apply += begin.elapsed();
        }
    }
    let total = start.elapsed();
    let repo = &app.repos[0];
    assert!(repo.view.error.is_none());
    let rows = repo.commits().len();
    assert_eq!(repo.graph().len(), rows);
    let cursor = if case == "all" {
        rows
    } else {
        repo.view.cursor
    };
    println!(
        "field {case} page={number} cursor={cursor} rows={rows} ms={:.3} apply_ms={:.3} cache={}",
        total.as_secs_f64() * 1000.,
        apply.as_secs_f64() * 1000.,
        repo.view.search_cache.reserved_bytes()
    );
}

#[test]
#[ignore = "set GITRILL_BENCH_REPO to a disposable full checkout"]
fn real_history_pages() {
    let Some(root) = std::env::var_os("GITRILL_BENCH_REPO") else {
        println!("Skipped field run: GITRILL_BENCH_REPO is unset");
        return;
    };
    let root = std::path::Path::new(&root);
    let git = Git::discover().unwrap();
    let reference_rows = reference(
        &git.command(root)
            .args([
                "-c",
                "core.quotePath=false",
                "log",
                "--date-order",
                "--no-show-signature",
                "--name-only",
                "--format=%H%x00%aN%x00%aE%x00%s",
                "--exclude=refs/stash",
                "--all",
            ])
            .run()
            .unwrap()
            .into_success()
            .unwrap(),
    );
    let mut app = GitRillApp::for_test();
    let start = Instant::now();
    let snapshot = gitrill_state::load_snapshot(&git, root).unwrap();
    app.repos.push(OpenRepo::new(snapshot, None));
    println!(
        "field snapshot rows={} ms={:.3} first_history_page={:?}",
        reference_rows.len(),
        start.elapsed().as_secs_f64() * 1000.,
        app.repos[0].snapshot.first_history_page
    );
    let w = Waker::new(|| {});
    let last = &reference_rows.last().unwrap().id;
    let mut checked = 0;
    let mode = std::env::var("GITRILL_BENCH_CASE").unwrap_or_default();
    assert!(matches!(
        mode.as_str(),
        "" | "all" | "search" | "cold" | "window"
    ));
    // Force a window on small fixtures to exercise SHA-256 capacity
    // independently of the real-time threshold on this machine.
    if mode == "window" {
        app.repos[0].view.search_cache = gitrill_git::HistoryCache::with_read_ahead();
    }
    let history_pages = if matches!(mode.as_str(), "search" | "cold") {
        1
    } else {
        std::env::var("GITRILL_BENCH_PAGES")
            .map_or(50, |v| v.parse::<usize>().unwrap().clamp(1, 250))
    };
    let graph_probe = std::env::var_os("GITRILL_BENCH_GRAPH").is_some();
    for number in 1..=history_pages {
        if number > 1 {
            let old_graph = Arc::downgrade(&app.repos[0].default_graph);
            let previous = (graph_probe
                && matches!(
                    number,
                    2 | 3 | 10 | 25 | 50 | 53 | 55 | 80 | 86 | 95 | 100 | 106 | 110
                ))
            .then(|| app.repos[0].default_graph.clone());
            let start = Instant::now();
            app.load_page(&w, 0, true);
            measured(&mut app, start, "all", number);
            if let Some(previous) = previous {
                verify_graph(&app.repos[0], &previous, number);
            }
            if app.repos[0].commits().len() > checked {
                assert!(
                    old_graph.upgrade().is_none(),
                    "retained graph at page {number}"
                );
            }
        }
        let repo = &app.repos[0];
        let count = (number * DEFAULT_LOG_LIMIT).min(reference_rows.len());
        assert_eq!(repo.commits().len(), count);
        for (i, row) in reference_rows.iter().enumerate().take(count).skip(checked) {
            assert!(repo.commits()[i].sha == row.id, "history row {i}");
        }
        checked = count;
        if !repo.history_more {
            assert_eq!(count, reference_rows.len());
            break;
        }
    }
    if matches!(mode.as_str(), "all" | "window") {
        return;
    }
    for (case, query, pages) in [
        ("miss", "gitrill-no-hit-f2927bb10", 1),
        ("tail", last.as_str(), 1),
        ("repeat", "gitrill-no-hit-de340f94f", 1),
        ("readme", "README", 4),
        ("merge", "MERGE", 6),
    ] {
        if mode == "cold" {
            if pages == 1 {
                continue;
            }
            app.repos[0].view.search_cache = Default::default();
        }
        let mut cursor = 0;
        for number in 1..=pages {
            let start = Instant::now();
            if number == 1 {
                search(&mut app, query);
            } else {
                app.load_page(&w, 0, true);
            }
            measured(&mut app, start, case, number);
            let repo = &app.repos[0];
            assert!(repo.view.cursor > cursor || !repo.view.more);
            cursor = repo.view.cursor;
            let expected = reference_rows[..cursor].iter().filter(|row| match case {
                "readme" => row.readme,
                "merge" => row.merge,
                "tail" => row.id == *last,
                _ => false,
            });
            assert!(
                repo.commits()
                    .iter()
                    .map(|c| &c.sha)
                    .eq(expected.map(|r| &r.id)),
                "different results at {case} page {number}"
            );
            if !repo.view.more {
                assert_eq!(cursor, reference_rows.len());
                break;
            }
        }
        // The reference command and equality check are outside the timers.
        // Use the same snapshot as the last page, with no live Git walk on a hit.
        let repo = &app.repos[0];
        let mut cache = repo.view.search_cache.clone();
        if case == "merge" && mode != "cold" && cache.reserved_bytes() > 0 {
            // Compare every hit, including paths beyond interactive pages.
            for (word, readme) in [("README", true), ("MERGE", false)] {
                let mut expected = reference_rows
                    .iter()
                    .filter(|r| if readme { r.readme } else { r.merge });
                let mut hits = 0;
                let mut scanned = 0;
                let state = cache
                    .visit(&git, &repo.snapshot.info, word, 0, |row| {
                        scanned += 1;
                        if let Some(commit) = row {
                            assert!(
                                expected.next().is_some_and(|r| r.id == commit.sha),
                                "different {word} hit at row {scanned}"
                            );
                            hits += 1;
                        }
                        ControlFlow::Continue(())
                    })
                    .unwrap();
                assert!(matches!(state, gitrill_git::HistoryVisit::Complete(_)));
                assert_eq!(scanned, reference_rows.len());
                assert!(expected.next().is_none());
                println!("verified {word} full search {hits} hits over {scanned} rows");
            }
        }
        if pages > 1 && cache.reserved_bytes() > 0 {
            let info = &repo.snapshot.info;
            let visible = repo.commits().iter().map(|row| row.sha.clone()).collect();
            let gitrill_git::HistoryVisit::Complete(topology) = cache
                .visit(&git, info, query, 1, |_| ControlFlow::Break(()))
                .unwrap()
            else {
                panic!("unexpected restart")
            };
            if let Some(links) = topology.bridges(&git, info, &visible).unwrap() {
                assert!(
                    links == git.history_bridges(info, &visible).unwrap(),
                    "different bridges for {case}"
                );
                println!(
                    "verified {case} topology for {} visible rows",
                    visible.len()
                );
            }
        }
        if pages == 1 {
            assert_eq!(cursor, reference_rows.len());
        }
    }
}

#[test]
#[ignore = "set GITRILL_BENCH_REPOS to three disposable checkouts in path-list format"]
fn real_history_sessions() {
    let Some(paths) = std::env::var_os("GITRILL_BENCH_REPOS") else {
        println!("Skipped multi-repository field run: GITRILL_BENCH_REPOS is unset");
        return;
    };
    let paths: Vec<_> = std::env::split_paths(&paths).collect();
    assert_eq!(paths.len(), 3);
    let git = Git::discover().unwrap();
    let mut app = GitRillApp::for_test();
    let rounds = std::env::var("GITRILL_BENCH_ROUNDS").map_or(1, |n| n.parse::<usize>().unwrap());
    assert!(rounds > 0);
    for round in 1..=rounds {
        println!("cycle {round}");
        session_round(&mut app, &git, &paths);
    }
}

fn session_round(app: &mut GitRillApp, git: &Git, paths: &[std::path::PathBuf]) {
    let w = Waker::new(|| {});
    let mut counts = Vec::new();
    for root in paths {
        let count = git
            .command(root)
            .args(["rev-list", "--count", "--exclude=refs/stash", "--all"])
            .run()
            .unwrap()
            .into_success()
            .unwrap()
            .trim()
            .parse::<usize>()
            .unwrap();
        counts.push(count);
        let snapshot = gitrill_state::load_snapshot(git, root).unwrap();
        app.repos.push(OpenRepo::new(snapshot, None));
    }
    let checkpoint = |app: &GitRillApp, phase: &str| {
        let bytes: Vec<_> = app
            .repos
            .iter()
            .map(|r| r.view.search_cache.reserved_bytes())
            .collect();
        let total: usize = bytes.iter().sum();
        assert!(total <= 63 * 1024 * 1024 + 768 * 1024);
        println!(
            "sessions pid={} phase={phase} total={total} bytes={bytes:?}",
            std::process::id()
        );
        std::thread::sleep(Duration::from_millis(400));
    };
    checkpoint(app, "before");
    let query = |app: &mut GitRillApp, indices: &[usize], pass: usize, counts: &[usize]| {
        let started = Instant::now();
        for &index in indices {
            app.repos[index].search_query = format!("gitrill-no-hit-f2927bb10-{pass}");
            app.apply_search(&w, index);
        }
        while indices.iter().any(|&i| app.repos[i].view.loading) {
            let message = app.task_rx.recv_timeout(Duration::from_secs(120)).unwrap();
            app.handle_background(message, &w);
        }
        let elapsed = started.elapsed();
        let mut rows = 0;
        for &index in indices {
            let repo = &app.repos[index];
            assert!(repo.view.error.is_none() && repo.commits().is_empty() && !repo.view.more);
            assert_eq!(repo.view.cursor, counts[index]);
            rows += repo.view.cursor;
        }
        println!(
            "query pass={pass} rows={rows} ms={:.2}",
            elapsed.as_secs_f64() * 1000.
        );
    };
    let concurrent = std::env::var_os("GITRILL_BENCH_CONCURRENT").is_some();
    for pass in 0..2 {
        if concurrent {
            query(app, &[0, 1, 2], pass, &counts);
        } else {
            for index in 0..counts.len() {
                query(app, &[index], pass, &counts);
            }
        }
        checkpoint(app, if pass == 0 { "initial" } else { "repeat" });
    }
    let held = Arc::downgrade(&app.repos[0].snapshot.commits);
    app.release_repository(0);
    assert!(held.upgrade().is_none());
    checkpoint(app, "closed-first");
    query(app, &[1], 2, &counts[1..]);
    checkpoint(app, "after-retry");
    app.release_repository(1);
    app.release_repository(0);
    checkpoint(app, "closed-all");
}

// Compare the same immutable prefix and color assignments outside the
// page timer. Alternate the order to reduce warm-cache bias.
fn verify_graph(repo: &OpenRepo, previous: &[GraphRow], number: usize) {
    let commits = &repo.snapshot.commits;
    let full = || {
        graph::layout_history_until_cancelled(commits, &HashMap::new(), previous, || false).unwrap()
    };
    let append = || graph::append_history_until_cancelled(commits, previous, || false).unwrap();
    let measure = |layout: &dyn Fn() -> Vec<GraphRow>| {
        let start = Instant::now();
        let rows = layout();
        let elapsed = start.elapsed();
        assert!(rows == repo.graph(), "different graph at page {number}");
        elapsed
    };
    let mut whole = [Duration::ZERO; 5];
    let mut incremental = whole;
    for i in 0..whole.len() {
        if i % 2 == 0 {
            whole[i] = measure(&full);
            incremental[i] = measure(&append);
        } else {
            incremental[i] = measure(&append);
            whole[i] = measure(&full);
        }
    }
    whole.sort_unstable();
    incremental.sort_unstable();
    println!(
        "graph page={number} full_ms={:.3} append_ms={:.3}",
        whole[2].as_secs_f64() * 1000.,
        incremental[2].as_secs_f64() * 1000.
    );
}
