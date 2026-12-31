use super::*;

#[test]
fn diagnostics_hide_remote_arguments_and_clone_stderr() {
    const MARKER: &str = "TEST_SENTINEL";
    let repo = TestRepo::new();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    git.remote_add(&info, "origin", "../existing").unwrap();
    let url = format!("https://user:{MARKER}@example.invalid/repo.git");
    let duplicate = git.remote_add(&info, "origin", &url).unwrap_err();
    let destination = repo._dir.path().join("destination");
    let missing = repo._dir.path().join(MARKER);
    let clone = git
        .create_repository(&destination, missing.to_str(), "", CancelToken::new())
        .unwrap_err();
    for (error, operation) in [(duplicate, "remote"), (clone, "clone")] {
        assert!(!format!("{error:?} {error}").contains(MARKER));
        assert!(error.to_string().contains(operation));
    }
    assert!(!destination.exists());
    assert_eq!(git.remotes(&info).unwrap()[0].url, "../existing");
}

#[test]
fn opens_empty_repository() {
    let repo = TestRepo::new();
    let git = git();
    let info = git.open(&repo.root).unwrap();
    assert_eq!(info.root, std::fs::canonicalize(&repo.root).unwrap());
    assert!(!info.bare);
    assert_eq!(git.current_branch(&info).unwrap().as_deref(), Some("main"));
    assert!(git.status(&info).unwrap().is_empty());
    assert!(git.log(&info, 100).unwrap().is_empty());
}

#[test]
fn opens_bare_repository() {
    let dir = tempfile::tempdir().unwrap();
    let bare = dir.path().join("bare.git");
    let output = Command::new("git")
        .args(["init", "--bare"])
        .arg(&bare)
        .output()
        .unwrap();
    assert!(output.status.success());

    let git = git();
    let info = git.open(&bare).unwrap();
    assert!(info.bare);
    assert_eq!(info.root, info.git_dir);
    assert!(git.status(&info).unwrap().is_empty());
    assert!(git.log(&info, 10).unwrap().is_empty());
}

#[test]
fn non_repository_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let git = git();
    let error = git.open(dir.path()).unwrap_err();
    assert!(
        matches!(error, gitrill_git::GitError::NotRepository(_)),
        "{error:?}"
    );
}

#[test]
fn safe_directory_config_roundtrip() {
    let repo = TestRepo::new();
    let git = repo.git();
    assert!(git.safe_directories().unwrap().is_empty());
    git.add_safe_directory(&repo.root, None).unwrap();
    let dirs = git.safe_directories().unwrap();
    assert_eq!(dirs.len(), 1);
    assert_eq!(
        dirs[0],
        gitrill_git::normalize_safe_directory(&repo.root.canonicalize().unwrap())
    );

    let other = repo
        .root
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
        .join("my repo");
    let hint = format!(
        "fatal: detected dubious ownership\nTo add an exception:\n\tgit config --global --add safe.directory '{}'",
        other.display()
    );
    git.add_safe_directory(std::path::Path::new("/ignored"), Some(&hint))
        .unwrap();
    let dirs = git.safe_directories().unwrap();
    assert!(
        dirs.iter()
            .any(|value| value == &gitrill_git::normalize_safe_directory(&other)),
        "{dirs:?}"
    );
}

#[test]
fn byte_prefix_drains_real_git_output_and_preserves_binary_content() {
    let repo = TestRepo::new();
    let blob: Vec<_> = (0..=u8::MAX).cycle().take(2 * 1024 * 1024).collect();
    std::fs::write(repo.root.join("blob.bin"), &blob).unwrap();
    repo.write("empty", "");
    repo.commit("data");
    let git = repo.git();
    let read = |object: &str| git.command(&repo.root).args(["cat-file", "blob", object]);
    for (limit, cancel) in [(0, None), (17, Some(CancelToken::new())), (65_537, None)] {
        let output = read("HEAD:blob.bin")
            .cancel_token(cancel)
            .run_bytes_prefix(limit)
            .unwrap()
            .into_success()
            .unwrap();
        assert!(output == blob[..limit]);
        assert!(output.capacity() <= 2 * limit + 16 * 1024);
    }
    let complete = read("HEAD:blob.bin")
        .run_bytes()
        .unwrap()
        .into_success()
        .unwrap();
    assert!(complete == blob);
    let empty = read("HEAD:empty")
        .run_bytes_prefix(1_000_000)
        .unwrap()
        .into_success()
        .unwrap();
    assert!(empty.is_empty() && empty.capacity() <= 16 * 1024);
    for limit in [blob.len(), blob.len() + 1] {
        let output = read("HEAD:blob.bin")
            .run_bytes_prefix(limit)
            .unwrap()
            .into_success()
            .unwrap();
        assert!(output == blob);
    }
    let missing = read("HEAD:missing").run_bytes_prefix(0).unwrap();
    assert!(missing.into_success().is_err());
}

#[test]
fn cancellation_before_spawn_prevents_text_and_binary_commands() {
    let repo = TestRepo::new();
    let token = CancelToken::new();
    token.cancel();
    let git = repo.git().with_cancel(token);
    for target in ["text", "bytes", "prefix"] {
        let command = git.command(&repo.root).args(["init", "--", target]);
        let result = match target {
            "text" => command.run().map(|_| ()),
            "bytes" => command.run_bytes().map(|_| ()),
            _ => command.run_bytes_prefix(16).map(|_| ()),
        };
        assert!(matches!(result, Err(gitrill_git::GitError::Cancelled)));
        assert!(!repo.root.join(target).exists());
    }
}

#[test]
fn applies_default_credential_helper_and_ssh_key() {
    let repo = TestRepo::new();
    let git = repo
        .git()
        .with_credential_helper(Some("store".to_owned()))
        .with_ssh_key(Some(PathBuf::from("/tmp/id_ed25519")));
    let info = git.open(&repo.root).unwrap();
    let helper = git
        .command(&info.root)
        .args(["config", "--get", "credential.helper"])
        .run()
        .unwrap();
    assert_eq!(helper.stdout.trim(), "store");
    let ssh = git
        .command(&info.root)
        .args(["-c", "alias.showssh=!echo \"$GIT_SSH_COMMAND\"", "showssh"])
        .run()
        .unwrap();
    let quoted = if cfg!(windows) {
        r#"ssh -i "/tmp/id_ed25519""#
    } else {
        "ssh -i '/tmp/id_ed25519'"
    };
    assert!(ssh.stdout.contains(quoted));
}

fn _assert_send_sync<T: Send + Sync>() {}

#[test]
fn git_handle_is_shareable() {
    _assert_send_sync::<Git>();
    let _ = Path::new(".");
}

#[test]
fn init_and_clone_accept_canonical_parent_and_local_source() {
    let repo = TestRepo::new();
    repo.write("tracked", "preserved\n");
    repo.commit("Initial");
    let git = repo.git();
    let parent = repo._dir.path().canonicalize().unwrap();
    let empty = parent.join("new repo");
    git.create_repository(&empty, None, "main", CancelToken::new())
        .unwrap();
    assert!(empty.join(".git").is_dir());
    let clone = parent.join("local clone");
    let source = repo.root.canonicalize().unwrap();
    git.create_repository(
        &clone,
        Some(source.to_str().unwrap()),
        "",
        CancelToken::new(),
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(clone.join("tracked")).unwrap(),
        "preserved\n"
    );
}

#[test]
fn clone_progress_cancellation_and_retry_preserve_user_files() {
    let repo = TestRepo::new();
    repo.write("base", "hello");
    repo.commit("test");
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("copy");
    std::fs::create_dir(&target).unwrap();
    let sentinel = target.join("mine");
    std::fs::write(&sentinel, "keep").unwrap();
    let git = repo.git();
    let url = format!("file://{}", repo.root.display());
    assert!(
        git.create_repository(&target, Some(&url), "", CancelToken::new())
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&sentinel).unwrap(), "keep");
    std::fs::remove_file(sentinel).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let stalled = format!("git://{}/slow", listener.local_addr().unwrap());
    let token = CancelToken::new();
    std::thread::scope(|s| {
        let worker = s.spawn(|| git.create_repository(&target, Some(&stalled), "", token.clone()));
        let connection = (0..300).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            listener.accept().ok()
        });
        token.cancel();
        assert!(worker.join().unwrap().is_err());
        assert!(connection.is_some());
    });
    assert!(target.is_dir() && target.read_dir().unwrap().next().is_none());
    assert_eq!(tmp.path().read_dir().unwrap().count(), 1);
    assert!(
        git.create_repository(&target, Some(&url), "missing", CancelToken::new())
            .is_err()
    );
    assert_eq!(tmp.path().read_dir().unwrap().count(), 1);
    let monitor = gitrill_git::CloneMonitor::default();
    git.create_monitored(
        &target,
        Some(&url),
        "main",
        CancelToken::new(),
        monitor.clone(),
    )
    .unwrap();
    assert_eq!(monitor.latest().unwrap().percent, Some(100));
    assert_eq!(
        std::fs::read_to_string(target.join("base")).unwrap(),
        "hello"
    );
}

#[test]
fn trust_entries_keep_the_exact_path_in_the_selected_config() {
    let a = TestRepo::new();
    let b = TestRepo::new();
    let name = if cfg!(windows) {
        "repo with spaces"
    } else {
        "repo\nwith spaces "
    };
    let path = a.root.join(name);
    std::fs::create_dir(&path).unwrap();
    let path = path.canonicalize().unwrap();
    let git = a.git();
    git.add_safe_directory(&path, None).unwrap();
    assert!(b.git().safe_directories().unwrap().is_empty());
    assert!(std::fs::metadata(&a.gitconfig).unwrap().len() > 0);
    let expected = if cfg!(windows) {
        gitrill_git::normalize_safe_directory(&path)
    } else {
        path.to_str().unwrap().to_owned()
    };
    assert_eq!(git.safe_directories().unwrap(), vec![expected]);
    std::fs::write(&a.gitconfig, "[invalid\n").unwrap();
    assert!(git.safe_directories().is_err());
}
