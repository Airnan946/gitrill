//! Background syntax annotation for diff lines using syntect's TextMate grammars.

use std::path::Path;
use std::sync::LazyLock;

use cpui::Color;
use gitrill_model::diff::{Diff, DiffRowKind, SyntaxKind, SyntaxSpan};
use syntect::parsing::{ParseState, ScopeStack, SyntaxSet};

struct SyntaxAssets {
    syntaxes: SyntaxSet,
}

static ASSETS: LazyLock<SyntaxAssets> = LazyLock::new(|| SyntaxAssets {
    syntaxes: SyntaxSet::load_defaults_newlines(),
});

/// Highlights every old/new line of `diff` using the syntax matching `path`'s extension.
///
/// This is intended to run off the UI thread when a diff model is prepared; lines are parsed with
/// persistent old/new parser states so multi-line comments and strings keep their scope.
pub fn annotate_diff(diff: &Diff, path: &str) {
    annotate_until_cancelled(diff, path, || false)
}
pub fn annotate_until_cancelled(diff: &Diff, path: &str, cancelled: impl Fn() -> bool) {
    annotate_in_batches(diff, path, cancelled, || {});
}

/// Publish complete lines in source order and notify the host periodically.
/// Reuse context spans only when both the parser state and scope stack agree.
pub fn annotate_in_batches(
    diff: &Diff,
    path: &str,
    cancelled: impl Fn() -> bool,
    mut notify: impl FnMut(),
) {
    if cancelled() {
        return;
    }
    let assets = &*ASSETS;
    let extension = Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");
    // The bundled grammar set may lack TypeScript and JSX. Use JavaScript
    // highlighting for their shared syntax when a native grammar is absent.
    let Some(syntax) = assets
        .syntaxes
        .find_syntax_by_extension(extension)
        .or_else(|| match extension {
            "ts" | "tsx" | "jsx" | "mjs" | "cjs" => assets.syntaxes.find_syntax_by_extension("js"),
            _ => None,
        })
    else {
        return;
    };
    if syntax.name == "Plain Text" {
        return;
    }

    let mut left = (ParseState::new(syntax), ScopeStack::new());
    // In the common case both sides share the exact same parser state.
    let mut right = None;
    for (index, row) in diff.rows.iter().enumerate() {
        if cancelled() {
            return;
        }
        if row.kind != DiffRowKind::Context && right.is_none() {
            right = Some(left.clone());
        }
        if let Some(text) = row.old_text.as_deref() {
            row.old_syntax.publish(highlight_line(
                &mut left.0,
                &mut left.1,
                text,
                &assets.syntaxes,
            ));
        }
        if let Some((state, stack)) = &mut right {
            if let Some(text) = row.new_text.as_deref() {
                row.new_syntax
                    .publish(highlight_line(state, stack, text, &assets.syntaxes));
            }
            if *state == left.0 && *stack == left.1 {
                right = None;
            }
        } else {
            row.new_syntax.share_from(&row.old_syntax);
        }
        if (index + 1) % 256 == 0 {
            notify();
        }
    }
    if !diff.rows.len().is_multiple_of(256) {
        notify();
    }
}

fn highlight_line(
    state: &mut ParseState,
    stack: &mut ScopeStack,
    text: &str,
    syntaxes: &SyntaxSet,
) -> Vec<SyntaxSpan> {
    let mut line = String::with_capacity(text.len() + 1);
    line.push_str(text);
    line.push('\n');
    let ops = state.parse_line(&line, syntaxes).unwrap_or_default();
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    for (offset, op) in ops {
        let end = offset.min(text.len());
        if end > cursor {
            push_span(&mut spans, cursor, end, classify(stack));
            cursor = end;
        }
        let _ = stack.apply(&op);
    }
    if cursor < text.len() {
        push_span(&mut spans, cursor, text.len(), classify(stack));
    }
    spans
}

fn push_span(spans: &mut Vec<SyntaxSpan>, start: usize, end: usize, kind: Option<SyntaxKind>) {
    let Some(kind) = kind else {
        return;
    };
    if let Some(last) = spans.last_mut()
        && last.kind == kind
        && last.range.end == start
    {
        last.range.end = end;
        return;
    }
    spans.push(SyntaxSpan {
        range: start..end,
        kind,
    });
}

fn classify(stack: &ScopeStack) -> Option<SyntaxKind> {
    let scope = stack.as_slice().last()?.to_string();
    if scope.contains("comment") {
        Some(SyntaxKind::Comment)
    } else if scope.contains("string") {
        Some(SyntaxKind::String)
    } else if scope.contains("constant.numeric") || scope.contains("numeric") {
        Some(SyntaxKind::Number)
    } else if scope.contains("operator") {
        Some(SyntaxKind::Operator)
    } else if scope.contains("entity.name.type")
        || scope.contains("entity.name.class")
        || scope.contains("entity.name.struct")
        || scope.contains("entity.name.enum")
        || scope.contains("entity.name.interface")
        || scope.contains("entity.name.trait")
        || scope.contains("support.type")
    {
        Some(SyntaxKind::Type)
    } else if scope.contains("keyword")
        || scope.contains("storage.type")
        || scope.contains("storage.modifier")
    {
        Some(SyntaxKind::Keyword)
    } else if scope.contains("entity.name.function")
        || scope.contains("support.function")
        || scope.contains("entity.name.method")
    {
        Some(SyntaxKind::Function)
    } else if scope.contains("constant") {
        Some(SyntaxKind::Constant)
    } else if scope.contains("variable") {
        Some(SyntaxKind::Variable)
    } else if scope.contains("punctuation") {
        Some(SyntaxKind::Punctuation)
    } else {
        None
    }
}

/// Maps a syntax category to a foreground color suitable for the active theme.
pub fn color(kind: SyntaxKind, dark: bool) -> Option<Color> {
    Some(match (kind, dark) {
        (SyntaxKind::Keyword, true) => Color::hex(0xc586c0),
        (SyntaxKind::Keyword, false) => Color::hex(0xa626a4),
        (SyntaxKind::Type, true) => Color::hex(0x4ec9b0),
        (SyntaxKind::Type, false) => Color::hex(0x0b7285),
        (SyntaxKind::Function, true) => Color::hex(0xdcdcaa),
        (SyntaxKind::Function, false) => Color::hex(0x285ccd),
        (SyntaxKind::String, true) => Color::hex(0xce9178),
        (SyntaxKind::String, false) => Color::hex(0x216c34),
        (SyntaxKind::Number, true) => Color::hex(0xb5cea8),
        (SyntaxKind::Number, false) => Color::hex(0x986801),
        (SyntaxKind::Comment, true) => Color::hex(0x93bf7b),
        (SyntaxKind::Comment, false) => Color::hex(0x58657b),
        (SyntaxKind::Constant, true) => Color::hex(0x569cd6),
        (SyntaxKind::Constant, false) => Color::hex(0x0184bc),
        (SyntaxKind::Operator, true) => Color::hex(0xd4d4d4),
        (SyntaxKind::Operator, false) => Color::hex(0x0184bc),
        (SyntaxKind::Punctuation | SyntaxKind::Variable, _) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitrill_model::diff::build_diff;

    #[test]
    fn annotates_rust_keywords_strings_comments_and_numbers() {
        let old = "// old comment\nfn main() {\n    let value = 1;\n}\n";
        let new = "// new comment\nfn main() {\n    let value = 2;\n}\n";
        let diff = build_diff(old, new);
        annotate_diff(&diff, "src/main.rs");
        let all: Vec<SyntaxKind> = diff
            .rows
            .iter()
            .flat_map(|row| row.old_syntax.iter().chain(row.new_syntax.iter()))
            .map(|span| span.kind)
            .collect();
        assert!(all.contains(&SyntaxKind::Keyword));
        assert!(all.contains(&SyntaxKind::Comment));
        assert!(all.contains(&SyntaxKind::Number));
    }

    #[test]
    fn plain_extension_gets_no_spans() {
        let diff = build_diff("a\n", "b\n");
        annotate_diff(&diff, "notes.unknown");
        assert!(diff.rows.iter().all(|row| row.new_syntax.is_empty()));
    }

    #[test]
    fn shares_identical_context_but_preserves_diverging_multiline_states() {
        let diff = build_diff(
            "fn x() {}\n/*\nlet n = 1;\n*/\n",
            "fn x() {}\n//\nlet n = 1;\n//\n",
        );
        annotate_diff(&diff, "code.rs");
        let first = &diff.rows[0];
        assert!(!first.old_syntax.is_empty());
        assert_eq!(first.old_syntax.as_ptr(), first.new_syntax.as_ptr());
        let changed_scope = &diff.rows[2];
        assert_eq!(changed_scope.kind, DiffRowKind::Context);
        assert!(
            changed_scope
                .old_syntax
                .iter()
                .any(|s| s.kind == SyntaxKind::Comment)
        );
        assert!(
            changed_scope
                .new_syntax
                .iter()
                .any(|s| s.kind == SyntaxKind::Keyword)
        );
    }

    #[test]
    fn cancels_between_batches_without_touching_line_mapping() {
        let text = "let n = 1;\n".repeat(512);
        let diff = build_diff(&text, &text);
        let batches = std::cell::Cell::new(0);
        annotate_in_batches(
            &diff,
            "code.rs",
            || batches.get() != 0,
            || batches.set(batches.get() + 1),
        );
        assert_eq!(batches.get(), 1);
        assert!(!diff.rows[255].old_syntax.is_empty());
        assert!(diff.rows[256].old_syntax.is_empty());
        assert_eq!(diff.rows[511].old_line, Some(512));
        assert_eq!(diff.unified_len(), 512);
    }
}
