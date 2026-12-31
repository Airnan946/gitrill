use std::path::{Path, PathBuf};
use std::process::Command;

use gitrill_git::{CancelToken, Git, LogOptions, ResetMode};
use gitrill_model::{
    ChangeState, CommitSearchMethod, FileDiffContent, RefKind, RepoOperation, build_diff,
    change_blocks,
};
use tempfile::TempDir;

struct TestRepo {
    _dir: TempDir,
    root: PathBuf,
    gitconfig: PathBuf,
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

    fn try_run(&self, args: &[&str]) -> std::process::Output {
        Command::new("git")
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
            .expect("git must be installed to run tests")
    }

    fn run(&self, args: &[&str]) -> String {
        let output = self.try_run(args);
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.root.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    fn commit(&self, message: &str) {
        self.run(&["add", "."]);
        self.run(&["commit", "-m", message]);
    }

    fn git(&self) -> Git {
        git().with_global_config(self.gitconfig.clone())
    }
}

fn git() -> Git {
    Git::discover().expect("git must be installed and >= 2.25.1")
}

#[path = "integration/commits.rs"]
mod commits;
#[path = "integration/conflicts.rs"]
mod conflicts;
#[path = "integration/history.rs"]
mod history;
#[path = "integration/line_edits.rs"]
mod line_edits;
#[path = "integration/linked_repositories.rs"]
mod linked_repositories;
#[path = "integration/mainline.rs"]
mod mainline;
#[path = "integration/operations.rs"]
mod operations;
#[path = "integration/previews.rs"]
mod previews;
#[path = "integration/references.rs"]
mod references;
#[path = "integration/repository.rs"]
mod repository;
#[path = "integration/revisions.rs"]
mod revisions;
#[path = "integration/sync.rs"]
mod sync;
#[path = "integration/tools.rs"]
mod tools;
#[path = "integration/working_copy.rs"]
mod working_copy;
