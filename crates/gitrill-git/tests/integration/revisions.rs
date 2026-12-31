use super::*;

#[test]
fn compares_revisions_and_commit_ranges() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\n");
    repo.commit("Base");
    repo.write("a.txt", "two\n");
    repo.write("b.txt", "new\n");
    repo.commit("Second");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let original = git.resolve_revision(&info, "HEAD~1").unwrap();
    repo.run(&["tag", "-a", "base-tag", "-m", "base", "HEAD~1"]);
    assert_eq!(git.resolve_revision(&info, "base-tag").unwrap(), original);
    assert!(git.resolve_revision(&info, "--help").is_err());
    let changes = git.compare_revisions(&info, "HEAD~1", "HEAD").unwrap();
    assert_eq!(changes.len(), 2);
    assert!(
        changes
            .iter()
            .any(|change| change.path == "a.txt" && change.index == ChangeState::Modified)
    );
    assert!(
        changes
            .iter()
            .any(|change| change.path == "b.txt" && change.index == ChangeState::Added)
    );
    assert!(
        git.compare_revisions(&info, "HEAD", "HEAD")
            .unwrap()
            .is_empty()
    );
    assert!(git.compare_revisions(&info, " ", "HEAD").is_err());
    let combined = git.compare_revisions(&info, "HEAD~1", "HEAD").unwrap();
    let modified = combined
        .iter()
        .find(|change| change.path == "a.txt")
        .unwrap();
    let diff = git
        .commit_file_diff(&info, "HEAD", Some("HEAD~1"), modified)
        .unwrap();
    assert!(matches!(diff.content, FileDiffContent::Text { .. }));
}

#[test]
fn reads_file_history_and_blame() {
    let repo = TestRepo::new();
    repo.write("file.txt", "one\ntwo\n");
    repo.commit("Base");
    repo.write("file.txt", "one\nchanged\n");
    repo.commit("Change second line");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let history = git.file_history(&info, "file.txt", None, 20).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].subject, "Change second line");
    assert_eq!(history[1].subject, "Base");
    let older = git
        .file_history(&info, "file.txt", Some("HEAD~1"), 20)
        .unwrap();
    assert_eq!(older.len(), 1);
    assert_eq!(older[0].subject, "Base");

    let lines = git.blame(&info, "file.txt", Some("HEAD")).unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].text, "one");
    assert_eq!(lines[1].text, "changed");
    assert_eq!(lines[1].line, 2);
    assert_ne!(lines[0].sha, lines[1].sha);
    assert!(git.blame(&info, " ", None).is_err());
    assert!(git.file_history(&info, " ", None, 10).is_err());

    let second_line = git.line_history(&info, "file.txt", 2, 2, None, 20).unwrap();
    assert_eq!(second_line.len(), 2);
    assert_eq!(second_line[0].subject, "Change second line");
    assert_eq!(second_line[1].subject, "Base");
    let first_line = git.line_history(&info, "file.txt", 1, 1, None, 20).unwrap();
    assert_eq!(first_line.len(), 1);
    assert_eq!(first_line[0].subject, "Base");
    assert!(git.line_history(&info, "file.txt", 0, 1, None, 20).is_err());
    assert!(git.line_history(&info, "file.txt", 2, 1, None, 20).is_err());
}

#[test]
fn root_commit_uses_repository_object_format_for_paths_and_stats() {
    for format in ["sha1", "sha256"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let repo = TestRepo {
            gitconfig: dir.path().join("config"),
            root,
            _dir: dir,
        };
        if format == "sha1" {
            repo.run(&["init"]);
        } else if git().version().major == 2 && git().version().minor < 29 {
            continue;
        } else {
            repo.run(&["init", "--object-format=sha256"]);
        }
        repo.write("first.txt", "first\nsecond\n");
        repo.commit("root");
        let git = repo.git();
        let info = git.open(&repo.root).unwrap();
        let head = repo.run(&["rev-parse", "HEAD"]);
        assert_eq!(head.len(), if format == "sha1" { 40 } else { 64 });
        let detail = git.commit_detail(&info, &head).unwrap();
        assert_eq!(detail.files[0].path, "first.txt");
        assert_eq!((detail.additions, detail.deletions), (2, 0));
        assert_eq!(detail.file_stats["first.txt"], (2, 0));
    }
}

#[cfg(unix)]
#[test]
fn exact_paths_survive_worktree_history_and_blame() {
    let repo = TestRepo::new();
    let name = " spaced\n[1] ";
    repo.write(name, "real\n");
    repo.write("spaced\n[1]", "other\n");
    repo.commit("base");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    assert_eq!(git.blame(&info, name, None).unwrap()[0].text, "real");
    assert_eq!(git.file_history(&info, name, None, 5).unwrap().len(), 1);
    let linked = repo.root.parent().unwrap().join("linked\nrepo ");
    repo.run(&["worktree", "add", "--detach", linked.to_str().unwrap()]);
    let listed = git.worktrees(&info);
    if let Ok(listed) = listed {
        let root = linked.canonicalize().unwrap();
        assert_eq!(git.open(&root).unwrap().root, root);
        assert!(listed.iter().any(|w| Path::new(&w.path) == root));
    } else {
        assert_eq!(
            git.command(&repo.root)
                .args(["worktree", "list", "--porcelain", "-z"])
                .run()
                .unwrap()
                .code,
            Some(129)
        );
    }
}
