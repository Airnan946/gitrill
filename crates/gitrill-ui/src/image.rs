//! Side-by-side, swipe, overlay and pixel-difference views for image diffs.

mod composite;
mod loading;

use std::fmt::Display;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use composite::State;
pub use loading::ImageError;

use cpui::{Bitmap, Sizing, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageDiffMode {
    #[default]
    SideBySide,
    Swipe,
    Overlay,
    Difference,
}

#[derive(Debug)]
struct Composite {
    mode: ImageDiffMode,
    step: u32,
    bitmap: Bitmap,
}

#[derive(Debug)]
struct Inputs {
    old: Option<Bitmap>,
    new: Option<Bitmap>,
    _reservation: loading::Reservation,
}

/// Immutable per-file inputs and at most one pending and one displayed composite.
#[derive(Debug)]
pub struct ImagePair {
    inputs: Arc<Inputs>,
    composite: Option<Composite>,
    pending: Option<mpsc::Receiver<Composite>>,
}

impl ImagePair {
    fn from_reserved(
        old: Option<Bitmap>,
        new: Option<Bitmap>,
        reservation: loading::Reservation,
    ) -> Self {
        Self {
            inputs: Arc::new(Inputs {
                old,
                new,
                _reservation: reservation,
            }),
            composite: None,
            pending: None,
        }
    }
}

/// Renders old/new decoded bitmaps using `mode`.
///
/// Side-by-side and missing-side fallbacks show both panes. Swipe/overlay/difference require both
/// images with equal dimensions and show `differ_label` otherwise. Composite bitmaps are cached by
/// mode and slider step so they are only rebuilt when the mode or position changes.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui<'_>,
    pair: &mut ImagePair,
    old_label: &impl Display,
    new_label: &impl Display,
    empty_label: &impl Display,
    differ_label: &impl Display,
    slider_label: &impl Display,
    mode: ImageDiffMode,
    position: &mut f32,
) {
    let both_present = pair.inputs.old.is_some() && pair.inputs.new.is_some();
    if both_present && mode != ImageDiffMode::SideBySide {
        let (Some(old_bitmap), Some(new_bitmap)) =
            (pair.inputs.old.as_ref(), pair.inputs.new.as_ref())
        else {
            return;
        };
        if old_bitmap.size() != new_bitmap.size() {
            ui.row().w_fill().p(8).children(|ui| {
                ui.alert(format_args!("{differ_label}")).danger();
            });
            return;
        }
        let interactive = matches!(mode, ImageDiffMode::Swipe | ImageDiffMode::Overlay);
        ui.column().w_fill().h_fill().gap(4).children(|ui| {
            ui.row().w_fill().px(8).items_center().children(|ui| {
                ui.text(format_args!("{old_label} / {new_label}"))
                    .font_semibold();
                if pair.pending.is_some() {
                    ui.spinner();
                }
                if let Some(bitmap) = pair.inputs.old.as_ref() {
                    let (width, height) = bitmap.size();
                    ui.spacer();
                    ui.text(format_args!("{width}×{height}")).text_sm().muted();
                }
            });
            let mut step = (position.clamp(0.0, 1.0) * 1000.0).round() as u32;
            if interactive {
                ui.row().w_fill().px(8).items_center().children(|ui| {
                    ui.text(slider_label).text_sm().muted();
                    ui.slider(position, 0.0..=1.0).aria_label(slider_label);
                });
                step = (position.clamp(0.0, 1.0) * 1000.0).round() as u32;
            }
            ui.column()
                .w_fill()
                .h_fill()
                .p(8)
                .items_center()
                .children(|ui| {
                    let state = pair.request(mode, step, ui.waker());
                    if state == State::Busy {
                        ui.request_repaint_after(Duration::from_millis(16));
                    }
                    if state == State::Unavailable {
                        ui.alert(cpui::t!("image-compose-failed")).danger();
                    } else if let Some(result) = pair.composite.as_ref().filter(|r| r.mode == mode)
                    {
                        // Leave the last accepted frame on screen while dragging.
                        fit_image(
                            ui,
                            &result.bitmap,
                            format_args!("{old_label} / {new_label}"),
                        );
                    } else {
                        ui.spinner();
                    }
                });
        });
        return;
    }
    ui.row().w_fill().h_fill().gap(1).children(|ui| {
        image_pane(ui, old_label, pair.inputs.old.as_ref(), empty_label);
        image_pane(ui, new_label, pair.inputs.new.as_ref(), empty_label);
    });
}

// Intrinsic bitmap dimensions must not affect the minimum width of the inspector.
fn fit_image(ui: &mut Ui<'_>, bitmap: &Bitmap, label: impl Display) {
    let bounds = ui.local("image-viewport", || (1.0_f32, 1.0_f32));
    let (w, h) = bitmap.size();
    let scale = (bounds.0 / w as f32).min(bounds.1 / h as f32).min(1.);
    let (_, area) = ui
        .column()
        .fill()
        .items_center()
        .justify_center()
        .children_with_response(|ui| {
            ui.image(bitmap)
                .size(w as f32 * scale, h as f32 * scale)
                .alt(label);
        });
    let r = area.rect();
    if r.w > 0. && r.h > 0. && bounds != (r.w, r.h) {
        ui.local_mut("image-viewport", || bounds, |value| *value = (r.w, r.h));
        ui.request_repaint();
    }
}

fn image_pane(
    ui: &mut Ui<'_>,
    label: &impl Display,
    bitmap: Option<&Bitmap>,
    empty_label: &impl Display,
) {
    ui.column()
        .w(Sizing::Grow(1.0))
        .h_fill()
        .gap(4)
        .children(|ui| {
            ui.row().w_fill().px(8).items_center().children(|ui| {
                ui.text(label).font_semibold();
                if let Some(bitmap) = bitmap {
                    let (width, height) = bitmap.size();
                    ui.spacer();
                    ui.text(format_args!("{width}×{height}")).text_sm().muted();
                }
            });
            if let Some(bitmap) = bitmap {
                ui.column()
                    .w_fill()
                    .h_fill()
                    .p(8)
                    .items_center()
                    .children(|ui| {
                        fit_image(ui, bitmap, label);
                    });
            } else {
                ui.row().px(8).children(|ui| {
                    ui.text(empty_label).muted();
                });
            }
        });
}

// Allocate the final Arc directly so Bitmap construction need not copy a Vec.
fn output_buffer(len: usize) -> Arc<[u8]> {
    std::iter::repeat_n(0, len).collect()
}

/// Creates a red-on-transparent difference bitmap for two same-sized images.
pub fn difference_bitmap(old: &Bitmap, new: &Bitmap) -> Option<Bitmap> {
    if old.size() != new.size() {
        return None;
    }
    let (width, height) = old.size();
    let old_pixels = old.rgba();
    let new_pixels = new.rgba();
    let mut output = output_buffer(old_pixels.len());
    let pixels = Arc::get_mut(&mut output)?;
    for index in (0..old_pixels.len()).step_by(4) {
        let changed = old_pixels[index..index + 4] != new_pixels[index..index + 4];
        if changed {
            pixels[index] = 255;
            pixels[index + 1] = 64;
            pixels[index + 2] = 64;
            pixels[index + 3] = 255;
        }
    }
    Bitmap::from_rgba(width, height, output)
}

/// Shows old on the left and new on the right, split at `position` (0 = all new, 1 = all old...
/// the split moves left-to-right across the image).
pub fn swipe_bitmap(old: &Bitmap, new: &Bitmap, position: f32) -> Option<Bitmap> {
    if old.size() != new.size() {
        return None;
    }
    let (width, height) = old.size();
    let position = position.clamp(0.0, 1.0);
    let split = ((position * width as f32).round() as u32).min(width);
    let old_pixels = old.rgba();
    let new_pixels = new.rgba();
    let mut output = output_buffer(old_pixels.len());
    let pixels = Arc::get_mut(&mut output)?;
    let row_bytes = width as usize * 4;
    if row_bytes == 0 {
        return None;
    }
    let split = split as usize * 4;
    for (y, row) in pixels.chunks_exact_mut(row_bytes).enumerate() {
        let start = y * row_bytes;
        row[..split].copy_from_slice(&old_pixels[start..start + split]);
        row[split..].copy_from_slice(&new_pixels[start + split..start + row_bytes]);
    }
    Bitmap::from_rgba(width, height, output)
}

/// Blends old toward new by `position` (0 = old, 1 = new).
pub fn overlay_bitmap(old: &Bitmap, new: &Bitmap, position: f32) -> Option<Bitmap> {
    if old.size() != new.size() {
        return None;
    }
    let (width, height) = old.size();
    let amount = position.clamp(0.0, 1.0);
    let old_pixels = old.rgba();
    let new_pixels = new.rgba();
    let mut output = output_buffer(old_pixels.len());
    let pixels = Arc::get_mut(&mut output)?;
    for ((&old_pixel, &new_pixel), output) in old_pixels
        .iter()
        .zip(new_pixels.iter())
        .zip(pixels.iter_mut())
    {
        *output =
            (f32::from(old_pixel) * (1.0 - amount) + f32::from(new_pixel) * amount).round() as u8;
    }
    Bitmap::from_rgba(width, height, output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(bitmap: &Bitmap, x: usize) -> [u8; 4] {
        let index = x * 4;
        [
            bitmap.rgba()[index],
            bitmap.rgba()[index + 1],
            bitmap.rgba()[index + 2],
            bitmap.rgba()[index + 3],
        ]
    }

    #[test]
    fn difference_marks_only_changed_pixels() {
        let old = Bitmap::from_rgba(
            2,
            1,
            vec![
                10, 10, 10, 255, // unchanged
                10, 10, 10, 255, // changed below
            ],
        )
        .unwrap();
        let new = Bitmap::from_rgba(
            2,
            1,
            vec![
                10, 10, 10, 255, // unchanged
                20, 10, 10, 255, // changed
            ],
        )
        .unwrap();
        let diff = difference_bitmap(&old, &new).unwrap();
        assert_eq!(diff.size(), (2, 1));
        assert_eq!(diff.rgba()[3], 0);
        assert_eq!(diff.rgba()[4], 255);
        assert_eq!(diff.rgba()[7], 255);
    }

    #[test]
    fn difference_rejects_mismatched_sizes() {
        let a = Bitmap::from_rgba(1, 1, vec![0_u8; 4]).unwrap();
        let b = Bitmap::from_rgba(2, 1, vec![0_u8; 8]).unwrap();
        assert!(difference_bitmap(&a, &b).is_none());
    }

    #[test]
    fn swipe_splits_pixels_between_old_and_new() {
        let old = Bitmap::from_rgba(2, 1, vec![255, 0, 0, 255, 255, 0, 0, 255]).unwrap();
        let new = Bitmap::from_rgba(2, 1, vec![0, 0, 255, 255, 0, 0, 255, 255]).unwrap();
        let half = swipe_bitmap(&old, &new, 0.5).unwrap();
        assert_eq!(pixel(&half, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&half, 1), [0, 0, 255, 255]);
        let all_new = swipe_bitmap(&old, &new, 0.0).unwrap();
        assert_eq!(pixel(&all_new, 0), [0, 0, 255, 255]);
        let all_old = swipe_bitmap(&old, &new, 1.0).unwrap();
        assert_eq!(pixel(&all_old, 1), [255, 0, 0, 255]);
    }

    #[test]
    fn overlay_blends_old_and_new() {
        let old = Bitmap::from_rgba(1, 1, vec![0, 0, 0, 255]).unwrap();
        let new = Bitmap::from_rgba(1, 1, vec![200, 100, 50, 255]).unwrap();
        let half = overlay_bitmap(&old, &new, 0.5).unwrap();
        assert_eq!(pixel(&half, 0), [100, 50, 25, 255]);
        let start = overlay_bitmap(&old, &new, 0.0).unwrap();
        assert_eq!(pixel(&start, 0), [0, 0, 0, 255]);
        let end = overlay_bitmap(&old, &new, 1.0).unwrap();
        assert_eq!(pixel(&end, 0), [200, 100, 50, 255]);
    }
}
