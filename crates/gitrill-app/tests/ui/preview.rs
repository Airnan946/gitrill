use super::*;

#[test]
fn image_pair_above_the_decoded_budget_uses_hex_before_pixel_allocation() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let oversized_header = |data: &[u8]| {
        let mut bytes = data.to_vec();
        bytes[16..20].copy_from_slice(&4096u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&4096u32.to_be_bytes());
        bytes
    };
    std::fs::write(repo.join("pic.png"), oversized_header(RED_PNG)).unwrap();
    run_git(&repo, &["add", "pic.png"]);
    run_git(&repo, &["commit", "-m", "Initial image"]);
    std::fs::write(repo.join("pic.png"), oversized_header(BLUE_PNG)).unwrap();
    for (width, height, theme) in [
        (900, 600, gitrill_ui::light()),
        (900, 600, gitrill_ui::dark()),
        (1280, 800, gitrill_ui::light()),
        (1280, 800, gitrill_ui::dark()),
    ] {
        let mut h = Harness::with(
            cpui_test::Setup::new().size(width, height).theme(theme),
            GitRillApp::for_test_open(repo.clone()),
        );
        assert!(wait_until(&mut h, |h| h
            .find(Role::Button, "Local Changes")
            .is_some()));
        h.click(Role::Button, "Local Changes");
        assert!(wait_until(&mut h, |h| has_label(
            h,
            "Image preview memory limit"
        ) && has_label(h, "Hex")));
        assert!(h.find(Role::Image, "New").is_none());
    }
}

#[test]
fn working_copy_previews_image_diff_modes() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("pic.png"), RED_PNG).unwrap();
    run_git(&repo, &["add", "pic.png"]);
    run_git(&repo, &["commit", "-m", "Initial image"]);
    std::fs::write(repo.join("pic.png"), BLUE_PNG).unwrap();

    let mut harness = Harness::new(GitRillApp::for_test_open(repo));
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Button, "Refresh").is_some()
                && h.find(Role::Button, "Initial image").is_some()
        }),
        "repository should load"
    );
    harness.click(Role::Button, "Local Changes");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::RadioButton, "Side by side").is_some()
                && h.find(Role::RadioButton, "Difference").is_some()
                && h.find(Role::Image, "Old").is_some()
                && h.find(Role::Image, "New").is_some()
        }),
        "old and new images should render side by side"
    );
    harness.click(Role::RadioButton, "Difference");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Image, "Old / New").is_some()
        }),
        "difference mode should render the pixel diff image"
    );
    harness.click(Role::RadioButton, "Swipe");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Slider, "Reveal").is_some() && h.find(Role::Image, "Old / New").is_some()
        }),
        "swipe mode should show a reveal slider and composite image"
    );
    harness.click(Role::RadioButton, "Overlay");
    assert!(
        wait_until(&mut harness, |h| {
            h.find(Role::Slider, "Opacity").is_some() && h.find(Role::Image, "Old / New").is_some()
        }),
        "overlay mode should show an opacity slider and blended image"
    );
}

#[test]
fn p1_binary_toggle_minimap_and_preview_limits() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    std::fs::write(repo.join("binary"), [0, 1, 2]).unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    std::fs::write(repo.join("binary"), [0, 2, 3, 4]).unwrap();
    std::fs::write(repo.join("long"), "x".repeat(33000)).unwrap();
    std::fs::write(repo.join("large.txt"), "x".repeat(4 * 1024 * 1024 + 1)).unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(gitrill_model::IMAGE_BYTES_LIMIT + 1, 0);
    std::fs::write(repo.join("image.png"), png).unwrap();
    std::fs::write(
        repo.join("rows"),
        (0..300)
            .map(|i| format!("unique {i}\n"))
            .collect::<String>(),
    )
    .unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo));
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Local Changes")
        .is_some()));
    h.resize(1280, 960);
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| has_label(h, "New (4 bytes)")));
    h.click(Role::RadioButton, "Old");
    assert!(has_label(&mut h, "Old (3 bytes)"));
    h.click(Role::Button, "U long");
    assert!(wait_until(&mut h, |h| has_label(h, "32 KiB")));
    h.click(Role::Button, "Retry");
    h.click(Role::Button, "U rows");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Diff minimap")
        .is_some()));
    h.settle();
    h.click(Role::Button, "Diff minimap");
    assert!(wait_until(&mut h, |h| has_label(h, "unique 150")));
    h.click(Role::Button, "U image.png");
    assert!(wait_until(&mut h, |h| has_label(h, "16 MiB") && has_label(h, "64 KiB")));
    h.click(Role::Button, "U large.txt");
    assert!(wait_until(&mut h, |h| has_label(h, "4 MiB")));
    h.click(Role::Button, "U long");
    h.click(Role::Button, "M binary");
    assert!(wait_until(&mut h, |h| h
        .find(Role::RadioButton, "Old")
        .is_some()));
}

#[test]
fn oversized_bitmap_stays_inside_the_preview() {
    struct Preview(gitrill_ui::image::ImagePair);
    impl cpui::App for Preview {
        fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
            ui.column().w(500).h(170).children(|ui| {
                gitrill_ui::image::show(
                    ui,
                    &mut self.0,
                    &"Old",
                    &"New",
                    &"Missing",
                    &"Mismatch",
                    &"Opacity",
                    gitrill_ui::image::ImageDiffMode::SideBySide,
                    &mut 0.5,
                );
            });
        }
    }
    let pic = cpui::Bitmap::from_rgba(1280, 800, vec![128; 1280 * 800 * 4]).unwrap();
    let mut h = Harness::new(Preview(
        gitrill_ui::image::ImagePair::try_new(None, Some(pic)).unwrap(),
    ));
    h.resize(900, 600);
    h.settle();
    let (x, y) = h.get(Role::Image, "New").center();
    assert!(x > 250. && x < 500. && y < 170., "{x},{y}");
}

#[test]
fn diff_drag_copies_display_lines_without_gutters_or_other_column() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    struct Preview(gitrill_ui::diff::Diff, bool);
    impl cpui::App for Preview {
        fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
            gitrill_ui::diff::show_with_mode(ui, &self.0, &mut Default::default(), false, self.1);
        }
    }
    let make = |unified| {
        Harness::new(Preview(
            gitrill_ui::diff::build_diff("alpha\n旧行\nomega\n", "alpha\n新行\nomega\n"),
            unified,
        ))
    };
    let mut h = make(true);
    h.settle();
    h.drag_at((64., 12.), (220., 84.));
    assert_eq!(
        h.shortcut(Shortcut::command('c')).clipboard.as_deref(),
        Some("alpha\n旧行\n新行\nomega")
    );
    h.secondary_click_at((75., 36.));
    h.settle();
    assert_eq!(
        h.click(Role::MenuItem, "Copy").clipboard.as_deref(),
        Some("alpha\n旧行\n新行\nomega")
    );
    let mut h = make(false);
    h.settle();
    h.drag_at((220., 60.), (64., 12.));
    assert_eq!(
        h.shortcut(Shortcut::command('c')).clipboard.as_deref(),
        Some("alpha\n旧行\nomega")
    );
    h.drag_at((465., 12.), (720., 60.));
    assert_eq!(
        h.shortcut(Shortcut::command('c')).clipboard.as_deref(),
        Some("alpha\n新行\nomega")
    );
}

struct LongPreview {
    model: gitrill_ui::diff::Diff,
    wrap: bool,
    single: bool,
    jump: Option<usize>,
    top: usize,
}
impl cpui::App for LongPreview {
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        let list = gitrill_ui::diff::preview(
            ui,
            &self.model,
            &mut Default::default(),
            gitrill_ui::diff::Options {
                single: self.single,
                wrap: self.wrap,
                jump: self.jump.take(),
                ..Default::default()
            },
        );
        self.top = ui.top_row(&list).0;
    }
}
fn long_preview(left: &str, right: &str) -> Harness<LongPreview> {
    let mut h = Harness::with(
        cpui_test::Setup::new().size(800, 300),
        LongPreview {
            model: gitrill_ui::diff::build_diff(left, right),
            wrap: false,
            single: false,
            jump: None,
            top: 0,
        },
    );
    h.settle();
    h
}
fn copy_at(h: &mut Harness<LongPreview>, start: (f32, f32), end: (f32, f32)) -> String {
    // Separate consecutive drag gestures from double-click word selection.
    h.advance(Duration::from_millis(650));
    h.drag_at(start, end);
    h.shortcut(Shortcut::command('c'))
        .clipboard
        .unwrap_or_default()
}

#[test]
fn diff_marks_missing_final_newline_without_changing_copy_or_selection() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    for (width, height, theme) in [
        (900, 600, gitrill_ui::light()),
        (900, 600, gitrill_ui::dark()),
        (1280, 800, gitrill_ui::light()),
        (1280, 800, gitrill_ui::dark()),
    ] {
        let mut h = Harness::with(
            cpui_test::Setup::new().size(width, height).theme(theme),
            LongPreview {
                model: gitrill_ui::diff::build_diff("末行\r\n", "末行"),
                wrap: true,
                single: false,
                jump: None,
                top: 0,
            },
        );
        h.settle();
        assert!(h.find(Role::Label, "+\\").is_some());
        assert!(h.find(Role::Label, "-\\").is_none());
        let right = width as f32 / 2.;
        assert_eq!(
            copy_at(&mut h, (right + 65., 12.), (right + 200., 12.)),
            "末行"
        );
        h.app.single = true;
        h.settle();
        assert!(h.find(Role::Label, "+\\").is_some());
        assert_eq!(copy_at(&mut h, (65., 12.), (200., 36.)), "末行\n末行");
    }
}

#[test]
fn split_preview_scrolls_from_either_side_and_clamps_shorter_side() {
    let a = "0123456789".repeat(60);
    let b = "0123456789".repeat(10);
    let mut h = long_preview(&a, &b);
    h.scroll_at((580., 12.), 134., 0.);
    h.settle();
    let left = copy_at(&mut h, (64., 12.), (148., 12.));
    let right = copy_at(&mut h, (465., 12.), (549., 12.));
    assert!(!left.starts_with('0'), "{left}");
    assert_eq!(left, right);
    h.scroll_at((120., 12.), 100000., 0.);
    h.settle();
    for x in [64., 465.] {
        let tail = copy_at(&mut h, (x, 12.), (x + 328., 12.));
        assert!(tail.ends_with("789") && tail.len() < 55, "{tail}");
    }
    h.drag_at((789., 294.), (1., 294.));
    h.settle();
    assert!(copy_at(&mut h, (64., 12.), (148., 12.)).starts_with("01234"));
}

#[test]
fn wrapped_preview_copies_source_and_aligns_next_line() {
    let a = "e\u{301}中文abc".repeat(18);
    let mut h = long_preview(&format!("{a}\nnext"), "tiny\nnext");
    h.app.wrap = true;
    h.settle();
    for (x, expected) in [
        (64., format!("{a}\nnext")),
        (465., "tiny\nnext".to_string()),
    ] {
        assert_eq!(copy_at(&mut h, (x, 12.), (x + 320., 210.)), expected);
    }
    h.resize(620, 300);
    h.settle();
    assert_eq!(
        copy_at(&mut h, (64., 12.), (305., 281.)),
        format!("{a}\nnext")
    );
}

#[test]
fn long_preview_keeps_gutters_and_fitting_pane_fixed() {
    let left = format!(
        "fn main() {{\n    let value = \"{}END\";\n    println!(\"{{value}}\");\n}}",
        "long source 中文 1234 ".repeat(14)
    );
    let right = "fn main() {\n    let value = \"short\";\n    println!(\"{value}\");\n}";
    let mut h = long_preview(&left, right);
    let pixels = |h: &Harness<LongPreview>, start: usize, end: usize| {
        let image = h.snapshot();
        image
            .pixels
            .chunks_exact(image.width as usize)
            .take(96)
            .flat_map(|row| row[start..end].to_vec())
            .collect::<Vec<_>>()
    };
    let gutter = pixels(&h, 0, 64);
    let short = pixels(&h, 400, 800);
    let start = pixels(&h, 64, 400);
    h.scroll_at((500., 12.), 100000., 0.);
    h.settle();
    assert_eq!(pixels(&h, 0, 64), gutter);
    assert_eq!(pixels(&h, 400, 800), short);
    let end = pixels(&h, 64, 400);
    assert_ne!(start, end);
    h.app.wrap = true;
    h.settle();
    assert_ne!(pixels(&h, 64, 400), end);
    h.app.wrap = false;
    h.settle();
    assert_eq!(pixels(&h, 64, 400), end);
}

#[test]
fn unified_preview_reflows_at_the_same_line_and_jumps_by_source_row() {
    let body = format!(
        "{}\n{}",
        "x".repeat(2500),
        (1..100).map(|n| format!("line {n}\n")).collect::<String>()
    );
    let mut h = long_preview(&body, &body);
    h.app.single = true;
    h.app.wrap = true;
    h.settle();
    h.app.jump = Some(48);
    h.settle();
    h.frame();
    assert!(h.app.top > 48, "top {}", h.app.top);
    let before = copy_at(&mut h, (64., 17.), (188., 17.));
    assert!(before.starts_with("line "), "{before}");
    h.app.wrap = false;
    h.settle();
    assert_eq!(copy_at(&mut h, (64., 17.), (188., 17.)), before);
    h.app.wrap = true;
    h.settle();
    assert_eq!(copy_at(&mut h, (64., 17.), (188., 17.)), before);
    h.resize(620, 300);
    h.settle();
    assert_eq!(copy_at(&mut h, (64., 17.), (188., 17.)), before);
}

#[test]
fn folded_diff_preserves_context_navigation_and_hunk_target() {
    let _guard = TRANSLATIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    gitrill_app::translations::install();
    cpui::i18n::set_language("en-US");
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    init_repo_for_working_copy(&repo);
    let file = repo.join("example.txt");
    let base = (1..=70).map(|i| format!("line {i}\n")).collect::<String>();
    std::fs::write(&file, &base).unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-m", "Base"]);
    let second = base.replace("line 52\n", "second\n");
    std::fs::write(&file, second.replace("line 10\n", "first\n")).unwrap();
    let mut h = Harness::new(GitRillApp::for_test_open(repo.clone()));
    h.resize(1280, 800);
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Base")
        .is_some()));
    h.click(Role::Button, "Local Changes");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Button, "Expand entire file")
        .is_some()));
    h.settle();
    let line = |h: &Harness<GitRillApp>, n| {
        let name = format!("line {n}");
        h.all(Role::Label).iter().any(|l| l.name() == Some(&name))
    };
    assert!(line(&h, 7) && line(&h, 13) && line(&h, 49) && line(&h, 55));
    assert!(!line(&h, 6) && !line(&h, 14) && !line(&h, 48) && !line(&h, 56));
    let gap = |n: usize| cpui::t!("diff-hidden", count = n).to_string();
    h.click(Role::Button, &gap(35));
    h.settle();
    assert!(line(&h, 14) && !line(&h, 6));
    assert!(h.find(Role::Button, &gap(6)).is_some());
    assert!(h.find(Role::Button, &gap(35)).is_none());
    h.click(Role::Button, "Split");
    h.settle();
    assert!(line(&h, 14) && !line(&h, 6));
    h.click(Role::Button, "Unified");
    h.click(Role::Button, "Expand entire file");
    h.settle();
    assert!(line(&h, 1) && line(&h, 14));
    h.click(Role::Button, "Next Hunk");
    h.settle();
    assert!(h.find(Role::Label, "second").is_some());
    h.click(Role::Button, "Prev Hunk");
    h.settle();
    assert!(h.find(Role::Label, "first").is_some());
    h.click(Role::Button, "Show changes with context");
    h.click(Role::Button, "Go to Line…");
    h.click(Role::TextInput, "Line Number");
    h.type_text("35");
    h.click(Role::Button, "Go");
    h.settle();
    assert!(wait_until(&mut h, |h| line(h, 35)));
    h.click(Role::Button, "Show changes with context");
    h.click(Role::Button, "Split");
    h.settle();
    h.hover(Role::Label, "second");
    h.frame();
    h.click(Role::Button, "Stage");
    assert!(wait_until(&mut h, |h| h
        .find(Role::Label, "second")
        .is_none()
        && h.find(Role::Label, "first").is_some()));
    assert_eq!(git_stdout(&repo, &["show", ":example.txt"]), second);
}

#[test]
fn highlights_fill_the_row_and_join_across_lines() {
    for theme in [gitrill_ui::dark(), gitrill_ui::light()] {
        let mut h = Harness::with(
            cpui_test::Setup::new()
                .size(460, 160)
                .scale(2.)
                .theme(theme),
            LongPreview {
                model: gitrill_ui::diff::build_diff(
                    "on: [push, pull_request, workflow_dispatch]\n",
                    "on:\n  push:\n    branches: ['**']\n  pull_request:\n",
                ),
                wrap: false,
                single: true,
                jump: None,
                top: 0,
            },
        );
        h.settle();
        h.drag_at((80., 60.), (198., 108.));
        h.settle();
        let image = h.snapshot();
        let pixel = |x: usize, y: usize| image.pixels[y * image.width as usize + x];
        // A word occupies both edges of a 24-point row at 2x. The overlapping
        // part of two selected rows has no horizontal seam.
        assert_ne!(pixel(300, 0), pixel(0, 0));
        assert_eq!(pixel(300, 0), pixel(300, 47));
        let joined = pixel(181, 143);
        assert_ne!(joined, pixel(0, 143));
        for y in 142..146 {
            assert_eq!(pixel(181, y), joined);
        }
        for y in [143, 144, 191, 192] {
            for x in 164..218 {
                assert_eq!(pixel(x, y), joined, "seam at {x},{y}");
            }
        }
        assert_eq!(pixel(181, 96), joined);
        assert_ne!(pixel(144, 96), joined);
    }
}
