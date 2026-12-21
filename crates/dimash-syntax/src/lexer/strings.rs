//! Разбор строковых литералов: `'...'`, `"..."` (с интерполяцией) и raw-строк.
//!
//! Разделение на подфункции сохраняет исходную структуру интерполяции в
//! [`DoubleQuotePart`] и позволяет корректно обрабатывать ошибки в обоих
//! режимах лексера (`Strict` и `Lossy`).

use crate::lexer::LexerError;
use crate::lexer::cursor::Cursor;
use crate::lexer::word::{is_ident_continue, is_ident_start};
use crate::span::Span;
use crate::token::{DoubleQuotePart, Token, TokenKind};

/// Разбирает буквальную строку в одинарных кавычках `'...'`.
pub(crate) fn scan_single_quoted(
    cursor: &mut Cursor<'_>,
    start: usize,
) -> Result<Token, LexerError> {
    cursor.bump();
    let content_start = cursor.pos();
    while let Some(ch) = cursor.bump() {
        if ch == '\'' {
            let end = cursor.pos();
            let raw = cursor.slice_from(content_start);
            let text = raw.strip_suffix('\'').unwrap_or(raw).to_owned();
            return Ok(Token::new(
                TokenKind::SingleQuoted(text),
                Span::new(start, end),
            ));
        }
    }
    Err(LexerError::new(
        "незакрытая одинарная кавычка",
        Span::new(start, cursor.pos()),
    ))
}

/// Разбирает интерполируемую строку `"..."` с escape-последовательностями и `$`/`$(...)`.
pub(crate) fn scan_double_quoted(
    cursor: &mut Cursor<'_>,
    start: usize,
) -> Result<Token, LexerError> {
    cursor.bump();
    let mut parts = Vec::new();
    let mut buf = String::new();
    while let Some(ch) = cursor.peek() {
        if ch == '"' {
            cursor.bump();
            flush_text_part(&mut buf, &mut parts);
            return Ok(Token::new(
                TokenKind::DoubleQuoted(parts),
                Span::new(start, cursor.pos()),
            ));
        }
        step_double_quoted(cursor, ch, start, &mut parts, &mut buf)?;
    }
    Err(LexerError::new(
        "незакрытая двойная кавычка",
        Span::new(start, cursor.pos()),
    ))
}

/// Обрабатывает один символ или конструкцию (`\`, `$`) внутри двойных кавычек.
fn step_double_quoted(
    cursor: &mut Cursor<'_>,
    ch: char,
    quote_start: usize,
    parts: &mut Vec<DoubleQuotePart>,
    buf: &mut String,
) -> Result<(), LexerError> {
    match ch {
        '\\' => push_double_escape(cursor, buf, quote_start)?,
        '$' => {
            flush_text_part(buf, parts);
            scan_dollar_in_double(cursor, parts, buf)?;
        }
        _ => {
            cursor.bump();
            buf.push(ch);
        }
    }
    Ok(())
}

/// Сбрасывает накопленный текстовый буфер в список сегментов, если он не пуст.
fn flush_text_part(buf: &mut String, parts: &mut Vec<DoubleQuotePart>) {
    if !buf.is_empty() {
        parts.push(DoubleQuotePart::Text(std::mem::take(buf)));
    }
}

/// Обрабатывает escape-последовательности `\"`, `\\`, `\n`, `\t`, `\$` внутри `"..."`.
fn push_double_escape(
    cursor: &mut Cursor<'_>,
    buf: &mut String,
    quote_start: usize,
) -> Result<(), LexerError> {
    cursor.bump();
    let Some(escaped) = cursor.bump() else {
        return Err(LexerError::new(
            "незавершённая escape-последовательность в строке",
            Span::new(quote_start, cursor.pos()),
        ));
    };
    match escaped {
        '"' => buf.push('"'),
        '\\' => buf.push('\\'),
        'n' => buf.push('\n'),
        't' => buf.push('\t'),
        '$' => buf.push('$'),
        other => {
            buf.push('\\');
            buf.push(other);
        }
    }
    Ok(())
}

/// Разбирает `$var`, `${var}` или `$(cmd)` внутри двойных кавычек.
fn scan_dollar_in_double(
    cursor: &mut Cursor<'_>,
    parts: &mut Vec<DoubleQuotePart>,
    buf: &mut String,
) -> Result<(), LexerError> {
    let start = cursor.pos();
    match cursor.peek_next() {
        Some('(') => parts.push(scan_cmd_subst_raw(cursor, start)?),
        Some('{') => parts.push(scan_braced_var_part(cursor, start)?),
        Some(ch) if is_ident_start(ch) || ch.is_ascii_digit() => {
            cursor.bump();
            let name = cursor.eat_while(is_ident_continue).to_owned();
            let span = Span::new(start, cursor.pos());
            parts.push(DoubleQuotePart::Var { name, span });
        }
        _ => {
            cursor.bump();
            buf.push('$');
        }
    }
    Ok(())
}

/// Разбирает `${name}` внутри двойных кавычек и возвращает сегмент [`DoubleQuotePart::Var`].
fn scan_braced_var_part(
    cursor: &mut Cursor<'_>,
    start: usize,
) -> Result<DoubleQuotePart, LexerError> {
    cursor.bump();
    cursor.bump();
    let name = cursor.eat_while(|ch| ch != '}' && ch != '"').to_owned();
    if cursor.peek() != Some('}') || name.is_empty() {
        return Err(LexerError::new(
            "некорректная или незакрытая подстановка ${...}",
            Span::new(start, cursor.pos()),
        ));
    }
    cursor.bump();
    Ok(DoubleQuotePart::Var {
        name,
        span: Span::new(start, cursor.pos()),
    })
}

/// Разбирает `$(...)` внутри двойных кавычек, учитывая вложенные скобки и кавычки.
fn scan_cmd_subst_raw(
    cursor: &mut Cursor<'_>,
    start: usize,
) -> Result<DoubleQuotePart, LexerError> {
    cursor.bump();
    cursor.bump();
    let raw_start = cursor.pos();
    let mut depth: usize = 1;
    while let Some(ch) = cursor.bump() {
        if step_cmd_subst(cursor, ch, &mut depth) {
            let raw_slice = cursor.slice_from(raw_start);
            let raw = raw_slice.strip_suffix(')').unwrap_or(raw_slice).to_owned();
            return Ok(DoubleQuotePart::CmdSubst {
                raw,
                span: Span::new(start, cursor.pos()),
            });
        }
    }
    Err(LexerError::new(
        "незакрытая подстановка команды $(...)",
        Span::new(start, cursor.pos()),
    ))
}

/// Обновляет глубину вложенности скобок внутри `$(...)`; возвращает `true` при закрытии.
fn step_cmd_subst(cursor: &mut Cursor<'_>, ch: char, depth: &mut usize) -> bool {
    match ch {
        '(' => *depth = depth.saturating_add(1),
        ')' => {
            *depth = depth.saturating_sub(1);
            return *depth == 0;
        }
        '\'' | '"' => skip_nested_quote(cursor, ch),
        _ => {}
    }
    false
}

/// Пропускает вложенную кавыченную строку внутри `$(...)`, не ломая подсчёт скобок.
fn skip_nested_quote(cursor: &mut Cursor<'_>, quote: char) {
    while let Some(ch) = cursor.bump() {
        if quote == '"' && ch == '\\' {
            cursor.bump();
        } else if ch == quote {
            break;
        }
    }
}

/// Проверяет наличие заголовка raw-строки `r'...'`, `r"..."` или `r#"..."#` на остатке строки.
pub(crate) fn detect_raw_header(rest: &str) -> Option<(usize, char)> {
    let after_r = rest.strip_prefix('r')?;
    let hashes = after_r.bytes().take_while(|&b| b == b'#').count();
    let delim = after_r.get(hashes..)?.chars().next()?;
    if hashes == 0 && (delim == '\'' || delim == '"') {
        Some((0, delim))
    } else if hashes > 0 && delim == '"' {
        Some((hashes, delim))
    } else {
        None
    }
}

/// Разбирает raw-строку `r'...'` или `r#"..."#` без обработки escape и подстановок.
pub(crate) fn scan_raw_string(
    cursor: &mut Cursor<'_>,
    start: usize,
    hashes: usize,
    delim: char,
) -> Result<Token, LexerError> {
    advance_raw_prefix(cursor, hashes);
    let content_start = cursor.pos();
    while !cursor.is_eof() {
        let before_close = cursor.pos();
        if cursor.peek() == Some(delim) && try_consume_raw_close(cursor, delim, hashes) {
            let text = cursor_slice_range(cursor, content_start, before_close);
            return Ok(Token::new(
                TokenKind::RawString(text),
                Span::new(start, cursor.pos()),
            ));
        }
        cursor.bump();
    }
    Err(LexerError::new(
        "незакрытая raw-строка",
        Span::new(start, cursor.pos()),
    ))
}

/// Сдвигает курсор через открывающий префикс `r`, `#...` и открывающую кавычку.
fn advance_raw_prefix(cursor: &mut Cursor<'_>, hashes: usize) {
    cursor.bump();
    for _ in 0..hashes {
        cursor.bump();
    }
    cursor.bump();
}

/// Проверяет и потребляет закрывающую последовательность кавычки и заданного числа `#`.
fn try_consume_raw_close(cursor: &mut Cursor<'_>, delim: char, hashes: usize) -> bool {
    let mut closing = String::with_capacity(1 + hashes);
    closing.push(delim);
    for _ in 0..hashes {
        closing.push('#');
    }
    cursor.eat_str(&closing)
}

/// Извлекает строку по уже известному диапазону внутри текущего курсора.
fn cursor_slice_range(cursor: &Cursor<'_>, content_start: usize, end: usize) -> String {
    let full = cursor.slice_from(content_start);
    let len = end.saturating_sub(content_start);
    full.get(..len).unwrap_or(full).to_owned()
}
