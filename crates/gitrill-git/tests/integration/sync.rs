use super::*;

#[test]
fn fetches_pulls_and_pushes_with_local_bare_remote() {
    let bare_dir = tempfile::tempdir().unwrap();
    let bare = bare_dir.path().join("remote.git");
    let init = Command::new("git")
        .args(["init", "--bare"])
        .arg(&bare)
        .output()
        .unwrap();
    assert!(init.status.success());

    let repo = TestRepo::new();
    repo.write("a.txt", "1\n");
    repo.commit("Initial");
    repo.run(&["remote", "add", "origin", bare.to_str().unwrap()]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.push(&info, Some("origin"), Some("main"), true, false)
        .unwrap();
    // Force must go through a preview that binds the expected old tip.
    assert!(
        git.push(&info, Some("origin"), Some("main"), true, true)
            .is_err()
    );
    let pushed = Command::new("git")
        .arg("--git-dir")
        .arg(&bare)
        .args(["rev-parse", "refs/heads/main"])
        .output()
        .unwrap();
    assert!(pushed.status.success());
    assert_eq!(
        String::from_utf8_lossy(&pushed.stdout).trim(),
        repo.run(&["rev-parse", "HEAD"])
    );

    let clone_dir = tempfile::tempdir().unwrap();
    let clone = clone_dir.path().join("clone");
    let clone_out = Command::new("git")
        .args(["clone", "--branch", "main"])
        .arg(&bare)
        .arg(&clone)
        .output()
        .unwrap();
    assert!(clone_out.status.success());
    let commit_and_push = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(&clone)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Other",
                "-c",
                "user.email=other@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    std::fs::write(clone.join("a.txt"), "2\n").unwrap();
    commit_and_push(&["commit", "-am", "Remote update"]);
    commit_and_push(&["push", "origin", "main"]);
    let remote_head = repo.run(&["ls-remote", "origin", "refs/heads/main"]);
    let remote_head = remote_head.split_whitespace().next().unwrap().to_owned();

    git.fetch(&info, "origin", true, false).unwrap();
    assert_eq!(
        repo.run(&["rev-parse", "refs/remotes/origin/main"]),
        remote_head
    );
    git.pull(&info, false, false).unwrap();
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), remote_head);
    assert_eq!(
        std::fs::read_to_string(repo.root.join("a.txt")).unwrap(),
        "2\n"
    );
}

#[test]
fn fetches_all_tags_and_pulls_with_rebase_and_autostash() {
    let bare_dir = tempfile::tempdir().unwrap();
    let bare = bare_dir.path().join("remote.git");
    let init = Command::new("git")
        .args(["init", "--bare"])
        .arg(&bare)
        .output()
        .unwrap();
    assert!(init.status.success());

    let repo = TestRepo::new();
    repo.write("a.txt", "1\n");
    repo.commit("Initial");
    repo.run(&["remote", "add", "origin", bare.to_str().unwrap()]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.push(&info, Some("origin"), Some("main"), true, false)
        .unwrap();

    let clone_dir = tempfile::tempdir().unwrap();
    let clone = clone_dir.path().join("clone");
    let clone_out = Command::new("git")
        .args(["clone"])
        .arg(&bare)
        .arg(&clone)
        .output()
        .unwrap();
    assert!(clone_out.status.success());
    let clone_run = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(&clone)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Other",
                "-c",
                "user.email=other@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    clone_run(&["checkout", "-b", "tag-only"]);
    std::fs::write(clone.join("tag.txt"), "tag\n").unwrap();
    clone_run(&["add", "tag.txt"]);
    clone_run(&["commit", "-m", "Tag only"]);
    clone_run(&["tag", "v-tag-only"]);
    clone_run(&["push", "origin", "v-tag-only"]);
    git.fetch(&info, "origin", true, false).unwrap();
    assert!(
        Command::new("git")
            .current_dir(&repo.root)
            .args(["rev-parse", "--verify", "refs/tags/v-tag-only"])
            .output()
            .unwrap()
            .status
            .code()
            .is_some_and(|code| code != 0)
    );
    git.fetch(&info, "origin", true, true).unwrap();
    assert_eq!(
        repo.run(&["rev-parse", "refs/tags/v-tag-only"]),
        Command::new("git")
            .current_dir(&clone)
            .args(["rev-parse", "HEAD"])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap()
    );

    clone_run(&["checkout", "main"]);
    std::fs::write(clone.join("remote.txt"), "remote\n").unwrap();
    clone_run(&["add", "remote.txt"]);
    clone_run(&["commit", "-m", "Remote file"]);
    clone_run(&["push", "origin", "main"]);
    repo.write("local.txt", "dirty\n");
    git.pull(&info, true, true).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("remote.txt")).unwrap(),
        "remote\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.root.join("local.txt")).unwrap(),
        "dirty\n"
    );
}

#[test]
fn manages_remotes() {
    let repo = TestRepo::new();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.remote_add(&info, "origin", "https://example.com/a.git")
        .unwrap();
    let remotes = git.remotes(&info).unwrap();
    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].name, "origin");
    assert_eq!(remotes[0].url, "https://example.com/a.git");

    git.remote_set_url(&info, "origin", "https://example.com/b.git")
        .unwrap();
    assert_eq!(
        git.remotes(&info).unwrap()[0].url,
        "https://example.com/b.git"
    );

    git.remote_update(
        &info,
        "origin",
        Some("ssh://git@example.com/push.git"),
        Some("/tmp/id_ed25519"),
        true,
    )
    .unwrap();
    let remote = git.remotes(&info).unwrap().remove(0);
    assert_eq!(
        remote.push_url.as_deref(),
        Some("ssh://git@example.com/push.git")
    );
    assert_eq!(remote.private_ssh_key.as_deref(), Some("/tmp/id_ed25519"));
    assert!(remote.disable_auto_fetch);
    git.remote_update(&info, "origin", None, None, false)
        .unwrap();
    let remote = git.remotes(&info).unwrap().remove(0);
    assert!(remote.push_url.is_none());
    assert!(remote.private_ssh_key.is_none());
    assert!(!remote.disable_auto_fetch);
    assert!(
        git.remote_update(&info, "missing", None, None, false)
            .is_err()
    );

    git.remote_rename(&info, "origin", "upstream").unwrap();
    let remotes = git.remotes(&info).unwrap();
    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].name, "upstream");

    git.remote_remove(&info, "upstream").unwrap();
    assert!(git.remotes(&info).unwrap().is_empty());
    assert!(git.remote_add(&info, " ", "https://example.com").is_err());
    assert!(git.remote_add(&info, "origin", " ").is_err());
}

#[test]
fn pull_uses_selected_remote_and_respects_renamed_upstream() {
    let repo = TestRepo::new();
    repo.write("notes", "a");
    repo.commit("initial");
    let remote = repo._dir.path().join("upstream");
    repo.run(&["clone", "-q", ".", remote.to_str().unwrap()]);
    repo.run(&["remote", "add", "other", remote.to_str().unwrap()]);
    repo.run(&["branch", "-m", "local"]);
    repo.run(&["fetch", "other"]);
    repo.run(&["branch", "--set-upstream-to=other/main"]);
    repo.run(&[
        "-C",
        remote.to_str().unwrap(),
        "commit",
        "--allow-empty",
        "-m",
        "remote change",
    ]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.pull_from(&info, Some("other"), false, false).unwrap();
    assert_eq!(repo.run(&["log", "-1", "--format=%s"]), "remote change");
    assert!(git.pull_from(&info, Some("missing"), false, false).is_err());
}

#[test]
fn merge_pull_never_silently_ignores_autostash_on_older_git() {
    let repo = TestRepo::new();
    repo.write("notes", "base");
    repo.commit("initial");
    let remote = repo._dir.path().join("upstream");
    repo.run(&["clone", "-q", ".", remote.to_str().unwrap()]);
    repo.run(&["remote", "add", "other", remote.to_str().unwrap()]);
    std::fs::write(remote.join("incoming"), "remote").unwrap();
    repo.run(&["-C", remote.to_str().unwrap(), "add", "incoming"]);
    repo.run(&[
        "-C",
        remote.to_str().unwrap(),
        "commit",
        "-m",
        "remote change",
    ]);
    repo.write("notes", "dirty");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let result = git.pull_branch(&info, Some(("other", "main")), false, true);
    if (git.version().major, git.version().minor) < (2, 27) {
        assert!(result.unwrap_err().to_string().contains("2.27"));
        assert_eq!(repo.run(&["log", "-1", "--format=%s"]), "initial");
        assert!(!repo.root.join("incoming").exists());
    } else {
        result.unwrap();
        assert_eq!(repo.run(&["log", "-1", "--format=%s"]), "remote change");
    }
    assert_eq!(
        std::fs::read_to_string(repo.root.join("notes")).unwrap(),
        "dirty"
    );
    assert!(repo.run(&["stash", "list"]).is_empty());
}

#[test]
fn reviewed_push_refuses_multiple_destinations_and_changed_url_rewriting() {
    let repo = TestRepo::new();
    repo.write("note", "first\n");
    repo.commit("first");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let head = repo.run(&["rev-parse", "HEAD"]);
    let a = "../a.git";
    let b = "../b.git";
    for path in [a, b] {
        repo.run(&["init", "--bare", path]);
    }
    repo.run(&["remote", "add", "origin", a]);
    let remote = || git.remotes(&info).unwrap().remove(0);
    let plan = || git.prepare_push(&info, &remote(), "main", &head, "published");
    let unchanged = || {
        for path in [a, b] {
            assert!(
                repo.run(&["-C", path, "for-each-ref", "refs/heads"])
                    .is_empty()
            );
        }
    };

    // Multiple fetch addresses are also push targets unless pushurl is set.
    repo.run(&["config", "--add", "remote.origin.url", b]);
    let multiple = remote();
    assert!(plan().is_err());
    repo.run(&[
        "config",
        "--replace-all",
        "remote.origin.url",
        "../other.git",
        "a.git",
    ]);
    assert!(git.verify_remote(&info, &multiple).is_err());
    repo.run(&["config", "--replace-all", "remote.origin.url", a]);
    repo.run(&["config", "--add", "remote.origin.pushurl", b]);
    let single = plan().unwrap();
    repo.run(&["config", "--add", "remote.origin.pushurl", a]);
    let both = remote();
    assert!(plan().is_err());
    assert!(git.push_plan(&info, &single, false, false).is_err());
    assert!(git.push_plan(&info, &single, false, true).is_err());
    assert!(
        git.push(&info, Some("origin"), Some("main"), true, false)
            .is_err()
    );
    repo.run(&[
        "config",
        "--replace-all",
        "remote.origin.pushurl",
        "../other.git",
        "b.git",
    ]);
    assert!(git.verify_remote(&info, &both).is_err());
    unchanged();

    // An effective destination can change without any remote.* key changing.
    repo.run(&["config", "--unset-all", "remote.origin.pushurl"]);
    let first = plan().unwrap();
    repo.run(&["config", "url.../b.git.pushInsteadOf", a]);
    assert!(git.push_plan(&info, &first, false, true).is_err());
    unchanged();
    let second = plan().unwrap();
    git.push_plan(&info, &second, false, true).unwrap();
    assert_eq!(repo.run(&["-C", b, "rev-parse", "published"]), head);
    assert!(
        repo.run(&["-C", a, "for-each-ref", "refs/heads"])
            .is_empty()
    );
}

#[test]
fn reviewed_branch_push_never_publishes_unreviewed_tags() {
    let repo = TestRepo::new();
    repo.write("a", "initial");
    repo.commit("base");
    repo.run(&["tag", "-a", "draft", "-m", "unpublished"]);
    repo.run(&["tag", "light"]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let head = repo.run(&["rev-parse", "HEAD"]);
    for (name, before, after, force) in [
        ("ordinary", "false", "false", false),
        ("enabled", "true", "true", false),
        ("changed", "false", "true", true),
    ] {
        let path = repo._dir.path().join(name);
        let path = path.to_str().unwrap();
        repo.run(&["init", "--bare", path]);
        repo.run(&["remote", "add", name, path]);
        repo.run(&["config", "push.followTags", before]);
        let remote = git
            .remotes(&info)
            .unwrap()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap();
        let plan = git
            .prepare_push(&info, &remote, "main", &head, "review/topic")
            .unwrap();
        repo.run(&["config", "push.followTags", after]);
        git.push_plan(&info, &plan, true, force).unwrap();
        assert_eq!(
            repo.run(&[
                "-C",
                path,
                "for-each-ref",
                "--format=%(objectname) %(refname)"
            ]),
            format!("{head} refs/heads/review/topic")
        );
        assert_eq!(
            repo.run(&["rev-parse", "--abbrev-ref", "@{u}"]),
            format!("{name}/review/topic")
        );
        assert_eq!(repo.run(&["config", "push.followTags"]), after);
    }
}

#[test]
fn reviewed_push_respects_destination_upstream_and_original_lease() {
    let repo = TestRepo::new();
    repo.write("a", "initial");
    repo.commit("base");
    for name in ["origin", "mirror"] {
        let path = repo._dir.path().join(name);
        repo.run(&["init", "--bare", path.to_str().unwrap()]);
        repo.run(&["remote", "add", name, path.to_str().unwrap()]);
    }
    repo.run(&["push", "-u", "origin", "main:published"]);
    repo.write("a", "next");
    repo.commit("next");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let remotes = git.remotes(&info).unwrap();
    let remote = |name: &str| remotes.iter().find(|r| r.name == name).unwrap();
    let head = repo.run(&["rev-parse", "HEAD"]);
    let plan =
        |name: &str, branch: &str| git.prepare_push(&info, remote(name), "main", &head, branch);
    for bad in ["", "HEAD", "-x", "foo:bar", "source*", "../x"] {
        assert!(plan("origin", bad).is_err());
    }
    let preview = plan("origin", "published").unwrap();
    assert_eq!(preview.outgoing, 1);
    git.push_plan(&info, &preview, false, false).unwrap();
    let mirror = plan("mirror", "review/topic").unwrap();
    git.push_plan(&info, &mirror, false, false).unwrap();
    assert_eq!(
        repo.run(&["rev-parse", "--abbrev-ref", "@{u}"]),
        "origin/published"
    );
    assert!(
        repo.run(&["ls-remote", "origin", "refs/heads/main"])
            .is_empty()
    );
    assert_eq!(repo.run(&["rev-parse", "mirror/review/topic"]), head);
    let stale = plan("origin", "published").unwrap();
    // Another client changes the destination and even a local fetch must not renew the lease.
    repo.run(&["push", "--force", "origin", "HEAD~1:refs/heads/published"]);
    repo.run(&["fetch", "origin"]);
    assert!(git.push_plan(&info, &stale, false, true).is_err());
    assert_eq!(
        repo.run(&["rev-parse", "origin/published"]),
        repo.run(&["rev-parse", "HEAD~1"])
    );
    let fresh = plan("origin", "published").unwrap();
    git.push_plan(&info, &fresh, false, true).unwrap();
    repo.run(&["checkout", "-b", "another"]);
    assert!(git.push_plan(&info, &mirror, true, false).is_err());
}

#[test]
fn explicit_pull_handles_missing_source_without_falling_back_and_reports_conflict() {
    let repo = TestRepo::new();
    repo.write("note", "base\n");
    repo.commit("base");
    let path = repo._dir.path().join("upstream");
    repo.run(&["clone", "-q", ".", path.to_str().unwrap()]);
    repo.run(&["remote", "add", "origin", path.to_str().unwrap()]);
    repo.run(&["-C", path.to_str().unwrap(), "checkout", "-b", "topic"]);
    std::fs::write(path.join("note"), "incoming\n").unwrap();
    repo.run(&["-C", path.to_str().unwrap(), "commit", "-am", "incoming"]);
    repo.run(&["fetch", "origin"]);
    repo.run(&["-C", path.to_str().unwrap(), "branch", "-D", "main"]);
    repo.write("note", "local\n");
    repo.commit("local");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let head = repo.run(&["rev-parse", "HEAD"]);
    assert!(
        git.pull_branch(&info, Some(("origin", "main")), false, true)
            .is_err()
    );
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), head);
    assert!(
        git.pull_branch(&info, Some(("origin", "topic")), false, true)
            .is_err()
    );
    assert_eq!(git.operation(&info).unwrap(), RepoOperation::Merge);
    git.abort_operation(&info, RepoOperation::Merge).unwrap();
    assert_eq!(repo.run(&["rev-parse", "HEAD"]), head);
}

#[test]
fn auto_fetch_skips_disabled_remote_and_retries_after_failure() {
    let repo = TestRepo::new();
    let other = TestRepo::new();
    other.write("note", "initial");
    other.commit("root");
    for name in ["off", "on"] {
        repo.run(&["remote", "add", name, other.root.to_str().unwrap()]);
    }
    let g = repo.git();
    let info = g.open(&repo.root).unwrap();
    g.remote_update(&info, "off", None, None, true).unwrap();
    g.remote_set_url(&info, "on", "/nonexistent/gitrill-test")
        .unwrap();
    assert!(g.auto_fetch(&info).is_err());
    g.remote_set_url(&info, "on", other.root.to_str().unwrap())
        .unwrap();
    g.auto_fetch(&info).unwrap();
    assert_eq!(repo.run(&["show", "on/main:note"]), "initial");
    assert!(
        !repo
            .try_run(&["rev-parse", "--verify", "off/main"])
            .status
            .success()
    );
}
