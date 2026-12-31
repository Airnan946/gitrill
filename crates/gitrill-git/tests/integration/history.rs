use super::*;

#[path = "history/fallbacks.rs"]
mod fallbacks;

#[test]
fn reads_history_with_decorations_and_refs() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\n");
    repo.commit("Initial commit");
    repo.run(&["checkout", "-b", "feature"]);
    repo.write("b.txt", "feature\n");
    repo.commit("Add feature");
    repo.run(&["checkout", "main"]);
    repo.write("c.txt", "main\n");
    repo.commit("Main commit");

    let git = git();
    let info = git.open(&repo.root).unwrap();
    assert_eq!(git.current_branch(&info).unwrap().as_deref(), Some("main"));
    assert!(git.has_head(&info).unwrap());

    let commits = git.log(&info, 100).unwrap();
    assert_eq!(commits.len(), 3);
    let main = commits
        .iter()
        .find(|c| c.subject == "Main commit")
        .expect("main commit is present");
    assert_eq!(main.author.name, "Test User");
    assert_eq!(main.author.email, "test@example.com");
    assert_eq!(main.short_sha().len(), 8);
    assert_eq!(main.parents.len(), 1);
    assert!(
        main.refs
            .iter()
            .any(|r| r.kind == RefKind::CurrentBranch && r.name == "main")
    );
    assert!(
        commits.iter().any(|c| c.subject == "Add feature")
            || commits.iter().any(|c| c.subject == "Initial commit")
    );
    assert!(
        commits
            .iter()
            .flat_map(|c| &c.refs)
            .any(|r| r.kind == RefKind::LocalBranch && r.name == "feature")
    );

    // Detached HEAD has no branch name.
    repo.run(&["checkout", "--detach", "HEAD"]);
    let info = git.open(&repo.root).unwrap();
    assert_eq!(git.current_branch(&info).unwrap(), None);
    let branches = git.branches(&info).unwrap();
    assert!(
        branches
            .iter()
            .any(|branch| branch.is_detached_head && branch.is_current),
        "detached HEAD should be listed as current: {branches:?}"
    );
}

#[test]
fn computes_repository_statistics() {
    let repo = TestRepo::new();
    repo.write("a.txt", "a\n");
    repo.commit("First");
    repo.write("b.txt", "b\n");
    repo.run(&["add", "."]);
    repo.run(&[
        "-c",
        "user.name=Other",
        "-c",
        "user.email=other@example.com",
        "commit",
        "-m",
        "Second",
    ]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let stats = git.statistics(&info).unwrap();
    assert_eq!(stats.total_commits, 2);
    assert_eq!(stats.tracked_files, 2);
    assert_eq!(stats.contributors.len(), 2);
    assert_eq!(stats.contributors[0].commits, 1);
    assert!(
        stats
            .contributors
            .iter()
            .any(|contributor| contributor.name == "Test User")
    );
}

#[test]
fn filters_history_searches_commits_and_reads_commit_detail() {
    let repo = TestRepo::new();
    repo.write("file.txt", "alpha\n");
    repo.run(&["add", "."]);
    repo.run(&["commit", "-m", "Initial alpha", "-m", "Root body"]);
    repo.write("other.txt", "beta\n");
    repo.commit("Add beta");

    repo.run(&["checkout", "-b", "feature"]);
    repo.write("feature.txt", "gamma\n");
    repo.commit("Feature gamma");
    repo.run(&["checkout", "main"]);
    repo.write("file.txt", "alpha2\n");
    repo.commit("Update alpha");

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();

    // Filter history by ref and path.
    let main_commits = git
        .history(
            &info,
            &LogOptions {
                revisions: vec!["refs/heads/main".into()],
                max_count: 100,
                ..Default::default()
            },
        )
        .unwrap();
    let main_subjects: Vec<&str> = main_commits.iter().map(|c| c.subject.as_str()).collect();
    assert!(main_subjects.contains(&"Update alpha"));
    assert!(main_subjects.contains(&"Add beta"));
    assert!(main_subjects.contains(&"Initial alpha"));
    assert!(!main_subjects.contains(&"Feature gamma"));

    let feature_commits = git
        .history(
            &info,
            &LogOptions {
                revisions: vec!["refs/heads/feature".into()],
                max_count: 100,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        feature_commits
            .iter()
            .any(|commit| commit.subject == "Feature gamma")
    );

    let file_commits = git
        .history(
            &info,
            &LogOptions {
                revisions: Vec::new(),
                max_count: 100,
                paths: vec!["file.txt".into()],
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        file_commits
            .iter()
            .all(|commit| commit.subject != "Add beta")
    );
    assert!(
        file_commits
            .iter()
            .any(|commit| commit.subject == "Initial alpha")
    );
    assert!(
        file_commits
            .iter()
            .any(|commit| commit.subject == "Update alpha")
    );

    let mut options = LogOptions {
        max_count: 100,
        ..Default::default()
    };
    let matched = git.search_history(&info, &options, "FEATURE.txt").unwrap();
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].subject, "Feature gamma");
    assert_eq!(
        git.search_history(&info, &options, &matched[0].sha[..9])
            .unwrap(),
        matched
    );
    assert_eq!(
        git.search_history(&info, &options, "test user")
            .unwrap()
            .len(),
        4
    );
    options.revisions.push("refs/heads/main".into());
    assert!(
        git.search_history(&info, &options, "feature.txt")
            .unwrap()
            .is_empty()
    );

    // Search methods.
    let by_message = git
        .search_commits(&info, "beta", CommitSearchMethod::ByMessage, false, 100)
        .unwrap();
    assert_eq!(by_message.len(), 1);
    assert_eq!(by_message[0].subject, "Add beta");

    let by_author = git
        .search_commits(&info, "Test User", CommitSearchMethod::ByAuthor, false, 100)
        .unwrap();
    assert_eq!(by_author.len(), 4);

    let by_path = git
        .search_commits(&info, "feature.txt", CommitSearchMethod::ByPath, false, 100)
        .unwrap();
    assert_eq!(by_path.len(), 1);
    assert_eq!(by_path[0].subject, "Feature gamma");

    let by_content = git
        .search_commits(&info, "gamma", CommitSearchMethod::ByContent, false, 100)
        .unwrap();
    assert_eq!(by_content.len(), 1);
    assert_eq!(by_content[0].subject, "Feature gamma");

    let feature_sha = by_content[0].sha.clone();
    let by_sha = git
        .search_commits(
            &info,
            &feature_sha[..8],
            CommitSearchMethod::BySha,
            false,
            100,
        )
        .unwrap();
    assert_eq!(by_sha.len(), 1);
    assert_eq!(by_sha[0].sha, feature_sha);
    assert!(
        git.search_commits(&info, "not-a-sha", CommitSearchMethod::BySha, false, 100)
            .unwrap()
            .is_empty()
    );

    // Current-branch-only search excludes the feature commit.
    let current_only = git
        .search_commits(&info, "gamma", CommitSearchMethod::ByMessage, true, 100)
        .unwrap();
    assert!(current_only.is_empty());

    // Commit detail: full multiline message and changed files.
    let root = main_commits
        .iter()
        .find(|commit| commit.subject == "Initial alpha")
        .unwrap();
    let root_detail = git.commit_detail(&info, &root.sha).unwrap();
    assert_eq!(root_detail.message, "Initial alpha\n\nRoot body");
    assert_eq!(root_detail.files.len(), 1);
    assert_eq!(root_detail.files[0].path, "file.txt");
    assert_eq!(root_detail.files[0].index, ChangeState::Added);

    let latest = main_commits
        .iter()
        .find(|commit| commit.subject == "Update alpha")
        .unwrap();
    assert_eq!(git.commit_paths(&info, &root.sha).unwrap(), ["file.txt"]);
    assert_eq!(
        git.commit_paths(&info, &latest.sha).unwrap(),
        ["file.txt", "other.txt"]
    );
    assert!(git.commit_paths(&info, "--help").is_err());
    let latest_detail = git.commit_detail(&info, &latest.sha).unwrap();
    assert_eq!((latest_detail.additions, latest_detail.deletions), (1, 1));
    assert_eq!(latest_detail.file_stats["file.txt"], (1, 1));
    assert_eq!(latest_detail.message, "Update alpha");
    assert_eq!(latest_detail.files.len(), 1);
    assert_eq!(latest_detail.files[0].path, "file.txt");
    assert_eq!(latest_detail.files[0].index, ChangeState::Modified);
}

#[test]
fn history_applies_multi_condition_filters() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n");
    repo.commit("Initial");
    repo.write("b.txt", "2\n");
    repo.run(&["add", "b.txt"]);
    repo.run(&[
        "commit",
        "--author=Alice <alice@example.com>",
        "-m",
        "Alice change",
    ]);
    repo.write("a.txt", "3\n");
    repo.commit("Main only");

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let subjects = |options: LogOptions| -> Vec<String> {
        git.history(&info, &options)
            .unwrap()
            .into_iter()
            .map(|commit| commit.subject)
            .collect()
    };

    assert_eq!(
        subjects(LogOptions {
            max_count: 100,
            author: Some("Alice".into()),
            ..Default::default()
        }),
        vec!["Alice change"]
    );
    assert_eq!(
        subjects(LogOptions {
            max_count: 100,
            grep: Some("Main".into()),
            ..Default::default()
        }),
        vec!["Main only"]
    );
    let path_commits = subjects(LogOptions {
        max_count: 100,
        paths: vec!["a.txt".into()],
        ..Default::default()
    });
    assert!(path_commits.contains(&"Initial".to_owned()));
    assert!(path_commits.contains(&"Main only".to_owned()));
    assert!(!path_commits.contains(&"Alice change".to_owned()));
    assert_eq!(
        subjects(LogOptions {
            max_count: 100,
            exclude_paths: vec!["a.txt".into()],
            ..Default::default()
        }),
        vec!["Alice change"]
    );
    assert!(
        subjects(LogOptions {
            max_count: 100,
            since: Some("2030-01-01".into()),
            ..Default::default()
        })
        .is_empty()
    );
    assert_eq!(
        subjects(LogOptions {
            max_count: 100,
            until: Some("2030-01-01".into()),
            ..Default::default()
        })
        .len(),
        3
    );
}

#[test]
fn statistics_excludes_stash_commits() {
    let repo = TestRepo::new();
    repo.write("tracked", "base");
    repo.commit("Only commit");
    repo.write("tracked", "work");
    repo.run(&["stash", "push", "-m", "Draft"]);
    let git = repo.git();
    let stats = git.statistics(&git.open(&repo.root).unwrap()).unwrap();
    assert_eq!(stats.total_commits, 1);
    assert_eq!(stats.contributors[0].commits, 1);
}

#[test]
fn p1_history_sparse_pages_and_bridges_follow_only_real_ancestors() {
    let repo = TestRepo::new();
    // Keep the full long ref even when the runner's temp directory has a long prefix.
    #[cfg(windows)]
    repo.run(&["config", "--local", "core.longpaths", "true"]);
    repo.write("base", "base");
    repo.commit("match first");
    let root = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&[
        "checkout",
        "-b",
        &format!("feature/{}", "long-name-".repeat(20)),
    ]);
    repo.write("branch", "branch");
    repo.commit("match other");
    let other = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&["checkout", "main"]);
    repo.write("hidden", "hidden");
    repo.commit("omitted");
    repo.write("tip", "tip");
    repo.commit("match last");
    let tip = repo.run(&["rev-parse", "HEAD"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let options = LogOptions {
        max_count: 2,
        revisions: vec!["main".into()],
        ..Default::default()
    };
    let (first, n) = git.history_page(&info, &options, "match", 0).unwrap();
    assert_eq!((first.len(), n), (1, 2));
    let (second, n) = git.history_page(&info, &options, "match", n).unwrap();
    assert_eq!((second[0].sha.as_str(), n), (root.as_str(), 1));
    let links = git
        .history_bridges(
            &info,
            &[root.clone(), tip.clone(), other.clone()]
                .into_iter()
                .collect(),
        )
        .unwrap();
    assert_eq!(links[&tip], std::slice::from_ref(&root));
    assert_eq!(links[&other], [root]);
}

#[test]
fn streaming_history_keeps_one_match_per_commit_and_cancels_independently() {
    use std::ops::ControlFlow;
    let repo = TestRepo::new();
    repo.write("Ångström/a.txt", "1");
    repo.write("Ångström/b.txt", "2");
    repo.commit("root");
    repo.write("plain", "test");
    repo.commit("no hit");
    repo.write("Ångström/a.txt", "3");
    repo.commit("ÅNGSTRÖM repeated");
    let token = CancelToken::new();
    let git = repo.git().with_cancel(token.clone());
    let info = git.open(&repo.root).unwrap();
    let options = LogOptions {
        max_count: usize::MAX,
        ..Default::default()
    };
    let all = git
        .history(
            &info,
            &LogOptions {
                max_count: 10,
                ..Default::default()
            },
        )
        .unwrap();
    let (first, n) = git
        .history_page_limited(&info, &options, " Ångström ", 0, 1)
        .unwrap();
    assert_eq!(first, all[..1]);
    assert_eq!(n, 1);
    assert!(!token.is_cancelled());
    let (rest, m) = git.history_page(&info, &options, "ÅNGSTRÖM", n).unwrap();
    assert_eq!(rest, all[2..]);
    assert_eq!(m, 2);
    let mut count = 0;
    let result = git.visit_history(&info, &options, "root", 0, |_| {
        count += 1;
        token.cancel();
        ControlFlow::Break(())
    });
    assert_eq!(count, 1);
    assert!(matches!(result, Err(gitrill_git::GitError::Cancelled)));
}

#[test]
fn history_distinguishes_bad_revisions_from_unborn_and_unmatched_walks() {
    let repo = TestRepo::new();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let mut options = LogOptions {
        max_count: 5,
        ..Default::default()
    };
    for query in ["", "filename"] {
        assert!(
            git.search_history(&info, &options, query)
                .unwrap()
                .is_empty()
        );
    }
    repo.write("filename", "one");
    repo.commit("example");
    assert!(
        git.search_history(&info, &options, "unmatched")
            .unwrap()
            .is_empty()
    );
    for revision in ["refs/heads/nonexistent", "filename", "--all"] {
        options.revisions = vec![revision.into()];
        for query in ["", "filename"] {
            let error = git.search_history(&info, &options, query).unwrap_err();
            assert!(!error.to_string().contains(revision));
        }
    }
}

#[test]
fn streaming_history_reports_real_git_errors() {
    let repo = TestRepo::new();
    repo.write("example", "one");
    repo.commit("example");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let options = LogOptions {
        max_count: 5,
        author: Some("[".into()),
        ..Default::default()
    };
    assert!(git.search_history(&info, &options, "example").is_err());
}

#[test]
fn cached_history_rechecks_refs_head_and_mailmap_and_matches_fresh_git() {
    use gitrill_git::HistoryCache;
    use std::ops::ControlFlow;
    let repo = TestRepo::new();
    repo.write("Ångström/a.txt", "one");
    repo.write("Ångström/b.txt", "two");
    repo.commit("Root");
    repo.write("new name.txt", "three");
    repo.commit("ÅNGSTRÖM");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let mut cache = HistoryCache::default();
    let options = LogOptions {
        max_count: 100,
        ..Default::default()
    };
    let check = |cache: &mut HistoryCache, query: &str, skip: usize| {
        let mut rows = Vec::new();
        let mut count = 0;
        cache
            .visit(&git, &info, query, skip, |row| {
                count += 1;
                rows.extend(row);
                ControlFlow::Continue(())
            })
            .unwrap();
        let expected = git.history_page(&info, &options, query, skip).unwrap();
        assert_eq!((rows, count), expected);
    };
    check(&mut cache, "no hit", 0);
    assert!(cache.reserved_bytes() > 0);
    assert!(cache.is_linear());
    for query in [
        "Test User",
        "EXAMPLE.org",
        "ångström",
        "Ångström/b.txt",
        "new name.txt",
        "missing",
        "ROOT",
        "root\0",
    ] {
        check(&mut cache, query, 0);
        check(&mut cache, query, 1);
    }
    // A log setting can hide the root paths without changing HEAD or any refs.
    repo.run(&["config", "log.showRoot", "false"]);
    check(&mut cache, "Ångström/b.txt", 0);
    assert_eq!(cache.reserved_bytes(), 0);
    repo.run(&["config", "--unset", "log.showRoot"]);
    check(&mut cache, "Ångström/b.txt", 0);
    assert!(cache.reserved_bytes() > 0);
    let token = CancelToken::new();
    let stopped = cache.visit(
        &git.clone().with_cancel(token.clone()),
        &info,
        "root",
        0,
        |_| {
            token.cancel();
            ControlFlow::Break(())
        },
    );
    assert!(matches!(stopped, Err(gitrill_git::GitError::Cancelled)));
    repo.run(&["branch", "next"]);
    check(&mut cache, "ångström", 0);
    // The ref tips stay identical, but decoration ownership changes.
    repo.run(&["switch", "next"]);
    check(&mut cache, "ångström", 0);
    repo.write("file", "four");
    repo.commit("newly committed");
    check(&mut cache, "newly committed", 0);
    check(&mut cache, &repo.run(&["rev-parse", "HEAD"])[..12], 0);
    repo.write(
        ".mailmap",
        "Mapped <other@example.org> <test@example.com>\n",
    );
    check(&mut cache, "Mapped", 0);
    assert!(cache.reserved_bytes() > 0);
    repo.write(
        ".mailmap",
        "Renamd <other@example.org> <test@example.com>\n",
    );
    check(&mut cache, "Mapped", 0);
    check(&mut cache, "Renamd", 0);
    repo.write(".mailmap", &"#".repeat(65537));
    check(&mut cache, "Renamd", 0);
    assert_eq!(cache.reserved_bytes(), 0);
}

#[test]
fn incomplete_and_oversize_records_do_not_publish_a_partial_index() {
    use std::ops::ControlFlow;
    let repo = TestRepo::new();
    repo.write("a", "one");
    repo.commit("first");
    repo.write("b", "two");
    repo.commit("second");
    let mut cache = gitrill_git::HistoryCache::default();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    cache
        .visit(&git, &info, "second", 0, |_| ControlFlow::Break(()))
        .unwrap();
    assert_eq!(cache.reserved_bytes(), 0);
    cache
        .visit(&git, &info, "first", 1, |_| ControlFlow::Continue(()))
        .unwrap();
    assert_eq!(cache.reserved_bytes(), 0);
    repo.write("large.txt", &"x".repeat(270_000));
    repo.run(&["add", "large.txt"]);
    repo.run(&["commit", "-F", "large.txt"]);
    let mut hits = 0;
    cache
        .visit(&git, &info, "first", 0, |row| {
            hits += usize::from(row.is_some());
            ControlFlow::Continue(())
        })
        .unwrap();
    assert_eq!(hits, 1);
    assert_eq!(cache.reserved_bytes(), 0);
}

#[test]
fn cached_parent_chain_rejects_interleaved_tips_and_merge_commits() {
    let repo = TestRepo::new();
    repo.write("root", "root");
    repo.commit("root");
    repo.run(&["checkout", "-b", "feature"]);
    repo.write("other", "feature");
    repo.commit("other");
    repo.run(&["checkout", "main"]);
    repo.write("main", "main");
    repo.commit("main");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let mut cache = gitrill_git::HistoryCache::default();
    for merge in [false, true] {
        if merge {
            repo.run(&["merge", "--no-edit", "feature"]);
        }
        let gitrill_git::HistoryVisit::Complete(topology) = cache
            .visit(&git, &info, "no matches", 0, |_| {
                std::ops::ControlFlow::Continue(())
            })
            .unwrap()
        else {
            panic!("unexpected restart")
        };
        assert!(cache.reserved_bytes() > 0);
        assert!(!cache.is_linear());
        let visible = [
            repo.run(&["rev-parse", "HEAD"]),
            repo.run(&["rev-parse", "feature"]),
            repo.run(&["rev-list", "--max-parents=0", "HEAD"]),
        ]
        .into();
        assert_eq!(
            topology.bridges(&git, &info, &visible).unwrap().unwrap(),
            git.history_bridges(&info, &visible).unwrap()
        );
    }
}

#[test]
fn only_the_current_search_may_use_its_prefix_for_bridges() {
    use gitrill_git::{HistoryCache, HistoryVisit};
    use std::ops::ControlFlow;
    let repo = TestRepo::new();
    for i in 0..5 {
        repo.write("f", &i.to_string());
        repo.commit(&format!("row {i}"));
    }
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let mut cache = HistoryCache::default();
    let mut n = 0;
    let HistoryVisit::Complete(topology) = cache
        .visit(&git, &info, "", 0, |_| {
            n += 1;
            if n == 3 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .unwrap()
    else {
        panic!("unexpected restart")
    };
    assert_eq!(cache.reserved_bytes(), 0);
    let tip = repo.run(&["rev-parse", "HEAD"]);
    let visible = [tip.clone(), repo.run(&["rev-parse", "HEAD~2"])].into();
    assert_eq!(
        topology.bridges(&git, &info, &visible).unwrap().unwrap(),
        git.history_bridges(&info, &visible).unwrap()
    );
    let outside = [tip, repo.run(&["rev-parse", "HEAD~3"])].into();
    assert!(topology.bridges(&git, &info, &outside).unwrap().is_none());
    repo.write("f", "stash");
    repo.run(&["stash", "push"]);
    let HistoryVisit::Complete(stashed) = cache
        .visit(&git, &info, "", 0, |_| ControlFlow::Continue(()))
        .unwrap()
    else {
        panic!("unexpected restart")
    };
    assert!(stashed.bridges(&git, &info, &visible).unwrap().is_none());
    let token = gitrill_git::CancelToken::new();
    token.cancel();
    assert!(matches!(
        topology.bridges(&git.with_cancel(token), &info, &visible),
        Err(gitrill_git::GitError::Cancelled)
    ));
}

#[test]
fn ordered_pages_match_complete_decorated_rows_and_reject_stale_ids() {
    let repo = TestRepo::new();
    repo.write("file", "one");
    repo.commit("root");
    repo.run(&["checkout", "-b", "topic"]);
    repo.write("topic", "two");
    repo.commit("topic commit");
    repo.run(&["tag", "-a", "v1", "-m", "annotated"]);
    repo.run(&["checkout", "main"]);
    repo.write("main", "three");
    repo.commit("main commit");
    repo.run(&["merge", "--no-ff", "-m", "merge", "topic"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let all = git.log(&info, 10).unwrap();
    assert_eq!(all.len(), 4);
    let mut cache = gitrill_git::HistoryCache::with_read_ahead();
    for start in 0..4 {
        let rows = cache
            .overlapping_page(&git, &info, start, 2)
            .unwrap()
            .unwrap();
        assert_eq!(rows, all[start..(start + 2).min(4)]);
    }
    assert!(cache.reserved_bytes() > 0);
    repo.run(&["tag", "new-tag"]);
    assert!(cache.overlapping_page(&git, &info, 1, 2).unwrap().is_none());
    let cancelled = CancelToken::new();
    cancelled.cancel();
    assert!(matches!(
        cache.overlapping_page(&git.with_cancel(cancelled), &info, 0, 2),
        Err(gitrill_git::GitError::Cancelled)
    ));
}

#[test]
fn dedicated_search_obeys_the_selected_revision_and_advanced_filters_before_paging() {
    use CommitSearchMethod::*;
    let repo = TestRepo::new();
    repo.write("base.txt", "shared base\n");
    repo.commit("Shared base");
    repo.run(&["checkout", "-b", "feature"]);
    repo.write("feature.txt", "shared feature\n");
    repo.commit("Shared feature");
    let feature = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&["tag", "-a", "demo", "-m", "feature tag"]);
    repo.run(&["checkout", "main"]);
    repo.write("main.txt", "shared main\n");
    repo.commit("Shared main");
    let main = repo.run(&["rev-parse", "HEAD"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let search = |method, query: &str, options: &LogOptions, page| {
        git.search_commits_page_in(&info, query, method, options, page)
            .unwrap()
    };
    let mut scope = LogOptions {
        revisions: vec!["refs/heads/feature".into()],
        ..Default::default()
    };
    for (method, query) in [
        (ByMessage, "shared"),
        (ByAuthor, "test user"),
        (ByPath, "*.txt"),
        (ByContent, "shared"),
    ] {
        let hits = search(method, query, &scope, 0..10);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].sha, feature);
        assert_eq!(hits[1].subject, "Shared base");
        assert_eq!(search(method, query, &scope, 1..2), hits[1..]);
    }
    assert!(search(BySha, &main, &scope, 0..1).is_empty());
    assert_eq!(search(BySha, &feature, &scope, 0..1)[0].sha, feature);
    assert!(
        git.search_commits(&info, &feature, BySha, true, 10)
            .unwrap()
            .is_empty()
    );
    scope.revisions = vec!["refs/tags/demo".into()];
    assert_eq!(search(BySha, &feature, &scope, 0..1)[0].sha, feature);
    scope.grep = Some("Shared base".into());
    scope.paths.push("base.txt".into());
    for (method, query) in [
        (ByMessage, "shar.*"),
        (ByAuthor, "test user"),
        (ByPath, "*.txt"),
        (ByContent, "shared"),
    ] {
        assert_eq!(
            search(method, query, &scope, 0..1)[0].subject,
            "Shared base"
        );
        assert!(search(method, query, &scope, 1..2).is_empty());
    }
    assert!(search(BySha, &feature, &scope, 0..1).is_empty());
    scope.paths = vec!["missing".into()];
    assert!(search(ByMessage, "Shared", &scope, 0..10).is_empty());
    assert!(
        git.search_commits_page_in(&info, "[", ByMessage, &scope, 0..10)
            .is_err()
    );
    assert_eq!(repo.run(&["symbolic-ref", "HEAD"]), "refs/heads/main");
}

#[test]
fn sha_search_requires_a_unique_commit_object_in_either_format() {
    for format in ["sha1", "sha256"] {
        let version = git().version();
        if format == "sha256" && (version.major, version.minor) < (2, 29) {
            continue;
        }
        let mut repo = TestRepo::new();
        if format == "sha256" {
            repo.run(&["init", "--object-format=sha256", "sha256"]);
            repo.root.push("sha256");
        }
        repo.write("note", "hello");
        repo.commit("example");
        repo.run(&["tag", "-a", "test-tag", "-m", "tag"]);
        let git = repo.git();
        let info = git.open(&repo.root).unwrap();
        let search = |query: &str| {
            git.search_commits(&info, query, CommitSearchMethod::BySha, false, 5)
                .unwrap()
        };
        let id = repo.run(&["rev-parse", "HEAD"]);
        assert_eq!(id.len(), if format == "sha256" { 64 } else { 40 });
        for query in [&id[..], &id[..10], &id.to_uppercase()] {
            assert_eq!(search(query)[0].sha, id);
        }
        repo.run(&["branch", "abcdef012345", "HEAD"]);
        for invalid in [
            "a",
            "zzzz",
            "abcdef012345",
            &format!("{id}0"),
            &repo.run(&["rev-parse", "HEAD:note"]),
            &repo.run(&["rev-parse", "test-tag"]),
        ] {
            assert!(search(invalid).is_empty());
        }
    }
}
