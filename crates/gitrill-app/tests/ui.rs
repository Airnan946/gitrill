//! Headless UI tests driven through CPUI's test harness.

use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use cpui::Shortcut;
use cpui_test::{Harness, Role};
use gitrill_app::app::GitRillApp;

static TRANSLATIONS_LOCK: Mutex<()> = Mutex::new(());

#[path = "ui/appearance.rs"]
mod appearance;
#[path = "ui/changes.rs"]
mod changes;
#[path = "ui/history.rs"]
mod history;
#[path = "ui/integration.rs"]
mod integration;
#[path = "ui/linked_repositories.rs"]
mod linked_repositories;
#[path = "ui/mainline.rs"]
mod mainline;
#[path = "ui/patches.rs"]
mod patches;
#[path = "ui/preview.rs"]
mod preview;
#[path = "ui/references.rs"]
mod references;
#[path = "ui/remotes.rs"]
mod remotes;
#[path = "ui/settings.rs"]
mod settings;
#[path = "ui/stashes.rs"]
mod stashes;
#[path = "ui/tools.rs"]
mod tools;
#[path = "ui/welcome.rs"]
mod welcome;

fn run_git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "user.name=Test User",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("git must be installed to run tests");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn assert_inline_buttons(h: &mut Harness<GitRillApp>, field: &str, buttons: &[&str]) {
    let input = h.get(Role::TextInput, field).rect();
    let mut right = input.x + input.w;
    for label in buttons {
        let button = h.get(Role::Button, label).rect();
        let gap = button.x - right;
        let offset = button.y + button.h / 2. - (input.y + input.h / 2.);
        assert!(
            (0.0..=3.0).contains(&gap) && offset.abs() <= 1.,
            "{label} should align with {field}, gap {gap}, offset {offset}"
        );
        right = button.x + button.w;
    }
}

fn wait_until(
    harness: &mut Harness<GitRillApp>,
    mut condition: impl FnMut(&mut Harness<GitRillApp>) -> bool,
) -> bool {
    for _ in 0..600 {
        harness.frame();
        if condition(harness) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn init_repo_with_history(root: &Path, main_subject: &str, feature_subject: &str) {
    std::fs::create_dir_all(root).unwrap();
    run_git(root, &["init"]);
    run_git(root, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    std::fs::write(root.join("base.txt"), "base\n").unwrap();
    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", "Base commit"]);
    run_git(root, &["checkout", "-b", "feature"]);
    std::fs::write(root.join("feature.txt"), "feature\n").unwrap();
    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", feature_subject]);
    run_git(root, &["checkout", "main"]);
    std::fs::write(root.join("main.txt"), "main\n").unwrap();
    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", main_subject]);
}

fn git_stdout(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()
        .expect("git must be installed to run tests");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn init_repo_for_working_copy(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    run_git(root, &["init"]);
    run_git(root, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    run_git(root, &["config", "user.name", "Test User"]);
    run_git(root, &["config", "user.email", "test@example.com"]);
    run_git(root, &["config", "commit.gpgsign", "false"]);
}

const RED_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0xc9, 0xfe, 0x92, 0xef, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];
const BLUE_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x60, 0xf8, 0xff,
    0x1f, 0x00, 0x03, 0x02, 0x01, 0xff, 0xe6, 0x77, 0x0b, 0xae, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn has_alert(h: &Harness<GitRillApp>, message: &str) -> bool {
    h.all(Role::Alert)
        .iter()
        .any(|a| a.node.value().is_some_and(|s| s.contains(message)))
}

fn has_label(h: &mut Harness<GitRillApp>, part: &str) -> bool {
    h.all(Role::Label)
        .iter()
        .any(|l| l.name().is_some_and(|text| text.contains(part)))
}

// Keep the exact test filter in docs/review-validation-2026-12-30.md valid.
#[test]
fn welcome_forgets_favorited_group_member_and_keeps_other_repositories() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let tmp = tempfile::tempdir().unwrap();
    let first = tmp.path().join("first");
    let second = tmp.path().join("second");
    init_repo_with_history(&first, "First work", "First topic");
    init_repo_with_history(&second, "Second work", "Second topic");
    let mut h = Harness::new(GitRillApp::for_test_open_many(vec![first, second]));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Refresh")
        .is_some()));
    h.click(Role::Button, "Welcome");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "first")
        .is_some()
        && h.find(Role::Button, "second").is_some()));
    h.click(Role::TextInput, "Search name or path");
    h.type_text("first");
    h.click(Role::Button, "Add to favorites");
    h.click(Role::Button, "Favorites");
    assert!(h.find(Role::Button, "first").is_some());
    h.click(
        Role::Button,
        "Change group for first (currently Default group)",
    );
    h.click(Role::MenuItem, "New group");
    h.click(Role::TextInput, "Group name");
    h.type_text("Desktop");
    h.click(Role::Button, "New group");
    assert!(h.find(Role::Button, "first").is_some());
    h.click(Role::Button, "More actions");
    h.click(Role::MenuItem, "Remove from repository list");
    h.click(Role::Button, "Confirm");
    h.click(Role::Button, "All repositories");
    h.click(Role::TextInput, "Search name or path");
    h.shortcut(Shortcut::command('a'));
    h.key(cpui::Key::Backspace);
    assert!(h.find(Role::Button, "first").is_none());
    assert!(h.find(Role::Button, "second").is_some());
    assert!(h.find(Role::Button, "Desktop").is_some());
    h.click(Role::Button, "More actions");
    h.click(Role::MenuItem, "Remove from repository list");
    h.click(Role::Button, "Confirm");
    h.frame();
    assert!(
        h.find(Role::Heading, "Open your first repository")
            .is_some()
    );
}
