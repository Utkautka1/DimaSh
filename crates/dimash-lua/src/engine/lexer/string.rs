//! Разбор коротких строк с escape-последовательностями и длинных `[[...]]`.
//!
//! Вынесен из `scan.rs`, чтобы соблюдать лимит размера функций и изолировать
//! логику декодирования строк и длинных комментариев Lua.

use crate::error::{LuaResult, SourcePos};

use super::scan::Lexer;

/// Читает строку в одинарных или двойных кавычках с поддержкой escape-последовательностей.
pub(crate) fn read_quoted_string(
    lexer: &mut Lexer<'_>,
    quote: char,
    start_pos: SourcePos,
) -> LuaResult<String> {
    lexer.bump();
    let mut out = String::new();
    while let Some(ch) = lexer.peek() {
        if ch == quote {
            lexer.bump();
            return Ok(out);
        }
        if ch == '\n' || ch == '\r' {
            return Err(lexer.err(start_pos, "незакрытая строка (перевод строки)"));
        }
        if ch == '\\' {
            let esc_pos = lexer.pos();
            lexer.bump();
            read_escape(lexer, esc_pos, &mut out)?;
        } else {
            out.push(ch);
            lexer.bump();
        }
    }
    Err(lexer.err(start_pos, "незакрытая строковая константа"))
}

/// Декодирует одну escape-последовательность после `\`.
fn read_escape(lexer: &mut Lexer<'_>, pos: SourcePos, out: &mut String) -> LuaResult<()> {
    let Some(ch) = lexer.peek() else {
        return Err(lexer.err(pos, "незавершённая escape-последовательность"));
    };
    match ch {
        'n' => push_bumped(lexer, out, '\n'),
        't' => push_bumped(lexer, out, '\t'),
        'r' => push_bumped(lexer, out, '\r'),
        '\\' => push_bumped(lexer, out, '\\'),
        '\'' => push_bumped(lexer, out, '\''),
        '"' => push_bumped(lexer, out, '"'),
        '0'..='9' => read_decimal_escape(lexer, pos, out)?,
        'a' => push_bumped(lexer, out, '\x07'),
        'b' => push_bumped(lexer, out, '\x08'),
        'f' => push_bumped(lexer, out, '\x0C'),
        'v' => push_bumped(lexer, out, '\x0B'),
        'x' => read_hex_escape(lexer, pos, out)?,
        other => return Err(lexer.err(pos, format!("неизвестный escape '\\{other}'"))),
    }
    Ok(())
}

/// Добавляет символ в буфер и сдвигает курсор лексера на один символ.
fn push_bumped(lexer: &mut Lexer<'_>, out: &mut String, ch: char) {
    out.push(ch);
    lexer.bump();
}

/// Разбирает шестнадцатеричный escape `\xHH`.
fn read_hex_escape(lexer: &mut Lexer<'_>, pos: SourcePos, out: &mut String) -> LuaResult<()> {
    lexer.bump();
    let mut digits = String::with_capacity(2);
    for _ in 0..2 {
        match lexer.peek() {
            Some(c) if c.is_ascii_hexdigit() => {
                digits.push(c);
                lexer.bump();
            }
            _ => return Err(lexer.err(pos, "ожидались 2 hex-цифры после '\\x'")),
        }
    }
    let val = u8::from_str_radix(&digits, 16)
        .map_err(|_| lexer.err(pos, "некорректный код в '\\xHH'"))?;
    out.push(char::from(val));
    Ok(())
}

/// Разбирает десятичный escape `\DDD` (от 1 до 3 цифр, максимум 255).
fn read_decimal_escape(lexer: &mut Lexer<'_>, pos: SourcePos, out: &mut String) -> LuaResult<()> {
    let mut digits = String::with_capacity(3);
    for _ in 0..3 {
        match lexer.peek() {
            Some(c) if c.is_ascii_digit() => {
                digits.push(c);
                lexer.bump();
            }
            _ => break,
        }
    }
    let val = digits
        .parse::<u16>()
        .map_err(|_| lexer.err(pos, "некорректный десятичный escape"))?;
    if val > 255 {
        return Err(lexer.err(pos, format!("escape '\\{digits}' превышает 255")));
    }
    out.push(char::from(val as u8));
    Ok(())
}

/// Пытается пропустить длинный комментарий `--[[...]]` или `--[=[...]=]`.
///
/// Возвращает `Ok(true)`, если комментарий действительно был длинным.
pub(crate) fn skip_long_comment(lexer: &mut Lexer<'_>, pos: SourcePos) -> LuaResult<bool> {
    if lexer.peek() != Some('[') {
        return Ok(false);
    }
    if read_long_bracket(lexer, pos)?.is_some() {
        return Ok(true);
    }
    Ok(false)
}

/// Читает длинную скобку `[[...]]` или `[=[...]=]`.
///
/// Возвращает `Ok(None)`, если после `[` не следует корректный открывающий разделитель.
pub(crate) fn read_long_bracket(
    lexer: &mut Lexer<'_>,
    start_pos: SourcePos,
) -> LuaResult<Option<String>> {
    let Some(level) = match_open_long_bracket(lexer) else {
        return Ok(None);
    };
    if lexer.peek() == Some('\r') {
        lexer.bump();
    }
    if lexer.peek() == Some('\n') {
        lexer.bump();
    }
    let mut out = String::new();
    while let Some(ch) = lexer.peek() {
        if ch == ']' && consume_close_long_bracket(lexer, level) {
            return Ok(Some(out));
        }
        out.push(ch);
        lexer.bump();
    }
    Err(lexer.err(start_pos, "незакрытая длинная строка или комментарий"))
}

/// Распознаёт и потребляет открывающую длинную скобку `[=*[` и возвращает число `=`.
fn match_open_long_bracket(lexer: &mut Lexer<'_>) -> Option<usize> {
    let rest = lexer.rest();
    if !rest.starts_with('[') {
        return None;
    }
    let mut level = 0usize;
    for ch in rest.chars().skip(1) {
        if ch == '=' {
            level += 1;
        } else if ch == '[' {
            for _ in 0..level + 2 {
                lexer.bump();
            }
            return Some(level);
        } else {
            return None;
        }
    }
    None
}

/// Проверяет и потребляет закрывающую длинную скобку `]=*]` заданного уровня.
fn consume_close_long_bracket(lexer: &mut Lexer<'_>, level: usize) -> bool {
    let rest = lexer.rest();
    if !rest.starts_with(']') {
        return false;
    }
    let bytes = rest.as_bytes();
    if bytes.len() < level + 2 || bytes[level + 1] != b']' {
        return false;
    }
    if !bytes[1..=level].iter().all(|b| *b == b'=') {
        return false;
    }
    for _ in 0..level + 2 {
        lexer.bump();
    }
    true
}
