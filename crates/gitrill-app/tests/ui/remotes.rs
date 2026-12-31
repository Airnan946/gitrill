use super::*;

#[test]
fn remote_context_menu_pushes_and_fetches() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "a\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Initial commit"]);
    let bare = dir.path().join("remote.git");
    run_git(dir.path(), &["init", "--bare", bare.to_str().unwrap()]);
    run_git(&repo, &["remote", "add", "origin", bare.to_str().unwrap()]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Initial commit").is_some()
        }),
        "repository should load"
    );
    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("Remotes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Remotes").is_some()
        }),
        "Remotes action should be listed"
    );
    harness.click(Role::Button, "Go to: Remotes");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Button).iter().any(|button| {
                button
                    .name()
                    .is_some_and(|name| name.starts_with("origin ("))
            })
        }),
        "remotes should be listed"
    );
    let remote_center = harness
        .all(Role::Button)
        .into_iter()
        .find(|button| {
            button
                .name()
                .is_some_and(|name| name.starts_with("origin ("))
        })
        .unwrap()
        .center();
    harness.secondary_click_at(remote_center);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Push").is_some()
        }),
        "remote context menu should offer push"
    );
    harness.click(Role::MenuItem, "Push (Force with Lease)");
    assert!(harness.find(Role::Dialog, "Push Options").is_some());
    assert!(
        harness
            .find(Role::Button, "Push (Force with Lease)")
            .is_some()
    );
    assert!(wait_until(&mut harness, |h| has_alert(
        h,
        "if the remote branch exists"
    )));
    harness.key(cpui::Key::Escape);
    assert!(
        git_stdout(&repo, &["ls-remote", "origin", "refs/heads/main"])
            .trim()
            .is_empty()
    );
    harness.secondary_click_at(remote_center);
    harness.click(Role::MenuItem, "Push");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Dialog, "Push Options")
        .is_some()));
    harness.click(Role::Button, "Cancel");
    assert_eq!(
        git_stdout(&repo, &["ls-remote", "origin", "refs/heads/main"]).trim(),
        ""
    );
    harness.secondary_click_at(remote_center);
    harness.click(Role::MenuItem, "Push");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Label, "Counting outgoing commits…")
        .is_none()
        && h.find(Role::Dialog, "Push Options").is_some()));
    // Keep Git in flight until the progress window has been dismissed.
    let hook = repo.join(".git/hooks/pre-push");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\ni=0; while [ $i -lt 100 ]; do i=$((i+1)); test -f .git/continue-push && exit 0; sleep 0.1; done\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    harness.click(Role::Button, "Push");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Button, "Hide progress")
        .is_some()));
    harness.click(Role::Button, "Hide progress");
    harness.frame();
    assert!(harness.find(Role::Button, "Hide progress").is_none());
    assert!(harness.find(Role::Label, "Push").is_some());
    std::fs::write(repo.join(".git/continue-push"), "").unwrap();
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Push complete"))
        }),
        "push should report completion"
    );
    assert_eq!(
        git_stdout(&repo, &["rev-parse", "HEAD"]).trim(),
        git_stdout(&repo, &["ls-remote", "origin", "refs/heads/main"])
            .split_whitespace()
            .next()
            .unwrap()
    );

    let remote_center = harness
        .all(Role::Button)
        .into_iter()
        .find(|button| {
            button
                .name()
                .is_some_and(|name| name.starts_with("origin ("))
        })
        .unwrap()
        .center();
    harness.secondary_click_at(remote_center);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Fetch").is_some()
        }),
        "remote context menu should offer fetch"
    );
    harness.click(Role::MenuItem, "Fetch");
    assert!(wait_until(&mut harness, |h| h
        .find(Role::Dialog, "Fetch Options")
        .is_some()));
    harness.click(Role::Button, "Fetch");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Fetch complete"))
        }),
        "fetch should report completion"
    );
}

#[test]
fn remotes_can_be_added_renamed_and_removed() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("file.txt"), "a\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);

    let mut harness = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some() && h.find(Role::Button, "Base").is_some()
        }),
        "repository should load"
    );
    harness.shortcut(Shortcut::command('p'));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Command palette").is_some()
        }),
        "command palette should open"
    );
    harness.type_text("Remotes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Go to: Remotes").is_some()
        }),
        "Remotes action should be listed"
    );
    harness.click(Role::Button, "Go to: Remotes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Add Remote…").is_some()
        }),
        "remotes section should offer adding"
    );
    harness.click(Role::Button, "Add Remote…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Add Remote").is_some()
        }),
        "add remote dialog should open"
    );
    harness.click(Role::TextInput, "Name");
    harness.type_text("origin");
    harness.click(Role::TextInput, "URL");
    let url = "https://TEST_SENTINEL@example.com/a.git?token=TEST_SENTINEL";
    harness.type_text(url);
    harness.frame();
    harness.click(Role::Button, "Add");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "origin (https://example.com/a.git)")
                .is_some()
        }),
        "new remote should appear in the sidebar without credentials"
    );
    assert!(git_stdout(&repo, &["config", "--get", "remote.origin.url"]).trim() == url);

    let remote = harness
        .get(Role::Button, "origin (https://example.com/a.git)")
        .center();
    harness.secondary_click_at(remote);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Rename Remote…").is_some()
                && h.find(Role::MenuItem, "Change URL…").is_some()
                && h.find(Role::MenuItem, "Remove Remote").is_some()
                && h.find(Role::MenuItem, "Copy URL").is_some()
                && h.find(Role::MenuItem, "Fetch").is_some()
                && h.find(Role::MenuItem, "Pull").is_some()
                && h.find(Role::MenuItem, "Remote Settings…").is_some()
        }),
        "remote menu should show management actions"
    );
    harness.click(Role::MenuItem, "Fetch");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Fetch Options").is_some()
                && h.find(Role::Button, "Fetch").is_some()
        }),
        "fetch options dialog should show its controls"
    );
    harness.click(Role::Button, "Cancel");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Fetch Options").is_none()
        }),
        "cancel should close fetch options"
    );
    let remote = harness
        .get(Role::Button, "origin (https://example.com/a.git)")
        .center();
    harness.secondary_click_at(remote);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Pull").is_some()
        }),
        "remote menu should reopen for pull options"
    );
    harness.click(Role::MenuItem, "Pull");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Pull Options").is_some() && h.find(Role::Button, "Pull").is_some()
        }),
        "pull options dialog should show its controls"
    );
    harness.click(Role::Button, "Cancel");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Pull Options").is_none()
        }),
        "cancel should close pull options"
    );

    let remote = harness
        .get(Role::Button, "origin (https://example.com/a.git)")
        .center();
    harness.secondary_click_at(remote);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Remote Settings…").is_some()
        }),
        "remote menu should reopen for settings"
    );
    harness.click(Role::MenuItem, "Remote Settings…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Remote Settings").is_some()
        }),
        "remote settings dialog should open"
    );
    harness.click(Role::TextInput, "Push URL");
    harness.type_text("ssh://git@example.com/push.git");
    harness.click(Role::TextInput, "SSH Key");
    harness.type_text("/tmp/id_ed25519");
    harness.frame();
    harness.click(Role::Button, "Save");
    assert!(
        wait_until(&mut harness, |h| {
            h.all(Role::Label)
                .iter()
                .any(|label| label.name() == Some("Remote settings saved"))
        }),
        "remote settings save should complete"
    );
    assert_eq!(
        git_stdout(&repo, &["config", "--get", "remote.origin.pushurl"]).trim(),
        "ssh://git@example.com/push.git"
    );
    assert_eq!(
        git_stdout(&repo, &["config", "--get", "remote.origin.sshkey"]).trim(),
        "/tmp/id_ed25519"
    );

    let remote = harness
        .get(Role::Button, "origin (https://example.com/a.git)")
        .center();
    harness.secondary_click_at(remote);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Change URL…").is_some()
        }),
        "remote menu should reopen for URL edit"
    );
    harness.click(Role::MenuItem, "Change URL…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Change Remote URL").is_some()
        }),
        "change URL dialog should open"
    );
    harness.click(Role::Button, "Cancel");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Change Remote URL").is_none()
        }),
        "cancel should close change URL dialog"
    );

    let remote = harness
        .get(Role::Button, "origin (https://example.com/a.git)")
        .center();
    harness.secondary_click_at(remote);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Rename Remote…").is_some()
        }),
        "remote menu should reopen"
    );
    harness.click(Role::MenuItem, "Rename Remote…");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Rename Remote").is_some()
        }),
        "rename dialog should open"
    );
    harness.click(Role::TextInput, "New Name");
    harness.type_text("upstream");
    harness.frame();
    harness.click(Role::Button, "Rename");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "upstream (https://example.com/a.git)")
                .is_some()
        }),
        "remote should be renamed"
    );
    assert_eq!(git_stdout(&repo, &["remote"]).trim(), "upstream");

    let remote = harness
        .get(Role::Button, "upstream (https://example.com/a.git)")
        .center();
    harness.secondary_click_at(remote);
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::MenuItem, "Remove Remote").is_some()
        }),
        "remote menu should reopen for removal"
    );
    harness.click(Role::MenuItem, "Remove Remote");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Dialog, "Remove remote?").is_some()
        }),
        "remove remote should confirm"
    );
    harness.click(Role::Button, "Remove");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "upstream (https://example.com/a.git)")
                .is_none()
        }),
        "confirmed removal should remove the remote"
    );
    assert!(git_stdout(&repo, &["remote"]).trim().is_empty());
}

#[test]
fn toolbar_syncs_with_a_local_remote() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_with_history(&repo, "Main work", "Topic work");
    let bare = dir.path().join("remote.git");
    run_git(dir.path(), &["init", "--bare", bare.to_str().unwrap()]);
    run_git(&repo, &["remote", "add", "origin", bare.to_str().unwrap()]);
    run_git(&repo, &["tag", "-a", "draft", "-m", "unpublished"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Push")
        .is_some()));
    h.click(Role::Button, "Push");
    assert!(h.find(Role::Dialog, "Push Options").is_some());
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "Counting outgoing commits…")
        .is_none()));
    run_git(&repo, &["config", "push.followTags", "true"]);
    h.click(Role::Button, "Push");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "Push complete")
        .is_some()));
    assert_eq!(
        git_stdout(&repo, &["rev-parse", "HEAD"]),
        git_stdout(&bare, &["rev-parse", "main"])
    );
    assert_eq!(
        git_stdout(&bare, &["for-each-ref", "--format=%(refname)"]).trim(),
        "refs/heads/main"
    );
    h.click(Role::Button, "Fetch");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Dialog, "Fetch Options")
        .is_some()));
    h.key(cpui::Key::Escape);
    h.click(Role::Button, "Pull");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Dialog, "Pull Options")
        .is_some()));
}

#[test]
fn push_review_blocks_multiple_destinations_and_redacts_credentials() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("review");
    init_repo_with_history(&repo, "Main", "Feature");
    run_git(&repo, &["remote", "add", "origin", "../local.git"]);
    for url in [
        "https://user:SENTINEL@first.invalid/a.git?token=SENTINEL",
        "ssh://SENTINEL@second.invalid/b.git",
    ] {
        run_git(&repo, &["config", "--add", "remote.origin.pushurl", url]);
    }
    let mut h = Harness::new(GitRillApp::for_test_open(repo));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Push")
        .is_some()));
    h.click(Role::Button, "Push");
    assert!(wait_until(&mut h, |h| has_label(
        h,
        "Multiple push destinations"
    )));
    assert!(h.get(Role::Button, "Push").node.is_disabled());
    assert!(has_label(&mut h, "first.invalid"));
    assert!(has_label(&mut h, "second.invalid"));
    assert!(!has_label(&mut h, "SENTINEL"));
}

#[test]
fn push_review_uses_renamed_upstream_and_allows_an_explicit_alternative() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("review");
    init_repo_with_history(&repo, "Main", "Feature");
    let remote = dir.path().join("remote.git");
    run_git(dir.path(), &["init", "--bare", remote.to_str().unwrap()]);
    run_git(
        &repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    run_git(&repo, &["push", "-u", "origin", "main:release"]);
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Push")
        .is_some()));
    h.click(Role::Button, "Push");
    assert_eq!(
        h.get(Role::TextInput, "Push to branch").node.value(),
        Some("release")
    );
    assert!(wait_until(&mut h, |h| has_label(h, "Outgoing commits: 0")));
    assert!(has_label(&mut h, "Remote target  origin/release ["));
    h.click(Role::CheckBox, "Push (Force with Lease)");
    assert!(wait_until(&mut h, |h| has_alert(
        h,
        "previewed tracking ref"
    )));
    h.click(Role::TextInput, "Push to branch");
    h.shortcut(Shortcut::command('a'));
    h.type_text("topic/new");
    assert!(wait_until(&mut h, |h| has_label(
        h,
        "Estimated outgoing commits"
    )));
    assert!(has_label(&mut h, "remote.git"));
    assert!(!has_label(&mut h, "Remote target  origin/release"));
    assert!(has_label(&mut h, "Remote target  origin/topic/new"));
    h.click(Role::Button, "Push");
    assert!(wait_until(&mut h, |h| has_label(h, "Push complete")));
    assert_eq!(
        git_stdout(&repo, &["rev-parse", "--abbrev-ref", "@{u}"]).trim(),
        "origin/release"
    );
    assert_eq!(
        git_stdout(&remote, &["rev-parse", "topic/new"]),
        git_stdout(&repo, &["rev-parse", "HEAD"])
    );
}

#[test]
fn long_push_refs_are_readable_before_confirming() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("local");
    init_repo_with_history(&repo, "Main", "Feature");
    let prefix = "release/service-android-ui-cross-platform-accessibility-integration-v3-hotfix-";
    let local = format!("{prefix}beta");
    let remote = format!("{prefix}prod");
    run_git(&repo, &["branch", "-m", &local]);
    run_git(dir.path(), &["init", "--bare", "remote.git"]);
    run_git(&repo, &["remote", "add", "origin", "../remote.git"]);
    run_git(&repo, &["push", "-u", "origin", &format!("HEAD:{remote}")]);
    let before = git_stdout(&repo, &["show-ref"]);
    for (w, hgt) in [(900, 600), (1280, 800)] {
        let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
        h.resize(w, hgt);
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Push")
            .is_some()));
        h.click(Role::Button, "Push");
        assert!(wait_until(&mut h, |h| has_label(
            h,
            &format!("origin/{remote} [")
        )));
        h.click(Role::CheckBox, "Push (Force with Lease)");
        h.frame();
        for name in [&local, &remote] {
            let rect = h
                .all(Role::Label)
                .into_iter()
                .find(|l| l.name().is_some_and(|x| x.contains(name)))
                .unwrap()
                .rect();
            assert!(
                rect.x >= 0.
                    && rect.x + rect.w <= w as f32
                    && rect.y + rect.h < h.get(Role::Button, "Cancel").rect().y,
                "{rect:?}"
            );
        }
        h.click(Role::Button, "Cancel");
        assert_eq!(git_stdout(&repo, &["show-ref"]), before);
    }
}
