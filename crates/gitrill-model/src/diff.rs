//! Pure line-diff model shared by the Git layer and the UI.
//!
//! `build_diff` produces side-by-side rows from old/new text. The selection helpers transform the
//! old or new text by applying or reverting selected rows, which is the basis for line/hunk
//! staging and discarding without invoking `git apply`.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::{Deref, Range};
use std::sync::{Arc, OnceLock};

use similar::{DiffOp, DiffTag, TextDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRowKind {
    Context,
    Added,
    Deleted,
    Replaced,
}

/// Coarse token categories produced by syntax highlighting for presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxKind {
    Keyword,
    Type,
    Function,
    String,
    Number,
    Comment,
    Constant,
    Operator,
    Punctuation,
    Variable,
}

/// A byte range of a diff line carrying a syntax category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxSpan {
    pub range: Range<usize>,
    pub kind: SyntaxKind,
}

/// A byte range in a shared input. Dereferencing hides the terminator for rendering.
#[derive(Clone)]
pub struct LineText {
    source: Arc<String>,
    bytes: Range<usize>,
}

impl LineText {
    pub fn raw(&self) -> &str {
        &self.source[self.bytes.clone()]
    }

    pub fn ending(&self) -> &str {
        &self.raw()[self.len()..]
    }
}

impl Deref for LineText {
    type Target = str;
    fn deref(&self) -> &str {
        without_ending(self.raw())
    }
}

impl PartialEq for LineText {
    fn eq(&self, other: &Self) -> bool {
        self.raw() == other.raw()
    }
}

impl Eq for LineText {}

impl fmt::Debug for LineText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.raw().fmt(f)
    }
}

/// Optional, write-once decoration. Rendering only reads completed spans and
/// never waits for annotation. Equal syntax states may share the same allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoration<T>(OnceLock<Arc<[T]>>);

impl<T> Default for Decoration<T> {
    fn default() -> Self {
        Self(OnceLock::new())
    }
}

impl<T> Decoration<T> {
    pub fn publish(&self, spans: Vec<T>) {
        if !spans.is_empty() {
            let _ = self.0.set(spans.into());
        }
    }

    pub fn share_from(&self, other: &Self) {
        if let Some(spans) = other.0.get() {
            let _ = self.0.set(Arc::clone(spans));
        }
    }
}

impl<T> Deref for Decoration<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        self.0.get().map_or(&[], AsRef::as_ref)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: DiffRowKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub old_text: Option<LineText>,
    pub new_text: Option<LineText>,
    /// Byte ranges highlighted inside `old_text`.
    pub old_highlight: Decoration<Range<usize>>,
    /// Byte ranges highlighted inside `new_text`.
    pub new_highlight: Decoration<Range<usize>>,
    /// Syntax spans for `old_text`.
    pub old_syntax: Decoration<SyntaxSpan>,
    /// Syntax spans for `new_text`.
    pub new_syntax: Decoration<SyntaxSpan>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    pub rows: Vec<DiffRow>,
    pub additions: usize,
    pub deletions: usize,
    /// Mapping from unified display row index to `(diff row index, old side)`.
    unified: Vec<(usize, bool)>,
    markers: Vec<(usize, usize, DiffRowKind)>,
}

impl Diff {
    /// Split and unified row positions for changed lines only.
    pub fn markers(&self) -> &[(usize, usize, DiffRowKind)] {
        &self.markers
    }
    pub fn unified_len(&self) -> usize {
        self.unified.len()
    }

    /// Returns `(row index, old_side)` for a unified display row.
    pub fn unified_row(&self, display_row: usize) -> Option<(usize, bool)> {
        self.unified.get(display_row).copied()
    }
}

pub const BINARY_PREVIEW_LIMIT: usize = 64 * 1024;
pub const IMAGE_BYTES_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDiffContent {
    Text {
        old: String,
        new: String,
    },
    Binary {
        old_size: usize,
        new_size: usize,
        old_preview: Vec<u8>,
        new_preview: Vec<u8>,
        truncated: bool,
    },
    Image {
        old: Option<Vec<u8>>,
        new: Option<Vec<u8>>,
        old_size: usize,
        new_size: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    pub original_path: Option<String>,
    pub old_label: String,
    pub new_label: String,
    pub content: FileDiffContent,
}

impl FileDiff {
    pub fn is_binary(&self) -> bool {
        matches!(
            self.content,
            FileDiffContent::Binary { .. } | FileDiffContent::Image { .. }
        )
    }

    pub fn is_image(&self) -> bool {
        matches!(self.content, FileDiffContent::Image { .. })
    }

    pub fn text(&self) -> Option<(&str, &str)> {
        match &self.content {
            FileDiffContent::Text { old, new } => Some((old, new)),
            FileDiffContent::Binary { .. } | FileDiffContent::Image { .. } => None,
        }
    }
}

const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
const MAX_TEXT_LINES: usize = 100_000;
const MAX_LINE_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLimit {
    TooLarge,
    LineTooLong,
}

/// Tokenize once per pass with identical CR, LF and CRLF semantics for budgets,
/// preview and writes. A final terminator belongs to its preceding line.
fn raw_lines(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let end = match text.find(['\r', '\n']) {
            Some(i) if text[i..].starts_with("\r\n") => i + 2,
            Some(i) => i + 1,
            None => text.len(),
        };
        let (line, rest) = text.split_at(end);
        text = rest;
        Some(line)
    })
}

fn without_ending(line: &str) -> &str {
    line.strip_suffix("\r\n")
        .or_else(|| line.strip_suffix(['\r', '\n']))
        .unwrap_or(line)
}

pub fn check_diff_budget(old: &str, new: &str) -> Result<(), DiffLimit> {
    if old.len().saturating_add(new.len()) > MAX_TEXT_BYTES {
        return Err(DiffLimit::TooLarge);
    }
    for (index, line) in raw_lines(old).chain(raw_lines(new)).enumerate() {
        if index >= MAX_TEXT_LINES {
            return Err(DiffLimit::TooLarge);
        }
        if without_ending(line).len() > MAX_LINE_BYTES {
            return Err(DiffLimit::LineTooLong);
        }
    }
    Ok(())
}

struct AlignedRow {
    kind: DiffRowKind,
    old: Option<usize>,
    new: Option<usize>,
}

/// Keep row numbering independent of syntax, inline highlights and visual wrapping.
/// Pair lines from replacements in order, leaving any excess as additions/deletions.
fn aligned_rows(ops: &[DiffOp]) -> impl Iterator<Item = AlignedRow> + '_ {
    ops.iter().flat_map(|op| {
        let (tag, mut old, mut new) = op.as_tag_tuple();
        (0..old.len().max(new.len())).map(move |_| {
            let old = old.next();
            let new = new.next();
            let kind = match (old, new) {
                (None, _) => DiffRowKind::Added,
                (_, None) => DiffRowKind::Deleted,
                _ if tag == DiffTag::Equal => DiffRowKind::Context,
                _ => DiffRowKind::Replaced,
            };
            AlignedRow { kind, old, new }
        })
    })
}

fn line_texts(source: Arc<String>, lines: &[&str]) -> impl Iterator<Item = LineText> {
    lines.iter().scan(0, move |offset, line| {
        let start = *offset;
        *offset += line.len();
        Some(LineText {
            source: Arc::clone(&source),
            bytes: start..*offset,
        })
    })
}

/// Build only the exact line model. Inline decoration can be added independently.
pub fn build_line_diff(old: &str, new: &str) -> Diff {
    let left = Arc::new(old.to_owned());
    let right = if old == new {
        Arc::clone(&left)
    } else {
        Arc::new(new.to_owned())
    };
    let old_lines: Vec<_> = raw_lines(old).collect();
    let new_lines: Vec<_> = raw_lines(new).collect();
    let diff = TextDiff::from_slices(&old_lines, &new_lines);
    let mut old_texts = line_texts(left, &old_lines);
    let mut new_texts = line_texts(right, &new_lines);
    let count = diff
        .ops()
        .iter()
        .map(|op| op.old_range().len().max(op.new_range().len()))
        .sum();
    let mut result = Diff {
        rows: Vec::with_capacity(count),
        ..Default::default()
    };
    for row in aligned_rows(diff.ops()) {
        if row.kind != DiffRowKind::Context {
            result.additions += usize::from(row.new.is_some());
            result.deletions += usize::from(row.old.is_some());
        }
        result.rows.push(DiffRow {
            kind: row.kind,
            old_line: row.old.map(|i| i + 1),
            new_line: row.new.map(|i| i + 1),
            old_text: row.old.and_then(|_| old_texts.next()),
            new_text: row.new.and_then(|_| new_texts.next()),
            old_highlight: Decoration::default(),
            new_highlight: Decoration::default(),
            old_syntax: Decoration::default(),
            new_syntax: Decoration::default(),
        });
    }
    result.unified = build_unified_rows(&result.rows);
    for (display, &(row, old)) in result.unified.iter().enumerate() {
        let kind = result.rows[row].kind;
        if kind != DiffRowKind::Context && (kind != DiffRowKind::Replaced || old) {
            result.markers.push((row, display, kind));
        }
    }
    result
}

pub fn build_diff(old: &str, new: &str) -> Diff {
    let diff = build_line_diff(old, new);
    annotate_word_ranges(&diff, || false);
    diff
}

fn build_unified_rows(rows: &[DiffRow]) -> Vec<(usize, bool)> {
    let mut unified = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        match row.kind {
            DiffRowKind::Replaced => {
                unified.push((index, true));
                unified.push((index, false));
            }
            DiffRowKind::Deleted => unified.push((index, true)),
            DiffRowKind::Added | DiffRowKind::Context => unified.push((index, false)),
        }
    }
    unified
}

// Inline comparisons can be quadratic. Bound both a single line pair and the whole
// document's work. Dropping decoration must never change line mapping or writeback.
const MAX_INLINE_BYTES: usize = 2_048;
const MAX_INLINE_WORK: usize = 16 * 1024 * 1024;

pub fn annotate_word_ranges(diff: &Diff, cancelled: impl Fn() -> bool) {
    let mut remaining = MAX_INLINE_WORK;
    for row in &diff.rows {
        if cancelled() {
            break;
        }
        if row.kind == DiffRowKind::Replaced
            && let (Some(old), Some(new)) = (row.old_text.as_deref(), row.new_text.as_deref())
        {
            let bytes = old.len() + new.len();
            if bytes <= MAX_INLINE_BYTES && bytes * bytes <= remaining && old != new {
                remaining -= bytes * bytes;
                let (left, right) = word_ranges(old, new);
                row.old_highlight.publish(left);
                row.new_highlight.publish(right);
            }
        }
    }
}

/// Byte ranges of differing characters. Very long lines omit optional decoration.
pub fn word_ranges(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    if old.len().saturating_add(new.len()) > MAX_INLINE_BYTES || old == new {
        return (Vec::new(), Vec::new());
    }
    let diff = TextDiff::from_chars(old, new);
    let mut old_ranges = Vec::new();
    let mut new_ranges = Vec::new();
    let (mut old_byte, mut new_byte) = (0, 0);
    for op in diff.ops() {
        let (tag, left, right) = op.as_tag_tuple();
        let old_start = old_byte;
        let new_start = new_byte;
        old_byte += diff.old_slices()[left]
            .iter()
            .map(|s| s.len())
            .sum::<usize>();
        new_byte += diff.new_slices()[right]
            .iter()
            .map(|s| s.len())
            .sum::<usize>();
        if tag != DiffTag::Equal {
            if old_start != old_byte {
                old_ranges.push(old_start..old_byte);
            }
            if new_start != new_byte {
                new_ranges.push(new_start..new_byte);
            }
        }
    }
    (old_ranges, new_ranges)
}

/// Groups adjacent changed rows into hunk-like blocks separated by context rows.
pub fn change_blocks(diff: &Diff) -> Vec<Vec<usize>> {
    let mut blocks: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    for (index, row) in diff.rows.iter().enumerate() {
        if row.kind == DiffRowKind::Context {
            if !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
        } else {
            current.push(index);
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }
    blocks
}

/// All changed row indices (everything except context).
pub fn change_rows(diff: &Diff) -> BTreeSet<usize> {
    diff.rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.kind != DiffRowKind::Context)
        .map(|(index, _)| index)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionError {
    Budget(DiffLimit),
    OutOfRange,
    Context,
    MissingBoundary,
}

impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Budget(DiffLimit::TooLarge) => "text exceeds the diff budget",
            Self::Budget(DiffLimit::LineTooLong) => "line exceeds the diff budget",
            Self::OutOfRange => "selected diff row is outside the current diff",
            Self::Context => "selected diff row has no change",
            Self::MissingBoundary => {
                "selection would join adjacent lines. Include the line ending change"
            }
        })
    }
}

impl std::error::Error for SelectionError {}

/// Stage selected rows, rejecting invalid or ambiguous selections before any write.
pub fn try_apply_selected_forward(
    old: &str,
    new: &str,
    selected: &[usize],
) -> Result<String, SelectionError> {
    transform(old, new, selected, true)
}

/// Restore selected rows, rejecting invalid or ambiguous selections before any write.
pub fn try_revert_selected(
    old: &str,
    new: &str,
    selected: &[usize],
) -> Result<String, SelectionError> {
    transform(old, new, selected, false)
}

/// Pure preview convenience. Invalid selections leave the original input untouched.
/// Writers must use the fallible variant to report rejected operations.
pub fn apply_selected_forward(old: &str, new: &str, selected: &[usize]) -> String {
    try_apply_selected_forward(old, new, selected).unwrap_or_else(|_| old.to_owned())
}

pub fn revert_selected(old: &str, new: &str, selected: &[usize]) -> String {
    try_revert_selected(old, new, selected).unwrap_or_else(|_| new.to_owned())
}

fn transform(
    old: &str,
    new: &str,
    selected: &[usize],
    forward: bool,
) -> Result<String, SelectionError> {
    check_diff_budget(old, new).map_err(SelectionError::Budget)?;
    if selected.is_empty() {
        return Ok(if forward { old } else { new }.to_owned());
    }
    let left: Vec<_> = raw_lines(old).collect();
    let right: Vec<_> = raw_lines(new).collect();
    let diff = TextDiff::from_slices(&left, &right);
    let mut mask = vec![false; left.len() + right.len()];
    for &index in selected {
        *mask.get_mut(index).ok_or(SelectionError::OutOfRange)? = true;
    }
    let mut output = String::with_capacity(old.len().max(new.len()));
    let mut count = 0;
    for (index, row) in aligned_rows(diff.ops()).enumerate() {
        count += 1;
        if mask[index] && row.kind == DiffRowKind::Context {
            return Err(SelectionError::Context);
        }
        let source = if forward == mask[index] {
            row.new.map(|i| right[i])
        } else {
            row.old.map(|i| left[i])
        };
        if let Some(raw) = source {
            // Appending to an unterminated line, or joining CR with LF across
            // sides, would silently merge distinct rows. Require the adjacent edit.
            if (!output.is_empty() && !output.ends_with(['\n', '\r']))
                || (output.ends_with('\r') && raw.starts_with('\n'))
            {
                return Err(SelectionError::MissingBoundary);
            }
            output.push_str(raw);
        }
    }
    if mask[count..].contains(&true) {
        return Err(SelectionError::OutOfRange);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_full_selections_preserve_exact_bytes_for_all_line_endings() {
        let samples = [
            "",
            "a",
            "a\n",
            "a\r",
            "a\r\n",
            "\n",
            "\r\n",
            "\r\r\n",
            "\n\n",
            "甲\r乙\r丙",
            "甲\n乙\r\n丙\r",
            "a\na\na",
            "a\n\rb\nc\r\n",
        ];
        for old in samples {
            for new in samples {
                let diff = build_diff(old, new);
                let rows: Vec<_> = change_rows(&diff).into_iter().collect();
                assert_eq!(
                    try_apply_selected_forward(old, new, &[])
                        .unwrap()
                        .as_bytes(),
                    old.as_bytes()
                );
                assert_eq!(
                    try_revert_selected(old, new, &[]).unwrap().as_bytes(),
                    new.as_bytes()
                );
                assert_eq!(
                    try_apply_selected_forward(old, new, &rows)
                        .unwrap()
                        .as_bytes(),
                    new.as_bytes()
                );
                assert_eq!(
                    try_revert_selected(old, new, &rows).unwrap().as_bytes(),
                    old.as_bytes()
                );
                for (left, expected) in [(true, old), (false, new)] {
                    let actual: String = diff
                        .rows
                        .iter()
                        .filter_map(|row| {
                            if left {
                                row.old_text.as_ref()
                            } else {
                                row.new_text.as_ref()
                            }
                        })
                        .map(LineText::raw)
                        .collect();
                    assert_eq!(actual.as_bytes(), expected.as_bytes());
                }
            }
        }
    }

    #[test]
    fn partial_selection_keeps_raw_lines_and_rejects_invalid_indices_or_joins() {
        let old = "甲\r\nb\rc\n未";
        let new = "甲\r\nB\nc\n末\r";
        assert_eq!(
            try_apply_selected_forward(old, new, &[1, 1]).unwrap(),
            "甲\r\nB\nc\n未"
        );
        assert_eq!(
            try_revert_selected(old, new, &[1]).unwrap(),
            "甲\r\nb\rc\n末\r"
        );
        assert_eq!(
            try_revert_selected(old, new, &[0]),
            Err(SelectionError::Context)
        );
        assert_eq!(
            try_revert_selected(old, new, &[4]),
            Err(SelectionError::OutOfRange)
        );
        assert_eq!(
            try_apply_selected_forward(old, new, &[usize::MAX]),
            Err(SelectionError::OutOfRange)
        );
        assert_eq!(
            try_apply_selected_forward("a", "a\nb\n", &[1]),
            Err(SelectionError::MissingBoundary)
        );
        assert_eq!(
            try_revert_selected("a", "a\nb\n", &[0]),
            Err(SelectionError::MissingBoundary)
        );
        assert_eq!(
            try_apply_selected_forward("a\r", "a\n\n", &[1]),
            Err(SelectionError::MissingBoundary)
        );
    }

    #[test]
    fn model_hides_line_terminators_without_losing_their_identity() {
        let diff = build_diff("a\r\nb\rc", "a\nb\r\nc\n");
        let rows: Vec<_> = diff
            .rows
            .iter()
            .map(|row| {
                let old = row.old_text.as_ref().unwrap();
                let new = row.new_text.as_ref().unwrap();
                assert_eq!(&**old, &**new);
                assert_eq!(row.kind, DiffRowKind::Replaced);
                (&**old, old.ending(), new.ending())
            })
            .collect();
        assert_eq!(
            rows,
            [("a", "\r\n", "\n"), ("b", "\r", "\r\n"), ("c", "", "\n")]
        );
    }

    #[test]
    fn budget_counts_cr_crlf_and_lf_exactly_like_the_diff() {
        let hostile = ("\r".repeat(16_000) + "\n").repeat(8);
        assert_eq!(raw_lines(&hostile).count(), 128_000);
        assert_eq!(check_diff_budget("", &hostile), Err(DiffLimit::TooLarge));
        assert_eq!(
            try_apply_selected_forward("", &hostile, &[0]),
            Err(SelectionError::Budget(DiffLimit::TooLarge))
        );
        assert!(check_diff_budget(&"\r".repeat(MAX_TEXT_LINES - 1), "x").is_ok());
        assert_eq!(
            check_diff_budget(&"\r".repeat(MAX_TEXT_LINES), "x"),
            Err(DiffLimit::TooLarge)
        );
        let line = "x".repeat(MAX_LINE_BYTES);
        assert!(check_diff_budget(&(line.clone() + "\r\n"), &line).is_ok());
        assert_eq!(
            check_diff_budget("", &(line + "x")),
            Err(DiffLimit::LineTooLong)
        );
        let large = ("x".repeat(4095) + "\n").repeat(MAX_TEXT_BYTES / 4096);
        assert_eq!(large.len(), MAX_TEXT_BYTES);
        assert!(check_diff_budget("", &large).is_ok());
        assert_eq!(check_diff_budget("a", &large), Err(DiffLimit::TooLarge));
    }

    #[test]
    fn optional_word_highlights_do_not_affect_line_mapping() {
        let old = "a".repeat(8192) + "\nfoo\n";
        let new = "b".repeat(8192) + "\nbar\n";
        let diff = build_line_diff(&old, &new);
        let bare = diff.clone();
        annotate_word_ranges(&diff, || true);
        assert_eq!(diff, bare);
        annotate_word_ranges(&diff, || false);
        assert!(diff.rows[0].old_highlight.is_empty());
        assert!(!diff.rows[1].old_highlight.is_empty());
        assert_eq!(change_rows(&diff), change_rows(&bare));
        assert_eq!(
            try_apply_selected_forward(&old, &new, &[1, 0]).unwrap(),
            new
        );
    }

    #[test]
    fn line_numbers_and_kinds() {
        let diff = build_diff("a\nb\nc\n", "a\nB\nc\nd\n");
        let kinds: Vec<DiffRowKind> = diff.rows.iter().map(|row| row.kind).collect();
        assert!(kinds.contains(&DiffRowKind::Context));
        assert!(kinds.contains(&DiffRowKind::Replaced));
        assert!(kinds.contains(&DiffRowKind::Added));
        assert_eq!(diff.additions, 2);
        assert_eq!(diff.deletions, 1);

        let replaced = diff
            .rows
            .iter()
            .find(|row| row.kind == DiffRowKind::Replaced)
            .unwrap();
        assert_eq!(replaced.old_line, Some(2));
        assert_eq!(replaced.new_line, Some(2));
        assert_eq!(replaced.old_text.as_deref(), Some("b"));
        assert_eq!(replaced.new_text.as_deref(), Some("B"));
    }

    #[test]
    fn pure_deletion_has_no_new_side() {
        let diff = build_diff("a\nb\n", "a\n");
        let deleted = diff
            .rows
            .iter()
            .find(|row| row.kind == DiffRowKind::Deleted)
            .unwrap();
        assert_eq!(deleted.old_line, Some(2));
        assert_eq!(deleted.new_line, None);
        assert_eq!(deleted.new_text, None);
        assert_eq!(diff.deletions, 1);
        assert_eq!(diff.additions, 0);
    }

    #[test]
    fn word_ranges_find_common_prefix_and_suffix() {
        let (old, new) = word_ranges("let answer = 41;", "let answer = 42;");
        assert_eq!(&"let answer = 41;"[old[0].clone()], "1");
        assert_eq!(&"let answer = 42;"[new[0].clone()], "2");
    }

    #[test]
    fn word_ranges_handle_unicode_and_insertions() {
        let (old, new) = word_ranges("你好世界", "你好 Rust 世界");
        assert!(old.is_empty());
        assert_eq!(&"你好 Rust 世界"[new[0].clone()], " Rust ");
    }

    #[test]
    fn word_ranges_highlight_multiple_inline_changes() {
        let old = "let foo = 1; foo();";
        let new = "let bar = 2; foo();";
        let (old_ranges, new_ranges) = word_ranges(old, new);
        let old_text: Vec<&str> = old_ranges.iter().map(|range| &old[range.clone()]).collect();
        let new_text: Vec<&str> = new_ranges.iter().map(|range| &new[range.clone()]).collect();
        assert_eq!(old_text, ["foo", "1"]);
        assert_eq!(new_text, ["bar", "2"]);
    }

    #[test]
    fn identical_lines_produce_identical_diff() {
        let diff = build_diff("same\n", "same\n");
        assert_eq!(diff.rows.len(), 1);
        assert_eq!(diff.rows[0].kind, DiffRowKind::Context);
        assert_eq!(diff.additions, 0);
        assert_eq!(diff.deletions, 0);
    }

    #[test]
    fn applies_and_reverts_selected_insertions() {
        let old = "a\nc\n";
        let new = "a\nb\nc\n";
        let diff = build_diff(old, new);
        let added = diff
            .rows
            .iter()
            .position(|row| row.kind == DiffRowKind::Added)
            .unwrap();
        assert_eq!(apply_selected_forward(old, new, &[added]), new);
        assert_eq!(revert_selected(old, new, &[added]), old);
        assert_eq!(apply_selected_forward(old, new, &[]), old);
        assert_eq!(revert_selected(old, new, &[]), new);
    }

    #[test]
    fn applies_and_reverts_selected_deletions_and_replacements() {
        let old = "a\nb\nc\nd\n";
        let new = "a\nB\nc\n";
        let diff = build_diff(old, new);
        let blocks = change_blocks(&diff);
        assert_eq!(blocks.len(), 2);
        // First block replaces b with B; second block deletes d.
        assert_eq!(apply_selected_forward(old, new, &blocks[0]), "a\nB\nc\nd\n");
        assert_eq!(apply_selected_forward(old, new, &blocks[1]), "a\nb\nc\n");
        assert_eq!(
            apply_selected_forward(old, new, &[blocks[0][0], blocks[1][0]]),
            new
        );
        assert_eq!(revert_selected(old, new, &blocks[0]), "a\nb\nc\n");
        assert_eq!(revert_selected(old, new, &blocks[1]), "a\nB\nc\nd\n");
        assert_eq!(
            revert_selected(old, new, &[blocks[0][0], blocks[1][0]]),
            old
        );
    }

    #[test]
    fn unified_rows_expand_replacements_into_old_and_new() {
        let diff = build_diff("a\nb\nc\n", "a\nB\nc\nd\n");
        assert_eq!(diff.unified_len(), 5);
        let mapped: Vec<_> = (0..diff.unified_len())
            .map(|display| diff.unified_row(display).unwrap())
            .collect();
        assert_eq!(
            mapped,
            vec![(0, false), (1, true), (1, false), (2, false), (3, false)]
        );
        assert!(diff.unified_row(5).is_none());
    }

    #[test]
    fn change_rows_returns_only_changed_rows() {
        let diff = build_diff("a\nb\n", "a\nc\nd\n");
        let rows = change_rows(&diff);
        assert!(!rows.is_empty());
        for row in rows {
            assert_ne!(diff.rows[row].kind, DiffRowKind::Context);
        }
    }
}
