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
    // Geometry from the same layout as the pointer event.
    cell: Option<(usize, cpui::Rect)>,
    size: f32,
}

impl<'v> TextSelection<'v> {
    pub fn begin(ui: &mut Ui<'_>, document: usize, mode: usize, view: &'v View) -> Self {
        let key = (document, mode);
        let previous = ui.local(("line-selection", key), || None::<Span>);
        let span = if ui.input().pressed || ui.key_pressed(Key::Escape) {
            None
        } else {
            previous
        };
        Self {
            key,
            view,
            span,
            previous,
            cell: None,
            size: ui.theme().font_size,
        }
    }

    pub fn cell(
        &mut self,
        ui: &mut Ui<'_>,
        row: usize,
        column: usize,
        text: &str,
        draw: impl FnOnce(&mut Ui<'_>, Range<usize>, Range<usize>),
    ) {
        let visual = row;
        let row = self.view.layout.line(visual);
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
                    .children(|ui| draw(ui, part, selected));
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

    pub fn line(&mut self, ui: &mut Ui<'_>, row: usize, text: &str) {
        self.cell(ui, row, 0, text, |ui, part, selected| {
            plain(ui, text, part, selected);
        });
    }

    pub fn finish<'a>(
        &mut self,
        ui: &mut Ui<'_>,
        list: &Response,
        line: impl Fn(usize, usize) -> Option<&'a str>,
    ) {
        let count = self.view.layout.len();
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
            if s.anchor != s.end && ui.key_pressed(Key::Copy) {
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
    }
}

pub(crate) fn plain(ui: &mut Ui<'_>, text: &str, part: Range<usize>, selected: Range<usize>) {
    if selected.is_empty() {
        ui.text(&text[part]).mono().w_fill();
    } else {
        let bg = ui.theme().selection;
        ui.rich_text::<()>(|runs| {
            runs.text(&text[part.start..selected.start]).mono();
            runs.text(&text[selected.clone()]).mono().bg(bg);
            runs.text(&text[selected.end..part.end]).mono();
        })
        .w_fill();
    }
}
