//! Shared compact rows for local changes, commit details, stashes and comparisons.
use super::*;
use cpui::{Color, Font, Metrics, Painter, Rect, Response};
use gitrill_model::commit::FileStats;
use inspector::Read;

pub(super) const HEIGHT: f32 = 24.;
const MARK_FONT: Font = Font::ui(10.).bold();

#[derive(Default)]
pub(crate) struct LocalStats(Read<[FileStats; 2]>);

impl LocalStats {
    pub(super) fn poll(
        &mut self,
        ui: &Ui<'_>,
        snapshot: &gitrill_state::RepoSnapshot,
        config: &GitDefaults,
    ) {
        if matches!(self.0, Read::Idle) && !snapshot.changes.is_empty() {
            let info = snapshot.info.clone();
            let config = config.clone();
            let staged = snapshot
                .changes
                .iter()
                .any(|c| c.index != ChangeState::None);
            let unstaged = snapshot
                .changes
                .iter()
                .any(|c| !matches!(c.worktree, ChangeState::None | ChangeState::Untracked));
            self.0.cancellable(&ui.waker(), move |token| {
                let git = discover_git(config)
                    .map_err(|e| e.to_string())?
                    .with_cancel(token);
                let read = |needed: bool, cached: bool| {
                    if needed {
                        git.local_stats(&info, cached).unwrap_or_default()
                    } else {
                        FileStats::new()
                    }
                };
                Ok([read(unstaged, false), read(staged, true)])
            });
        }
        self.0.poll();
    }

    pub(super) fn get(&self, staged: bool, path: &str) -> Option<(usize, usize)> {
        match &self.0 {
            Read::Ready(stats) => stats[usize::from(staged)].get(path).copied(),
            _ => None,
        }
    }
}

fn glyph(p: &mut Painter<'_>, x: f32, metrics: Metrics, name: &str, state: ChangeState) {
    let t = *p.theme();
    let icon = Rect::new(x, 4., 16., 16.);
    if state == ChangeState::Conflicted {
        p.icon(I::Warning, icon, t.danger);
        return;
    }
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let (mark, light, dark) = match ext.to_ascii_lowercase().as_str() {
        "rs" => ("RS", 0xb64a12, 0xff975b),
        "ts" | "tsx" => ("TS", 0x2168b6, 0x67aeff),
        "js" | "jsx" => ("JS", 0x876200, 0xf1d560),
        "md" => ("#", 0x296da7, 0x93bce2),
        "py" => ("Py", 0x246e94, 0x81c9f8),
        "go" => ("Go", 0x007a8b, 0x67d8eb),
        "json" | "toml" | "yaml" | "yml" => ("{}", 0x805301, 0xe4bf72),
        "css" | "scss" => ("#", 0x71409f, 0xc6a0f6),
        _ => {
            p.icon(I::FileCode, icon, t.muted_foreground);
            return;
        }
    };
    // CPUI centers capitals in the line box. Include the descending y in Py.
    let tail = if mark == "Py" { metrics.descent } else { 0. };
    let mark_y = (HEIGHT - metrics.ascent - metrics.descent - tail) * 0.5;
    p.text(
        MARK_FONT,
        (x + (icon.w - p.measure(MARK_FONT, mark)) / 2., mark_y),
        mark,
        Color::hex(if t.is_dark() { dark } else { light }),
    );
}

// Retain the nearest directories when space is limited. Measure shaped text so
// CJK names and proportional digits never run into the right-hand columns.
pub(crate) fn fit(p: &Painter<'_>, font: Font, text: &str, width: f32, suffix: bool) -> String {
    if p.measure(font, text) <= width {
        return text.into();
    }
    let mut out = String::new();
    let mut lo = 0;
    let mut hi = text.chars().count();
    while lo < hi {
        let n = (lo + hi) / 2;
        let candidate = if suffix {
            let start = text
                .char_indices()
                .rev()
                .nth(n)
                .map_or(0, |(i, c)| i + c.len_utf8());
            format!("…{}", &text[start..])
        } else {
            let end = text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
            format!("{}…", &text[..end])
        };
        if p.measure(font, &candidate) <= width {
            out = candidate;
            lo = n + 1;
        } else {
            hi = n;
        }
    }
    if suffix && let Some(slash) = out.find('/') {
        return format!("…{}", &out[slash..]);
    }
    out
}

pub(super) struct FileRow<'a> {
    pub path: &'a str,
    pub state: ChangeState,
    pub depth: Option<usize>,
    pub active: bool,
    pub counts: Option<(usize, usize)>,
}

impl FileRow<'_> {
    pub(super) fn show(&self, ui: &mut Ui<'_>, label: &str, actions: bool) -> (Response, bool) {
        let pointer = ui.input().pointer;
        let mark_metrics = ui.font_system().metrics(MARK_FONT);
        let name_y = crate::history::center_text(ui, Font::ui(13.), HEIGHT);
        let small_y = crate::history::center_text(ui, Font::ui(12.), HEIGHT);
        let mut hover = false;
        let r = ui
            .canvas(Sizing::FILL, HEIGHT)
            .aria_role(cpui::accesskit::Role::Button)
            .aria_label(label)
            .keys(&[Key::Enter, Key::Space])
            .paint(|p| {
                let rect = p.response().rect();
                // The action buttons sit above the row and take over its pointer events.
                hover = p.response().hovered()
                    || (actions
                        && pointer.is_some_and(|(x, y)| {
                            x >= rect.x && x < rect.x + rect.w && y >= rect.y && y < rect.y + rect.h
                        }));
                let w = p.size().0;
                let t = *p.theme();
                let blue = gitrill_ui::theme::selection_ink(&t);
                let bg = if self.active {
                    t.surface
                        .mix(t.accent, if t.is_dark() { 0.26 } else { 0.13 })
                } else if hover {
                    t.surface.mix(t.foreground, 0.06)
                } else {
                    t.surface
                };
                if self.active || hover {
                    p.rounded(Rect::new(0., 1., w, HEIGHT - 2.), 6., bg);
                }
                let color = match self.state {
                    ChangeState::Added | ChangeState::Untracked => t.success,
                    ChangeState::Deleted | ChangeState::Conflicted => t.danger,
                    ChangeState::None => t.foreground,
                    _ => blue,
                };
                let color = gitrill_ui::theme::readable(color, bg);
                let (dir, name) = self.path.rsplit_once('/').unwrap_or(("", self.path));
                let x = self
                    .depth
                    .map_or(5., |depth| 18. + depth.min(8) as f32 * 14.);
                glyph(p, x, mark_metrics, name, self.state);
                let x = x + 21.;
                let small = Font::ui(12.);
                let mut right = w - 6.;
                if actions && hover {
                    right -= 46.;
                } else if self.state != ChangeState::None {
                    p.text(small, (w - 18., small_y), self.state.badge(), color);
                    right = w - 25.;
                    if let Some((a, d)) = self.counts {
                        let plus = format!("+{a}");
                        let minus = format!("−{d}");
                        let dx = right - p.measure(small, &minus);
                        let ax = dx - 5. - p.measure(small, &plus);
                        if ax >= x + p.measure(Font::ui(13.), name).min(164.) + 8. {
                            p.text(
                                small,
                                (dx, small_y),
                                minus,
                                gitrill_ui::theme::readable(t.danger, bg),
                            );
                            p.text(
                                small,
                                (ax, small_y),
                                plus,
                                gitrill_ui::theme::readable(t.success, bg),
                            );
                            right = ax - 7.;
                        }
                    }
                }
                let font = Font::ui(13.);
                let name = fit(p, font, name, right - x, true);
                let start = x + p.measure(font, &name) + 7.;
                p.text(font, (x, name_y), name, color);
                if self.depth.is_none() && !dir.is_empty() && right - start > 19. {
                    let dir = fit(p, small, dir, right - start, true);
                    let muted = gitrill_ui::theme::readable(t.muted_foreground, bg);
                    p.text(small, (start, small_y), dir, muted);
                }
            });
        ui.tooltip(&r, self.path);
        (r, hover)
    }
}

pub(super) enum Action {
    StageToggle,
    Discard,
}

pub(super) fn actions(
    ui: &mut Ui<'_>,
    path: &str,
    staged: bool,
    hint: &str,
    hover: bool,
    busy: bool,
) -> Option<Action> {
    ui.row().fill().gap(0).children(|ui| {
        ui.spacer();
        let mut selected = None;
        if hover && !staged {
            let discard = t!("diff-discard-file").to_string();
            if action(
                ui,
                &format!("{discard} {path}"),
                &discard,
                I::Undo,
                true,
                busy,
            ) {
                selected = Some(Action::Discard);
            }
        }
        // Keep the same focus target as the discard button appears and disappears.
        let icon = if staged { I::Minus } else { I::Plus };
        if ui.key("stage", |ui| {
            action(ui, &format!("{hint} {path}"), hint, icon, hover, busy)
        }) {
            selected = Some(Action::StageToggle);
        }
        selected
    })
}

fn action(ui: &mut Ui<'_>, label: &str, hint: &str, icon: I, visible: bool, busy: bool) -> bool {
    let r = ui
        .canvas(24, HEIGHT)
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(label)
        .keys(&[Key::Enter, Key::Space])
        .paint(|p| {
            let r = p.response();
            if visible || r.hovered() || r.focused() {
                let t = *p.theme();
                if r.focused() && !visible {
                    p.rounded(Rect::new(0., 1., 24., 22.), 5., t.surface);
                }
                if r.hovered() && !busy {
                    p.rounded(
                        Rect::new(1., 2., 22., 20.),
                        5.,
                        t.surface.mix(t.foreground, 0.12),
                    );
                }
                p.icon(
                    icon,
                    Rect::new(4., 4., 16., 16.),
                    if busy {
                        t.muted_foreground
                    } else {
                        t.foreground
                    },
                );
            }
        });
    ui.tooltip(&r, hint);
    !busy && sidebar::activated(ui, &r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui_test::{Harness, Setup};

    struct Sample(&'static str);

    impl App for Sample {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            FileRow {
                path: self.0,
                state: ChangeState::Modified,
                depth: None,
                active: true,
                counts: None,
            }
            .show(ui, self.0, false);
        }
    }

    #[test]
    fn file_marks_are_centered_at_each_scale() {
        for (scale, theme) in [
            (1., gitrill_ui::light()),
            (1.5, gitrill_ui::dark()),
            (2., gitrill_ui::light()),
        ] {
            for path in ["src/app.rs", "src/main.ts", "src/app.py"] {
                let setup = Setup::new().size(160, HEIGHT).scale(scale).theme(theme);
                let mut h = Harness::with(setup, Sample(path));
                h.settle();
                let image = h.snapshot();
                // Skip the rounded selection corners and stop before the file name.
                let start = (7. * scale) as usize;
                let end = (23. * scale) as usize;
                let mut rows = image
                    .pixels
                    .chunks_exact(image.width as usize)
                    .enumerate()
                    .filter(|(_, row)| row[start..end].iter().any(|&pixel| pixel != row[end]))
                    .map(|(y, _)| y);
                let top = rows.next().expect("missing file mark");
                let bottom = image.height as usize - 1 - rows.next_back().unwrap();
                // Allow one physical pixel of rounding at either edge.
                assert!(
                    top.abs_diff(bottom) <= 2,
                    "{path} at {scale}x: {top} / {bottom}"
                );
            }
        }
    }
}
