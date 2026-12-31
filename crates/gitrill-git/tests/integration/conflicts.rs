use super::*;

#[test]
fn status_reports_merge_conflict() {
    let repo = TestRepo::new();
    repo.write("conflict.txt", "base\n");
    repo.commit("Base");
    repo.run(&["checkout", "-b", "other"]);
    repo.write("conflict.txt", "other\n");
    repo.commit("Other change");
    repo.run(&["checkout", "main"]);
    repo.write("conflict.txt", "main\n");
    repo.commit("Main change");

    let merge = repo.try_run(&["merge", "other"]);
    assert!(
        !merge.status.success(),
        "merge should conflict: {}",
        String::from_utf8_lossy(&merge.stdout)
    );

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let changes = git.status(&info).unwrap();
    let conflict = changes
        .iter()
        .find(|change| change.path == "conflict.txt")
        .expect("conflicted file is listed");
    assert!(conflict.is_conflicted());
    assert_eq!(
        conflict.conflict,
        gitrill_model::ConflictReason::BothModified
    );
}

#[test]
fn resolves_conflicts_by_side_and_manual_content() {
    fn conflicted_repo() -> TestRepo {
        let repo = TestRepo::new();
        repo.write("conflict.txt", "base\n");
        repo.commit("Base");
        repo.run(&["checkout", "-b", "other"]);
        repo.write("conflict.txt", "other\n");
        repo.commit("Other change");
        repo.run(&["checkout", "main"]);
        repo.write("conflict.txt", "main\n");
        repo.commit("Main change");
        let merge = repo.try_run(&["merge", "other"]);
        assert!(!merge.status.success());
        repo
    }

    let repo = conflicted_repo();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let stages = git.conflict_stages(&info, "conflict.txt").unwrap();
    assert_eq!(stages.base.as_deref(), Some("base\n"));
    assert_eq!(stages.ours.as_deref(), Some("main\n"));
    assert_eq!(stages.theirs.as_deref(), Some("other\n"));
    git.resolve_conflict_side(&info, "conflict.txt", gitrill_git::ConflictSide::Ours)
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("conflict.txt")).unwrap(),
        "main\n"
    );
    assert!(
        git.status(&info)
            .unwrap()
            .iter()
            .all(|change| !change.is_conflicted())
    );

    let repo = conflicted_repo();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.resolve_conflict_side(&info, "conflict.txt", gitrill_git::ConflictSide::Theirs)
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("conflict.txt")).unwrap(),
        "other\n"
    );

    let repo = conflicted_repo();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.resolve_conflict_content(&info, "conflict.txt", "manual\n")
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("conflict.txt")).unwrap(),
        "manual\n"
    );
    assert!(
        git.status(&info)
            .unwrap()
            .iter()
            .all(|change| !change.is_conflicted())
    );
    assert!(git.resolve_conflict_content(&info, " ", "x").is_err());
    assert!(git.conflict_stages(&info, " ").is_err());
    assert!(
        git.resolve_conflict_content(&info, "../escape.txt", "x")
            .is_err()
    );
}

#[test]
fn reports_and_aborts_conflicted_merge() {
    let repo = TestRepo::new();
    repo.write("conflict.txt", "base\n");
    repo.commit("Base");
    repo.run(&["branch", "conflict"]);
    repo.write("conflict.txt", "main\n");
    repo.commit("Main side");
    repo.run(&["checkout", "conflict"]);
    repo.write("conflict.txt", "feature\n");
    repo.commit("Feature side");
    repo.run(&["checkout", "main"]);

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    assert_eq!(git.operation(&info).unwrap(), RepoOperation::None);
    assert!(git.merge(&info, "conflict", false).is_err());
    assert_eq!(git.operation(&info).unwrap(), RepoOperation::Merge);
    assert!(
        git.status(&info)
            .unwrap()
            .iter()
            .any(|change| change.is_conflicted())
    );
    git.abort_operation(&info, RepoOperation::Merge).unwrap();
    assert_eq!(git.operation(&info).unwrap(), RepoOperation::None);
    assert!(git.status(&info).unwrap().is_empty());
    assert_eq!(
        std::fs::read_to_string(repo.root.join("conflict.txt")).unwrap(),
        "main\n"
    );
}

#[test]
fn multi_file_merge_handles_binary_and_modify_delete() {
    use gitrill_git::ConflictSide;
    let repo = TestRepo::new();
    for f in ["keep", "remove", "binary"] {
        repo.write(f, "base");
    }
    repo.commit("base");
    repo.run(&["checkout", "-b", "topic"]);
    repo.run(&["rm", "remove"]);
    repo.write("keep", "topic");
    repo.write("binary", "topic\0data");
    repo.commit("topic");
    repo.run(&["checkout", "main"]);
    repo.run(&["rm", "keep"]);
    repo.write("remove", "main");
    repo.write("binary", "main\0data");
    repo.commit("main");
    assert!(!repo.try_run(&["merge", "topic"]).status.success());
    let g = repo.git();
    let info = g.open(&repo.root).unwrap();
    for (path, ours, theirs) in [
        ("binary", true, true),
        ("keep", false, true),
        ("remove", true, false),
    ] {
        let stages = g.read_conflict(&info, path).unwrap().stages;
        assert_eq!((stages.ours_present, stages.theirs_present), (ours, theirs));
    }
    assert_eq!(
        g.status(&info)
            .unwrap()
            .iter()
            .filter(|c| c.is_conflicted())
            .count(),
        3
    );
    for path in ["keep", "remove", "binary"] {
        g.resolve_conflict_side(&info, path, ConflictSide::Theirs)
            .unwrap();
    }
    assert_eq!(
        std::fs::read(repo.root.join("binary")).unwrap(),
        b"topic\0data"
    );
    assert!(!repo.root.join("remove").exists());
    assert_eq!(repo.run(&["show", ":keep"]), "topic");
    assert!(repo.run(&["ls-files", "-u"]).is_empty());
    repo.run(&["commit", "--no-edit"]);
}

#[test]
fn rebase_pauses_resolves_and_continues() {
    let repo = TestRepo::new();
    repo.run(&["config", "user.name", "Example"]);
    repo.run(&["config", "user.email", "example@example.org"]);
    repo.write("note", "base");
    repo.commit("base");
    repo.run(&["checkout", "-b", "topic"]);
    repo.write("note", "topic");
    repo.commit("change");
    repo.write("later", "later");
    repo.commit("later");
    repo.run(&["checkout", "main"]);
    repo.write("note", "main");
    repo.commit("main");
    repo.run(&["checkout", "topic"]);
    let g = repo.git();
    let info = g.open(&repo.root).unwrap();
    assert!(g.rebase(&info, "main").is_err());
    assert_eq!(g.operation(&info).unwrap(), RepoOperation::Rebase);
    g.resolve_conflict_content(&info, "note", "resolved\n")
        .unwrap();
    g.continue_operation(&info, RepoOperation::Rebase).unwrap();
    assert_eq!(g.operation(&info).unwrap(), RepoOperation::None);
    assert_eq!(repo.run(&["show", "HEAD:note"]), "resolved");
    assert_eq!(repo.run(&["show", "HEAD:later"]), "later");
    assert_eq!(repo.run(&["branch", "--show-current"]), "topic");
}

#[test]
fn stash_pop_conflict_keeps_entry_and_index_stages() {
    let repo = TestRepo::new();
    repo.write("note", "base");
    repo.commit("base");
    repo.write("note", "stash");
    repo.run(&["stash", "push"]);
    repo.write("note", "main");
    repo.commit("main");
    let g = repo.git();
    let info = g.open(&repo.root).unwrap();
    let before = g.stashes(&info).unwrap();
    assert!(g.stash_pop(&info, "stash@{0}").is_err());
    assert_eq!(g.stashes(&info).unwrap(), before);
    assert_eq!(repo.run(&["show", ":3:note"]), "stash");
    assert_eq!(repo.run(&["show", ":2:note"]), "main");
}

#[test]
fn reviewed_conflict_binds_marker_width_worktree_and_stages() {
    let repo = TestRepo::new();
    repo.write(".gitattributes", "file conflict-marker-size=9\n");
    repo.write("file", "base\n");
    repo.commit("base");
    repo.run(&["checkout", "-b", "other"]);
    repo.write("file", "other\n");
    repo.commit("other");
    repo.run(&["checkout", "main"]);
    repo.write("file", "main\n");
    repo.commit("main");
    assert!(!repo.try_run(&["merge", "other"]).status.success());
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let input = git.read_conflict(&info, "file").unwrap();
    assert_eq!(input.marker_width, 9);
    let original = input.content.unwrap();
    let entries = repo.run(&["ls-files", "-u"]);
    assert!(original.contains("<<<<<<<<< "));
    assert!(
        git.resolve_reviewed_conflict(&info, &input.review, None, &original)
            .is_err()
    );
    repo.write("file", "another editor\n");
    assert!(
        git.resolve_reviewed_conflict(&info, &input.review, None, "manual\n")
            .is_err()
    );
    assert_eq!(
        std::fs::read(repo.root.join("file")).unwrap(),
        b"another editor\n"
    );
    assert_eq!(repo.run(&["ls-files", "-u"]), entries);
    repo.write("file", &original);
    repo.write(".gitattributes", "file conflict-marker-size=7\n");
    assert!(
        git.resolve_reviewed_conflict(&info, &input.review, None, "manual\n")
            .is_err()
    );
    repo.write(".gitattributes", "file conflict-marker-size=9\n");
    repo.run(&["add", "file"]);
    assert!(
        git.resolve_reviewed_conflict(
            &info,
            &input.review,
            Some(gitrill_git::ConflictSide::Ours),
            ""
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(repo.root.join("file")).unwrap(),
        original
    );
}
