//! Git conflict marker recognition and byte-preserving text resolution.

use std::ops::Range;

pub const DEFAULT_MARKER_WIDTH: usize = 7;

/// UTF-8 byte offsets into the original text, including each side's line endings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictHunk {
    pub start: usize,
    pub end: usize,
    pub ours: Range<usize>,
    pub theirs: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    Ours,
    Theirs,
    Both,
}

struct Marker {
    symbol: u8,
    start: usize,
    end: usize,
}

/// Git emits a bare separator. The other three markers may have a space and a label.
/// Strip LF or CRLF for matching only. Preserve all bytes in the resulting ranges.
fn markers(text: &str, width: usize) -> impl Iterator<Item = Marker> + '_ {
    let width = if width == 0 {
        DEFAULT_MARKER_WIDTH
    } else {
        width
    };
    let mut offset = 0;
    text.split_inclusive('\n').filter_map(move |line| {
        let start = offset;
        offset += line.len();
        let line = line.strip_suffix('\n').unwrap_or(line);
        let bytes = line.strip_suffix('\r').unwrap_or(line).as_bytes();
        let &symbol = bytes.first()?;
        if !matches!(symbol, b'<' | b'=' | b'|' | b'>')
            || width > bytes.len()
            || (bytes.len() > width && (symbol == b'=' || bytes[width] != b' '))
            || !bytes[..width].iter().all(|&byte| byte == symbol)
        {
            return None;
        }
        Some(Marker {
            symbol,
            start,
            end: offset,
        })
    })
}

/// Report orphan markers as well as complete blocks, including a lone separator.
pub fn has_unresolved_markers_with_width(text: &str, width: usize) -> bool {
    markers(text, width).next().is_some()
}

pub fn has_unresolved_markers(text: &str) -> bool {
    has_unresolved_markers_with_width(text, DEFAULT_MARKER_WIDTH)
}

/// Refuse automatic resolution for the entire file if any marker is out of order.
/// Require one opener, an optional diff3 base, one separator and one closer per block.
pub fn parse_conflicts_with_width(text: &str, width: usize) -> Vec<ConflictHunk> {
    let mut hunks = Vec::new();
    let mut markers = markers(text, width);
    while let Some(open) = markers.next() {
        let Some(boundary) = markers.next() else {
            return Vec::new();
        };
        let ours = open.end..boundary.start;
        let separator = if boundary.symbol == b'|' {
            markers.next()
        } else {
            Some(boundary)
        };
        let (Some(separator), Some(close)) = (separator, markers.next()) else {
            return Vec::new();
        };
        if open.symbol != b'<' || separator.symbol != b'=' || close.symbol != b'>' {
            return Vec::new();
        }
        hunks.push(ConflictHunk {
            start: open.start,
            end: close.end,
            ours,
            theirs: separator.end..close.start,
        });
    }
    hunks
}

pub fn parse_conflicts(text: &str) -> Vec<ConflictHunk> {
    parse_conflicts_with_width(text, DEFAULT_MARKER_WIDTH)
}

/// Reparse the current editor contents before replacement. A user edit may invalidate
/// byte offsets obtained when rendering the choice buttons.
pub fn apply_choice_with_width(
    text: &mut String,
    index: usize,
    choice: ConflictChoice,
    width: usize,
) -> bool {
    let Some(hunk) = parse_conflicts_with_width(text, width)
        .into_iter()
        .nth(index)
    else {
        return false;
    };
    let replacement = match choice {
        ConflictChoice::Ours => text[hunk.ours].to_owned(),
        ConflictChoice::Theirs => text[hunk.theirs].to_owned(),
        ConflictChoice::Both => [&text[hunk.ours], &text[hunk.theirs]].concat(),
    };
    text.replace_range(hunk.start..hunk.end, &replacement);
    true
}

pub fn apply_choice(text: &mut String, index: usize, choice: ConflictChoice) -> bool {
    apply_choice_with_width(text, index, choice, DEFAULT_MARKER_WIDTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFLICTED: &str = concat!(
        "before\n",
        "<<<<<<< HEAD\n",
        "ours one\nours two\n",
        "=======\n",
        "theirs one\n",
        ">>>>>>> feature\n",
        "after\n",
    );

    #[test]
    fn parses_multiple_conflict_blocks_with_offsets() {
        let text = format!("{CONFLICTED}{CONFLICTED}");
        let hunks = parse_conflicts(&text);
        assert_eq!(hunks.len(), 2);
        assert_eq!(&text[hunks[0].ours.clone()], "ours one\nours two\n");
        assert_eq!(&text[hunks[0].theirs.clone()], "theirs one\n");
        assert_eq!(
            &text[hunks[0].start..hunks[0].end],
            "<<<<<<< HEAD\nours one\nours two\n=======\ntheirs one\n>>>>>>> feature\n"
        );
        assert_eq!(
            &text[hunks[1].start..hunks[1].end],
            &text[hunks[0].start..hunks[0].end]
        );
    }

    #[test]
    fn resolves_each_choice_and_removes_markers() {
        let mut text = CONFLICTED.to_owned();
        assert!(apply_choice(&mut text, 0, ConflictChoice::Theirs));
        assert_eq!(text, "before\ntheirs one\nafter\n");
        assert!(parse_conflicts(&text).is_empty());

        let mut text = CONFLICTED.to_owned();
        assert!(apply_choice(&mut text, 0, ConflictChoice::Ours));
        assert_eq!(text, "before\nours one\nours two\nafter\n");

        let mut text = CONFLICTED.to_owned();
        assert!(apply_choice(&mut text, 0, ConflictChoice::Both));
        assert_eq!(text, "before\nours one\nours two\ntheirs one\nafter\n");
        assert!(!apply_choice(&mut text, 9, ConflictChoice::Ours));
    }

    #[test]
    fn supports_diff3_base_section() {
        let text = "top\n<<<<<<< HEAD\nours\n||||||| merged common ancestors\nbase\n=======\ntheirs\n>>>>>>> side\nend\n";
        let hunks = parse_conflicts(text);
        assert_eq!(hunks.len(), 1);
        assert_eq!(&text[hunks[0].ours.clone()], "ours\n");
        assert_eq!(&text[hunks[0].theirs.clone()], "theirs\n");
    }

    #[test]
    fn ignores_unterminated_blocks() {
        let text = "top\n<<<<<<< HEAD\nours\n=======\ntheirs\n";
        assert!(parse_conflicts(text).is_empty());
    }

    #[test]
    fn marker_prefixes_and_different_widths_are_content() {
        let ours = "======= chapter heading\n========\n<<<<<<<token\n|||||||tag\n  =======\n";
        let theirs = ">>>>>>>token\n>>>>>>>> label\n";
        let mut text = format!("<<<<<<< HEAD\n{ours}=======\n{theirs}>>>>>>> branch\n");
        assert!(apply_choice(&mut text, 0, ConflictChoice::Both));
        assert_eq!(text, format!("{ours}{theirs}"));
        assert!(!has_unresolved_markers(&text));
    }

    #[test]
    fn respects_configured_width_crlf_and_unterminated_last_line() {
        for width in [3, 9, 14] {
            let marker = |symbol: &str| symbol.repeat(width);
            let mut text = format!(
                "前\r\n{} HEAD\r\n本地\r\n{} base\r\n共同\r\n{}\r\n远端\r\n{} feature",
                marker("<"),
                marker("|"),
                marker("="),
                marker(">")
            );
            assert!(has_unresolved_markers_with_width(&text, width));
            assert!(!has_unresolved_markers(&text));
            assert!(apply_choice_with_width(
                &mut text,
                0,
                ConflictChoice::Both,
                width
            ));
            assert_eq!(text.as_bytes(), "前\r\n本地\r\n远端\r\n".as_bytes());
            assert!(!has_unresolved_markers_with_width(&text, width));
        }
    }

    #[test]
    fn malformed_marker_anywhere_disables_automatic_choices_and_saving() {
        for malformed in [
            "<<<<<<< HEAD",
            ">>>>>>> feature",
            "||||||| base",
            "=======",
            "<<<<<<< HEAD\n=======\n>>>>>>>> feature\n",
            "<<<<<<< HEAD\n========\n>>>>>>> feature\n",
            "<<<<<<< HEAD\n=======\n=======\n>>>>>>> feature\n",
            "<<<<<<< HEAD\n<<<<<<< nested\n=======\n>>>>>>> feature\n",
            "<<<<<<< HEAD\n=======\n||||||| base\n>>>>>>> feature\n",
        ] {
            let mut text = format!("{CONFLICTED}{malformed}");
            let original = text.clone();
            assert!(has_unresolved_markers(malformed));
            assert!(parse_conflicts(&text).is_empty());
            assert!(!apply_choice(&mut text, 0, ConflictChoice::Ours));
            assert_eq!(text, original);
        }
    }

    #[test]
    fn empty_sides_and_no_labels_are_supported() {
        let mut text = "before\n<<<<<<<\n=======\n>>>>>>>\nafter".to_owned();
        assert!(apply_choice(&mut text, 0, ConflictChoice::Both));
        assert_eq!(text, "before\nafter");
    }
}
