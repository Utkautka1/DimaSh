//! Форматирование диагностики с исходным фрагментом и UTF-8 подчёркиванием.
//!
//! Отрисовывает понятное человеку сообщение с позицией `name:line:col`,
//! строкой исходного кода, точным указателем `^^^` по символьным колонкам
//! (корректно для кириллицы и эмодзи) и опциональной подсказкой `hint:`.

use std::fmt::Write as _;

use super::{Diagnostic, DiagnosticLabel, HintProvider};
use crate::span::{SourceFile, Span};

/// Форматирует [`Diagnostic`] в многострочную строку для терминала или логов.
///
/// Приоритет выбора подсказки: `diag.hint` -> `hints.hint_for(diag.code)` -> отсутствует.
pub fn format_diagnostic(
    source: &SourceFile,
    diag: &Diagnostic,
    hints: Option<&dyn HintProvider>,
) -> String {
    let mut out = String::new();
    let loc = source.line_col(diag.span.start);
    let _ = writeln!(
        out,
        "{}[{}]: {}",
        diag.severity.as_str(),
        diag.code,
        diag.message
    );
    let _ = writeln!(out, "  --> {}:{}", source.name(), loc);
    append_snippet(&mut out, source, diag.span, None);
    for label in &diag.labels {
        append_label(&mut out, source, label);
    }
    if let Some(hint) = resolve_hint(diag, hints) {
        let _ = writeln!(out, "hint: {hint}");
    }
    out
}

/// Выбирает итоговый текст подсказки с учётом явного значения и провайдера.
fn resolve_hint(diag: &Diagnostic, hints: Option<&dyn HintProvider>) -> Option<String> {
    if let Some(explicit) = &diag.hint {
        return Some(explicit.clone());
    }
    hints.and_then(|provider| provider.hint_for(diag.code))
}

/// Добавляет строку исходника и подчёркивание `^^^` для заданного диапазона.
fn append_snippet(out: &mut String, source: &SourceFile, span: Span, note: Option<&str>) {
    let start_lc = source.line_col(span.start);
    let Some(line_text) = source.line_text(start_lc.line) else {
        return;
    };
    let line_num = start_lc.line.to_string();
    let gutter = " ".repeat(line_num.len());
    let (pad, carets) = build_underline(source, line_text, span);
    let _ = writeln!(out, "{gutter} |");
    let _ = writeln!(out, "{line_num} | {line_text}");
    match note {
        Some(msg) => {
            let _ = writeln!(out, "{gutter} | {pad}{carets} {msg}");
        }
        None => {
            let _ = writeln!(out, "{gutter} | {pad}{carets}");
        }
    }
}

/// Добавляет отформатированную дополнительную метку с позицией и текстом.
fn append_label(out: &mut String, source: &SourceFile, label: &DiagnosticLabel) {
    let loc = source.line_col(label.span.start);
    let _ = writeln!(out, "  --> {}:{}", source.name(), loc);
    append_snippet(out, source, label.span, Some(&label.message));
}

/// Строит отступ пробелами и строку из `^` по символьным колонкам UTF-8.
fn build_underline(source: &SourceFile, line_text: &str, span: Span) -> (String, String) {
    let start_lc = source.line_col(span.start);
    let end_lc = source.line_col(span.end);
    let start_col = start_lc.col.saturating_sub(1) as usize;
    let width = if end_lc.line == start_lc.line && end_lc.col > start_lc.col {
        end_lc.col.saturating_sub(start_lc.col) as usize
    } else if span.is_empty() {
        1
    } else {
        line_text.chars().count().saturating_sub(start_col).max(1)
    };
    (" ".repeat(start_col), "^".repeat(width))
}
