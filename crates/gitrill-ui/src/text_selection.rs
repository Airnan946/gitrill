//! Text selection across virtual list rows. Store document positions, never widget IDs:
//! list cells are recycled as the viewport scrolls.
use crate::code::View;
use cpui::{CursorIcon, Font, Key, Response, TextDirection, Ui};
use std::ops::Range;

#[derive(Clone, Copy, Default, PartialEq)]
struct Span {
    column: usize,
    anchor: (usize, usize),
    end: (usize, usize),
    dragging: bool,
}

impl Span {
    fn range(self, row: usize, len: usize) -> Range<usize> {
        let (start, end) = (self.anchor.min(self.end), self.anchor.max(self.end));
        if row < start.0 || row > end.0 {
            return 0..0;
        }
        let a = if row == start.0 { start.1.min(len) } else { 0 };
        let b = if row == end.0 { end.1.min(len) } else { len };
        a..b
    }
}

pub struct TextSelection<'a> {
    view: &'a View,
    key: (usize, usize),
    span: Option<Span>,
    previous: Option<Span>,
    started: bool,
    // Geometry from the same layout as the pointer event.
    cell: Option<(usize, cpui::Rect)>,
    size: f32,
}

impl<'v> TextSelection<'v> {
    pub fn begin(ui: &mut Ui<'_>, document: usize, mode: usize, view: &'v View) -> Self {
        let key = (document, mode);
        let previous = ui.local(("line-selection", key), || None::<Span>);
        let span = if ui.key_pressed(Key::Escape) {
            None
        } else {
            previous
        };
        Self {
            key,
            view,
            span,
            previous,
            started: false,
            cell: None,
            size: ui.theme().font_size,
        }
    }

    pub(crate) fn cell<'a>(
        &mut self,
        ui: &mut Ui<'_>,
        row: usize,
        column: usize,
        line: impl Fn(usize, usize) -> Option<&'a str>,
        words: Option<(&[Range<usize>], cpui::Color)>,
        draw: impl FnOnce(&mut Ui<'_>, Range<usize>, Range<usize>),
    ) {
        let visual = row;
        let row = self.view.layout.line(visual);
        let text = line(row, column).unwrap_or_default();
        let fragment = self.view.layout.part(visual, column, text.len());
        let x = self.view.layout.offset(self.view.x, column);
        let font = Font::mono(self.size);
        let selected = self
            .span
            .filter(|s| s.column == column)
            .map_or(0..0, |s| s.range(row, text.len()));
        let (_, r) = ui
            .row()
            .fill()
            .overflow_hidden()
            .children_with_response(|ui| {
                let mut part = fragment.clone();
                let mut shift = x;
                let width = ui.available_width();
                // Bound shaping and syntax work to the visible slice on very long lines.
                if part.len() > 256 && part.len() == text.len() {
                    let fonts = ui.font_system();
                    let ascii = text.is_ascii() && !text.contains('\t');
                    let cell = fonts.measure(font, "M");
                    let at = |px: f32| {
                        if ascii {
                            ((px / cell).round() as usize).min(text.len())
                        } else {
                            fonts.index_at(font, text, TextDirection::Ltr, px)
                        }
                    };
                    part.start = at((x - 32.).max(0.));
                    part.end = at(x + width + 32.).max(part.start);
                    shift -= if ascii {
                        cell * part.start as f32
                    } else {
                        fonts.caret_x(font, text, TextDirection::Ltr, part.start)
                    };
                }
                let selected = selected.start.max(part.start)..selected.end.min(part.end);
                let inner_width =
                    (width + 64.).max(ui.font_system().measure(font, &text[part.clone()]) + 16.);
                ui.row()
                    .w(inner_width)
                    .h_fill()
                    .items_center()
                    .translate(-shift, 0.)
                    .children(|ui| {
                        let marks = words.filter(|(ranges, _)| !ranges.is_empty());
                        if selected.is_empty() && marks.is_none() {
                            draw(ui, part, selected);
                            return;
                        }
                        // Measure exactly the clipped fragment used for glyphs. Syntax runs
                        // never split a background. Adjacent visual rows can share an edge.
                        let fonts = ui.font_system();
                        let pixels = |s: &str, part: &Range<usize>, range: &Range<usize>| {
                            let start = range.start.max(part.start);
                            let end = range.end.min(part.end);
                            if start >= end {
                                return None;
                            }
                            let slice = &s[part.clone()];
                            let at =
                                |i| fonts.caret_x(font, slice, TextDirection::Ltr, i - part.start);
                            let (a, b) = (at(start), at(end));
                            Some(a.min(b)..a.max(b))
                        };
                        let neighbor = |v: usize| {
                            let span = self.span?;
                            let layout = &self.view.layout;
                            if v >= layout.len() {
                                return None;
                            }
                            let n = layout.line(v);
                            let s = line(n, column)?;
                            let other = layout.part(v, column, s.len());
                            let mut extent = pixels(s, &other, &span.range(n, s.len()))?;
                            extent.start -= x - shift;
                            extent.end -= x - shift;
                            Some(extent)
                        };
                        let selection = pixels(text, &part, &selected).map(|extent| {
                            (
                                extent,
                                visual.checked_sub(1).and_then(neighbor),
                                neighbor(visual + 1),
                            )
                        });
                        let words = marks.map(|(ranges, bg)| {
                            (
                                ranges
                                    .iter()
                                    .filter_map(|r| pixels(text, &part, r))
                                    .collect::<Vec<_>>(),
                                bg,
                            )
                        });
                        ui.stack().fill().children(|ui| {
                            ui.canvas(cpui::Sizing::FILL, cpui::Sizing::FILL)
                                .pointer_events_none()
                                .paint(|p| {
                                    let height = p.size().1;
                                    if let Some((words, bg)) = words {
                                        for r in words {
                                            p.rounded(
                                                cpui::Rect::new(
                                                    r.start,
                                                    0.,
                                                    r.end - r.start,
                                                    height,
                                                ),
                                                3.5,
                                                bg,
                                            );
                                        }
                                    }
                                    if let Some((r, above, below)) = selection {
                                        paint_selection(p, r, above, below);
                                    }
                                });
                            ui.row()
                                .fill()
                                .items_center()
                                .children(|ui| draw(ui, part, selected));
                        });
                    });
            });
        let rect = r.rect();
        if r.hovered() {
            ui.set_cursor(CursorIcon::Text);
        }
        if ui.input().pressed
            && r.pressed()
            && let Some((x, _)) = ui.pointer()
        {
            ui.clear_focus();
            let at = fragment.start
                + ui.font_system().index_at(
                    Font::mono(self.size),
                    &text[fragment],
                    TextDirection::Ltr,
                    x - rect.x + self.view.layout.offset(self.view.x, column),
                );
            // A press in the other pane can follow a cell from the previous selection.
            self.cell = None;
            self.started = true;
            self.span = Some(Span {
                column,
                anchor: (row, at),
                end: (row, at),
                dragging: true,
            });
        }
        if self.cell.is_none() && rect.h > 0. && self.span.is_some_and(|s| s.column == column) {
            self.cell = Some((visual, rect));
        }
        if r.clicks() >= 2
            && let Some(s) = &mut self.span
            && s.column == column
        {
            let mut range = 0..text.len();
            if r.clicks() == 2 {
                let at = s.anchor.1.min(text.len());
                let word = |c: char| c.is_alphanumeric() || c == '_';
                range.start = text[..at]
                    .char_indices()
                    .rev()
                    .find(|&(_, c)| !word(c))
                    .map_or(0, |(i, c)| i + c.len_utf8());
                range.end = at + text[at..].find(|c| !word(c)).unwrap_or(text.len() - at);
            }
            s.anchor = (row, range.start);
            s.end = (row, range.end);
            s.dragging = false;
        }
    }

    pub fn line<'a>(
        &mut self,
        ui: &mut Ui<'_>,
        row: usize,
        column: usize,
        line: impl Fn(usize, usize) -> Option<&'a str> + Copy,
    ) {
        let text = line(self.view.layout.line(row), column).unwrap_or_default();
        self.cell(ui, row, column, line, None, |ui, part, _| {
            ui.text(&text[part]).mono().w_fill();
        });
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.span.is_some_and(|s| s.anchor != s.end)
    }

    /// Returns whether the user is dragging or interacting with the copy menu.
    pub fn finish<'a>(
        &mut self,
        ui: &mut Ui<'_>,
        list: &Response,
        line: impl Fn(usize, usize) -> Option<&'a str>,
    ) -> bool {
        let count = self.view.layout.len();
        // A primary press on the menu belongs to the menu, not a new selection.
        let menu = self
            .span
            .filter(|s| s.anchor != s.end && !s.dragging)
            .and_then(|_| {
                ui.context_menu(list).children(|ui| {
                    ui.menu_item(cpui::t!("preview-copy"))
                        .shortcut(cpui::Shortcut::command('c'))
                        .clicked()
                })
            });
        if ui.input().pressed && menu.is_none() && !self.started {
            self.span = None;
        }
        if let Some(s) = &mut self.span {
            if s.dragging
                && let Some((n, rect)) = self.cell
                && let Some((x, y)) = ui.pointer()
                && count > 0
            {
                let view = list.rect();
                let top = view.y;
                let bottom = top + view.h;
                let dy = (y.clamp(top, (bottom - 0.1).max(top)) - rect.y) / rect.h;
                let row = (n as isize + dy.floor() as isize).clamp(0, count as isize - 1) as usize;
                let logical = self.view.layout.line(row);
                let text = line(logical, s.column).unwrap_or_default();
                let part = self.view.layout.part(row, s.column, text.len());
                let offset = part.start
                    + ui.font_system().index_at(
                        Font::mono(self.size),
                        &text[part],
                        TextDirection::Ltr,
                        (x - rect.x + self.view.layout.offset(self.view.x, s.column)).max(0.),
                    );
                s.end = (logical, offset);
                if ui.input().down {
                    let outside = x - x.clamp(rect.x, rect.x + rect.w);
                    self.view.pan_selection(ui, s.column, outside);
                }
                if ui.input().down && (y < top || y > bottom) {
                    let (first, offset) = ui.top_row(list);
                    let next = if y < top {
                        first.saturating_sub(1)
                    } else {
                        (first + 1).min(count - 1)
                    };
                    if next != first && (y < top || row + 1 < count) {
                        ui.set_top_row(list, next, offset);
                        ui.request_repaint();
                    }
                }
            }
            if !ui.input().down {
                s.dragging = false;
            }
            if s.anchor != s.end && (menu == Some(true) || ui.key_pressed(Key::Copy)) {
                let mut result = String::new();
                let mut newline = false;
                for row in s.anchor.0.min(s.end.0)..=s.anchor.0.max(s.end.0) {
                    if let Some(text) = line(row, s.column)
                        && let Some(part) = text.get(s.range(row, text.len()))
                    {
                        if newline {
                            result.push('\n');
                        }
                        result.push_str(part);
                        newline = true;
                    }
                }
                ui.take_key(Key::Copy);
                ui.copy_text(result);
            }
        }
        if self.previous != self.span {
            ui.request_repaint();
        }
        ui.local_mut(
            ("line-selection", self.key),
            || None::<Span>,
            |slot| *slot = self.span,
        );
        menu.is_some() || self.span.is_some_and(|s| s.dragging)
    }
}

pub(crate) fn selection_color(dark: bool) -> cpui::Color {
    cpui::Color::hex(if dark { 0x075e91 } else { 0xcce4ff })
}

fn paint_selection(
    p: &mut cpui::Painter<'_>,
    r: Range<f32>,
    above: Option<Range<f32>>,
    below: Option<Range<f32>>,
) {
    let h = p.size().1;
    let fill = selection_color(p.theme().is_dark());
    let touches = |s: &Range<f32>| r.start.max(s.start) < r.end.min(s.end);
    let top = above.filter(touches);
    let bottom = below.filter(touches);
    let corners = |side: &Option<Range<f32>>| {
        let left = side
            .as_ref()
            .map_or(4., |s| (s.start - r.start).clamp(0., 4.));
        let right = side.as_ref().map_or(4., |s| (r.end - s.end).clamp(0., 4.));
        [left, right]
    };
    let [tl, tr] = corners(&top);
    let [bl, br] = corners(&bottom);
    p.rounded(
        cpui::Rect::new(r.start, 0., r.end - r.start, h),
        [tl, tr, br, bl],
        fill,
    );
    for (neighbor, y, dy) in [(top, 0., 1.), (bottom, h, -1.)] {
        let Some(other) = neighbor else { continue };
        // A rounded path is antialiased even along its straight edges. Cover
        // the shared segment with a solid rectangle, clipped to the text cell.
        let start = r.start.max(other.start);
        let end = r.end.min(other.end);
        p.rect(cpui::Rect::new(start, y - 1., end - start, 2.), fill);
        // Join the wider row with a concave arc in the same solid fill.
        for (x, dx, space) in [
            (r.start, -1., r.start - other.start),
            (r.end, 1., other.end - r.end),
        ] {
            let radius = (space * 0.5).min(4.);
            if radius <= 0. {
                continue;
            }
            let mut path = cpui::Path::new();
            path.move_to(x, y + radius * dy)
                .quad_to(x, y, x + radius * dx, y)
                .line_to(x, y)
                .close();
            p.fill_path(&path, cpui::FillRule::NonZero, fill);
        }
    }
}
