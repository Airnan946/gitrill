use super::*;

#[test]
fn creates_signed_commit_with_ssh_signing_key() {
    let key_dir = tempfile::tempdir().unwrap();
    let key = key_dir.path().join("signing_key");
    let generated = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .output();
    let Ok(output) = generated else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let public_key = key.with_extension("pub");
    let repo = TestRepo::new();
    repo.run(&["config", "gpg.format", "ssh"]);
    repo.run(&["config", "user.signingkey", public_key.to_str().unwrap()]);
    repo.write("file.txt", "signed\n");
    repo.run(&["add", "."]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.commit_signed(
        &info,
        "Signed with key",
        false,
        true,
        Some(public_key.to_str().unwrap()),
    )
    .unwrap();
    let commit = repo.run(&["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("gpgsig -----BEGIN SSH SIGNATURE"));
    assert_eq!(repo.run(&["log", "-1", "--format=%s"]), "Signed with key");

    repo.write("file.txt", "signed twice\n");
    repo.run(&["add", "."]);
    git.commit_signed(&info, "Signed via config", false, true, None)
        .unwrap();
    let commit = repo.run(&["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("gpgsig -----BEGIN SSH SIGNATURE"));
}

#[test]
fn commits_amends_and_loads_commit_file_diff() {
    let repo = TestRepo::new();
    repo.write("file.txt", "one\n");
    repo.commit("Initial");

    repo.write("file.txt", "two\n");
    repo.run(&["add", "file.txt"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let output = git.commit(&info, "Second commit", false).unwrap();
    assert!(output.contains("Second commit") || !output.is_empty());
    let log = git.log(&info, 10).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].subject, "Second commit");

    // Amend with an empty message keeps the subject.
    let top_sha = log[0].sha.clone();
    let parent_sha = log[0].parents.first().cloned();
    let detail = git.commit_detail(&info, &top_sha).unwrap();
    let change = detail
        .files
        .iter()
        .find(|change| change.path == "file.txt")
        .unwrap();
    let file_diff = git
        .commit_file_diff(&info, &top_sha, parent_sha.as_deref(), change)
        .unwrap();
    assert_eq!(file_diff.text(), Some(("one\n", "two\n")));
    assert_eq!(file_diff.path, "file.txt");

    repo.write("file.txt", "three\n");
    repo.run(&["add", "file.txt"]);
    git.commit(&info, "", true).unwrap();
    let log = git.log(&info, 10).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].subject, "Second commit");

    // Amend with a new message replaces the subject.
    git.commit(&info, "Second amended", true).unwrap();
    let log = git.log(&info, 10).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].subject, "Second amended");

    assert!(git.commit(&info, "   ", false).is_err());
}

#[test]
fn undoes_last_commit_keeping_changes_staged() {
    let repo = TestRepo::new();
    repo.write("base.txt", "base\n");
    repo.commit("Base");
    repo.write("second.txt", "second\n");
    repo.commit("Second");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.undo_last_commit(&info).unwrap();
    assert_eq!(
        repo.run(&["log", "--format=%s"])
            .lines()
            .collect::<Vec<_>>(),
        vec!["Base"]
    );
    assert_eq!(repo.run(&["diff", "--cached", "--name-only"]), "second.txt");
    git.undo_last_commit(&info).unwrap();
    assert!(
        repo.try_run(&["rev-parse", "--verify", "HEAD"])
            .status
            .code()
            != Some(0)
    );
    assert!(git.undo_last_commit(&info).is_err());
}

#[test]
fn loads_commit_template_relative_to_repository() {
    let repo = TestRepo::new();
    repo.write("template.txt", "Template subject\n\nBody\n");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    assert_eq!(git.commit_template(&info).unwrap(), None);

    repo.run(&["config", "commit.template", "template.txt"]);
    assert_eq!(
        git.commit_template(&info).unwrap().as_deref(),
        Some("Template subject\n\nBody\n")
    );

    repo.run(&["config", "commit.template", "missing-template.txt"]);
    assert_eq!(git.commit_template(&info).unwrap(), None);
}

#[test]
fn editing_head_subject_keeps_body_and_staged_files() {
    let repo = TestRepo::new();
    repo.write("file.txt", "one\n");
    repo.commit("Initial\n\nBody text\nSecond line");
    let sha = repo.run(&["rev-parse", "HEAD"]);
    let tree = repo.run(&["rev-parse", "HEAD^{tree}"]);
    repo.write("file.txt", "two\n");
    repo.run(&["add", "."]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.edit_head_subject(&info, &sha, "New name", false, None)
        .unwrap();
    assert_eq!(
        repo.run(&["log", "-1", "--format=%B"]),
        "New name\n\nBody text\nSecond line"
    );
    assert_eq!(repo.run(&["rev-parse", "HEAD^{tree}"]), tree);
    assert_eq!(repo.run(&["diff", "--cached", "--name-only"]), "file.txt");
    assert!(
        git.edit_head_subject(&info, &sha, "Stale", false, None)
            .is_err()
    );
}

#[test]
fn undo_requires_the_reviewed_commit_even_for_a_root() {
    let repo = TestRepo::new();
    repo.write("note", "first");
    repo.commit("first");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let first = repo.run(&["rev-parse", "HEAD"]);
    repo.write("note", "second");
    repo.commit("second");
    let second = repo.run(&["rev-parse", "HEAD"]);
    assert!(git.undo_commit(&info, &first).is_err());
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), second);
    repo.write("note", "third");
    repo.commit("third");
    let third = repo.run(&["rev-parse", "HEAD"]);
    assert!(git.undo_commit(&info, &second).is_err());
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), third);
    assert!(repo.run(&["status", "--porcelain"]).is_empty());
}

#[test]
fn undo_root_restores_unborn_branch_with_partial_index() {
    let repo = TestRepo::new();
    repo.write("note", "initial");
    repo.commit("root");
    repo.write("note", "index");
    repo.run(&["add", "note"]);
    repo.write("note", "working");
    let g = repo.git();
    let info = g.open(&repo.root).unwrap();
    g.undo_commit(&info, &repo.run(&["rev-parse", "HEAD"]))
        .unwrap();
    assert!(
        !repo
            .try_run(&["rev-parse", "--verify", "HEAD"])
            .status
            .success()
    );
    assert_eq!(repo.run(&["show", ":note"]), "index");
    assert_eq!(
        std::fs::read_to_string(repo.root.join("note")).unwrap(),
        "working"
    );
}
