use super::*;

#[test]
fn runs_bisect_session() {
    let repo = TestRepo::new();
    for index in 0..5 {
        repo.write("file.txt", &format!("{index}\n"));
        repo.commit(&format!("Commit {index}"));
    }
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let output = git
        .bisect_start(&info, Some("HEAD"), Some("HEAD~4"))
        .unwrap();
    assert!(output.contains("Bisecting"), "unexpected output: {output}");
    let status = git.bisect_status(&info).unwrap();
    assert!(status.active);
    assert!(status.current.is_some());
    assert!(!status.log.is_empty());
    git.bisect_good(&info, None).unwrap();
    let finished = git.bisect_bad(&info, None).unwrap();
    assert!(finished.contains("first bad commit") || finished.contains("Commit 3"));
    git.bisect_reset(&info).unwrap();
    assert!(!git.bisect_status(&info).unwrap().active);
}

#[test]
fn runs_gitflow_feature_and_release_workflow() {
    let repo = TestRepo::new();
    repo.write("base.txt", "base\n");
    repo.commit("Base");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.gitflow_init(&info).unwrap();
    assert_eq!(
        repo.run(&["config", "--get", "gitflow.branch.master"]),
        "main"
    );
    assert_eq!(
        repo.run(&["config", "--get", "gitflow.branch.develop"]),
        "develop"
    );
    assert!(
        repo.run(&["branch", "--list", "develop"])
            .contains("develop")
    );

    git.gitflow_start(&info, gitrill_git::GitFlowKind::Feature, "auth")
        .unwrap();
    assert_eq!(
        repo.run(&["symbolic-ref", "--short", "HEAD"]),
        "feature/auth"
    );
    repo.write("auth.txt", "auth\n");
    repo.commit("Add auth");
    git.gitflow_finish(&info, gitrill_git::GitFlowKind::Feature, "auth", None)
        .unwrap();
    assert_eq!(repo.run(&["symbolic-ref", "--short", "HEAD"]), "develop");
    assert!(repo.root.join("auth.txt").exists());
    assert!(
        repo.run(&["branch", "--list", "feature/auth"])
            .trim()
            .is_empty()
    );

    git.gitflow_start(&info, gitrill_git::GitFlowKind::Release, "1.0")
        .unwrap();
    assert_eq!(
        repo.run(&["symbolic-ref", "--short", "HEAD"]),
        "release/1.0"
    );
    repo.write("release.txt", "release\n");
    repo.commit("Release 1.0");
    git.gitflow_finish(
        &info,
        gitrill_git::GitFlowKind::Release,
        "1.0",
        Some("v1.0"),
    )
    .unwrap();
    assert_eq!(repo.run(&["symbolic-ref", "--short", "HEAD"]), "develop");
    assert!(repo.root.join("release.txt").exists());
    assert_eq!(
        repo.run(&["rev-parse", "v1.0"]),
        repo.run(&["rev-parse", "main"])
    );
    assert!(
        git.gitflow_start(&info, gitrill_git::GitFlowKind::Feature, " ")
            .is_err()
    );
    assert!(
        git.gitflow_finish(&info, gitrill_git::GitFlowKind::Feature, "missing", None)
            .is_err()
    );
}

#[test]
fn tracks_and_untracks_lfs_patterns() {
    let repo = TestRepo::new();
    repo.write("file.txt", "base\n");
    repo.commit("Base");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    assert!(git.lfs_patterns(&info).unwrap().is_empty());
    git.lfs_track(&info, "*.bin").unwrap();
    git.lfs_track(&info, "*.bin").unwrap();
    git.lfs_track(&info, "assets/**").unwrap();
    assert_eq!(
        git.lfs_patterns(&info).unwrap(),
        vec!["*.bin".to_owned(), "assets/**".to_owned()]
    );
    let attributes = std::fs::read_to_string(repo.root.join(".gitattributes")).unwrap();
    assert_eq!(attributes.matches("*.bin filter=lfs").count(), 1);
    git.lfs_untrack(&info, "*.bin").unwrap();
    assert_eq!(
        git.lfs_patterns(&info).unwrap(),
        vec!["assets/**".to_owned()]
    );
    assert!(git.lfs_track(&info, " ").is_err());
    assert!(git.lfs_track(&info, "bad\npattern").is_err());
}

#[test]
fn creates_archives_and_format_patches() {
    let repo = TestRepo::new();
    repo.write("file.txt", "content\n");
    repo.commit("Base archive");
    let out_dir = tempfile::tempdir().unwrap();
    let zip = out_dir.path().join("out.zip");
    let tar = out_dir.path().join("out.tar.gz");
    let patch = out_dir.path().join("out.patch");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.archive(&info, "HEAD", &zip, gitrill_git::ArchiveFormat::Zip)
        .unwrap();
    assert!(std::fs::read(&zip).unwrap().starts_with(b"PK"));
    git.archive(&info, "HEAD", &tar, gitrill_git::ArchiveFormat::TarGz)
        .unwrap();
    assert!(!std::fs::read(&tar).unwrap().is_empty());
    git.format_patch(&info, "HEAD", &patch).unwrap();
    let text = std::fs::read_to_string(&patch).unwrap();
    assert!(text.contains("Subject: [PATCH] Base archive"));
    assert!(
        git.archive(&info, " ", &zip, gitrill_git::ArchiveFormat::Zip)
            .is_err()
    );
    assert!(git.format_patch(&info, " ", &patch).is_err());
    assert!(
        git.archive(
            &info,
            "HEAD",
            Path::new(""),
            gitrill_git::ArchiveFormat::Zip
        )
        .is_err()
    );
}

#[test]
fn applies_mailbox_and_plain_patches() {
    let repo = TestRepo::new();
    repo.write("file.txt", "base\n");
    repo.commit("Base");
    repo.write("file.txt", "feature\n");
    repo.commit("Feature");
    let patch_dir = tempfile::tempdir().unwrap();
    let mailbox = patch_dir.path().join("feature.patch");
    let output = Command::new("git")
        .current_dir(&repo.root)
        .args(["format-patch", "-1", "--stdout"])
        .output()
        .unwrap();
    assert!(output.status.success());
    std::fs::write(&mailbox, &output.stdout).unwrap();
    let diff = repo.try_run(&["diff", "HEAD~1", "HEAD"]);
    assert!(diff.status.success());
    let plain = patch_dir.path().join("feature.diff");
    std::fs::write(&plain, &diff.stdout).unwrap();
    repo.run(&["reset", "--hard", "HEAD~1"]);

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.apply_patch(&info, &plain).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("file.txt")).unwrap(),
        "feature\n"
    );
    repo.run(&["checkout", "--", "file.txt"]);

    git.am(&info, &[PathBuf::from(&mailbox)], false).unwrap();
    assert_eq!(
        std::fs::read_to_string(repo.root.join("file.txt")).unwrap(),
        "feature\n"
    );
    assert_eq!(repo.run(&["log", "-1", "--format=%s"]), "Feature");
    assert!(git.am(&info, &[], false).is_err());
    assert!(git.apply_patch(&info, Path::new("")).is_err());
}

#[test]
fn failed_flow_and_bisect_leave_the_original_branch_available() {
    let repo = TestRepo::new();
    repo.write("base", "first");
    repo.commit("first");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    assert!(
        git.bisect_start(&info, Some("HEAD"), Some("missing"))
            .is_err()
    );
    assert!(!git.bisect_status(&info).unwrap().active);
    git.gitflow_init(&info).unwrap();
    git.gitflow_start(&info, gitrill_git::GitFlowKind::Release, "one")
        .unwrap();
    repo.run(&["tag", "taken"]);
    let before = repo.run(&["rev-parse", "main"]);
    repo.write("base", "second");
    repo.commit("second");
    assert!(
        git.gitflow_finish(
            &info,
            gitrill_git::GitFlowKind::Release,
            "one",
            Some("taken")
        )
        .is_err()
    );
    assert_eq!(repo.run(&["rev-parse", "main"]), before);
    assert_eq!(repo.run(&["branch", "--show-current"]), "release/one");
    git.gitflow_finish(&info, gitrill_git::GitFlowKind::Release, "one", Some("one"))
        .unwrap();
}
