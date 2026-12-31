//! Application themes and custom paint colours.

use cpui::{Color, Theme};

fn compact(base: Theme) -> Theme {
    Theme {
        control_height: 32.,
        control_height_sm: 26.,
        control_height_lg: 36.,
        row_height: 34.,
        font_size: 13.,
        font_size_sm: 12.,
        font_size_heading: 16.,
        radius: 6.,
        radius_lg: 12.,
        ..base
    }
    // Fading layered surfaces blends them with the scrim and underlying content.
    // Show popups at full opacity while keeping scrolling and control feedback.
    .with_motion_effect(cpui::MotionEffect::Popup, false)
}

/// CPUI already paints a one-pixel accent (or validation) border on focus.
/// Hide the outer halo only within fields so keyboard focus stays visible elsewhere.
pub fn field<R>(ui: &mut cpui::Ui<'_>, draw: impl FnOnce(&mut cpui::Ui<'_>) -> R) -> R {
    let theme = ui.theme();
    let fill = theme.surface.mix(
        theme.foreground,
        if theme.is_dark() { 0.065 } else { 0.055 },
    );
    ui.with_theme(
        Theme {
            surface: fill,
            border: fill,
            ring: theme.ring.alpha(0.),
            border_strong: fill.mix(theme.foreground, 0.24),
            ..theme
        },
        draw,
    )
}

pub fn window_frame(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x14161b)
    } else {
        Color::hex(0xe9edf3)
    }
}

pub fn selection_ink(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x7cb3fc)
    } else {
        theme.accent
    }
}

pub fn light() -> Theme {
    Theme {
        background: Color::hex(0xf6f8fb),
        foreground: Color::hex(0x192232),
        surface: Color::hex(0xffffff),
        muted: Color::hex(0xeef1f6),
        muted_foreground: Color::hex(0x58657b),
        tooltip: Color::hex(0xe3eaf5),
        tooltip_foreground: Color::hex(0x192232),
        border: Color::hex(0xe2e6ee),
        border_strong: Color::hex(0xd2d8e3),
        success: Color::hex(0x168458),
        danger: Color::hex(0xc83f49),
        ..compact(Theme::light())
    }
    .with_accent(Color::hex(0x2362e8))
}

pub fn dark() -> Theme {
    Theme {
        background: Color::hex(0x161a21),
        foreground: Color::hex(0xedf1fa),
        surface: Color::hex(0x1d1f25),
        muted: Color::hex(0x262d39),
        muted_foreground: Color::hex(0x9ba8be),
        tooltip: Color::hex(0x343c4a),
        tooltip_foreground: Color::hex(0xf1f5ff),
        border: Color::hex(0x303744),
        border_strong: Color::hex(0x3f495a),
        success: Color::hex(0x5ed9a7),
        danger: Color::hex(0xff8a91),
        ..compact(Theme::dark())
    }
    .with_accent(Color::hex(0x2865e8))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffPalette {
    pub added_bg: Color,
    pub deleted_bg: Color,
    pub added_word: Color,
    pub deleted_word: Color,
    pub gutter: Color,
}

pub fn diff_palette(dark: bool) -> DiffPalette {
    if dark {
        DiffPalette {
            added_bg: Color::hex(0x14372d),
            deleted_bg: Color::hex(0x42292f),
            added_word: Color::hex(0x225e39),
            deleted_word: Color::hex(0x722f37),
            gutter: Color::hex(0x1c1c1c),
        }
    } else {
        DiffPalette {
            added_bg: Color::hex(0xe0f7ea),
            deleted_bg: Color::hex(0xffe8e9),
            added_word: Color::hex(0xb7e5c0),
            deleted_word: Color::hex(0xf4b8b8),
            gutter: Color::hex(0xf7f7f7),
        }
    }
}

const GRAPH_COLORS: [u32; 6] = [0x2362e8, 0x168458, 0x8051cb, 0xf68b13, 0xdb2777, 0xca8a04];

pub fn graph_color(index: usize, dark: bool) -> Color {
    let base = Color::hex(GRAPH_COLORS[index % GRAPH_COLORS.len()]);
    if dark {
        base.mix(Color::hex(0xffffff), 0.12)
    } else {
        base.mix(Color::hex(0x000000), 0.08)
    }
}

fn luminance(c: Color) -> f32 {
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    linear(c.r) * 0.2126 + linear(c.g) * 0.7152 + linear(c.b) * 0.0722
}
fn contrast(fg: Color, bg: Color) -> f32 {
    let (a, b) = (luminance(fg), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Keep the hue when possible. Icons and graph strokes keep their original colors.
pub fn readable(fg: Color, bg: Color) -> Color {
    if contrast(fg, bg) >= 4.5 {
        return fg;
    }
    let edge = if luminance(bg) > 0.179 {
        Color::hex(0)
    } else {
        Color::hex(0xffffff)
    };
    for amount in [0.22, 0.42, 0.64] {
        let ink = fg.mix(edge, amount);
        if contrast(ink, bg) >= 4.5 {
            return ink;
        }
    }
    edge
}

#[test]
fn final_text_contrast() {
    use gitrill_model::diff::SyntaxKind::*;
    for t in [light(), dark()] {
        let d = t.is_dark();
        let palette = diff_palette(d);
        let selected = t
            .surface
            .mix(selection_ink(&t), if d { 0.20 } else { 0.14 });
        let check = |fg, bg| assert!(contrast(readable(fg, bg), bg) >= 4.5);
        for bg in [
            t.surface,
            t.background,
            palette.added_bg,
            palette.deleted_bg,
            palette.added_word,
            palette.deleted_word,
        ] {
            for kind in [
                Keyword,
                Type,
                Function,
                String,
                Number,
                Comment,
                Constant,
                Operator,
                Variable,
                Punctuation,
            ] {
                let fg = crate::syntax::color(kind, d).unwrap_or(t.foreground);
                for background in [
                    bg,
                    bg.mix(t.accent, 0.09),
                    crate::text_selection::selection_color(d),
                ] {
                    check(fg, background);
                }
            }
        }
        for row in [
            t.surface,
            t.surface.mix(t.foreground, 0.055),
            selected,
            t.surface.mix(t.accent, if d { 0.26 } else { 0.13 }),
        ] {
            for fg in [t.success, t.danger, selection_ink(&t)] {
                check(fg, row);
            }
            for fg in (0..6).map(|i| graph_color(i, d)).chain([
                selection_ink(&t),
                Color::hex(if d { 0xf1c477 } else { 0xb45b08 }),
            ]) {
                check(fg, row.mix(fg, 0.14));
            }
        }
    }
}
#[test]
fn primary_and_secondary_text_contrast() {
    for theme in [light(), dark()] {
        for bg in [theme.surface, theme.background, theme.muted] {
            for fg in [theme.foreground, theme.muted_foreground] {
                let (a, b) = (luminance(fg), luminance(bg));
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
            }
        }
    }
}
