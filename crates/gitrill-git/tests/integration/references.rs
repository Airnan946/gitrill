use super::*;

#[test]
fn queries_branches_tags_remotes_and_stashes() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\n");
    repo.commit("Initial commit");
    repo.run(&["tag", "light"]);
    repo.run(&["tag", "-a", "ann", "-m", "annotated message"]);

    let remote_dir = tempfile::tempdir().unwrap();
    let remote_path = remote_dir.path().join("origin.git");
    let output = Command::new("git")
        .args(["init", "--bare"])
        .arg(&remote_path)
        .output()
        .unwrap();
    assert!(output.status.success());
    repo.run(&["remote", "add", "origin", remote_path.to_str().unwrap()]);
    repo.run(&["push", "-u", "origin", "main"]);
    repo.run(&[
        "config",
        "remote.origin.pushurl",
        "ssh://example.com/repo.git",
    ]);
    repo.run(&["config", "remote.origin.sshkey", "/tmp/id_ed25519"]);
    repo.run(&["config", "remote.origin.disableautofetch", "true"]);

    repo.write("a.txt", "two\n");
    repo.commit("Local commit");
    repo.run(&["checkout", "-b", "feature"]);
    repo.write("feature.txt", "feature\n");
    repo.commit("Feature commit");
    repo.run(&["checkout", "main"]);
    repo.run(&["checkout", "--detach", "HEAD"]);
    repo.run(&["checkout", "main"]);

    // Stash a working-tree change.
    repo.write("a.txt", "stashed\n");
    repo.run(&["stash", "push", "-m", "saved work"]);

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();

    let branches = git.branches(&info).unwrap();
    let main = branches
        .iter()
        .find(|branch| branch.full_name == "refs/heads/main")
        .unwrap();
    assert!(main.is_current);
    assert!(main.is_local);
    assert_eq!(main.upstream.as_deref(), Some("refs/remotes/origin/main"));
    assert_eq!(main.ahead, 1);
    assert_eq!(main.behind, 0);
    assert!(!main.upstream_gone);
    assert!(
        branches
            .iter()
            .any(|branch| branch.is_local && branch.name == "feature")
    );

    let remote_main = branches
        .iter()
        .find(|branch| branch.full_name == "refs/remotes/origin/main")
        .expect("pushed remote branch is listed");
    assert!(!remote_main.is_local);
    assert_eq!(remote_main.friendly_name(), "origin/main");

    let tags = git.tags(&info).unwrap();
    let light = tags.iter().find(|tag| tag.name == "light").unwrap();
    assert!(!light.is_annotated);
    assert_eq!(light.sha.len(), 40);
    let ann = tags.iter().find(|tag| tag.name == "ann").unwrap();
    assert!(ann.is_annotated);
    assert_eq!(ann.creator_name, "Test User");
    assert_eq!(ann.creator_email, "test@example.com");
    assert_eq!(ann.message.as_deref(), Some("annotated message"));

    let remotes = git.remotes(&info).unwrap();
    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].name, "origin");
    assert!(remotes[0].url.ends_with("origin.git"));
    assert_eq!(
        remotes[0].push_url.as_deref(),
        Some("ssh://example.com/repo.git")
    );
    assert_eq!(
        remotes[0].private_ssh_key.as_deref(),
        Some("/tmp/id_ed25519")
    );
    assert!(remotes[0].disable_auto_fetch);

    let stashes = git.stashes(&info).unwrap();
    assert_eq!(stashes.len(), 1);
    assert_eq!(stashes[0].name, "stash@{0}");
    assert_eq!(stashes[0].parents.len(), 2);
    assert!(
        stashes[0].message.contains("saved work"),
        "{:?}",
        stashes[0]
    );
}

#[test]
fn creates_checks_out_and_deletes_branches_and_tags() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n");
    repo.commit("Initial");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();

    git.create_branch(&info, "feature", None, false).unwrap();
    assert!(
        git.branches(&info)
            .unwrap()
            .iter()
            .any(|branch| branch.is_local && branch.name == "feature")
    );
    assert_eq!(git.current_branch(&info).unwrap().as_deref(), Some("main"));

    git.checkout(&info, "feature").unwrap();
    assert_eq!(
        git.current_branch(&info).unwrap().as_deref(),
        Some("feature")
    );
    repo.write("b.txt", "2\n");
    repo.commit("Feature change");
    git.checkout(&info, "main").unwrap();

    git.create_branch(&info, "topic", Some("refs/heads/feature"), true)
        .unwrap();
    assert_eq!(git.current_branch(&info).unwrap().as_deref(), Some("topic"));
    git.checkout(&info, "main").unwrap();
    git.delete_branch(&info, "topic", true).unwrap();
    assert!(
        !git.branches(&info)
            .unwrap()
            .iter()
            .any(|branch| branch.name == "topic")
    );
    assert!(git.delete_branch(&info, "main", false).is_err());

    git.create_tag(&info, "v1", None, None).unwrap();
    git.create_tag(&info, "v2", Some("Release 2"), Some("HEAD"))
        .unwrap();
    let tags = git.tags(&info).unwrap();
    assert!(tags.iter().any(|tag| tag.name == "v1"));
    assert!(tags.iter().any(|tag| tag.name == "v2"));
    git.delete_tag(&info, "v2").unwrap();
    assert!(!git.tags(&info).unwrap().iter().any(|tag| tag.name == "v2"));
    assert!(git.create_branch(&info, "  ", None, false).is_err());
    assert!(git.create_tag(&info, " ", None, None).is_err());
}

#[test]
fn renames_branch_and_checks_out_remote_branch() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n");
    repo.commit("Base");
    repo.run(&["branch", "feature"]);
    repo.run(&["checkout", "feature"]);
    repo.write("b.txt", "2\n");
    repo.commit("Feature");
    let feature_sha = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&["checkout", "main"]);
    repo.run(&["remote", "add", "origin", "."]);
    repo.run(&[
        "update-ref",
        "refs/remotes/origin/remote-feature",
        &feature_sha,
    ]);

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.rename_branch(&info, "feature", "renamed").unwrap();
    let branches = git.branches(&info).unwrap();
    assert!(branches.iter().any(|branch| branch.name == "renamed"));
    assert!(!branches.iter().any(|branch| branch.name == "feature"));
    assert!(git.rename_branch(&info, "main", "main").is_err());
    assert!(git.rename_branch(&info, "", "x").is_err());

    git.checkout_remote(&info, "origin", "remote-feature")
        .unwrap();
    assert_eq!(
        git.current_branch(&info).unwrap().as_deref(),
        Some("remote-feature")
    );
    let branch = git
        .branches(&info)
        .unwrap()
        .into_iter()
        .find(|branch| branch.name == "remote-feature" && branch.is_local)
        .unwrap();
    assert_eq!(
        branch.upstream.as_deref(),
        Some("refs/remotes/origin/remote-feature")
    );
    assert!(git.checkout_remote(&info, "", "remote-feature").is_err());
}

#[test]
fn removed_checkout_target_never_restores_a_same_named_file() {
    let repo = TestRepo::new();
    repo.write("release", "base");
    repo.commit("base");
    repo.write("release", "keep");
    repo.run(&["tag", "release"]);
    repo.run(&["tag", "-d", "release"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    assert!(git.checkout(&info, "release").is_err());
    assert_eq!(std::fs::read(repo.root.join("release")).unwrap(), b"keep");
    assert_eq!(repo.run(&["branch", "--show-current"]), "main");
}

#[test]
fn checkout_checks_namespace_and_annotated_object_before_switch() {
    use gitrill_git::RevisionTarget;
    let repo = TestRepo::new();
    repo.write("release", "base");
    repo.commit("base");
    let base = repo.run(&["rev-parse", "HEAD"]);
    repo.run(&["branch", "release"]);
    repo.run(&["tag", "-a", "release", "-m", "original"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let tag = git.tags(&info).unwrap().remove(0);
    assert_eq!(tag.name, "release");
    let target = RevisionTarget::Tag {
        name: tag.name,
        object: tag.object,
        commit: tag.sha,
    };
    repo.run(&["tag", "-fa", "release", "-m", "different tag object"]);
    assert!(git.checkout_reviewed(&info, &target).is_err());
    repo.write("second", "next");
    repo.commit("new");
    let branch = RevisionTarget::Local {
        name: "release".into(),
        oid: base.clone(),
    };
    repo.run(&["branch", "-f", "release", "HEAD"]);
    assert!(git.checkout_reviewed(&info, &branch).is_err());
    assert_eq!(repo.run(&["branch", "--show-current"]), "main");
    let tag = git.tags(&info).unwrap().remove(0);
    git.checkout_reviewed(
        &info,
        &RevisionTarget::Tag {
            name: tag.name,
            object: tag.object,
            commit: tag.sha,
        },
    )
    .unwrap();
    assert_eq!(repo.run(&["branch", "--show-current"]), "");
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), base);
}
