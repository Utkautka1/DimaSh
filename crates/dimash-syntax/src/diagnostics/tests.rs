//! Unit-тесты форматирования диагностики, UTF-8 подчёркивания и `HintProvider`.

use super::*;
use crate::span::{SourceFile, SourceId, Span};

struct CustomHints;

impl HintProvider for CustomHints {
    fn hint_for(&self, code: DiagnosticCode) -> Option<String> {
        match code {
            DiagnosticCode::UnterminatedString => {
                Some("добавьте закрывающую кавычку (из Lua)".to_owned())
            }
            _ => None,
        }
    }
}

#[test]
fn diagnostic_code_display_and_default_hint() {
    assert_eq!(DiagnosticCode::UnterminatedString.to_string(), "E0101");
    assert_eq!(DiagnosticCode::InvalidSyntax.to_string(), "E0109");
    assert!(!DiagnosticCode::MaxDepthExceeded.default_hint().is_empty());
}

#[test]
fn format_diagnostic_renders_header_location_underline_and_default_hint() {
    let src = SourceFile::new(SourceId(0), "script.dsh", "echo \"hello");
    let diag = Diagnostic::error(
        DiagnosticCode::UnterminatedString,
        "unterminated string literal",
        Span::new(5, 11),
    );
    let rendered = format_diagnostic(&src, &diag, Some(&DefaultHintProvider));
    assert!(rendered.contains("error[E0101]: unterminated string literal"));
    assert!(rendered.contains("--> script.dsh:1:6"));
    assert!(rendered.contains("1 | echo \"hello"));
    assert!(rendered.contains("     ^^^^^^"));
    assert!(rendered.contains("hint: add the matching closing quote"));
}

#[test]
fn format_diagnostic_aligns_utf8_cyrillic_and_emoji() {
    let text = "привет 🚀 \"мир";
    let src = SourceFile::new(SourceId(0), "utf8.dsh", text);
    let start = text.find('"').unwrap_or(0);
    let end = text.len();
    let diag = Diagnostic::error(
        DiagnosticCode::UnterminatedString,
        "незакрытая строка",
        Span::new(start, end),
    );
    let rendered = format_diagnostic(&src, &diag, None);
    assert!(rendered.contains("--> utf8.dsh:1:10"));
    assert!(rendered.contains("         ^^^^"));
    assert!(!rendered.contains("hint:"));
}

#[test]
fn custom_hint_provider_and_explicit_hint_precedence() {
    let src = SourceFile::new(SourceId(0), "a.dsh", "let x = \"abc");
    let diag = Diagnostic::error(
        DiagnosticCode::UnterminatedString,
        "unterminated string",
        Span::new(8, 12),
    );
    let with_lua = format_diagnostic(&src, &diag, Some(&CustomHints));
    assert!(with_lua.contains("hint: добавьте закрывающую кавычку (из Lua)"));

    let with_explicit = diag.with_hint("local explicit hint");
    let rendered = format_diagnostic(&src, &with_explicit, Some(&CustomHints));
    assert!(rendered.contains("hint: local explicit hint"));
    assert!(!rendered.contains("из Lua"));
}

#[test]
fn format_diagnostic_handles_multiline_span_and_labels() {
    let src = SourceFile::new(SourceId(0), "m.dsh", "if true {\n  echo hi");
    let diag = Diagnostic::error(
        DiagnosticCode::UnexpectedEof,
        "unexpected end of file",
        Span::new(0, src.text().len()),
    )
    .with_label(Span::new(8, 9), "block opened here");
    let rendered = format_diagnostic(&src, &diag, None);
    assert!(rendered.contains("error[E0107]: unexpected end of file"));
    assert!(rendered.contains("1 | if true {"));
    assert!(rendered.contains("block opened here"));
}
