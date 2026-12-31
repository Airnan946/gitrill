//! Virtualized history table, with the topology pinned to the subject column.
use crate::sidebar;
use cpui::{Color, Font, Key, Rect, Sizing, Ui, t};
use gitrill_model::{Commit, RefKind};
use gitrill_ui::graph;

pub const ROW_HEIGHT: f32 = 34.;

fn author_width(width: f32) -> f32 {
    (width * 0.19).clamp(110., 210.)
}
fn sha_width(width: f32) -> f32 {
    (width * 0.115).clamp(75., 124.)
}

pub fn header(ui: &mut Ui<'_>, width: f32) {
    let theme = ui.theme();
    ui.row()
        .w_fill()
        .h(30)
        .px(14)
        .gap(10)
        .items_center()
        .bg(theme.background)
        .children(|ui| {
            ui.text(t!("history-graph"))
                .font_semibold()
                .muted()
                .w_fill();
            if width >= 500. {
                ui.text(t!("repo-author"))
                    .font_semibold()
                    .muted()
                    .w(author_width(width));
            }
            ui.text("SHA").font_semibold().muted().w(sha_width(width));
            if width >= 650. {
                ui.text(t!("history-time"))
                    .font_semibold()
                    .muted()
                    .text_sm()
                    .w(56);
            }
        });
}

fn author(ui: &mut Ui<'_>, commit: &Commit, width: f32, picture: Option<&cpui::Bitmap>) {
    ui.row()
        .w(author_width(width))
        .gap(8)
        .items_center()
        .children(|ui| {
            avatar(ui, &commit.author.name, picture);
            ui.text(&commit.author.name).truncate().w_fill();
        });
}

#[allow(clippy::too_many_arguments)]
pub fn row(
    ui: &mut Ui<'_>,
    commit: &Commit,
    g: &graph::GraphRow,
    width: f32,
    active: bool,
    trace: Option<usize>,
    hover: &mut Option<usize>,
    picture: Option<&cpui::Bitmap>,
) -> bool {
    let theme = ui.theme();
    let dark = theme.is_dark();
    let subject_font = Font::ui(theme.font_size);
    let badge_font = Font::ui(theme.font_size_sm);
    let subject_y = center_text(ui, subject_font, ROW_HEIGHT);
    let badge_y = center_text(ui, badge_font, ROW_HEIGHT);
    let center = ROW_HEIGHT / 2.;
    let bg = if active {
        sidebar::selected_background(&theme)
    } else {
        theme.surface
    };
    let (pressed, r) = sidebar::highlighted_row(ui, active, |ui| {
        ui.row().fill().children_with_response(|ui| {
            let limit = if width < 650. { 92. } else { 178. };
            let graph_width =
                (g.width_with_limit(limit) + 14.).max(if width < 650. { 45. } else { 72. });
            let graph_area = ui
                .canvas(graph_width, ROW_HEIGHT)
                .track_pointer()
                .paint(|p| {
                    graph::paint_traced(p, g, ROW_HEIGHT, dark, bg, limit, trace);
                });
            if graph_area.hovered()
                && let Some((x, y)) = ui.pointer()
            {
                let rect = graph_area.rect();
                if y >= rect.y && y < rect.y + rect.h && x >= rect.x && x < rect.x + rect.w {
                    *hover = g.line_at(x - rect.x, y - rect.y, limit, ROW_HEIGHT);
                }
            }
            if g.has_bridge() && hover.is_some() && graph_area.hovered() {
                ui.tooltip(&graph_area, t!("history-bridge"));
            }
            let graph_clicked = graph_area.clicked() || graph_area.secondary_clicked();
            ui.column().fill().children(|ui| {
                let clicked = ui
                    .row()
                    .fill()
                    .pr(14)
                    .gap(10)
                    .items_center()
                    .children(|ui| {
                        let subject = ui
                            .canvas(Sizing::FILL, ROW_HEIGHT)
                            .aria_role(cpui::accesskit::Role::Button)
                            .aria_label(&commit.subject)
                            .keys(&[Key::Enter, Key::Space])
                            .paint(|p| {
                                let mut x = 0.;
                                let max = (p.size().0 * 0.58).max(0.);
                                let font = badge_font;
                                for (i, reference) in commit.refs.iter().enumerate() {
                                    let (icon, fg) = ref_style(reference.kind, &theme, g.color);
                                    let badge = p.measure(font, &reference.name) + 27.;
                                    if x + badge > max {
                                        p.text(
                                            font,
                                            (x, badge_y),
                                            format!("+{}", commit.refs.len() - i),
                                            theme.muted_foreground,
                                        );
                                        x += 28.;
                                        break;
                                    }
                                    p.rounded(
                                        Rect::new(x, center - 10., badge, 20.),
                                        5.,
                                        bg.mix(fg, 0.14),
                                    );
                                    p.icon(icon, Rect::new(x + 5., center - 6., 12., 12.), fg);
                                    p.text(
                                        font,
                                        (x + 20., badge_y),
                                        &reference.name,
                                        gitrill_ui::theme::readable(fg, bg.mix(fg, 0.14)),
                                    );
                                    x += badge + 8.;
                                }
                                p.text(
                                    subject_font,
                                    (x, subject_y),
                                    crate::app::file_rows::fit(
                                        p,
                                        subject_font,
                                        &commit.subject,
                                        (p.size().0 - x).max(0.),
                                        false,
                                    ),
                                    theme.foreground,
                                );
                            });
                        if subject.hovered() || subject.focused() {
                            if commit.refs.is_empty() {
                                ui.tooltip(&subject, &commit.subject);
                            } else {
                                let refs = commit
                                    .refs
                                    .iter()
                                    .map(|r| r.name.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                ui.tooltip(&subject, format_args!("{refs}\n{}", commit.subject));
                            }
                        }
                        if width >= 500. {
                            author(ui, commit, width, picture);
                        }
                        ui.text(commit.short_sha())
                            .text_sm()
                            .muted()
                            .mono()
                            .w(sha_width(width));
                        if width >= 650. {
                            ui.text(commit.commit_date.get(11..16).unwrap_or_default())
                                .muted()
                                .text_sm()
                                .w(56);
                        }
                        sidebar::activated(ui, &subject) || subject.secondary_clicked()
                    });
                clicked || graph_clicked
            })
        })
    });
    pressed || r.clicked() || r.secondary_clicked()
}

fn ref_style(kind: RefKind, theme: &cpui::Theme, lane: usize) -> (cpui::IconName, Color) {
    use cpui::IconName as I;
    let dark = theme.is_dark();
    match kind {
        RefKind::Tag => (I::Tag, Color::hex(if dark { 0xf1c477 } else { 0xb45b08 })),
        RefKind::RemoteBranch => (I::Cloud, gitrill_ui::graph_color(lane, dark)),
        RefKind::LocalBranch => (I::GitBranch, gitrill_ui::graph_color(lane, dark)),
        RefKind::Head | RefKind::CurrentBranch => {
            (I::GitBranch, gitrill_ui::theme::selection_ink(theme))
        }
    }
}

pub(crate) fn ref_badge(ui: &mut Ui<'_>, reference: &gitrill_model::CommitRef, lane: usize) {
    let theme = ui.theme();
    let (icon, fg) = ref_style(reference.kind, &theme, lane);
    let bg = theme.surface.mix(fg, 0.14);
    let ink = gitrill_ui::theme::readable(fg, bg);
    ui.row()
        .gap(4)
        .px(6)
        .py(3)
        .rounded(5)
        .bg(bg)
        .items_center()
        .children(|ui| {
            ui.icon(icon).size(12).text_color(ink);
            ui.text(&reference.name)
                .text_sm()
                .text_color(ink)
                .selectable();
        });
}

pub(crate) fn avatar(ui: &mut Ui<'_>, name: &str, picture: Option<&cpui::Bitmap>) {
    if let Some(bitmap) = picture {
        ui.avatar(name).image(bitmap).size(22);
        return;
    }
    let fonts = ui.font_system().clone();
    ui.canvas(22, 22).pointer_events_none().paint(|p| {
        let color = name
            .bytes()
            .fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize));
        let fg = gitrill_ui::graph_color(color % 3, p.theme().is_dark());
        let fill = p.theme().surface.mix(fg, 0.13);
        let initials = name
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let font = Font::ui(if initials.is_ascii() { 11. } else { 9. }).bold();
        let metrics = fonts.metrics(font);
        p.rounded(Rect::new(0., 0., 22., 22.), 11., fill);
        p.text(
            font,
            (
                (22. - p.measure(font, &initials)) * 0.5,
                (22. - metrics.ascent - metrics.descent) * 0.5,
            ),
            initials,
            gitrill_ui::theme::readable(fg, fill),
        );
    });
}

pub(crate) fn center_text(ui: &Ui<'_>, font: Font, height: f32) -> f32 {
    let metrics = ui.font_system().metrics(font);
    (height - metrics.ascent - metrics.descent) * 0.5
}
