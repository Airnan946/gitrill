use super::*;
use crate::app::tests::install_translations;
use cpui_test::{Harness, Role, Setup};
use std::time::Instant;

#[test]
fn legacy_duplicates_keep_the_first_position_and_a_single_library_row() {
    let mut app = GitRillApp::for_test();
    let old = PathBuf::from("example/a");
    app.prefs.recent_repos = vec![old.clone(), "example/b".into(), old.clone()];
    app.prefs.favorites.insert(old.clone());
    app.prefs.default_repos.insert(old.clone());
    app.prefs.workspaces.push(gitrill_state::WorkspaceGroup {
        name: "Tools".into(),
        repos: vec![old.clone()],
        ..Default::default()
    });
    let index = app.library_index();
    assert_eq!(index.paths, vec![old, PathBuf::from("example/b")]);
    assert_eq!(index.groups, [Some(0), None]);
    assert_eq!(index.defaults, [1]);
    assert!(Arc::ptr_eq(&index, &app.library_index()));
    app.home.filter = Filter::Favorites;
    let first = app.home.visible_rows(&index, &app.prefs);
    assert_eq!(first.as_slice(), [0]);
    assert!(Arc::ptr_eq(
        &first,
        &app.home.visible_rows(&index, &app.prefs)
    ));
    app.home.query = "B".into();
    assert!(app.home.visible_rows(&index, &app.prefs).is_empty());
    app.home.filter = Filter::DefaultGroup;
    assert_eq!(app.home.visible_rows(&index, &app.prefs).as_slice(), [1]);
}

#[test]
#[ignore = "1000 repositories in a single workspace group"]
fn library_frames() {
    install_translations();
    let mut app = GitRillApp::for_test();
    app.prefs.workspaces.push(gitrill_state::WorkspaceGroup {
        name: "Tools".into(),
        repos: (0..1000)
            .map(|n| PathBuf::from(format!("dev/repos/tool-{n:04}")))
            .collect(),
        ..Default::default()
    });
    let mut h = Harness::with(Setup::new().size(1280, 800), app);
    h.click(Role::Button, "Tools");
    assert!(h.find(Role::Button, "tool-0000").is_some());
    let mut samples = Vec::new();
    for _ in 0..20 {
        let start = Instant::now();
        h.frame();
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    println!(
        "1000 grouped paths, stable frames p50 {:?} p95 {:?}",
        samples[9], samples[18]
    );
}
