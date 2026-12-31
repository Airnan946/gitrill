use super::*;

#[test]
fn parses_working_tree_changes_including_rename_and_untracked() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\n");
    repo.write("old name.txt", "rename me\n");
    repo.commit("Initial");

    repo.write("a.txt", "modified\n");
    repo.write("space name.txt", "untracked\n");
    repo.run(&["mv", "old name.txt", "new name.txt"]);

    let git = git();
    let info = git.open(&repo.root).unwrap();
    let changes = git.status(&info).unwrap();

    let modified = changes.iter().find(|c| c.path == "a.txt").unwrap();
    assert_eq!(modified.worktree, ChangeState::Modified);
    assert_eq!(modified.index, ChangeState::None);

    let untracked = changes.iter().find(|c| c.path == "space name.txt").unwrap();
    assert_eq!(untracked.worktree, ChangeState::Untracked);

    let renamed = changes.iter().find(|c| c.path == "new name.txt").unwrap();
    assert_eq!(renamed.index, ChangeState::Renamed);
    assert_eq!(renamed.original_path.as_deref(), Some("old name.txt"));
}

#[test]
fn line_counts_separate_index_and_worktree_for_the_same_path() {
    let repo = TestRepo::new();
    let path = "two words.txt";
    repo.write(path, "one\n");
    repo.commit("Initial");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    repo.write(path, "two\n");
    git.stage_paths(&info, &[path.to_owned()]).unwrap();
    repo.write(path, "two\nthree\nfour\n");
    assert_eq!(git.local_stats(&info, true).unwrap()[path], (1, 1));
    assert_eq!(git.local_stats(&info, false).unwrap()[path], (2, 0));
}

#[test]
fn discard_literal_paths_and_preflight_entire_selection() {
    let repo = TestRepo::new();
    repo.write("note[1].txt", "base");
    repo.write("note1.txt", "base");
    repo.commit("base");
    repo.write("note[1].txt", "index");
    repo.run(&["add", "."]);
    repo.write("note[1].txt", "work");
    repo.write("note1.txt", "keep");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let changes = git.status(&info).unwrap();
    let target = changes
        .into_iter()
        .find(|c| c.path == "note[1].txt")
        .unwrap();
    git.discard_paths(&info, &[target]).unwrap();
    let read = |p: &str| std::fs::read_to_string(repo.root.join(p)).unwrap();
    assert_eq!(read("note1.txt"), "keep");
    assert_eq!(read("note[1].txt"), "index");
    repo.run(&["init", "child"]);
    repo.write("child/keep", "nested");
    let changes = git.status(&info).unwrap();
    assert!(git.discard_paths(&info, &changes).is_err());
    assert_eq!(read("child/keep"), "nested");
    assert_eq!(read("note1.txt"), "keep");
}

#[test]
fn stages_unstages_and_discards_files() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\n");
    repo.commit("Initial");

    repo.write("a.txt", "two\n");
    repo.write("untracked.txt", "new\n");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let changes = git.status(&info).unwrap();
    let change = changes.iter().find(|c| c.path == "a.txt").unwrap();

    let diff = git.working_file_diff(&info, change, false).unwrap();
    assert_eq!(diff.old_label, "Index");
    assert_eq!(diff.new_label, "Working Tree");
    assert_eq!(diff.text(), Some(("one\n", "two\n")));

    git.stage_paths(&info, &["a.txt".to_owned()]).unwrap();
    let changes = git.status(&info).unwrap();
    let staged = changes.iter().find(|c| c.path == "a.txt").unwrap();
    assert_eq!(staged.index, ChangeState::Modified);
    assert_eq!(staged.worktree, ChangeState::None);
    assert!(changes.iter().any(|c| c.path == "untracked.txt"));

    let staged_diff = git.working_file_diff(&info, staged, true).unwrap();
    assert_eq!(staged_diff.old_label, "HEAD");
    assert_eq!(staged_diff.new_label, "Index");
    assert_eq!(staged_diff.text(), Some(("one\n", "two\n")));

    git.unstage_paths(&info, &["a.txt".to_owned()]).unwrap();
    let changes = git.status(&info).unwrap();
    let unstaged = changes.iter().find(|c| c.path == "a.txt").unwrap();
    assert_eq!(unstaged.index, ChangeState::None);
    assert_eq!(unstaged.worktree, ChangeState::Modified);

    let discard = vec![
        unstaged.clone(),
        changes
            .iter()
            .find(|c| c.path == "untracked.txt")
            .unwrap()
            .clone(),
    ];
    git.discard_paths(&info, &discard).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(!repo.root.join("untracked.txt").exists());
    assert!(git.status(&info).unwrap().is_empty());

    // Unstage in a repository whose HEAD does not exist yet uses `git rm --cached`.
    let fresh = TestRepo::new();
    fresh.write("new.txt", "content\n");
    fresh.run(&["add", "new.txt"]);
    let fresh_git = fresh.git();
    let fresh_info = fresh_git.open(&fresh.root).unwrap();
    fresh_git
        .unstage_paths(&fresh_info, &["new.txt".to_owned()])
        .unwrap();
    let changes = fresh_git.status(&fresh_info).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].worktree, ChangeState::Untracked);
}

#[test]
fn cleans_gc_and_toggles_assume_unchanged() {
    let repo = TestRepo::new();
    repo.write("tracked.txt", "base\n");
    repo.commit("Base");
    repo.write("scratch.txt", "scratch\n");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let snapshot = git.maintenance_snapshot(&info, false).unwrap();
    assert!(snapshot.untracked.contains(&"scratch.txt".to_owned()));
    assert!(snapshot.assumed_unchanged.is_empty());
    git.clean_untracked(&info, false).unwrap();
    assert!(!repo.root.join("scratch.txt").exists());

    repo.write("tracked.txt", "changed\n");
    git.assume_unchanged(&info, "tracked.txt", true).unwrap();
    let snapshot = git.maintenance_snapshot(&info, false).unwrap();
    assert_eq!(snapshot.assumed_unchanged, vec!["tracked.txt".to_owned()]);
    assert!(
        git.status(&info)
            .unwrap()
            .iter()
            .all(|change| change.path != "tracked.txt")
    );
    git.assume_unchanged(&info, "tracked.txt", false).unwrap();
    assert!(
        git.status(&info)
            .unwrap()
            .iter()
            .any(|change| change.path == "tracked.txt")
    );
    git.gc(&info, false).unwrap();
    assert!(git.assume_unchanged(&info, " ", true).is_err());
}

#[test]
fn bulk_discard_respects_reviewed_files_and_ignored_content() {
    let repo = TestRepo::new();
    repo.write("file.txt", "initial\n");
    repo.write(".gitignore", "protected.txt\n");
    repo.commit("Base");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    repo.write("new.txt", "added\n");
    repo.write("file.txt", "staged\n");
    repo.run(&["add", "."]);
    repo.write("file.txt", "unstaged\n");
    repo.write("protected.txt", "keep me");
    let old = git.status(&info).unwrap();
    repo.write("more/[draft].txt", "not reviewed");
    assert!(git.discard_all_changes(&info, &old).is_err());
    assert!(repo.root.join("new.txt").exists());
    let changes = git.status(&info).unwrap();
    git.discard_all_changes(&info, &changes).unwrap();
    assert!(git.status(&info).unwrap().is_empty());
    assert_eq!(
        std::fs::read_to_string(repo.root.join("protected.txt")).unwrap(),
        "keep me"
    );
    assert_eq!(
        std::fs::read_to_string(repo.root.join("file.txt")).unwrap(),
        "initial\n"
    );
}

#[test]
fn maintenance_cleans_only_selected_literal_files() {
    let repo = TestRepo::new();
    repo.write(".gitignore", "*.tmp\n");
    repo.commit("Base");
    for name in [
        "folder/笔记 [a].txt",
        "folder/笔记 a.txt",
        "kept.tmp",
        "also kept",
    ] {
        repo.write(name, "data");
    }
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let selected = "folder/笔记 [a].txt".to_owned();
    let preview = git.maintenance_snapshot(&info, false).unwrap();
    assert!(preview.untracked.contains(&selected));
    assert!(!preview.untracked.iter().any(|p| p == "kept.tmp"));
    assert!(
        git.maintenance_snapshot(&info, true)
            .unwrap()
            .untracked
            .contains(&"kept.tmp".to_owned())
    );
    assert!(
        git.clean_selected(&info, false, &["kept.tmp".into()])
            .is_err()
    );
    assert!(git.clean_selected(&info, true, &["folder".into()]).is_err());
    git.clean_selected(&info, false, std::slice::from_ref(&selected))
        .unwrap();
    assert!(!repo.root.join(&selected).exists());
    for name in ["folder/笔记 a.txt", "kept.tmp", "also kept"] {
        assert!(repo.root.join(name).is_file());
    }
    repo.run(&["add", "also kept"]);
    assert!(
        git.clean_selected(&info, false, &["also kept".into()])
            .is_err()
    );
    assert!(repo.root.join("also kept").is_file());
}

#[test]
fn discard_rechecks_bytes_even_when_porcelain_does_not_change() {
    let repo = TestRepo::new();
    repo.write("a", "base");
    repo.commit("base");
    repo.write("a", "edit");
    repo.write("b", "temp");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let changes = git.status(&info).unwrap();
    let plan = git.prepare_discard(&info, &changes, true).unwrap();
    repo.write("b", "keep");
    assert_eq!(git.status(&info).unwrap(), changes);
    assert!(git.discard_reviewed(&info, &plan).is_err());
    assert_eq!(std::fs::read(repo.root.join("a")).unwrap(), b"edit");
    assert_eq!(std::fs::read(repo.root.join("b")).unwrap(), b"keep");
}

#[cfg(unix)]
#[test]
fn discard_rejects_link_and_unrepresentable_path() {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    let repo = TestRepo::new();
    repo.write("a", "base");
    repo.commit("base");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    symlink(repo.root.join("a"), repo.root.join("link")).unwrap();
    let changes = git.status(&info).unwrap();
    assert!(git.discard_paths(&info, &changes).is_err());
    assert!(git.discard_lines(&info, &changes[0], &[0]).is_err());
    assert_eq!(std::fs::read(repo.root.join("a")).unwrap(), b"base");
    // On macOS the filesystem rejects such a name. The Git index can still carry it.
    let oid = repo.run(&["rev-parse", "HEAD:a"]);
    assert!(
        Command::new("git")
            .current_dir(&repo.root)
            .args(["update-index", "--add", "--cacheinfo", "100644", oid.trim()])
            .arg(std::ffi::OsStr::from_bytes(b"f\xff"))
            .status()
            .unwrap()
            .success()
    );
    assert!(git.status(&info).is_err());
}

#[test]
fn refresh_status_checks_branch_and_oid_without_changing_the_porcelain_rows() {
    let repo = TestRepo::new();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let refresh = |branch, head| git.status_for_refresh(&info, branch, head);
    assert!(refresh(Some("main"), None).unwrap().is_empty());
    repo.write("# branch.head misleading", "rename");
    repo.write("tracked", "one");
    repo.commit("first");
    let oid = repo.run(&["rev-parse", "HEAD"]);
    assert!(refresh(Some("main"), None).is_err());
    repo.run(&["mv", "# branch.head misleading", "renamed"]);
    repo.write("tracked", "two");
    repo.write("未跟踪文件", "new");
    let actual = refresh(Some("main"), Some(&oid)).unwrap();
    assert_eq!(actual, git.status(&info).unwrap());
    assert_eq!(actual.len(), 3);
    repo.run(&["checkout", "-b", "feature"]);
    assert!(refresh(Some("main"), Some(&oid)).is_err());
    assert_eq!(refresh(Some("feature"), Some(&oid)).unwrap(), actual);
    repo.commit("second");
    assert!(refresh(Some("feature"), Some(&oid)).is_err());
    let tip = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&["tag", "feature"]);
    let qualified = git.current_branch(&info).unwrap();
    assert!(
        refresh(qualified.as_deref(), Some(&tip))
            .unwrap()
            .is_empty()
    );
    repo.run(&["checkout", "--detach"]);
    assert!(refresh(Some("feature"), Some(&tip)).is_err());
    assert!(refresh(None, Some(&tip)).unwrap().is_empty());
}
