//! Run separately from large_history. Timings are observations, not CI limits.
use cpui_test::{Harness, Role, Setup};
use gitrill_app::app::GitRillApp;
use std::{
    process::Command,
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "30k untracked files and 240 stable working-copy frames"]
fn working_copy_frames() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    for args in [
        &["init", "-q"][..],
        &["commit", "--allow-empty", "-m", "Initial"],
    ] {
        assert!(
            Command::new("git")
                .current_dir(path)
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.org",
                    "-c",
                    "commit.gpgsign=false"
                ])
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    for i in 0..30_000 {
        std::fs::write(path.join(format!("f{i:05}.txt")), "line\n").unwrap();
    }
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let mut h = Harness::with(
        Setup::new().size(1280, 800),
        GitRillApp::for_test_open(path.to_owned()),
    );
    let start = Instant::now();
    while h.find(Role::Button, "Local Changes").is_none() {
        assert!(start.elapsed() < Duration::from_secs(30));
        h.frame();
        thread::sleep(Duration::from_millis(5));
    }
    h.click(Role::Button, "Local Changes");
    for (stage, warmup) in [("initial", 600), ("selected", 300)] {
        if stage == "selected" {
            h.click(Role::Button, "U f00000.txt");
        }
        let warm = Instant::now();
        while warm.elapsed() < Duration::from_millis(warmup) {
            h.frame();
            thread::sleep(Duration::from_millis(5));
        }
        let mut samples = Vec::with_capacity(120);
        for _ in 0..120 {
            let start = Instant::now();
            h.frame();
            samples.push(start.elapsed());
        }
        samples.sort_unstable();
        println!("30k {stage} p50 {:?} p95 {:?}", samples[59], samples[113]);
    }
}
