use super::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(15);
static EXCLUSIVE: Mutex<()> = Mutex::new(());

fn occupy(pool: &Pool, count: usize) -> Vec<mpsc::Sender<()>> {
    let (started, running) = mpsc::channel();
    let mut held = vec![];
    for _ in 0..count {
        let (release, paused) = mpsc::channel::<()>();
        held.push(release);
        let started = started.clone();
        pool.submit(
            CancelToken::new(),
            0,
            Box::new(move || {
                started.send(std::thread::current().id()).unwrap();
                let _ = paused.recv_timeout(TIMEOUT);
            }),
        )
        .unwrap();
    }
    let ids = (0..count)
        .map(|_| running.recv_timeout(TIMEOUT).unwrap())
        .collect::<HashSet<_>>();
    assert_eq!(ids.len(), count);
    held
}

#[test]
fn cancelled_jobs_free_queue_slots_and_never_start() {
    let pool = Pool::new("test", 1);
    let held = occupy(&pool, 1);
    let cancelled = CancelToken::new();
    let launched = Arc::new(AtomicBool::new(false));
    for _ in 0..MAX_WAITING {
        let launched = launched.clone();
        pool.submit(
            cancelled.clone(),
            0,
            Box::new(move || launched.store(true, Ordering::SeqCst)),
        )
        .unwrap();
    }
    assert_eq!(
        pool.submit(CancelToken::new(), 0, Box::new(|| {})),
        Err(Busy::Full)
    );
    cancelled.cancel();
    assert_eq!(
        pool.submit(cancelled, 0, Box::new(|| {})),
        Err(Busy::Cancelled)
    );
    let (tx, rx) = mpsc::channel();
    pool.submit(
        CancelToken::new(),
        0,
        Box::new(move || tx.send(()).unwrap()),
    )
    .unwrap();
    drop(held);
    rx.recv_timeout(TIMEOUT).unwrap();
    assert!(!launched.load(Ordering::SeqCst));
}

#[test]
fn worker_rechecks_cancellation_after_dequeuing_and_caps_retained_inputs() {
    let pool = Pool::new("test", 1);
    let held = occupy(&pool, 1);
    let token = CancelToken::new();
    let (tx, rx) = mpsc::channel();
    pool.submit(
        token.clone(),
        MAX_PREVIEW_BYTES,
        Box::new(move || tx.send(()).unwrap()),
    )
    .unwrap();
    assert_eq!(
        pool.submit(CancelToken::new(), 1, Box::new(|| {})),
        Err(Busy::Full)
    );
    token.cancel();
    drop(held);
    assert_eq!(
        rx.recv_timeout(TIMEOUT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
fn no_worker_means_explicit_failure() {
    let pool = Pool::new("disabled", 0);
    assert_eq!(
        pool.submit(CancelToken::new(), 0, Box::new(|| {})),
        Err(Busy::Full)
    );
}

#[derive(Default)]
struct Activity {
    active: AtomicUsize,
    peak: AtomicUsize,
    workers: Mutex<HashSet<std::thread::ThreadId>>,
}

impl Activity {
    fn record<T>(&self, task: impl FnOnce() -> T) -> T {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(active, Ordering::SeqCst);
        self.workers
            .lock()
            .unwrap()
            .insert(std::thread::current().id());
        let result = task();
        self.active.fetch_sub(1, Ordering::SeqCst);
        result
    }

    fn peak(&self) -> usize {
        self.peak.load(Ordering::SeqCst)
    }

    fn worker_count(&self) -> usize {
        self.workers.lock().unwrap().len()
    }
}

#[test]
#[ignore = "occupies all global worker slots, run in isolation"]
fn queue_saturation_reports_errors_without_waiting_for_workers() {
    use crate::app::inspector::Read;
    let _guard = EXCLUSIVE.lock().unwrap();
    crate::translations::install();
    cpui::i18n::set_language("en-US");
    let held = occupy(&READS, 4);
    let obsolete = CancelToken::new();
    for _ in 0..MAX_WAITING {
        git(obsolete.clone(), || {}).unwrap();
    }
    let (tx, rx) = mpsc::channel();
    read(
        CancelToken::new(),
        |_| Ok(1),
        move |result| tx.send(result).unwrap(),
    );
    assert_eq!(rx.try_recv().unwrap(), Err(Busy::Full.to_string()));
    // Opening a repository uses a structured result. Even without an
    // available worker the UI must clear the request so Retry can work.
    let mut app = crate::app::GitRillApp::for_test();
    let waker = cpui::Waker::new(|| {});
    let tmp = tempfile::tempdir().unwrap();
    for _ in 0..2 {
        app.start_open(waker.clone(), tmp.path().to_owned());
        let reply = app.task_rx.try_recv().unwrap();
        assert!(
            matches!(&reply, crate::workspace::BackgroundResult::RepoLoaded {
            result: Err(gitrill_git::GitError::Io(message)), ..
        } if *message == Busy::Full.to_string())
        );
        app.handle_background(reply, &waker);
        assert!(app.loading.is_empty() && app.home.opening.is_empty());
        assert!(app.repos.is_empty());
    }
    let mut view = Read::<usize>::Idle;
    view.cancellable(&cpui::Waker::new(|| {}), |_| Ok(1));
    view.poll();
    assert!(matches!(view, Read::Failed(message) if message == Busy::Full.to_string()));
    let (tx, rx) = mpsc::channel();
    preview(CancelToken::new(), move || tx.send(()).unwrap()).unwrap();
    rx.recv_timeout(TIMEOUT).unwrap();
    obsolete.cancel();
    drop(held);

    let held = occupy(&PREVIEWS, 2);
    let obsolete = CancelToken::new();
    PREVIEWS
        .submit(obsolete.clone(), MAX_PREVIEW_BYTES, Box::new(|| {}))
        .unwrap();
    let (tx, rx) = mpsc::channel();
    file(
        CancelToken::new(),
        |_| {
            Ok(FileDiff {
                path: "test".into(),
                old_label: String::new(),
                new_label: String::new(),
                original_path: None,
                content: FileDiffContent::Text {
                    old: "x".into(),
                    new: "y".into(),
                },
            })
        },
        |_, _| Ok(1),
        move |result| tx.send(result).unwrap(),
    );
    assert_eq!(
        rx.recv_timeout(TIMEOUT).unwrap(),
        Err(Busy::Full.to_string())
    );
    obsolete.cancel();
    drop(held);
}

#[test]
#[ignore = "standalone real Git and CPU worker measurements"]
fn read_and_preview_worker_limits() {
    use crate::app::prepare_file_diff;
    use cpui::Waker;
    use gitrill_git::Git;
    use gitrill_model::{Change, ChangeState};
    let _guard = EXCLUSIVE.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let git = Git::discover().unwrap();
    let command = |args: &[&str]| {
        git.command(root)
            .args([
                "-c",
                "user.name=Preview",
                "-c",
                "user.email=preview@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args.iter().copied())
            .run()
            .unwrap()
            .into_success()
            .unwrap()
    };
    command(&["init", "-q"]);
    std::fs::write(
        root.join("lines.txt"),
        "text for the preview\n".repeat(8000),
    )
    .unwrap();
    command(&["add", "lines.txt"]);
    command(&["commit", "-qm", "Sample"]);
    let info = git.open(root).unwrap();
    let change = Change {
        path: "lines.txt".into(),
        original_path: None,
        index: ChangeState::Added,
        worktree: ChangeState::None,
        conflict: Default::default(),
    };
    let reads = Arc::new(Activity::default());
    let cpu = Arc::new(Activity::default());
    let (tx, rx) = mpsc::channel();
    let mut timings = Vec::new();
    let start = Instant::now();
    for _ in 0..40 {
        let git = git.clone();
        let info = info.clone();
        let change = change.clone();
        let read = reads.clone();
        let build = cpu.clone();
        let tx = tx.clone();
        let submit = Instant::now();
        file(
            CancelToken::new(),
            move |token| {
                read.record(|| {
                    git.with_cancel(token)
                        .commit_file_diff(&info, "HEAD", None, &change)
                        .map_err(|err| err.to_string())
                })
            },
            move |input, token| {
                build.record(|| {
                    let result = prepare_file_diff(input, token, &Waker::new(|| {}), false)?;
                    Ok(result.model.unwrap().rows.len())
                })
            },
            move |result| tx.send(result).unwrap(),
        );
        timings.push(submit.elapsed());
    }
    for _ in 0..40 {
        assert_eq!(rx.recv_timeout(TIMEOUT).unwrap().unwrap(), 8000);
    }
    timings.sort_unstable();
    let elapsed = start.elapsed();
    eprintln!(
        "40x8000 lines Git peak={} threads={} model peak={} threads={} submitted p50={:?} p95={:?} elapsed={elapsed:?}",
        reads.peak(),
        reads.worker_count(),
        cpu.peak(),
        cpu.worker_count(),
        timings[20],
        timings[37]
    );
    assert!((1..=4).contains(&reads.peak()));
    assert!((1..=2).contains(&cpu.peak()));
    assert!(reads.worker_count() <= 4 && cpu.worker_count() <= 2);
    assert_eq!(reads.active.load(Ordering::SeqCst), 0);
    assert_eq!(cpu.active.load(Ordering::SeqCst), 0);
}

#[test]
fn history_helpers_use_only_idle_slots_and_leave_foreground_capacity() {
    let pool = Pool::new("history", 4);
    let held = occupy(&pool, 1);
    let deadline = Instant::now() + TIMEOUT;
    while pool.0.waiting.lock().unwrap().idle != 3 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut helpers = vec![];
    for _ in 0..2 {
        let (release, wait) = mpsc::channel::<()>();
        helpers.push(release);
        assert!(pool.offer(Box::new(move || {
            let _ = wait.recv_timeout(TIMEOUT);
        })));
    }
    assert!(!pool.offer(Box::new(|| panic!("borrowed the last worker"))));
    let (done, received) = mpsc::channel();
    pool.submit(
        CancelToken::new(),
        0,
        Box::new(move || done.send(()).unwrap()),
    )
    .unwrap();
    received.recv_timeout(TIMEOUT).unwrap();
    drop(helpers);
    drop(held);
}
