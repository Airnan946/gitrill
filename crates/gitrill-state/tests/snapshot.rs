use std::path::Path;
use std::process::Command;

use gitrill_git::Git;
use gitrill_model::{ChangeState, RefKind};
use gitrill_state::load_snapshot;

struct TestRepo {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    gitconfig: std::path::PathBuf,
}

impl TestRepo {
    fn new() -> TestRepo {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let gitconfig = dir.path().join("gitconfig");
        std::fs::write(&gitconfig, "").unwrap();
        let repo = TestRepo {
            _dir: dir,
            root,
            gitconfig,
        };
        repo.run(&["init"]);
        repo.run(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        repo
    }

    fn run(&self, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(&self.root)
            .env("GIT_CONFIG_GLOBAL", &self.gitconfig)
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

    fn write(&self, name: &str, content: &str) {
        std::fs::write(self.root.join(name), content).unwrap();
    }
}

fn git() -> Git {
    Git::discover().expect("git must be installed and >= 2.25.1")
}

#[test]
fn loads_snapshot_of_repository_with_changes_and_commits() {
    let repo = TestRepo::new();
    let git = git();

    let empty = load_snapshot(&git, &repo.root).unwrap();
    assert_eq!(empty.branch.as_deref(), Some("main"));
    assert!(empty.changes.is_empty());
    assert!(empty.commits.is_empty());
    assert!(empty.first_history_page.is_none());

    repo.write("README.md", "hello\n");
    repo.run(&["add", "."]);
    repo.run(&["commit", "-m", "Initial commit"]);
    repo.run(&["tag", "v1"]);
    repo.run(&["branch", "feature"]);
    repo.run(&[
        "remote",
        "add",
        "origin",
        "https://example.com/repository.git",
    ]);

    repo.write("README.md", "changed\n");
    repo.write("new.txt", "untracked\n");

    // A subdirectory should discover the same repository.
    let snapshot = load_snapshot(&git, &repo.root.join(".")).unwrap();
    assert_eq!(
        snapshot.info.root,
        std::fs::canonicalize(&repo.root).unwrap()
    );
    assert_eq!(snapshot.branch.as_deref(), Some("main"));
    assert_eq!(snapshot.commits.len(), 1);
    assert_eq!(snapshot.commits[0].subject, "Initial commit");
    assert!(
        snapshot.commits[0]
            .refs
            .iter()
            .any(|r| r.kind == RefKind::CurrentBranch && r.name == "main")
    );
    assert!(
        snapshot
            .branches
            .iter()
            .any(|branch| branch.is_local && branch.name == "feature")
    );
    assert!(
        snapshot
            .branches
            .iter()
            .any(|branch| branch.is_current && branch.name == "main")
    );
    assert!(snapshot.tags.iter().any(|tag| tag.name == "v1"));
    assert_eq!(snapshot.remotes.len(), 1);
    assert_eq!(snapshot.remotes[0].name, "origin");
    assert!(snapshot.stashes.is_empty());
    assert_eq!(snapshot.worktrees.len(), 1);
    assert_eq!(
        std::fs::canonicalize(&snapshot.worktrees[0].path).unwrap(),
        std::fs::canonicalize(&repo.root).unwrap()
    );
    assert!(snapshot.submodules.is_empty());
    assert!(
        snapshot
            .changes
            .iter()
            .any(|c| c.path == "README.md" && c.worktree == ChangeState::Modified)
    );
    assert!(
        snapshot
            .changes
            .iter()
            .any(|c| c.path == "new.txt" && c.worktree == ChangeState::Untracked)
    );

    repo.run(&["stash", "push", "-m", "saved work"]);
    let snapshot = load_snapshot(&git, &repo.root).unwrap();
    assert_eq!(snapshot.stashes.len(), 1);
    assert!(snapshot.stashes[0].message.contains("saved work"));
    assert!(
        snapshot
            .changes
            .iter()
            .any(|c| c.path == "new.txt" && c.worktree == ChangeState::Untracked)
    );

    let missing = load_snapshot(&git, Path::new("/definitely/not/a/repo")).unwrap_err();
    assert!(missing.to_string().contains("cannot open"), "{missing}");
}

#[test]
fn loads_snapshot_of_bare_repository() {
    let dir = tempfile::tempdir().unwrap();
    let bare = dir.path().join("bare.git");
    let output = Command::new("git")
        .args(["init", "--bare"])
        .arg(&bare)
        .output()
        .expect("git must be installed");
    assert!(output.status.success());

    let git = git();
    let snapshot = load_snapshot(&git, &bare).unwrap();
    assert!(snapshot.info.bare);
    assert!(snapshot.changes.is_empty());
    assert!(snapshot.commits.is_empty());
    assert!(snapshot.branches.is_empty());
    assert!(snapshot.tags.is_empty());
    assert!(snapshot.remotes.is_empty());
    assert!(snapshot.stashes.is_empty());
    assert!(snapshot.submodules.is_empty());
    assert_eq!(snapshot.worktrees.len(), 1);
    assert!(snapshot.worktrees[0].is_bare);
}
