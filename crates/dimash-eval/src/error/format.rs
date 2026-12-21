//! Форматирование ошибок времени выполнения с привязкой к исходному коду.
//!
//! Переиспользует [`SourceFile`] из `dimash-syntax`, чтобы позиция
//! `name:line:col` и подчёркивание `^^^` одинаково работали для UTF-8
//! (включая кириллицу и эмодзи) на этапе парсинга и вычисления.

use std::fmt::Write as _;

use dimash_syntax::{SourceFile, Span};

use super::{EvalError, StackFrame};

/// Форматирует [`EvalError`] в многострочное диагностическое сообщение.
///
/// Выводит код, позицию `name:line:col`, строку исходника с подчёркиванием
/// `^^^`, стек вызовов (если он непуст) и встроенную подсказку `hint:`.
pub fn format_eval_error(error: &EvalError, source: &SourceFile) -> String {
    let mut out = String::new();
    let loc = source.line_col(error.span.start);
    let _ = writeln!(out, "error[{}]: {}", error.code, error.message);
    let _ = writeln!(out, "  --> {}:{}", source.name(), loc);
    append_snippet(&mut out, source, error.span);
    append_stack_trace(&mut out, source, &error.stack_trace);
    let _ = writeln!(out, "hint: {}", error.code.default_hint());
    out
}

/// Добавляет фрагмент строки исходного кода и указатель `^^^` для диапазона.
fn append_snippet(out: &mut String, source: &SourceFile, span: Span) {
    let start_lc = source.line_col(span.start);
    let Some(line_text) = source.line_text(start_lc.line) else {
        return;
    };
    let line_num = start_lc.line.to_string();
    let gutter = " ".repeat(line_num.len());
    let (pad, carets) = build_underline(source, line_text, span);
    let _ = writeln!(out, "{gutter} |");
    let _ = writeln!(out, "{line_num} | {line_text}");
    let _ = writeln!(out, "{gutter} | {pad}{carets}");
}

/// Выводит кадры стека вызовов, если ошибка произошла внутри функций.
fn append_stack_trace(out: &mut String, source: &SourceFile, frames: &[StackFrame]) {
    if frames.is_empty() {
        return;
    }
    let _ = writeln!(out, "stack trace:");
    for frame in frames {
        let loc = source.line_col(frame.span.start);
        let _ = writeln!(
            out,
            "  at {} ({}:{})",
            frame.function_name,
            source.name(),
            loc
        );
    }
}

/// Вычисляет отступ и длину подчёркивания `^` по символьным колонкам UTF-8.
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
