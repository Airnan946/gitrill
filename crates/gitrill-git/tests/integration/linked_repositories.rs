use super::*;

#[test]
fn queries_worktrees_and_submodules() {
    let repo = TestRepo::new();
    repo.write("a.txt", "one\n");
    repo.commit("Initial commit");

    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let main_worktrees = git.worktrees(&info).unwrap();
    assert_eq!(main_worktrees.len(), 1);
    assert_eq!(
        std::fs::canonicalize(&main_worktrees[0].path).unwrap(),
        std::fs::canonicalize(&repo.root).unwrap()
    );
    assert_eq!(main_worktrees[0].branch_name(), Some("main"));

    let worktree_dir = tempfile::tempdir().unwrap();
    let linked = worktree_dir.path().join("linked");
    repo.run(&["worktree", "add", "-b", "topic", linked.to_str().unwrap()]);
    let worktrees = git.worktrees(&info).unwrap();
    assert_eq!(worktrees.len(), 2);
    let linked_entry = worktrees
        .iter()
        .find(|worktree| worktree.branch.as_deref() == Some("refs/heads/topic"))
        .unwrap();
    assert_eq!(
        std::fs::canonicalize(&linked_entry.path).unwrap(),
        std::fs::canonicalize(&linked).unwrap()
    );
    assert!(!linked_entry.is_bare);

    // A local submodule committed under `libs/sub`.
    let sub_dir = tempfile::tempdir().unwrap();
    let sub_root = sub_dir.path().join("sub");
    std::fs::create_dir_all(&sub_root).unwrap();
    let sub_git = TestRepo {
        _dir: tempfile::tempdir().unwrap(),
        root: sub_root,
        gitconfig: repo.gitconfig.clone(),
    };
    sub_git.run(&["init"]);
    sub_git.run(&["symbolic-ref", "HEAD", "refs/heads/main"]);
    sub_git.write("sub.txt", "sub\n");
    sub_git.commit("Sub initial");
    let sub_url = sub_git.root.to_str().unwrap();
    repo.run(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        sub_url,
        "libs/sub",
    ]);
    repo.run(&[
        "config",
        "-f",
        ".gitmodules",
        "submodule.libs/sub.branch",
        "main",
    ]);
    repo.commit("Add submodule");
    let info = git.open(&repo.root).unwrap();
    let submodules = git.submodules(&info).unwrap();
    assert_eq!(submodules.len(), 1);
    assert_eq!(submodules[0].path, "libs/sub");
    assert_eq!(submodules[0].sha, sub_git.run(&["rev-parse", "HEAD"]));
    assert_eq!(submodules[0].url, sub_url);
    assert_eq!(submodules[0].branch.as_deref(), Some("main"));
    assert_eq!(submodules[0].status, gitrill_model::SubmoduleStatus::Normal);

    // A working-tree change inside the submodule marks it Modified.
    std::fs::write(repo.root.join("libs/sub/sub.txt"), "dirty\n").unwrap();
    let submodules = git.submodules(&info).unwrap();
    assert_eq!(
        submodules[0].status,
        gitrill_model::SubmoduleStatus::Modified
    );
}

#[test]
fn adds_locks_unlocks_and_removes_worktree() {
    let repo = TestRepo::new();
    repo.write("a.txt", "1\n");
    repo.commit("Base");
    let holder = tempfile::tempdir().unwrap();
    let worktree_path = holder.path().join("linked");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();

    git.worktree_add(&info, &worktree_path, Some("linked-branch"), true)
        .unwrap();
    assert!(worktree_path.join("a.txt").exists());
    let entry = git
        .worktrees(&info)
        .unwrap()
        .into_iter()
        .find(|entry| entry.path.ends_with("linked"))
        .unwrap();
    assert_eq!(entry.branch_name(), Some("linked-branch"));
    assert!(!entry.is_locked);

    git.worktree_lock(&info, &worktree_path, Some("busy"))
        .unwrap();
    let entry = git
        .worktrees(&info)
        .unwrap()
        .into_iter()
        .find(|entry| entry.path.ends_with("linked"))
        .unwrap();
    assert!(entry.is_locked);
    git.worktree_unlock(&info, &worktree_path).unwrap();
    let entry = git
        .worktrees(&info)
        .unwrap()
        .into_iter()
        .find(|entry| entry.path.ends_with("linked"))
        .unwrap();
    assert!(!entry.is_locked);

    git.worktree_remove(&info, &worktree_path, false).unwrap();
    assert!(!worktree_path.exists());
    git.worktree_prune(&info).unwrap();
    assert!(
        git.worktrees(&info)
            .unwrap()
            .iter()
            .all(|entry| !entry.path.ends_with("linked"))
    );
    assert!(
        git.worktree_add(&info, std::path::Path::new(""), None, false)
            .is_err()
    );
}

#[test]
fn submodule_deinit_keeps_local_data_and_active_operations() {
    let child = TestRepo::new();
    child.write("tracked", "base\n");
    child.write(".gitignore", "ignored\n");
    child.commit("Child");
    let parent = TestRepo::new();
    parent.run(&[
        "config",
        "--file",
        parent.gitconfig.to_str().unwrap(),
        "protocol.file.allow",
        "always",
    ]);
    let git = parent.git();
    let info = git.open(&parent.root).unwrap();
    let path = "libs/child";
    git.submodule_add(&info, child.root.to_str().unwrap(), Some(path), None)
        .unwrap();
    parent.commit("Parent");
    let root = parent.root.join(path);
    let sub = git.open(&root).unwrap();
    let head = parent.run(&["-C", path, "rev-parse", "HEAD"]);
    let reject = |file: &str, expected: &str| {
        assert!(git.submodule_deinit(&info, Some(path)).is_err());
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), expected);
        assert_eq!(parent.run(&["-C", path, "rev-parse", "HEAD"]), head);
    };
    // The parent can be configured to ignore changes inside the module.
    parent.run(&["config", "submodule.libs/child.ignore", "all"]);
    parent.run(&["-C", path, "update-index", "--assume-unchanged", "tracked"]);
    parent.write("libs/child/tracked", "edited\n");
    reject("tracked", "edited\n");
    parent.run(&[
        "-C",
        path,
        "update-index",
        "--no-assume-unchanged",
        "tracked",
    ]);
    reject("tracked", "edited\n");
    parent.run(&["-C", path, "add", "tracked"]);
    reject("tracked", "edited\n");
    assert_eq!(parent.run(&["-C", path, "show", ":tracked"]), "edited");
    parent.run(&["-C", path, "restore", "--staged", "--worktree", "tracked"]);
    for file in ["local", "ignored"] {
        parent.write(&format!("{path}/{file}"), "keep\n");
        reject(file, "keep\n");
        assert!(git.submodule_deinit(&info, None).is_err());
        std::fs::remove_file(root.join(file)).unwrap();
    }
    let marker = sub.git_dir.join("MERGE_HEAD");
    std::fs::write(&marker, format!("{head}\n")).unwrap();
    reject("tracked", "base\n");
    std::fs::remove_file(marker).unwrap();
    git.submodule_deinit(&info, Some(path)).unwrap();
    parent.write("libs/child/local", "new\n");
    assert!(git.submodule_deinit(&info, Some(path)).is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("local")).unwrap(),
        "new\n"
    );
}

#[test]
fn submodule_actions_are_limited_to_one_exact_gitlink() {
    let leaf = TestRepo::new();
    leaf.write("leaf", "leaf\n");
    leaf.commit("Leaf");
    let child = TestRepo::new();
    child.write("tracked", "child\n");
    child.run(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        leaf.root.to_str().unwrap(),
        "nested",
    ]);
    child.commit("Child");
    let parent = TestRepo::new();
    parent.run(&[
        "config",
        "--file",
        parent.gitconfig.to_str().unwrap(),
        "protocol.file.allow",
        "always",
    ]);
    let git = parent.git();
    let info = git.open(&parent.root).unwrap();
    let selected = "libs/module[1]";
    let sibling = "libs/module1";
    for path in [selected, sibling] {
        git.submodule_add(&info, child.root.to_str().unwrap(), Some(path), None)
            .unwrap();
    }
    parent.commit("Parent");
    // Both checkouts exist. Expanding [1] in the Windows submodule wrapper
    // would deinitialize the sibling instead of the reviewed gitlink.
    git.submodule_deinit(&info, Some(selected)).unwrap();
    assert!(!parent.root.join(selected).join("tracked").exists());
    assert!(parent.root.join(sibling).join("tracked").exists());
    git.submodule_deinit(&info, None).unwrap();
    for invalid in ["", "libs", "libs/module?", "."] {
        assert!(git.submodule_init_path(&info, invalid).is_err());
        assert!(git.submodule_update_path(&info, invalid, false).is_err());
        assert!(git.submodule_deinit(&info, Some(invalid)).is_err());
    }
    git.submodule_init_path(&info, selected).unwrap();
    let registered = parent.run(&[
        "config",
        "--local",
        "--name-only",
        "--get-regexp",
        "^submodule.*url$",
    ]);
    assert_eq!(registered, "submodule.libs/module[1].url");
    git.submodule_update_path(&info, selected, false).unwrap();
    let root = parent.root.join(selected);
    assert!(root.join("tracked").exists());
    assert!(!root.join("nested/leaf").exists());
    assert!(!parent.root.join(sibling).join("tracked").exists());
    git.submodule_update_path(&info, selected, true).unwrap();
    assert!(root.join("nested/leaf").exists());
    assert!(!parent.root.join(sibling).join("tracked").exists());
    let nested = git.open(&root.join("nested")).unwrap();
    std::fs::write(nested.git_dir.join("BISECT_START"), "main\n").unwrap();
    assert!(git.submodule_deinit(&info, Some(selected)).is_err());
    assert!(root.join("nested/leaf").exists());
}

#[test]
fn adds_updates_inits_and_deinits_submodules() {
    let child = TestRepo::new();
    child.write("lib.txt", "child\n");
    child.commit("Child initial");
    let parent = TestRepo::new();
    parent.write("root.txt", "root\n");
    parent.commit("Parent initial");
    parent.run(&[
        "config",
        "--file",
        parent.gitconfig.to_str().unwrap(),
        "protocol.file.allow",
        "always",
    ]);

    let git = parent.git();
    let info = git.open(&parent.root).unwrap();
    git.submodule_add(
        &info,
        child.root.to_str().unwrap(),
        Some("libs/child"),
        None,
    )
    .unwrap();
    parent.commit("Add submodule");
    let submodules = git.submodules(&info).unwrap();
    assert_eq!(submodules.len(), 1);
    assert_eq!(submodules[0].path, "libs/child");
    assert_eq!(submodules[0].status, gitrill_model::SubmoduleStatus::Normal);
    assert!(!submodules[0].url.is_empty());

    git.submodule_deinit(&info, Some("libs/child")).unwrap();
    let submodules = git.submodules(&info).unwrap();
    assert_eq!(
        submodules[0].status,
        gitrill_model::SubmoduleStatus::NotInited
    );

    git.submodule_init(&info).unwrap();
    git.submodule_update(&info, false, false).unwrap();
    let submodules = git.submodules(&info).unwrap();
    assert_eq!(submodules[0].status, gitrill_model::SubmoduleStatus::Normal);
    git.submodule_sync(&info, Some("libs/child"), false)
        .unwrap();
    git.submodule_sync(&info, None, true).unwrap();

    git.submodule_deinit(&info, None).unwrap();
    git.submodule_update(&info, true, true).unwrap();
    let submodules = git.submodules(&info).unwrap();
    assert_eq!(submodules[0].status, gitrill_model::SubmoduleStatus::Normal);

    assert!(git.submodule_add(&info, " ", None, None).is_err());
}
