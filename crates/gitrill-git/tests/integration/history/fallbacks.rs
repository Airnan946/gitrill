use super::*;
use gitrill_git::{HistoryCache, HistoryVisit, RepoInfo};
use std::ops::ControlFlow;

fn search(
    cache: &mut HistoryCache,
    git: &Git,
    info: &RepoInfo,
    query: &str,
    skip: usize,
) -> (Vec<String>, usize) {
    let mut hits = Vec::new();
    let mut scanned = 0;
    let result = cache
        .visit(git, info, query, skip, |row| {
            scanned += 1;
            if let Some(row) = row {
                hits.push(row.subject);
            }
            ControlFlow::Continue(())
        })
        .unwrap();
    assert!(matches!(result, HistoryVisit::Complete(_)));
    (hits, scanned)
}

#[test]
fn shallow_history_uses_the_current_boundary_even_when_head_does_not_move() {
    let repo = TestRepo::new();
    for subject in ["root", "boundary", "middle", "tip"] {
        repo.write("note.txt", subject);
        repo.commit(subject);
    }
    repo.run(&["clone", "--no-local", "--depth=3", ".", "../shallow"]);
    let git = repo.git();
    let info = git.open(&repo.root.join("../shallow")).unwrap();
    let head = repo.run(&["-C", "../shallow", "rev-parse", "HEAD"]);
    let mut cache = HistoryCache::with_read_ahead();
    let page = cache.overlapping_page(&git, &info, 0, 2).unwrap().unwrap();
    assert_eq!(page, git.log(&info, 2).unwrap());
    assert_eq!(cache.reserved_bytes(), 0);
    assert_eq!(search(&mut cache, &git, &info, "root", 0), (vec![], 3));
    assert_eq!(
        search(&mut cache, &git, &info, "note.txt", 1),
        (vec!["middle".into(), "boundary".into()], 2)
    );
    assert_eq!(cache.reserved_bytes(), 0);
    assert!(!cache.is_linear());

    repo.run(&["-C", "../shallow", "fetch", "--unshallow"]);
    assert_eq!(repo.run(&["-C", "../shallow", "rev-parse", "HEAD"]), head);
    assert_eq!(
        search(&mut cache, &git, &info, "root", 0),
        (vec!["root".into()], 4)
    );
    assert!(cache.reserved_bytes() > 0);
    assert!(cache.is_linear());
}

#[test]
fn adding_a_linked_worktree_invalidates_the_main_index_and_keeps_maps_local() {
    let repo = TestRepo::new();
    repo.write("note.txt", "one");
    repo.commit("first");
    repo.write("note.txt", "two");
    repo.commit("second");
    let git = repo.git();
    let main = git.open(&repo.root).unwrap();
    let mut cache = HistoryCache::default();
    search(&mut cache, &git, &main, "missing", 0);
    assert!(cache.reserved_bytes() > 0);
    // A detached worktree can appear without moving any branch.
    repo.run(&["worktree", "add", "--detach", "../linked", "HEAD"]);
    let result = cache
        .visit(&git, &main, "note.txt", 1, |_| panic!("stale index"))
        .unwrap();
    assert!(matches!(result, HistoryVisit::Restart));

    let linked = git.open(&repo.root.join("../linked")).unwrap();
    std::fs::write(
        linked.root.join(".mailmap"),
        "Linked <linked@example.org> <test@example.com>\n",
    )
    .unwrap();
    let query = "linked@example.org";
    assert_eq!(search(&mut cache, &git, &main, query, 0), (vec![], 2));
    assert_eq!(cache.reserved_bytes(), 0);
    assert_eq!(
        search(&mut cache, &git, &linked, query, 0),
        (vec!["second".into(), "first".into()], 2)
    );
    assert_eq!(cache.reserved_bytes(), 0);
    std::fs::remove_file(linked.root.join(".mailmap")).unwrap();
    assert_eq!(search(&mut cache, &git, &linked, query, 0), (vec![], 2));
}

#[test]
#[ignore = "fills the process-wide search budget, run in isolation"]
fn concurrent_index_builds_leave_other_searches_streaming_until_the_last_release() {
    use std::io::Write;
    use std::process::Stdio;
    use std::sync::Barrier;

    let repo = TestRepo::new();
    // Each header and its folded keys occupy more than half a 256 KiB block.
    // Exactly 120 records fill one index without triggering compaction.
    let mut child = Command::new("git")
        .current_dir(&repo.root)
        .env("GIT_CONFIG_GLOBAL", &repo.gitconfig)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = child.stdin.take().unwrap();
    let subject = "x".repeat(68 * 1024);
    for i in 0..120 {
        writeln!(
            stream,
            "commit refs/heads/main\ncommitter Test <test@example.org> {} +0000\ndata {}\n{subject}",
            1_700_000_000 + i,
            subject.len()
        )
        .unwrap();
    }
    drop(stream);
    assert!(child.wait().unwrap().success());
    repo.run(&["clone", "--no-checkout", ".", "../other"]);
    let git = repo.git();
    let main = git.open(&repo.root).unwrap();
    let other = git.open(&repo.root.join("../other")).unwrap();
    let start = Barrier::new(2);
    let build = |info: &RepoInfo| {
        let mut cache = HistoryCache::default();
        start.wait();
        assert_eq!(search(&mut cache, &git, info, "missing", 0), (vec![], 120));
        cache
    };
    let (first, second) = std::thread::scope(|s| {
        let first = s.spawn(|| build(&main));
        let second = build(&other);
        (first.join().unwrap(), second)
    });
    assert_eq!(first.reserved_bytes(), 120 * 272 * 1024);
    assert_eq!(second.reserved_bytes(), first.reserved_bytes());

    let third = TestRepo::new();
    third.write("needle.txt", "found");
    third.commit("first");
    third.write("other.txt", "missing");
    third.commit("second");
    let git = third.git();
    let info = git.open(&third.root).unwrap();
    let check = |cache: &mut HistoryCache| {
        assert_eq!(
            search(cache, &git, &info, "needle.txt", 0),
            (vec!["first".into()], 2)
        );
    };
    let mut cache = HistoryCache::default();
    let held = first.clone();
    drop(first);
    check(&mut cache);
    assert_eq!(cache.reserved_bytes(), 0);
    drop(held);
    check(&mut cache);
    assert!(cache.reserved_bytes() > 0);
}
