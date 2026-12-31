//! Repeatable local benchmark. Run with --ignored --nocapture, one process per sample.
use cpui_test::{Harness, Role};
use gitrill_app::app::GitRillApp;
use gitrill_git::{CancelToken, Git};
use std::{
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "10k commits, synthetic file storm and 8 MiB working diff"]
fn large_history() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let cmd = || {
        let mut cmd = Command::new("git");
        cmd.current_dir(path);
        cmd
    };
    assert!(
        cmd()
            .args(["init", "-q", "-b", "main"])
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
    for n in 0..10000 {
        let row = format!("commit {n}");
        writeln!(stream,"commit refs/heads/main\ncommitter Test <test@example.org> {} +0000\ndata {}\n{}\nM 100644 inline note.txt\ndata {}\n{}\n",1700000000+n,row.len(),row,row.len(),row).unwrap();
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
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let git = Git::discover().unwrap();
    let info = git.open(path).unwrap();
    let start = Instant::now();
    let mut h = Harness::new(GitRillApp::for_test_open(path.to_owned()));
    while h.find(Role::Button, "commit 9999").is_none() {
        assert!(start.elapsed() < Duration::from_secs(15));
        h.frame();
        thread::sleep(Duration::from_millis(3));
    }
    println!("first {:?}", start.elapsed());
    let point = h.get(Role::Button, "commit 9999").center();
    let mut samples = Vec::new();
    for _ in 0..120 {
        let start = Instant::now();
        h.scroll_at(point, 0., 102.);
        samples.push(start.elapsed());
    }
    samples.sort();
    println!("scroll p50 {:?} p95 {:?}", samples[60], samples[113]);
    drop(h);
    let start = Instant::now();
    let results = git
        .search_commits(
            &info,
            "commit 4242",
            gitrill_model::CommitSearchMethod::ByMessage,
            false,
            1000,
        )
        .unwrap();
    assert_eq!(results.len(), 1);
    println!("search {:?}", start.elapsed());
    let watcher =
        gitrill_state::RepositoryWatcher::new(&info, gitrill_state::DEFAULT_DEBOUNCE).unwrap();
    let file = path.join("note.txt");
    for i in 0..2000 {
        std::fs::write(&file, i.to_string()).unwrap();
    }
    let start = Instant::now();
    while watcher.drain().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
    let snap = gitrill_state::load_snapshot(&git, path).unwrap();
    assert_eq!(snap.changes.len(), 1);
    println!("burst to snapshot {:?}", start.elapsed());
    drop(watcher);
    std::fs::write(&file, "a".repeat(8 * 1024 * 1024)).unwrap();
    let start = Instant::now();
    let diff = git
        .working_file_diff(&info, &snap.changes[0], false)
        .unwrap();
    println!("8MiB read {:?}", start.elapsed());
    std::hint::black_box(diff);
    let token = CancelToken::new();
    thread::scope(|s| {
        let job = s.spawn(|| {
            git.working_file_diff_cancellable(&info, &snap.changes[0], false, token.clone())
        });
        thread::sleep(Duration::from_millis(1));
        let start = Instant::now();
        token.cancel();
        assert!(job.join().unwrap().is_err());
        println!("cancel {:?}", start.elapsed());
    });
}
