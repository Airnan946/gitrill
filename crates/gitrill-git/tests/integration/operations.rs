use super::*;

#[test]
fn pushes_applies_pops_drops_and_clears_stashes() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n");
    repo.commit("Initial");
    repo.write("a.txt", "2\n");
    repo.write("new.txt", "untracked\n");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();

    git.stash_push(&info, Some("work in progress"), true)
        .unwrap();
    let stashes = git.stashes(&info).unwrap();
    assert_eq!(stashes.len(), 1);
    assert!(stashes[0].subject().contains("work in progress"));
    assert_eq!(git.status(&info).unwrap().len(), 0);
    assert_eq!(
        std::fs::read_to_string(repo.root.join("a.txt")).unwrap(),
        "1\n"
    );

    git.stash_apply(&info, &stashes[0].name).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("a.txt")).unwrap(),
        "2\n"
    );
    assert_eq!(git.stashes(&info).unwrap().len(), 1);
    let _ = std::fs::remove_file(repo.root.join("new.txt"));
    repo.run(&["checkout", "--", "a.txt"]);

    git.stash_pop(&info, &stashes[0].name).unwrap();
    assert!(git.stashes(&info).unwrap().is_empty());
    assert_eq!(
        std::fs::read_to_string(repo.root.join("a.txt")).unwrap(),
        "2\n"
    );

    let _ = std::fs::remove_file(repo.root.join("new.txt"));
    repo.run(&["checkout", "--", "a.txt"]);
    repo.write("a.txt", "3\n");
    git.stash_push(&info, Some("first"), false).unwrap();
    repo.write("a.txt", "4\n");
    git.stash_push(&info, Some("second"), false).unwrap();
    assert_eq!(git.stashes(&info).unwrap().len(), 2);
    git.stash_clear(&info).unwrap();
    assert!(git.stashes(&info).unwrap().is_empty());
    assert!(git.stash_drop(&info, "  ").is_err());
}

#[test]
fn merges_and_rebases_branches() {
    let repo = TestRepo::new();
    repo.write("base.txt", "base\n");
    repo.commit("Base");
    repo.run(&["branch", "feature"]);
    repo.write("main.txt", "main\n");
    repo.commit("Main change");

    repo.run(&["checkout", "feature"]);
    repo.write("feature.txt", "feature\n");
    repo.commit("Feature change");
    repo.run(&["checkout", "main"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let main = repo.run(&["rev-parse", "main"]);
    let feature = repo.run(&["rev-parse", "feature"]);
    git.merge(&info, "feature", true).unwrap();
    assert!(repo.root.join("feature.txt").exists());
    let log = git.log(&info, 10).unwrap();
    // Git's generated subject varies with the version and default branch.
    assert_eq!(log[0].parents, [main, feature]);
    assert!(log.iter().any(|commit| commit.subject == "Feature change"));

    repo.run(&["checkout", "-b", "work", "feature"]);
    repo.run(&["checkout", "work"]);
    repo.write("work.txt", "work\n");
    repo.commit("Work change");
    repo.write("feature.txt", "feature2\n");
    repo.commit("Feature work");
    repo.run(&["checkout", "main"]);
    repo.run(&["checkout", "work"]);
    git.rebase(&info, "main").unwrap();
    let log = git.log(&info, 10).unwrap();
    assert_eq!(log[0].subject, "Feature work");
    assert!(log.iter().any(|commit| commit.subject == "Main change"));
}

#[test]
fn cherry_picks_reverts_and_resets_commits() {
    let repo = TestRepo::new();
    repo.write("base.txt", "base\n");
    repo.commit("Base");
    let base_sha = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&["checkout", "-b", "feature"]);
    repo.write("feature.txt", "feature\n");
    repo.commit("Feature change");
    let feature_sha = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&["checkout", "main"]);

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.cherry_pick(&info, &feature_sha, false).unwrap();
    assert!(repo.root.join("feature.txt").exists());
    let picked_sha = repo.run(&["rev-parse", "HEAD"]);
    assert_eq!(repo.run(&["log", "-1", "--format=%s"]), "Feature change");

    git.revert(&info, &picked_sha, false).unwrap();
    assert!(!repo.root.join("feature.txt").exists());
    assert!(
        repo.run(&["log", "-1", "--format=%s"])
            .starts_with("Revert")
    );
    let revert_sha = repo.run(&["rev-parse", "HEAD"]);

    repo.write("reset.txt", "reset\n");
    repo.commit("Extra");
    git.reset(&info, ResetMode::Soft, &revert_sha).unwrap();
    let changes = git.status(&info).unwrap();
    assert!(changes.iter().any(|change| change.path == "reset.txt"));
    assert!(changes[0].index != ChangeState::None);
    git.reset(&info, ResetMode::Mixed, &revert_sha).unwrap();
    let changes = git.status(&info).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].worktree, ChangeState::Untracked);
    let _ = std::fs::remove_file(repo.root.join("reset.txt"));
    repo.write("base.txt", "dirty\n");
    git.reset(&info, ResetMode::Hard, &revert_sha).unwrap();
    assert!(git.status(&info).unwrap().is_empty());
    assert_eq!(
        std::fs::read_to_string(repo.root.join("base.txt")).unwrap(),
        "base\n"
    );
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), revert_sha);
    assert_eq!(base_sha.len(), 40);
}

#[test]
fn runs_interactive_rebase_from_a_todo() {
    let repo = TestRepo::new();
    repo.write("base.txt", "base\n");
    repo.commit("Base");
    repo.write("a.txt", "a\n");
    repo.commit("Add a");
    repo.write("b.txt", "b\n");
    repo.commit("Add b");
    let base_sha = repo.run(&["rev-parse", "HEAD~2"]);
    let a_sha = repo.run(&["rev-parse", "HEAD~1"]);
    let b_sha = repo.run(&["rev-parse", "HEAD"]);
    let todo = format!("pick {a_sha} Add a\ndrop {b_sha} Add b\n");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.interactive_rebase(&info, Some(&base_sha), &todo)
        .unwrap();
    assert_eq!(repo.run(&["log", "-1", "--format=%s"]), "Add a");
    assert_eq!(repo.run(&["log", "--format=%s"]).lines().count(), 2);
    assert!(!repo.root.join("b.txt").exists());
    assert!(git.interactive_rebase(&info, Some(&base_sha), " ").is_err());
}

#[test]
fn rebase_plan_follows_head_even_when_another_branch_is_newer() {
    let repo = TestRepo::new();
    repo.write("base", "base");
    repo.commit("Root");
    repo.write("main", "main");
    repo.commit("Main change");
    repo.run(&["checkout", "-b", "other"]);
    repo.write("other", "other");
    repo.commit("Unrelated tip");
    repo.run(&["checkout", "main"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let commits = git.log(&info, 10).unwrap();
    let find = |subject: &str| commits.iter().find(|c| c.subject == subject).unwrap();
    let plan = git.rebase_commits(&info, find("Root")).unwrap();
    assert_eq!(
        plan.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
        ["Root", "Main change"]
    );
    assert_eq!(
        git.rebase_commits(&info, find("Main change")).unwrap(),
        [find("Main change").clone()]
    );
    assert!(git.rebase_commits(&info, find("Unrelated tip")).is_err());
}

#[test]
fn stash_push_requires_a_new_entry_even_with_saved_stashes() {
    let repo = TestRepo::new();
    repo.write("base", "before\n");
    repo.commit("Initial");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let no_entry = |include| {
        let before = git.stashes(&info).unwrap();
        assert!(matches!(
            git.stash_push(&info, None, include),
            Err(gitrill_git::GitError::StashNotCreated)
        ));
        assert_eq!(git.stashes(&info).unwrap(), before);
    };
    no_entry(false);
    repo.write("new", "still here");
    no_entry(false);
    assert_eq!(
        std::fs::read_to_string(repo.root.join("new")).unwrap(),
        "still here"
    );
    git.stash_push(&info, None, true).unwrap();
    assert_eq!(git.stashes(&info).unwrap().len(), 1);
    no_entry(true);
    repo.write("base", "temporary\n");
    assert!(!git.status(&info).unwrap().is_empty());
    repo.run(&["checkout", "--", "base"]);
    no_entry(false);
    repo.write("base", "tracked only\n");
    git.stash_push(&info, None, true).unwrap();
    let stashes = git.stashes(&info).unwrap();
    assert_eq!(stashes.len(), 2);
    assert!(
        git.commit_detail(&info, &stashes[0].parents[2])
            .unwrap()
            .files
            .is_empty()
    );
}

#[test]
fn stash_third_parent_stats_and_previews_match_restored_files() {
    let repo = TestRepo::new();
    repo.write("base", "old\n");
    repo.commit("Initial");
    repo.write("base", "modified\n");
    repo.write("new.txt", "first\nsecond\n");
    let bytes = [0, 200, 255, 1];
    std::fs::write(repo.root.join("payload.bin"), bytes).unwrap();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.stash_push(&info, None, true).unwrap();
    let stash = &git.stashes(&info).unwrap()[0];
    let third = &stash.parents[2];
    let detail = git.commit_detail(&info, third).unwrap();
    assert_eq!(detail.files.len(), 2);
    assert_eq!(detail.file_stats["new.txt"], (2, 0));
    let text = git
        .commit_file_diff(&info, third, None, &detail.files[0])
        .unwrap();
    assert_eq!(text.text(), Some(("", "first\nsecond\n")));
    let data = git
        .commit_file_diff(&info, third, None, &detail.files[1])
        .unwrap();
    assert!(
        matches!(data.content, FileDiffContent::Binary{old_size:0,new_preview,..} if new_preview==bytes)
    );
    git.stash_apply(&info, &stash.name).unwrap();
    assert_eq!(std::fs::read(repo.root.join("payload.bin")).unwrap(), bytes);
    assert_eq!(
        std::fs::read_to_string(repo.root.join("new.txt")).unwrap(),
        "first\nsecond\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.root.join("base")).unwrap(),
        "modified\n"
    );
}

#[test]
fn rejects_replay_of_merges_before_starting_either_operation() {
    for parents in [2, 3] {
        let repo = TestRepo::new();
        repo.write("base", "base\n");
        repo.commit("Base");
        let base = repo.run(&["rev-parse", "HEAD"]);
        for branch in ["first", "second"] {
            repo.run(&["checkout", "-b", branch, &base]);
            repo.write(branch, "content\n");
            repo.commit(branch);
        }
        repo.run(&["checkout", "main"]);
        repo.write("main", "main\n");
        repo.commit("Main");
        let ordinary = repo.run(&["rev-parse", "HEAD"]);
        let mut merge = vec!["merge", "--no-ff", "-m", "Joined", "first"];
        if parents == 3 {
            merge.push("second");
        }
        repo.run(&merge);
        let head = repo.run(&["rev-parse", "HEAD"]);
        assert_eq!(
            repo.run(&["show", "-s", "--format=%P"])
                .split_whitespace()
                .count(),
            parents
        );
        let git = repo.git();
        let info = git.open(&repo.root).unwrap();
        assert!(!git.is_merge_commit(&info, &base).unwrap());
        assert!(!git.is_merge_commit(&info, &ordinary).unwrap());
        assert!(git.is_merge_commit(&info, &head).unwrap());
        let index = repo.run(&["write-tree"]);
        for no_commit in [false, true] {
            for result in [
                git.cherry_pick(&info, &head, no_commit),
                git.revert(&info, &head, no_commit),
            ] {
                assert!(matches!(
                    result,
                    Err(gitrill_git::GitError::MainlineRequired)
                ));
            }
            assert_eq!(repo.run(&["rev-parse", "HEAD"]), head);
            assert_eq!(repo.run(&["write-tree"]), index);
            assert!(git.status(&info).unwrap().is_empty());
            assert!(!info.git_dir.join("CHERRY_PICK_HEAD").exists());
            assert!(!info.git_dir.join("REVERT_HEAD").exists());
        }
    }
}
