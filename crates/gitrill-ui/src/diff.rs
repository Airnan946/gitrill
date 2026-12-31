//! Virtualized side-by-side diff view built on the pure `gitrill_model::diff` model.

use std::collections::BTreeSet;
use std::ops::Range;

use cpui::{Align, Color, Rect, Response, Sizing, Ui};

pub use gitrill_model::diff::{
    Diff, DiffRow, DiffRowKind, FoldState, SyntaxKind, SyntaxSpan, apply_selected_forward,
    build_diff, change_blocks, change_rows, revert_selected, word_ranges,
};

use crate::text_selection::TextSelection;
use crate::theme::diff_palette;

pub const ROW_HEIGHT: f32 = 24.0;

/// Shows a read-only side-by-side diff.
pub fn show(ui: &mut Ui<'_>, diff: &Diff) -> Response {
    let mut selection = BTreeSet::new();
    show_selectable(ui, diff, &mut selection, false)
}

/// Shows a diff in split or unified mode.
pub fn show_with_mode(
    ui: &mut Ui<'_>,
    diff: &Diff,
    selected: &mut BTreeSet<usize>,
    selectable: bool,
    single_column: bool,
) -> Response {
    show_with_mode_highlighted(ui, diff, selected, selectable, single_column, None)
}

/// Shows a diff in split or unified mode, tinting rows in `highlighted`.
pub fn show_with_mode_highlighted(
    ui: &mut Ui<'_>,
    diff: &Diff,
    selected: &mut BTreeSet<usize>,
    selectable: bool,
    single_column: bool,
    highlighted: Option<&[usize]>,
) -> Response {
    if single_column {
        show_unified_highlighted(ui, diff, selected, selectable, highlighted)
    } else {
        show_selectable_highlighted(ui, diff, selected, selectable, highlighted)
    }
}

/// Shows a side-by-side diff in unified (single-column) form with old/new sides stacked.
pub fn show_unified(
    ui: &mut Ui<'_>,
    diff: &Diff,
    selected: &mut BTreeSet<usize>,
    selectable: bool,
) -> Response {
    show_unified_highlighted(ui, diff, selected, selectable, None)
}

/// Shows a unified diff, tinting rows in `highlighted`.
pub fn show_unified_highlighted(
    ui: &mut Ui<'_>,
    diff: &Diff,
    selected: &mut BTreeSet<usize>,
    selectable: bool,
    highlighted: Option<&[usize]>,
) -> Response {
    preview(
        ui,
        diff,
        selected,
        Options {
            single: true,
            selectable,
            highlighted,
            ..Default::default()
        },
    )
}

/// Shows a side-by-side diff. When `selectable` is true, changed rows get a toggle button that
/// adds/removes their index from `selected`; the caller reads `selected` for line/hunk operations.
pub fn show_selectable(
    ui: &mut Ui<'_>,
    diff: &Diff,
    selected: &mut BTreeSet<usize>,
    selectable: bool,
) -> Response {
    show_selectable_highlighted(ui, diff, selected, selectable, None)
}

/// Shows a side-by-side diff, tinting rows in `highlighted`.
pub fn show_selectable_highlighted(
    ui: &mut Ui<'_>,
    diff: &Diff,
    selected: &mut BTreeSet<usize>,
    selectable: bool,
    highlighted: Option<&[usize]>,
) -> Response {
    preview(
        ui,
        diff,
        selected,
        Options {
            selectable,
            highlighted,
            ..Default::default()
        },
    )
}

#[derive(Default)]
pub struct Options<'a> {
    pub folds: Option<&'a mut FoldState>,
    pub single: bool,
    pub wrap: bool,
    pub selectable: bool,
    pub highlighted: Option<&'a [usize]>,
    pub jump: Option<usize>,
}

pub fn preview(
    ui: &mut Ui<'_>,
    diff: &Diff,
    selected: &mut BTreeSet<usize>,
    options: Options<'_>,
) -> Response {
    preview_with_hunks(ui, diff, selected, options, &[]).list
}

/// Index in the supplied change blocks and the first visible row of that block.
pub struct HoveredHunk {
    pub index: usize,
    pub anchor: Rect,
}

pub struct PreviewResponse {
    pub list: Response,
    pub hover: Option<HoveredHunk>,
    /// Text selection owns the context menu until cleared.
    pub text_active: bool,
}

pub fn preview_with_hunks(
    ui: &mut Ui<'_>,
    diff: &Diff,
    selected: &mut BTreeSet<usize>,
    options: Options<'_>,
    blocks: &[Vec<usize>],
) -> PreviewResponse {
    let mut text_active = false;
    let mut hover = None;
    let Options {
        folds,
        single,
        wrap,
        selectable,
        highlighted,
        jump,
    } = options;
    let document = diff.rows.as_ptr() as usize;
    let fold_key = ("diff-folds", document);
    let local = folds.is_none();
    let mut fallback = if local {
        ui.local_mut(fold_key, FoldState::default, std::mem::take)
    } else {
        FoldState::default()
    };
    let folds = folds.unwrap_or(&mut fallback);
    let rows = folds.rows(diff, single);
    let mut expand = None;
    let count = rows.count();
    let columns = if single { 1 } else { 2 };
    let source = |n, side| -> Result<_, usize> {
        let full = rows.source(n)?;
        Ok(if single {
            diff.unified_row(full).expect("unified row")
        } else {
            (full, side == 0)
        })
    };
    let text = |n, side| {
        let (index, old) = source(n, side).ok()?;
        let row = &diff.rows[index];
        if old {
            row.old_text.as_deref()
        } else {
            row.new_text.as_deref()
        }
    };
    let theme = ui.theme();
    let palette = diff_palette(theme.is_dark());
    let map = count > 20;
    let mut toggled = None;
    let response = ui.column().fill().gap(0).children(|ui| {
        let id = (document, columns + folds.revision() * 4);
        let hover_key = ("diff-hover", id);
        let previous_hover = ui.local(hover_key, || (None::<usize>, None::<usize>));
        let (hovered_line, hovered_block) = previous_hover;
        let pointed = hovered_block.and_then(|i| blocks.get(i));
        let available =
            ui.available_width() - if map { 14. } else { 0. } - if selectable { 25. } else { 0. };
        // 2x6 padding, 36 line number, 10 sign, 2x6 gaps and scrollbar clearance.
        let width = (available - (columns - 1) as f32) / columns as f32 - 78.;
        let view = crate::code::View::new(ui, id, count, columns, width, wrap, text);
        let mut selection = TextSelection::begin(ui, id.0, id.1, &view);
        let layout = &view.layout;
        // A collapsed list's old extent cannot be used to reveal a newly expanded row.
        let list = ui.key((document, columns, folds.is_full()), |ui| {
            ui.row().fill().gap(0).children(|ui| {
                let list =
                    ui.list(layout.len())
                        .row_height(ROW_HEIGHT)
                        .fill()
                        .row_key(|row| row)
                        .show(|ui, visual| {
                            let n = layout.line(visual);
                            let first = visual == layout.first(n);
                            let index = match source(n, 0) {
                                Ok((index, _)) => index,
                                Err(hidden) => {
                                    let label = cpui::t!("diff-hidden", count = hidden).to_string();
                                    let font = cpui::Font::ui(theme.font_size_sm);
                                    let metrics = ui.font_system().metrics(font);
                                    let open = ui
                                        .canvas(Sizing::FILL, ROW_HEIGHT)
                                        .aria_role(cpui::accesskit::Role::Button)
                                        .aria_label(&label)
                                        .keys(&[cpui::Key::Enter, cpui::Key::Space])
                                        .paint(|p| {
                                            let (w, h) = p.size();
                                            let hot = p.response().hovered()
                                                || p.response().focus_ring() > 0.;
                                            let bg = if hot {
                                                theme.muted.mix(theme.accent, 0.13)
                                            } else {
                                                theme.muted
                                            };
                                            let ink = if hot {
                                                theme.foreground
                                            } else {
                                                theme.muted_foreground
                                            };
                                            p.rect(Rect::new(0., 0., w, h), bg);
                                            p.icon(
                                                cpui::IconName::ChevronRight,
                                                Rect::new(12., (h - 14.) / 2., 14., 14.),
                                                ink,
                                            );
                                            p.text(
                                                font,
                                                (34., (h - metrics.ascent - metrics.descent) * 0.5),
                                                &label,
                                                ink,
                                            );
                                        });
                                    if open.hovered() {
                                        ui.set_cursor(cpui::CursorIcon::Pointer);
                                    }
                                    if open.clicked()
                                        || ui.key_pressed_on(&open, cpui::Key::Space)
                                        || ui.key_pressed_on(&open, cpui::Key::Enter)
                                    {
                                        expand = Some(n);
                                    }
                                    return;
                                }
                            };
                            let row = &diff.rows[index];
                            ui.row().fill().gap(1).children(|ui| {
                                if selectable {
                                    if first && row.kind != DiffRowKind::Context {
                                        if change_checkbox(
                                            ui,
                                            selected.contains(&index),
                                            hovered_line == Some(n),
                                        ) {
                                            toggled = Some(index);
                                        }
                                    } else {
                                        ui.row().w(24).children(|_| {});
                                    }
                                }
                                for column in 0..columns {
                                    let old = source(n, column).expect("visible source row").1;
                                    let (line, syntax, highlights, word) = if old {
                                        (
                                            row.old_line,
                                            &row.old_syntax,
                                            &row.old_highlight,
                                            palette.deleted_word,
                                        )
                                    } else {
                                        (
                                            row.new_line,
                                            &row.new_syntax,
                                            &row.new_highlight,
                                            palette.added_word,
                                        )
                                    };
                                    let value = text(n, column);
                                    let (sign, color, mut bg) = if value.is_none() {
                                        (
                                            "",
                                            theme.muted_foreground,
                                            theme.background.mix(palette.gutter, 0.35),
                                        )
                                    } else if row.kind == DiffRowKind::Context {
                                        (
                                            "",
                                            theme.muted_foreground,
                                            if single {
                                                theme.surface
                                            } else {
                                                theme.background
                                            },
                                        )
                                    } else if old {
                                        ("-", theme.danger, palette.deleted_bg)
                                    } else {
                                        ("+", theme.success, palette.added_bg)
                                    };
                                    if selectable && selected.contains(&index) {
                                        bg = bg.mix(theme.accent, 0.26);
                                    } else if highlighted
                                        .is_some_and(|rows| rows.binary_search(&index).is_ok())
                                    {
                                        bg = bg.mix(theme.accent, 0.09);
                                    }
                                    if pointed
                                        .is_some_and(|block| block.binary_search(&index).is_ok())
                                    {
                                        bg = bg.mix(theme.accent, 0.18);
                                    }
                                    let color = crate::theme::readable(color, bg);
                                    ui.row().fill().items_center().gap(6).px(6).bg(bg).children(
                                        |ui| {
                                            let raw =
                                                if old { &row.old_text } else { &row.new_text };
                                            let missing_ending = first
                                                && raw
                                                    .as_ref()
                                                    .is_some_and(|line| line.ending().is_empty());
                                            if let Some(number) = line.filter(|_| first) {
                                                ui.text(number)
                                                    .mono()
                                                    .text_sm()
                                                    .text_color(crate::theme::readable(
                                                        theme.muted_foreground,
                                                        bg,
                                                    ))
                                                    .w(if missing_ending { 30 } else { 36 })
                                                    .text_align(Align::End);
                                            } else {
                                                ui.text("").w(36);
                                            }
                                            if missing_ending {
                                                ui.text(format_args!("{sign}\\"))
                                                    .mono()
                                                    .text_sm()
                                                    .text_color(color)
                                                    .w(16)
                                                    .tooltip(cpui::t!("diff-no-newline"));
                                            } else {
                                                ui.text(if first { sign } else { "" })
                                                    .mono()
                                                    .text_color(color)
                                                    .w(10);
                                            }
                                            let value = value.unwrap_or("");
                                            selection.cell(
                                                ui,
                                                visual,
                                                column,
                                                text,
                                                Some((highlights, word)),
                                                |ui, part, range| {
                                                    code_text(
                                                        ui,
                                                        value,
                                                        part,
                                                        syntax,
                                                        highlights,
                                                        (bg, word),
                                                        range,
                                                    );
                                                },
                                            );
                                        },
                                    );
                                }
                            });
                        });
                if map {
                    show_minimap(ui, diff, &list, single, rows, layout);
                }
                list
            })
        });
        // Track the displayed line separately from the block. Unified replacements
        // have two display lines, and checked rows suppress only the block toolbar.
        let mut line_hover = None;
        if (selectable || !blocks.is_empty())
            && let Some((x, y)) = ui.input().pointer
        {
            let rect = list.rect();
            if x >= rect.x && x < rect.x + rect.w - 8. && y >= rect.y && y < rect.y + rect.h {
                let (top, offset) = ui.top_row(&list);
                let visual = top + ((y - rect.y + offset) / ROW_HEIGHT).floor() as usize;
                if visual < layout.len()
                    && let Ok((row, _)) = source(layout.line(visual), 0)
                {
                    if selectable && diff.rows[row].kind != DiffRowKind::Context {
                        line_hover = Some(layout.line(visual));
                    }
                    if (!selectable || selected.is_empty())
                        && let Some(index) = block_at(blocks, row)
                        && let Some(line) = block_start(diff, blocks[index][0], single)
                            .and_then(|line| rows.visible(line))
                    {
                        let dy =
                            layout.first(line).saturating_sub(top) as f32 * ROW_HEIGHT - offset;
                        let anchor = Rect::new(rect.x, rect.y + dy.max(0.), rect.w, ROW_HEIGHT);
                        if dy + ROW_HEIGHT <= rect.h {
                            hover = Some(HoveredHunk { index, anchor });
                        }
                    }
                }
            }
        }
        let current_hover = (line_hover, hover.as_ref().map(|h| h.index));
        if previous_hover != current_hover {
            ui.local_mut(hover_key, || (None, None), |s| *s = current_hover);
            ui.request_repaint();
        }
        let interacting = selection.finish(ui, &list, text);
        text_active = interacting || selection.has_selection();
        if interacting {
            // Keep the range tint but never overlay text or the copy command.
            hover = None;
        }
        view.finish(
            ui,
            &list,
            jump.and_then(|r| rows.visible(r)).filter(|&r| r < count),
        );
        list
    });
    if let Some(n) = expand {
        folds.expand(diff, single, n);
        ui.request_repaint();
    }
    if local {
        ui.local_mut(fold_key, FoldState::default, |s| *s = fallback);
    }
    if let Some(index) = toggled
        && !selected.remove(&index)
    {
        selected.insert(index);
    }
    PreviewResponse {
        list: response,
        hover,
        text_active,
    }
}

// Retain the gutter width and keyboard navigation even when the box is hidden.
fn change_checkbox(ui: &mut Ui<'_>, mut checked: bool, hovered: bool) -> bool {
    let label = if checked {
        cpui::t!("diff-unselect-line")
    } else {
        cpui::t!("diff-select-line")
    };
    ui.row()
        .w(24)
        .h_fill()
        .items_center()
        .px(4)
        .opacity(if checked || hovered { 1. } else { 0. })
        .focus_within(|s| s.opacity(1.))
        .children(|ui| {
            let toggle = ui
                .checkbox(&mut checked, "")
                .aria_label(&label)
                .tooltip(&label)
                .response();
            if toggle.clicked() && !checked {
                ui.clear_focus();
            }
            toggle.changed()
        })
}

pub fn block_start(diff: &Diff, start: usize, single: bool) -> Option<usize> {
    if !single {
        return Some(start);
    }
    let markers = diff.markers();
    let i = markers.binary_search_by_key(&start, |m| m.0).ok()?;
    Some(markers[i].1)
}

fn block_at(blocks: &[Vec<usize>], row: usize) -> Option<usize> {
    let index = blocks.partition_point(|b| b.last().is_none_or(|&end| end < row));
    (blocks.get(index)?.first()? <= &row).then_some(index)
}

fn show_minimap(
    ui: &mut Ui<'_>,
    diff: &Diff,
    list: &Response,
    unified: bool,
    rows: gitrill_model::diff::DisplayRows<'_>,
    layout: &crate::code::Layout,
) {
    let total = layout.len();
    if total == 0 {
        return;
    }
    let theme = ui.theme();
    let (first, offset) = ui.top_row(list);
    let visible = list.rect().h / ROW_HEIGHT;
    let map = ui
        .canvas(Sizing::Fixed(14.), Sizing::FILL)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(cpui::t!("diff-minimap"))
        .paint(|p| {
            let (w, h) = p.size();
            if h <= 0. {
                return;
            }
            let scale = h / total as f32;
            let view = (visible * scale).clamp(4f32.min(h), h);
            let top = ((first as f32 + offset / ROW_HEIGHT) * scale).clamp(0., h - view);
            p.rect(
                Rect::new(0., top, w, view),
                theme.surface.mix(theme.accent, 0.19),
            );
            let mut last = None;
            for &(index, display, kind) in diff.markers() {
                let Some(start) = rows.visible(if unified { display } else { index }) else {
                    continue;
                };
                let y = (layout.first(start) as f32 * scale).floor();
                if last == Some(y) {
                    continue;
                }
                last = Some(y);
                let color = match kind {
                    DiffRowKind::Added => theme.success,
                    DiffRowKind::Deleted => theme.danger,
                    _ => theme.accent,
                };
                let end = start
                    + if unified && kind == DiffRowKind::Replaced {
                        2
                    } else {
                        1
                    };
                let rows = (layout.first(end) - layout.first(start)) as f32;
                p.rect(
                    Rect::new(2., y, (w - 4.).max(1.), (scale * rows).max(1.).min(h - y)),
                    color,
                );
            }
            for y in [top, top + view - 1.] {
                p.rect(Rect::new(0., y, w, 1.), theme.accent);
            }
        });
    if map.clicked()
        && let Some((_, y)) = ui.pointer()
    {
        let rect = map.rect();
        let row = ((y - rect.y) / rect.h.max(1.) * total as f32 - visible / 2.).round() as usize;
        ui.set_top_row(
            list,
            row.min(total.saturating_sub(visible.ceil() as usize)),
            0.,
        );
    }
}

fn code_text(
    ui: &mut Ui<'_>,
    text: &str,
    part: Range<usize>,
    syntax: &[SyntaxSpan],
    highlights: &[Range<usize>],
    (line_bg, word_bg): (Color, Color),

    selected: Range<usize>,
) {
    let dark = ui.theme().is_dark();
    if (syntax.is_empty() && highlights.is_empty() && selected.is_empty()) || text.is_empty() {
        ui.text(&text[part]).mono().w_fill();
        return;
    }
    let syntax = &syntax[syntax.partition_point(|s| s.range.end <= part.start)..];
    let syntax = &syntax[..syntax.partition_point(|s| s.range.start < part.end)];
    let highlights = &highlights[highlights.partition_point(|s| s.end <= part.start)..];
    let highlights = &highlights[..highlights.partition_point(|s| s.start < part.end)];
    let mut boundaries = Vec::with_capacity(syntax.len() * 2 + highlights.len() * 2 + 2);
    if !selected.is_empty() {
        boundaries.extend([selected.start, selected.end]);
    }
    let theme = ui.theme();
    let selection_bg = crate::text_selection::selection_color(dark);
    boundaries.push(part.start);
    boundaries.push(part.end);
    for span in syntax {
        let start = span.range.start.max(part.start);
        let end = span.range.end.min(part.end);
        if start < end {
            boundaries.push(start);
            boundaries.push(end);
        }
    }
    for range in highlights {
        let start = range.start.max(part.start);
        let end = range.end.min(part.end);
        if start < end {
            boundaries.push(start);
            boundaries.push(end);
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    ui.rich_text::<()>(|runs| {
        for pair in boundaries.windows(2) {
            let start = pair[0];
            let end = pair[1];
            if start >= end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                continue;
            }
            let fg = syntax
                .iter()
                .find(|span| span.range.start <= start && span.range.end >= end)
                .and_then(|s| crate::syntax::color(s.kind, dark))
                .unwrap_or(theme.foreground);
            let fill = if selected.contains(&start) {
                Some(selection_bg)
            } else if highlights.iter().any(|r| r.start <= start && r.end >= end) {
                Some(word_bg)
            } else {
                None
            };
            runs.text(&text[start..end])
                .mono()
                .text_color(crate::theme::readable(fg, fill.unwrap_or(line_bg)));
        }
    })
    .w_fill();
}

#[test]
fn hover_maps_only_changed_rows_to_their_block() {
    let blocks = vec![vec![1, 2, 3], vec![5]];
    for (row, expected) in [None, Some(0), Some(0), Some(0), None, Some(1), None]
        .into_iter()
        .enumerate()
    {
        assert_eq!(block_at(&blocks, row), expected);
    }
}
