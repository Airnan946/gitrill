//! Virtual code rows. Byte offsets always refer to the source, including after reflow.
use cpui::{Font, Rect, Response, Sizing, Ui};
use std::{ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub struct Layout {
    // Only wrapped views need an index. Each extra row belongs to both panes.
    starts: Vec<usize>,
    fragments: Vec<[Range<usize>; 2]>,
    count: usize,
    limits: [f32; 2],
}

impl Layout {
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    pub fn first(&self, line: usize) -> usize {
        self.starts
            .get(line)
            .copied()
            .unwrap_or(line)
            .min(self.count)
    }
    pub fn line(&self, row: usize) -> usize {
        if self.starts.is_empty() {
            row
        } else {
            self.starts
                .partition_point(|&start| start <= row)
                .saturating_sub(1)
        }
    }
    pub fn part(&self, row: usize, side: usize, len: usize) -> Range<usize> {
        self.fragments
            .get(row)
            .map_or(0..len, |pair| pair[side].clone())
    }
    pub fn offset(&self, x: f32, side: usize) -> f32 {
        x.min(self.limits[side])
    }

    fn build<'a>(
        ui: &Ui<'_>,
        lines: usize,
        columns: usize,
        width: f32,
        wrap: bool,
        text: impl Fn(usize, usize) -> Option<&'a str>,
    ) -> Self {
        let mut layout = Self::default();
        let font = Font::mono(ui.theme().font_size);
        let fonts = ui.font_system();
        let cell = fonts.measure(font, "M");
        let mut parts = [Vec::new(), Vec::new()];
        for line in 0..lines {
            for (side, pieces) in parts.iter_mut().enumerate().take(columns) {
                pieces.clear();
                let s = text(line, side).unwrap_or("");
                let ascii = s.is_ascii() && !s.contains('\t');
                let size = if ascii {
                    cell * s.len() as f32
                } else {
                    fonts.measure(font, s)
                };
                if !wrap {
                    layout.limits[side] = layout.limits[side].max(size - width);
                } else if size <= width {
                    pieces.push(0..s.len());
                } else if ascii {
                    let step = (width / cell).floor().max(1.) as usize;
                    let mut start = 0;
                    while start < s.len() {
                        let mut end = (start + step).min(s.len());
                        // Prefer a nearby separator, but keep long tokens and indentation moving.
                        if end < s.len() {
                            let from = start + step * 2 / 3;
                            if let Some(n) = s[from..end].rfind([' ', ',', ';', '/', '.']) {
                                end = from + n + 1;
                            }
                        }
                        pieces.push(start..end);
                        start = end;
                    }
                } else {
                    let (mut start, mut used) = (0, 0.);
                    let mut boundary = None;
                    for (i, g) in s.grapheme_indices(true) {
                        let advance = fonts.measure(font, g);
                        if used + advance > width && i > start {
                            let (end, consumed) = boundary
                                .take()
                                .filter(|&(_, w)| {
                                    w >= width * 2. / 3. && used - w + advance <= width
                                })
                                .unwrap_or((i, used));
                            pieces.push(start..end);
                            start = end;
                            used -= consumed;
                        }
                        used += advance;
                        if matches!(g, " " | "\t" | "," | ";" | "/" | ".") {
                            boundary = Some((i + g.len(), used));
                        }
                    }
                    pieces.push(start..s.len());
                }
            }
            if wrap {
                layout.starts.push(layout.fragments.len());
                for n in 0..parts[0].len().max(parts[1].len()) {
                    layout.fragments.push(std::array::from_fn(|side| {
                        let end = parts[side].last().map_or(0, |p| p.end);
                        parts[side].get(n).cloned().unwrap_or(end..end)
                    }));
                }
            }
        }
        layout.count = if wrap { layout.fragments.len() } else { lines };
        if wrap {
            layout.starts.push(layout.count);
        }
        layout
    }
}

#[derive(Default)]
struct State {
    geometry: Option<(u32, u32, bool)>,
    layout: Rc<Layout>,
    x: f32,
    grab: Option<f32>,
}

pub struct View {
    pub layout: Rc<Layout>,
    pub x: f32,
    width: f32,
    key: (usize, usize, usize),
    previous: Option<Rc<Layout>>,
}

impl View {
    /// Call inside a fixed viewport. Width excludes the sticky gutter and scrollbar clearance.
    pub fn new<'a>(
        ui: &mut Ui<'_>,
        id: (usize, usize),
        lines: usize,
        columns: usize,
        width: f32,
        wrap: bool,
        text: impl Fn(usize, usize) -> Option<&'a str>,
    ) -> Self {
        let width = width.floor().max(1.);
        let key = (id.0, id.1, lines);
        let geometry = (width.to_bits(), ui.theme().font_size.to_bits(), wrap);
        let (mut layout, changed, mut x) = ui.local_mut(("code", key), State::default, |s| {
            (s.layout.clone(), s.geometry != Some(geometry), s.x)
        });
        let previous = changed.then(|| layout.clone()).filter(|l| !l.is_empty());
        if changed {
            layout = Rc::new(Layout::build(ui, lines, columns, width, wrap, text));
            ui.local_mut(("code", key), State::default, |s| {
                s.layout = layout.clone();
                s.geometry = Some(geometry);
                s.grab = None;
                if !wrap {
                    x = x.min(layout.limits[0].max(layout.limits[1]));
                    s.x = x;
                }
            });
        }
        Self {
            layout,
            x,
            key,
            width,
            previous,
        }
    }

    pub(crate) fn pan_selection(&self, ui: &mut Ui<'_>, side: usize, delta: f32) {
        if delta == 0. || self.layout.limits[side] == 0. {
            return;
        }
        let next = (self.layout.offset(self.x, side) + delta.clamp(-28., 28.))
            .clamp(0., self.layout.limits[side]);
        if next != self.layout.offset(self.x, side) {
            ui.local_mut(("code", self.key), State::default, |s| s.x = next);
            ui.request_repaint();
        }
    }

    pub fn finish(&self, ui: &mut Ui<'_>, list: &Response, jump: Option<usize>) {
        if let Some(line) = jump {
            ui.scroll_to_row(list, self.layout.first(line));
        } else if let Some(old) = &self.previous {
            let (row, offset) = ui.top_row(list);
            let line = old.line(row.min(old.len() - 1));
            let side = usize::from(old.part(row, 1, 0).start > old.part(row, 0, 0).start);
            let byte = old.part(row, side, 0).start;
            let target = (self.layout.first(line)..self.layout.first(line + 1))
                .find(|&r| self.layout.part(r, side, 0).end > byte)
                .unwrap_or(self.layout.first(line));
            ui.set_top_row(list, target, offset);
        }
        let max = self.layout.limits[0].max(self.layout.limits[1]);
        if max <= 0. {
            return;
        }
        let ratio = self.width / (self.width + max);
        let thumb = |w: f32| (ratio * w).max(28.).min(w);
        let theme = ui.theme();
        let bar = ui.canvas(Sizing::FILL, 12.).track_pointer().paint(|p| {
            let w = p.size().0;
            let x = (w - thumb(w)) * self.x / max;
            let hot = p.response().hovered() || p.response().pressed();
            p.rounded(
                Rect::new(x, 3., thumb(w), 6.),
                3.,
                theme
                    .surface
                    .mix(theme.muted_foreground, if hot { 0.85 } else { 0.5 }),
            );
        });
        let mut x = ui.local_mut(("code", self.key), State::default, |s| s.x);
        let input = ui.input();
        if list.hovered() || bar.hovered() {
            x += input.scroll_x;
            if bar.hovered() {
                x += input.scroll;
            }
        }
        let (down, press) = (input.down, input.pressed);
        let pointer = ui.pointer();
        ui.local_mut(("code", self.key), State::default, |s| {
            let w = bar.rect().w;
            let track = (w - thumb(w)).max(1.);
            if let Some((px, _)) = pointer {
                let px = px - bar.rect().x;
                if press && bar.pressed() {
                    let grab = px - self.x / max * track;
                    s.grab = Some(if (0.0..=thumb(w)).contains(&grab) {
                        grab
                    } else {
                        thumb(w) / 2.
                    });
                }
                if let Some(grab) = s.grab {
                    x = (px - grab) / track * max;
                }
            }
            if !down {
                s.grab = None;
            }
            s.x = x.clamp(0., max);
        });
        if x.clamp(0., max) != self.x {
            ui.request_repaint();
        }
    }
}

/// Read-only conflict sources share a single virtual list, even when one is empty.
pub fn sources(ui: &mut Ui<'_>, left: &str, right: Option<&str>, wrap: bool) {
    source_list(ui, left, right, wrap, 12., [ui.theme().background; 2]);
}

pub const CONFLICT_GUTTER: f32 = 136.;

pub fn conflict_colors(t: &cpui::Theme) -> [cpui::Color; 2] {
    [
        crate::theme::selection_ink(t),
        crate::theme::readable(t.success, t.surface),
    ]
}

/// Keep the controls fixed between the two sources while their text scrolls together.
pub fn conflict_sources(
    ui: &mut Ui<'_>,
    left: &str,
    right: &str,
    wrap: bool,
    controls: impl FnOnce(&mut Ui<'_>),
) {
    let gutter = CONFLICT_GUTTER;
    ui.stack().fill().children(|ui| {
        let t = ui.theme();
        let backgrounds = conflict_colors(&t).map(|ink| t.surface.mix(ink, 0.11));
        ui.row().fill().gap(gutter).children(|ui| {
            for color in backgrounds {
                ui.column().fill().rounded_md().bg(color).children(|_| {});
            }
        });
        source_list(ui, left, Some(right), wrap, gutter, backgrounds);
        ui.row().fill().justify_center().children(|ui| {
            ui.column()
                .w(gutter)
                .h_fill()
                .px(8)
                .gap(6)
                .children(controls);
        });
    });
}

fn source_list(
    ui: &mut Ui<'_>,
    left: &str,
    right: Option<&str>,
    wrap: bool,
    gap: f32,
    backgrounds: [cpui::Color; 2],
) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    (left, right).hash(&mut hasher);
    let id = hasher.finish() as usize;
    let columns = if right.is_some() { 2 } else { 1 };
    let lines = [left, right.unwrap_or("")].map(|s| s.lines().collect::<Vec<_>>());
    let count = lines[0].len().max(lines[1].len());
    let text = |row: usize, side: usize| lines[side].get(row).copied();
    ui.column().fill().gap(0).children(|ui| {
        let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32 - 30.;
        let view = View::new(ui, (id, 4), count, columns, width, wrap, text);
        let mut selection = crate::text_selection::TextSelection::begin(ui, id, 4, &view);
        let list = ui
            .list(view.layout.len())
            .row_height(24)
            .fill()
            .show(|ui, row| {
                ui.row().fill().gap(gap).children(|ui| {
                    for (side, bg) in backgrounds.iter().enumerate().take(columns) {
                        ui.row().fill().px(10).bg(*bg).children(|ui| {
                            selection.line(ui, row, side, text);
                        });
                    }
                });
            });
        selection.finish(ui, &list, text);
        view.finish(ui, &list, None);
    });
}
