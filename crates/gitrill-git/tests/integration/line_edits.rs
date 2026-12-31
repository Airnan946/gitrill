use super::*;

#[test]
fn stages_unstages_and_discards_selected_lines() {
    let repo = TestRepo::new();
    repo.write("file.txt", "a\nb\nc\n");
    repo.commit("Initial");
    repo.write("file.txt", "a\nB\nc\nd\n");

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();

    // Stage only the added line "d".
    let change = git
        .status(&info)
        .unwrap()
        .into_iter()
        .find(|c| c.path == "file.txt")
        .unwrap();
    let diff = git.working_file_diff(&info, &change, false).unwrap();
    let (old, new) = diff.text().unwrap();
    let rows = build_diff(old, new);
    let add_d: Vec<usize> = rows
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.new_text.as_deref() == Some("d"))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(add_d.len(), 1);
    git.stage_lines(&info, &change, &add_d).unwrap();

    let staged_text = repo.run(&["show", ":file.txt"]);
    assert_eq!(staged_text, "a\nb\nc\nd");
    let changes = git.status(&info).unwrap();
    let change = changes.iter().find(|c| c.path == "file.txt").unwrap();
    assert_eq!(change.index, ChangeState::Modified);
    assert_eq!(change.worktree, ChangeState::Modified);

    // Stage the remaining replacement b -> B.
    let diff = git.working_file_diff(&info, change, false).unwrap();
    let (old, new) = diff.text().unwrap();
    let rows = build_diff(old, new);
    let blocks = change_blocks(&rows);
    assert_eq!(blocks.len(), 1);
    git.stage_lines(&info, change, &blocks[0]).unwrap();
    assert_eq!(repo.run(&["show", ":file.txt"]), "a\nB\nc\nd");
    let changes = git.status(&info).unwrap();
    let change = changes.iter().find(|c| c.path == "file.txt").unwrap();
    assert_eq!(change.worktree, ChangeState::None);

    // Unstage only the added line "d"; the replacement remains staged.
    let diff = git.working_file_diff(&info, change, true).unwrap();
    let (old, new) = diff.text().unwrap();
    let rows = build_diff(old, new);
    let add_d: Vec<usize> = rows
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.new_text.as_deref() == Some("d"))
        .map(|(index, _)| index)
        .collect();
    git.unstage_lines(&info, change, &add_d).unwrap();
    assert_eq!(repo.run(&["show", ":file.txt"]), "a\nB\nc");
    assert_eq!(
        std::fs::read_to_string(repo.root.join("file.txt")).unwrap(),
        "a\nB\nc\nd\n"
    );

    // Discard the added line "d" from the working tree.
    let changes = git.status(&info).unwrap();
    let change = changes.iter().find(|c| c.path == "file.txt").unwrap();
    let diff = git.working_file_diff(&info, change, false).unwrap();
    let (old, new) = diff.text().unwrap();
    let rows = build_diff(old, new);
    let add_d: Vec<usize> = rows
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.new_text.as_deref() == Some("d"))
        .map(|(index, _)| index)
        .collect();
    git.discard_lines(&info, change, &add_d).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("file.txt")).unwrap(),
        "a\nB\nc\n"
    );
}

#[test]
fn selected_lines_keep_original_endings_in_index_and_worktree() {
    let repo = TestRepo::new();
    repo.run(&["config", "core.autocrlf", "false"]);
    let old = "甲\r\nb\rc\n未";
    let new = "甲\r\nB\nc\n末\r";
    let partial = "甲\r\nB\nc\n未";
    repo.write("file.txt", old);
    repo.commit("Initial");
    repo.write("file.txt", new);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let current = || git.status(&info).unwrap().into_iter().next().unwrap();
    let check = |index: &str, worktree: &str| {
        let blob = repo.try_run(&["show", ":file.txt"]);
        assert!(blob.status.success());
        assert_eq!(blob.stdout, index.as_bytes());
        assert_eq!(
            std::fs::read(repo.root.join("file.txt")).unwrap(),
            worktree.as_bytes()
        );
    };
    git.stage_lines(&info, &current(), &[1]).unwrap();
    check(partial, new);
    git.stage_lines(&info, &current(), &[3]).unwrap();
    check(new, new);
    git.unstage_lines(&info, &current(), &[3]).unwrap();
    check(partial, new);
    git.discard_lines(&info, &current(), &[3]).unwrap();
    check(partial, partial);
    git.unstage_lines(&info, &current(), &[1]).unwrap();
    check(old, partial);
    git.discard_lines(&info, &current(), &[1]).unwrap();
    check(old, old);
    assert!(git.status(&info).unwrap().is_empty());
}

#[test]
fn unstage_and_discard_all_lines_of_new_files() {
    let repo = TestRepo::new();
    repo.write("new.txt", "x\ny\n");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.stage_paths(&info, &["new.txt".to_owned()]).unwrap();
    let change = git
        .status(&info)
        .unwrap()
        .into_iter()
        .find(|c| c.path == "new.txt")
        .unwrap();
    assert_eq!(change.index, ChangeState::Added);
    let diff = git.working_file_diff(&info, &change, true).unwrap();
    let (old, new) = diff.text().unwrap();
    let rows = build_diff(old, new);
    let all: Vec<usize> = (0..rows.rows.len()).collect();
    git.unstage_lines(&info, &change, &all).unwrap();
    let changes = git.status(&info).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].worktree, ChangeState::Untracked);

    repo.write("untracked.txt", "p\nq\n");
    let untracked = git
        .status(&info)
        .unwrap()
        .into_iter()
        .find(|c| c.path == "untracked.txt")
        .unwrap();
    let diff = git.working_file_diff(&info, &untracked, false).unwrap();
    let (old, new) = diff.text().unwrap();
    let rows = build_diff(old, new);
    let all: Vec<usize> = (0..rows.rows.len()).collect();
    git.discard_lines(&info, &untracked, &all).unwrap();
    assert!(!repo.root.join("untracked.txt").exists());
}

#[test]
fn line_edits_cannot_resolve_unmerged_stages_even_for_stale_changes() {
    for scenario in ["UU", "UD", "DU", "rebase", "stash"] {
        let repo = TestRepo::new();
        repo.write("file", "base\n");
        repo.commit("base");
        let git = repo.git();
        let info = git.open(&repo.root).unwrap();
        repo.write("file", "stale\n");
        let stale = git.status(&info).unwrap().remove(0);
        if scenario == "stash" {
            repo.run(&["stash", "push"]);
        } else {
            repo.run(&["checkout", "-b", "other"]);
            if scenario == "UD" {
                repo.run(&["rm", "-f", "file"]);
            } else {
                repo.write("file", "other\n");
            }
            repo.commit("other");
            repo.run(&["checkout", "main"]);
        }
        if scenario == "DU" {
            repo.run(&["rm", "file"]);
        } else {
            repo.write("file", "main\n");
        }
        repo.commit("main");
        let args = match scenario {
            "stash" => ["stash", "pop"],
            "rebase" => ["rebase", "other"],
            _ => ["merge", "other"],
        };
        assert!(!repo.try_run(&args).status.success(), "{scenario}");
        let conflict = git.status(&info).unwrap().remove(0);
        assert!(conflict.is_conflicted());
        let before = repo.run(&["ls-files", "-u"]);
        let bytes = std::fs::read(repo.root.join("file")).unwrap();
        assert!(!before.is_empty());
        for c in [&stale, &conflict] {
            assert!(git.stage_lines(&info, c, &[0]).is_err(), "stage {scenario}");
            assert!(
                git.unstage_lines(&info, c, &[0]).is_err(),
                "unstage {scenario}"
            );
            assert!(
                git.discard_lines(&info, c, &[0]).is_err(),
                "discard {scenario}"
            );
        }
        assert_eq!(repo.run(&["ls-files", "-u"]), before, "{scenario}");
        assert_eq!(
            std::fs::read(repo.root.join("file")).unwrap(),
            bytes,
            "{scenario}"
        );
    }
}

#[test]
fn unstaged_rename_uses_current_index_path_and_preserves_endings() {
    let repo = TestRepo::new();
    repo.write("before", "a\r\nb\nc\rd");
    repo.commit("base");
    repo.run(&["mv", "before", "after"]);
    repo.write("after", "a\r\nB\nc\rd");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let change = git.status(&info).unwrap().remove(0);
    assert_eq!(change.original_path.as_deref(), Some("before"));
    let diff = git.working_file_diff(&info, &change, false).unwrap();
    assert_eq!(diff.text(), Some(("a\r\nb\nc\rd", "a\r\nB\nc\rd")));
    let (old, new) = diff.text().unwrap();
    let blocks = change_blocks(&build_diff(old, new));
    git.stage_lines(&info, &change, &blocks[0]).unwrap();
    assert_eq!(repo.try_run(&["show", ":after"]).stdout, b"a\r\nB\nc\rd");
    assert_eq!(
        std::fs::read(repo.root.join("after")).unwrap(),
        b"a\r\nB\nc\rd"
    );
}

#[test]
fn reviewed_lines_refuse_new_worktree_index_and_conversion_rules() {
    use gitrill_git::LineAction::{Discard, Stage, Unstage};
    let repo = TestRepo::new();
    repo.write("file", "a\nb\n");
    repo.commit("base");
    repo.write("file", "a\nB\n");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let current = || {
        git.status(&info)
            .unwrap()
            .into_iter()
            .find(|c| c.path == "file")
            .unwrap()
    };
    let before = git.review_working_file(&info, &current(), false).unwrap();
    repo.write("file", "a\nX\n");
    for action in [Stage, Discard] {
        assert!(
            git.apply_reviewed_lines(&info, &before, action, &[1])
                .is_err()
        );
        assert_eq!(std::fs::read(repo.root.join("file")).unwrap(), b"a\nX\n");
        assert_eq!(repo.try_run(&["show", ":file"]).stdout, b"a\nb\n");
    }
    repo.run(&["add", "file"]);
    let staged = git.review_working_file(&info, &current(), true).unwrap();
    repo.write("file", "a\nY\n");
    repo.run(&["add", "file"]);
    assert!(
        git.apply_reviewed_lines(&info, &staged, Unstage, &[1])
            .is_err()
    );
    assert_eq!(repo.try_run(&["show", ":file"]).stdout, b"a\nY\n");
    repo.write("file", "a\nZ\n");
    let fresh = git.review_working_file(&info, &current(), false).unwrap();
    repo.write(".gitattributes", "file text eol=lf\n");
    assert!(
        git.review_working_file(&info, &current(), false)
            .unwrap()
            .line_editable()
    );
    assert!(
        git.apply_reviewed_lines(&info, &fresh, Stage, &[1])
            .is_err()
    );
    assert_eq!(repo.try_run(&["show", ":file"]).stdout, b"a\nY\n");
    let missing = current();
    repo.run(&["rm", "--cached", "-f", "file"]);
    assert!(git.working_file_diff(&info, &missing, false).is_err());
}

#[test]
fn lf_attributes_allow_an_unterminated_addition_but_block_conversions() {
    let repo = TestRepo::new();
    repo.write(".gitattributes", "NOTICE text eol=lf\n");
    repo.write("NOTICE", "first\nlast\n");
    repo.commit("Base");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let current = || {
        git.status(&info)
            .unwrap()
            .into_iter()
            .find(|c| c.path == "NOTICE")
            .unwrap()
    };
    repo.write("NOTICE", "changed\nlast\n新增");
    git.stage_lines(&info, &current(), &[2]).unwrap();
    assert_eq!(
        repo.try_run(&["show", ":NOTICE"]).stdout,
        "first\nlast\n新增".as_bytes()
    );
    git.unstage_lines(&info, &current(), &[2]).unwrap();
    assert_eq!(repo.try_run(&["show", ":NOTICE"]).stdout, b"first\nlast\n");
    git.discard_lines(&info, &current(), &[2]).unwrap();
    assert_eq!(
        std::fs::read(repo.root.join("NOTICE")).unwrap(),
        b"changed\nlast\n"
    );
    repo.write("NOTICE", "changed\r\nlast\r\n");
    assert!(
        !git.review_working_file(&info, &current(), false)
            .unwrap()
            .line_editable()
    );
    repo.write("NOTICE", "changed\nlast\n");
    for attrs in ["text eol=crlf", "text eol=lf filter=custom", "ident"] {
        repo.write(".gitattributes", &format!("NOTICE {attrs}\n"));
        assert!(
            !git.review_working_file(&info, &current(), false)
                .unwrap()
                .line_editable()
        );
    }
}
