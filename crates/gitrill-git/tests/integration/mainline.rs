use super::*;
use gitrill_git::GitError::{
    MainlineChanged, MainlineEmpty, MainlineUnavailable, MainlineWorktree,
};
use gitrill_git::ReplayKind::{CherryPick, Revert};

fn joined(sides: &[&str], sha256: bool) -> (TestRepo, String) {
    let mut repo = TestRepo::new();
    if sha256 {
        repo.run(&["init", "--object-format=sha256", "sha256"]);
        repo.root.push("sha256");
        repo.run(&["symbolic-ref", "HEAD", "refs/heads/main"]);
    }
    repo.run(&["config", "user.name", "Test User"]);
    repo.run(&["config", "user.email", "test@example.invalid"]);
    repo.write("old/base", "common\n");
    repo.commit("Base");
    let topics: Vec<_> = sides.iter().map(|s| format!("topic-{s}")).collect();
    for (side, branch) in sides.iter().zip(&topics) {
        repo.run(&["checkout", "-b", branch, "main"]);
        repo.write(side, &format!("{side}\n"));
        repo.commit(side);
    }
    repo.run(&["checkout", "main"]);
    repo.write("first", "first\n");
    repo.commit("first");
    let mut args = vec!["merge", "--no-ff", "-m", "Joined"];
    args.extend(topics.iter().map(String::as_str));
    repo.run(&args);
    let merge = repo.run(&["rev-parse", "HEAD"]);
    (repo, merge)
}

#[test]
fn both_directions_match_the_chosen_parent_in_preview_and_commit() {
    let version = git().version();
    for sha256 in [false, true] {
        if sha256 && (version.major, version.minor) < (2, 29) {
            continue;
        }
        let (repo, merge) = joined(&["second"], sha256);
        let git = repo.git();
        let info = git.open(&repo.root).unwrap();
        let parents = git.mainline_parents(&info, &merge).unwrap();
        assert_eq!(parents.len(), 2);
        for (i, parent) in parents.iter().enumerate() {
            assert_eq!(parent.number, i + 1);
            assert_eq!(parent.subject, ["first", "second"][i]);
            assert_eq!(
                parent.sha,
                repo.run(&["rev-parse", &format!("main^{}", i + 1)])
            );
            let path = ["second", "first"][i];
            let text = format!("{path}\n");
            for kind in [CherryPick, Revert] {
                let (from, to, state, stats, content) = match kind {
                    CherryPick => (
                        &parent.sha,
                        &merge,
                        ChangeState::Added,
                        (1, 0),
                        ("", text.as_str()),
                    ),
                    Revert => (
                        &merge,
                        &parent.sha,
                        ChangeState::Deleted,
                        (0, 1),
                        (text.as_str(), ""),
                    ),
                };
                repo.run(&["checkout", "--detach", from]);
                let plan = git.prepare_mainline(&info, &merge, kind, parent).unwrap();
                assert_eq!(plan.kind(), kind);
                assert_eq!(plan.target(), merge);
                assert_eq!(plan.parent(), parent);
                assert_eq!((plan.from(), plan.to()), (from.as_str(), to.as_str()));
                assert_eq!(plan.files().len(), 1);
                let file = &plan.files()[0];
                assert_eq!(file.path, path);
                assert_eq!(file.index, state);
                assert_eq!(plan.stats()[path], stats);
                let preview = git
                    .commit_file_diff(&info, plan.to(), Some(plan.from()), file)
                    .unwrap();
                assert_eq!(preview.text(), Some(content));
                assert_eq!(repo.run(&["rev-parse", "HEAD"]), *from);
                git.apply_mainline(&info, &plan).unwrap();
                assert_eq!(repo.run(&["log", "-1", "--format=%P"]), *from);
                let tree = repo.run(&["rev-parse", &format!("{to}^{{tree}}")]);
                assert_eq!(repo.run(&["rev-parse", "HEAD^{tree}"]), tree);
                assert_eq!(repo.run(&["write-tree"]), tree);
                assert!(git.status(&info).unwrap().is_empty());
            }
        }
        assert_eq!(repo.run(&["rev-parse", "main"]), merge);
    }
}

#[test]
fn octopus_replay_requires_matching_number_and_object_and_can_use_parent_three() {
    let (repo, merge) = joined(&["second", "third"], false);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let parents = git.mainline_parents(&info, &merge).unwrap();
    assert_eq!(parents.len(), 3);
    let third = &parents[2];
    assert_eq!(third.number, 3);
    assert_eq!(third.sha, repo.run(&["rev-parse", "topic-third"]));
    for number in [0, 1, 4, usize::MAX] {
        let mut wrong = third.clone();
        wrong.number = number;
        assert_eq!(
            git.prepare_mainline(&info, &merge, Revert, &wrong),
            Err(MainlineChanged)
        );
    }
    let mut wrong = third.clone();
    wrong.sha.clone_from(&parents[0].sha);
    assert_eq!(
        git.prepare_mainline(&info, &merge, Revert, &wrong),
        Err(MainlineChanged)
    );
    assert!(git.mainline_parents(&info, &third.sha).is_err());
    assert!(git.mainline_parents(&info, "--all").is_err());
    let plan = git.prepare_mainline(&info, &merge, Revert, third).unwrap();
    git.apply_mainline(&info, &plan).unwrap();
    assert_eq!(repo.run(&["rev-parse", "HEAD^"]), merge);
    assert_eq!(
        repo.run(&["write-tree"]),
        repo.run(&["rev-parse", "topic-third^{tree}"])
    );
    assert!(git.status(&info).unwrap().is_empty());
}

#[test]
fn changed_checkout_index_and_operation_cannot_reuse_a_review() {
    let (repo, merge) = joined(&["second"], false);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let parent = &git.mainline_parents(&info, &merge).unwrap()[0];
    let plan = git.prepare_mainline(&info, &merge, Revert, parent).unwrap();
    let blocked = |reason| {
        let before = repo.run(&["rev-parse", "HEAD"]);
        let index = repo.run(&["write-tree"]);
        assert_eq!(git.apply_mainline(&info, &plan), Err(reason));
        assert_eq!(repo.run(&["rev-parse", "HEAD"]), before);
        assert_eq!(repo.run(&["write-tree"]), index);
        assert!(!info.git_dir.join("REVERT_HEAD").exists());
    };
    repo.run(&["checkout", "-b", "same-head"]);
    blocked(MainlineChanged);
    repo.run(&["checkout", "main"]);
    repo.write("old/base", "local work\n");
    blocked(MainlineWorktree);
    repo.run(&["add", "old/base"]);
    blocked(MainlineWorktree);
    assert_eq!(
        std::fs::read_to_string(repo.root.join("old/base")).unwrap(),
        "local work\n"
    );
    repo.run(&["restore", "--staged", "--worktree", "old/base"]);
    let marker = info.git_dir.join("MERGE_HEAD");
    std::fs::write(&marker, format!("{}\n", parent.sha)).unwrap();
    blocked(MainlineWorktree);
    assert_eq!(std::fs::read_to_string(&marker).unwrap().trim(), parent.sha);
    std::fs::remove_file(marker).unwrap();
    repo.write("extra", "new tip");
    repo.commit("External change");
    blocked(MainlineChanged);
    assert!(git.status(&info).unwrap().is_empty());
}

#[test]
fn reject_foreign_worktrees_shallow_boundaries_and_replaced_parent_order() {
    let (repo, merge) = joined(&["second"], false);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let parents = git.mainline_parents(&info, &merge).unwrap();
    let plan = git
        .prepare_mainline(&info, &merge, Revert, &parents[0])
        .unwrap();
    let other = |name: &str| git.open(&repo.root.with_file_name(name)).unwrap();
    repo.run(&["clone", ".", "../copy"]);
    assert_eq!(
        git.apply_mainline(&other("copy"), &plan),
        Err(MainlineChanged)
    );
    assert_eq!(repo.run(&["-C", "../copy", "rev-parse", "HEAD"]), merge);
    repo.run(&["clone", "--bare", ".", "../bare"]);
    assert_eq!(
        git.prepare_mainline(&other("bare"), &merge, Revert, &parents[0]),
        Err(MainlineWorktree)
    );
    repo.run(&["clone", "--no-local", "--depth=1", ".", "../shallow"]);
    assert_eq!(
        git.mainline_parents(&other("shallow"), &merge),
        Err(MainlineUnavailable)
    );
    repo.run(&[
        "replace",
        "--graft",
        &merge,
        &parents[1].sha,
        &parents[0].sha,
    ]);
    assert_eq!(
        git.mainline_parents(&info, &merge),
        Err(MainlineUnavailable)
    );
    assert_eq!(git.apply_mainline(&info, &plan), Err(MainlineUnavailable));
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), merge);
    assert!(git.status(&info).unwrap().is_empty());
}

#[test]
fn empty_mainline_delta_cannot_start_a_replay() {
    let (repo, _) = joined(&["second"], false);
    repo.run(&["checkout", "-b", "empty", "main^1"]);
    repo.run(&["merge", "-s", "ours", "-m", "No changes", "topic-second"]);
    let merge = repo.run(&["rev-parse", "HEAD"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let parent = &git.mainline_parents(&info, &merge).unwrap()[0];
    let plan = git.prepare_mainline(&info, &merge, Revert, parent).unwrap();
    assert!(plan.files().is_empty());
    assert_eq!(git.apply_mainline(&info, &plan), Err(MainlineEmpty));
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), merge);
    assert_eq!(git.operation(&info).unwrap(), RepoOperation::None);
}

fn check_ignored_file(repo: &TestRepo, merge: &str, local: &str) {
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let head = repo.run(&["rev-parse", "HEAD"]);
    let parent = &git.mainline_parents(&info, merge).unwrap()[0];
    let plan = git
        .prepare_mainline(&info, merge, CherryPick, parent)
        .unwrap();
    repo.write(".git/info/exclude", &format!("/{local}\n"));
    repo.write(local, "ignored local data\n");
    assert!(git.status(&info).unwrap().is_empty());
    assert_eq!(
        git.apply_mainline(&info, &plan),
        Err(MainlineWorktree),
        "{local}"
    );
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), head);
    assert_eq!(
        repo.run(&["write-tree"]),
        repo.run(&["rev-parse", "HEAD^{tree}"])
    );
    assert_eq!(
        std::fs::read_to_string(repo.root.join(local)).unwrap(),
        "ignored local data\n"
    );
    assert_eq!(git.operation(&info).unwrap(), RepoOperation::None);
}

#[test]
fn ignored_files_at_the_target_or_an_ancestor_block_replay_after_preview() {
    for target in ["second", "second/child"] {
        let (repo, merge) = joined(&[target], false);
        repo.run(&["checkout", "--detach", "main^1"]);
        check_ignored_file(&repo, &merge, "second");
        if target == "second" && repo.root.join("SECOND").exists() {
            std::fs::remove_file(repo.root.join("second")).unwrap();
            check_ignored_file(&repo, &merge, "SECOND");
        }
    }
}

#[test]
fn renamed_directory_in_head_cannot_redirect_replay_over_ignored_data() {
    let (repo, merge) = joined(&["old/new"], false);
    repo.run(&["checkout", "--detach", "main^1"]);
    repo.run(&["mv", "old", "renamed"]);
    repo.commit("Move directory");
    check_ignored_file(&repo, &merge, "renamed/new");
}

#[test]
fn conflicting_mainline_operations_keep_git_state_and_can_be_aborted() {
    let (repo, merge) = joined(&["second"], false);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let parent = &git.mainline_parents(&info, &merge).unwrap()[0];
    for (kind, start, operation) in [
        (CherryPick, &parent.sha, RepoOperation::CherryPick),
        (Revert, &merge, RepoOperation::Revert),
    ] {
        repo.run(&["checkout", "--detach", start]);
        repo.write("second", "competing change\n");
        repo.commit("Conflicting work");
        let before = repo.run(&["rev-parse", "HEAD"]);
        let plan = git.prepare_mainline(&info, &merge, kind, parent).unwrap();
        assert!(git.apply_mainline(&info, &plan).is_err());
        assert_eq!(git.operation(&info).unwrap(), operation);
        assert!(git.status(&info).unwrap().iter().any(|c| c.is_conflicted()));
        git.abort_operation(&info, operation).unwrap();
        assert_eq!(git.operation(&info).unwrap(), RepoOperation::None);
        assert_eq!(repo.run(&["rev-parse", "HEAD"]), before);
        assert!(git.status(&info).unwrap().is_empty());
        assert_eq!(repo.run(&["show", ":second"]), "competing change");
    }
}

#[test]
fn renamed_binary_replays_both_ways_without_touching_unrelated_local_files() {
    let repo = TestRepo::new();
    repo.run(&["config", "user.name", "Test User"]);
    repo.run(&["config", "user.email", "test@example.invalid"]);
    let bytes = b"\0\xff\x13mainline\n";
    let (old, new) = ("old.bin", "新名字 v2.bin");
    std::fs::write(repo.root.join(old), bytes).unwrap();
    repo.commit("Binary base");
    repo.run(&["checkout", "-b", "topic"]);
    repo.run(&["mv", old, new]);
    repo.commit("Move binary");
    repo.run(&["checkout", "main"]);
    repo.run(&["merge", "--no-ff", "-m", "Joined", "topic"]);
    let merge = repo.run(&["rev-parse", "HEAD"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let parent = &git.mainline_parents(&info, &merge).unwrap()[0];
    repo.write("local.txt", "keep me");
    for (kind, start, src, dst) in [
        (CherryPick, &parent.sha, old, new),
        (Revert, &merge, new, old),
    ] {
        repo.run(&["checkout", "--detach", start]);
        let plan = git.prepare_mainline(&info, &merge, kind, parent).unwrap();
        let [file] = plan.files() else {
            panic!("expected one rename")
        };
        assert_eq!(file.index, ChangeState::Renamed);
        assert_eq!(file.original_path.as_deref(), Some(src));
        assert_eq!(file.path, dst);
        let diff = git
            .commit_file_diff(&info, plan.to(), Some(plan.from()), file)
            .unwrap();
        let FileDiffContent::Binary {
            old_preview,
            new_preview,
            ..
        } = diff.content
        else {
            panic!("expected a binary preview")
        };
        assert_eq!(old_preview, bytes);
        assert_eq!(new_preview, bytes);
        git.apply_mainline(&info, &plan).unwrap();
        assert!(!repo.root.join(src).exists());
        assert_eq!(std::fs::read(repo.root.join(dst)).unwrap(), bytes);
        assert_eq!(
            std::fs::read(repo.root.join("local.txt")).unwrap(),
            b"keep me"
        );
        assert_eq!(
            repo.run(&["write-tree"]),
            repo.run(&["rev-parse", &format!("{}^{{tree}}", plan.to())])
        );
    }
}

#[test]
fn equivalent_tree_keeps_the_historical_diff_without_starting_an_empty_operation() {
    let (repo, merge) = joined(&["second"], false);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let parent = &git.mainline_parents(&info, &merge).unwrap()[0];
    for (kind, tip) in [(CherryPick, &merge), (Revert, &parent.sha)] {
        repo.run(&["checkout", "--detach", tip]);
        repo.run(&[
            "commit",
            "--allow-empty",
            "-m",
            "Same tree, different commit",
        ]);
        let before = repo.run(&["rev-parse", "HEAD"]);
        let plan = git.prepare_mainline(&info, &merge, kind, parent).unwrap();
        assert_ne!(plan.to(), before);
        assert!(!plan.files().is_empty());
        assert!(plan.head_matches_destination());
        assert_eq!(git.apply_mainline(&info, &plan), Err(MainlineEmpty));
        assert_eq!(repo.run(&["rev-parse", "HEAD"]), before);
        assert_eq!(git.operation(&info).unwrap(), RepoOperation::None);
        assert!(!info.git_dir.join("CHERRY_PICK_HEAD").exists());
        assert!(!info.git_dir.join("REVERT_HEAD").exists());
        assert!(git.status(&info).unwrap().is_empty());
    }
}
