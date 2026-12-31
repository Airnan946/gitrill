//! Virtualized hexadecimal view for binary file previews.

use std::fmt::{Display, Write as _};

use cpui::{Sizing, Ui};

pub const ROW_HEIGHT: f32 = 20.0;
const BYTES_PER_ROW: usize = 16;

pub fn row_count(bytes: &[u8]) -> usize {
    bytes.len().div_ceil(BYTES_PER_ROW)
}

pub fn format_row(bytes: &[u8], row: usize) -> (String, String) {
    let start = row * BYTES_PER_ROW;
    let end = (start + BYTES_PER_ROW).min(bytes.len());
    let mut hex = String::with_capacity(BYTES_PER_ROW * 3);
    let mut ascii = String::with_capacity(BYTES_PER_ROW);
    for index in 0..BYTES_PER_ROW {
        let position = start + index;
        if position < end {
            let byte = bytes[position];
            let _ = write!(hex, "{byte:02x} ");
            ascii.push(if (0x20..0x7f).contains(&byte) {
                byte as char
            } else {
                '.'
            });
        } else {
            hex.push_str("   ");
        }
    }
    (hex, ascii)
}

/// Shows a labelled binary preview column with offset, hex and ASCII columns.
pub fn show_pane(
    ui: &mut Ui<'_>,
    label: impl Display,
    bytes: &[u8],
    size: usize,
    truncated_label: Option<impl Display>,
) {
    let theme = ui.theme();
    ui.column()
        .w(Sizing::Grow(1.0))
        .h_fill()
        .gap(4)
        .children(|ui| {
            ui.row().w_fill().px(8).items_center().children(|ui| {
                ui.text(format_args!("{label} ({size} bytes)"))
                    .font_semibold();
                if let Some(label) = truncated_label {
                    ui.spacer();
                    ui.text(label).text_sm().muted();
                }
            });
            if !bytes.is_empty() {
                ui.list(row_count(bytes))
                    .row_height(ROW_HEIGHT)
                    .fill()
                    .show(|ui, row| {
                        let (hex, ascii) = format_row(bytes, row);
                        ui.row().fill().gap(8).px(8).items_center().children(|ui| {
                            ui.text(format_args!("{:08x}", row * BYTES_PER_ROW))
                                .mono()
                                .text_sm()
                                .text_color(theme.muted_foreground);
                            ui.text(hex).mono().text_sm();
                            ui.text(ascii)
                                .mono()
                                .text_sm()
                                .text_color(theme.muted_foreground);
                        });
                    });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_hex_and_ascii_rows() {
        let bytes = b"a\x00b\n";
        assert_eq!(row_count(bytes), 1);
        let (hex, ascii) = format_row(bytes, 0);
        assert!(hex.starts_with("61 00 62 0a"));
        assert_eq!(ascii, "a.b.");
    }

    #[test]
    fn handles_partial_final_row() {
        let bytes = vec![0u8; 17];
        assert_eq!(row_count(&bytes), 2);
        let (hex, ascii) = format_row(&bytes, 1);
        assert!(hex.starts_with("00 "));
        assert_eq!(ascii, ".");
    }
}
