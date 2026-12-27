//! Расчёт видимой ширины ANSI/OSC-строк и позиций курсора с учётом soft-wrap.

use std::iter::Peekable;
use std::str::Chars;

/// Вычисляет визуальную позицию `(row, col)` с учётом явных `\n` и soft-wrap.
pub(super) fn visual_pos(prompt_width: usize, text: &str, cols: usize) -> (usize, usize) {
    let cols = cols.max(1);
    let mut row = 0usize;
    let mut lines = text.split('\n').peekable();
    let mut first = true;
    while let Some(line) = lines.next() {
        let width = (if first { prompt_width } else { 0 }) + line.chars().count();
        first = false;
        if lines.peek().is_some() {
            row += width.saturating_sub(1) / cols + 1;
        } else {
            let extra = width.saturating_sub(1) / cols;
            let col = if width == 0 { 0 } else { width - extra * cols };
            return (row + extra, col);
        }
    }
    (row, 0)
}

/// Вычисляет видимую ширину строки с пропуском CSI (`\x1b[...`) и OSC (`\x1b]...\x07`/ST).
pub(super) fn visible_ansi_width(text: &str) -> usize {
    let mut width = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            width += 1;
            continue;
        }
        skip_escape_sequence(&mut chars);
    }
    width
}

fn skip_escape_sequence(chars: &mut Peekable<Chars<'_>>) {
    match chars.peek().copied() {
        Some(']') => skip_osc_sequence(chars),
        Some('[') => skip_csi_sequence(chars),
        Some(_) => {
            chars.next();
        }
        None => {}
    }
}

fn skip_osc_sequence(chars: &mut Peekable<Chars<'_>>) {
    chars.next();
    while let Some(ch) = chars.next() {
        if ch == '\x07' {
            return;
        }
        if ch == '\x1b' && chars.peek() == Some(&'\\') {
            chars.next();
            return;
        }
    }
}

fn skip_csi_sequence(chars: &mut Peekable<Chars<'_>>) {
    chars.next();
    for ch in chars.by_ref() {
        if ('@'..='~').contains(&ch) {
            return;
        }
    }
}
