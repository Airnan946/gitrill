use super::*;

const RED_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0xc9, 0xfe, 0x92, 0xef, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];
const BLUE_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x60, 0xf8, 0xff,
    0x1f, 0x00, 0x03, 0x02, 0x01, 0xff, 0xe6, 0x77, 0x0b, 0xae, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn image_file_diff_returns_original_image_bytes() {
    let repo = TestRepo::new();
    std::fs::write(repo.root.join("pic.png"), RED_PNG).unwrap();
    repo.commit("Initial");
    std::fs::write(repo.root.join("pic.png"), BLUE_PNG).unwrap();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let change = git
        .status(&info)
        .unwrap()
        .into_iter()
        .find(|c| c.path == "pic.png")
        .unwrap();
    let diff = git.working_file_diff(&info, &change, false).unwrap();
    assert!(diff.is_image());
    assert!(diff.is_binary());
    match diff.content {
        FileDiffContent::Image {
            old,
            new,
            old_size,
            new_size,
        } => {
            assert_eq!(old.as_deref(), Some(RED_PNG));
            assert_eq!(new.as_deref(), Some(BLUE_PNG));
            assert_eq!(old_size, RED_PNG.len());
            assert_eq!(new_size, BLUE_PNG.len());
        }
        other => panic!("image diff expected, got {other:?}"),
    }
}

#[test]
fn cancelled_working_diff_returns_error() {
    let repo = TestRepo::new();
    repo.write("file.txt", "one\n");
    repo.commit("Initial");
    repo.write("file.txt", "two\n");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let change = git
        .status(&info)
        .unwrap()
        .into_iter()
        .find(|c| c.path == "file.txt")
        .unwrap();
    let token = CancelToken::new();
    token.cancel();
    assert!(
        git.working_file_diff_cancellable(&info, &change, false, token)
            .is_err()
    );
}

#[test]
fn binary_file_diff_returns_bounded_preview() {
    let repo = TestRepo::new();
    repo.write("data.bin", "a\0b");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let change = git
        .status(&info)
        .unwrap()
        .into_iter()
        .find(|c| c.path == "data.bin")
        .unwrap();
    let diff = git.working_file_diff(&info, &change, false).unwrap();
    match diff.content {
        FileDiffContent::Binary {
            old_size,
            new_size,
            new_preview,
            ..
        } => {
            assert_eq!(old_size, 0);
            assert_eq!(new_size, 3);
            assert_eq!(new_preview, b"a\0b");
        }
        _ => panic!("binary diff expected"),
    }
}

#[test]
fn p1_swapping_revisions_reverses_renames_and_binary_previews() {
    let repo = TestRepo::new();
    repo.write("old", "rename");
    repo.write("data", "a\0b");
    repo.commit("before");
    repo.run(&["mv", "old", "new"]);
    repo.write("data", "x\0yz");
    repo.commit("after");
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    for (base, target, from, to, old, new) in [
        ("HEAD~1", "HEAD", "old", "new", "a\0b", "x\0yz"),
        ("HEAD", "HEAD~1", "new", "old", "x\0yz", "a\0b"),
    ] {
        let changes = git.compare_revisions(&info, base, target).unwrap();
        assert_eq!(changes.len(), 2);
        let renamed = changes
            .iter()
            .find(|c| c.index == ChangeState::Renamed)
            .unwrap();
        assert_eq!(
            (&*renamed.path, renamed.original_path.as_deref()),
            (to, Some(from))
        );
        let data = changes.iter().find(|c| c.path == "data").unwrap();
        let diff = git
            .commit_file_diff(&info, target, Some(base), data)
            .unwrap();
        let FileDiffContent::Binary {
            old_preview,
            new_preview,
            ..
        } = diff.content
        else {
            panic!("expected binary")
        };
        assert_eq!(old_preview, old.as_bytes());
        assert_eq!(new_preview, new.as_bytes());
    }
}

#[test]
fn sparse_large_worktree_file_has_a_bounded_preview() {
    let repo = TestRepo::new();
    let file = std::fs::File::create(repo.root.join("sparse.data")).unwrap();
    file.set_len(256 * 1024 * 1024).unwrap();
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let changes = git.status(&info).unwrap();
    let diff = git.working_file_diff(&info, &changes[0], false).unwrap();
    let FileDiffContent::Binary {
        new_preview,
        new_size,
        truncated,
        ..
    } = diff.content
    else {
        panic!("expected bounded hex preview");
    };
    assert!(truncated);
    assert_eq!(new_size, 256 * 1024 * 1024);
    assert_eq!(new_preview.len(), gitrill_model::BINARY_PREVIEW_LIMIT);
}

#[test]
fn staged_and_committed_blobs_keep_exact_lengths_but_only_prefixes() {
    use gitrill_model::{BINARY_PREVIEW_LIMIT, IMAGE_BYTES_LIMIT};
    use std::io::Write;
    let repo = TestRepo::new();
    let size = IMAGE_BYTES_LIMIT + 1;
    let file = repo.root.join("large");
    let write = |size: usize, prefix: &[u8]| {
        let mut f = std::fs::File::create(&file).unwrap();
        f.set_len(size as u64).unwrap();
        f.write_all(prefix).unwrap();
    };
    write(size, b"old");
    repo.commit("large");
    write(size + 1, b"new");
    repo.run(&["add", "."]);
    let git = repo.git();
    let info = git.open(&repo.root).unwrap();
    let c = git.status(&info).unwrap().remove(0);
    let preview = git.review_working_file(&info, &c, true).unwrap();
    assert!(!preview.line_editable());
    let check = |diff: &gitrill_model::FileDiff| {
        let FileDiffContent::Binary {
            old_size,
            new_size,
            old_preview,
            new_preview,
            truncated,
        } = &diff.content
        else {
            panic!("large file must be bounded")
        };
        assert!(*truncated);
        assert_eq!((*old_size, *new_size), (size, size + 1));
        assert_eq!(
            (old_preview.len(), new_preview.len()),
            (BINARY_PREVIEW_LIMIT, BINARY_PREVIEW_LIMIT)
        );
        assert_eq!(
            (&old_preview[..3], &new_preview[..3]),
            (&b"old"[..], &b"new"[..])
        );
    };
    check(preview.diff());
    repo.commit("new");
    check(
        &git.commit_file_diff(&info, "HEAD", Some("HEAD^"), &c)
            .unwrap(),
    );
}
