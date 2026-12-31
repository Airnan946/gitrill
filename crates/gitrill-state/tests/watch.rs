//! Standalone watch probes use independent repositories and no GUI.
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use gitrill_git::{CancelToken, Git};
use gitrill_state::{DEFAULT_DEBOUNCE, RefreshScope, RepositoryWatcher};

fn sample(phase: &str, count: usize) {
    // Allow an external sampler to query this process after backends settle.
    std::thread::sleep(Duration::from_millis(400));
    println!(
        "watch phase={phase} count={count} pid={}",
        std::process::id()
    );
    std::thread::sleep(Duration::from_millis(600));
}

#[test]
#[ignore = "20 repositories, burst writes and idle resource sampling windows"]
fn watch_resources() {
    let tmp = tempfile::tempdir().unwrap();
    let git = Git::discover().unwrap();
    let mut repos = Vec::new();
    for i in 0..20 {
        let root = tmp.path().join(format!("repo-{i}"));
        git.create_repository(&root, None, "main", CancelToken::new())
            .unwrap();
        repos.push(git.open(&root).unwrap());
    }
    sample("baseline", 0);
    for count in [1, 8, 20] {
        let (tx, rx) = mpsc::channel();
        let mut watchers = Vec::new();
        for (i, repo) in repos[..count].iter().enumerate() {
            let tx = tx.clone();
            let wake = Arc::new(move || {
                let _ = tx.send(i);
            });
            watchers
                .push(RepositoryWatcher::with_notify(repo, DEFAULT_DEBOUNCE, Some(wake)).unwrap());
        }
        drop(tx);
        sample("active", count);
        for watcher in &watchers {
            watcher.drain();
        }
        while rx.try_recv().is_ok() {}
        for i in 0..2000 {
            std::fs::write(repos[i % count].root.join("sample.txt"), i.to_string()).unwrap();
        }
        let end = Instant::now();
        let mut changed = vec![false; count];
        while !changed.iter().all(|seen| *seen) {
            let remaining = Duration::from_secs(10).saturating_sub(end.elapsed());
            let i = rx.recv_timeout(remaining).unwrap();
            changed[i] |= watchers[i].drain().contains(RefreshScope::WORKING_COPY);
        }
        println!(
            "all {count} watchers observed writes after {:?}",
            end.elapsed()
        );
        drop(watchers);
        sample("closed", count);
        while rx.try_recv().is_ok() {}
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
}
