//! Библиотека `string` стандартной библиотеки Lua.
//!
//! Реализует базовые операции над строками: длину, срезы (с отрицательными
//! индексами), смену регистра, повторение, разворот, коды байтов, поиск
//! подстроки и форматирование `string.format`.

use std::sync::{Arc, Mutex};

use crate::engine::value::{LuaTable, LuaValue};
use crate::error::LuaResult;

use super::core::runtime_err;

/// Собирает таблицу `string` с нативными функциями.
pub fn build_table() -> Arc<Mutex<LuaTable>> {
    let mut t = LuaTable::new();
    t.set_str("len", LuaValue::from_native("string.len", fn_len));
    t.set_str("sub", LuaValue::from_native("string.sub", fn_sub));
    t.set_str("upper", LuaValue::from_native("string.upper", fn_upper));
    t.set_str("lower", LuaValue::from_native("string.lower", fn_lower));
    t.set_str("rep", LuaValue::from_native("string.rep", fn_rep));
    t.set_str(
        "reverse",
        LuaValue::from_native("string.reverse", fn_reverse),
    );
    t.set_str("byte", LuaValue::from_native("string.byte", fn_byte));
    t.set_str("char", LuaValue::from_native("string.char", fn_char));
    t.set_str("find", LuaValue::from_native("string.find", fn_find));
    t.set_str("format", LuaValue::from_native("string.format", fn_format));
    Arc::new(Mutex::new(t))
}

/// Извлекает строковый аргумент (в Lua числа автоматически приводятся к строке).
fn require_str(args: &[LuaValue], idx: usize, name: &str) -> LuaResult<String> {
    match args.get(idx) {
        Some(LuaValue::Str(s)) => Ok(s.clone()),
        Some(LuaValue::Int(i)) => Ok(i.to_string()),
        Some(LuaValue::Float(f)) => Ok(f.to_string()),
        _ => Err(runtime_err(format!(
            "bad argument #{} to 'string.{name}' (string expected)",
            idx + 1
        ))),
    }
}

/// Переводит 1-indexed (или отрицательный) индекс Lua в 0-based индекс байта.
fn resolve_byte_index(idx: i64, len: usize) -> i64 {
    if idx < 0 { len as i64 + idx + 1 } else { idx }
}

/// Возвращает длину строки в байтах (`string.len(s)`).
fn fn_len(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let s = require_str(args, 0, "len")?;
    Ok(vec![LuaValue::Int(s.len() as i64)])
}

/// Возвращает подстроку по 1-based индексам с поддержкой отрицательных границ.
fn fn_sub(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let s = require_str(args, 0, "sub")?;
    let bytes = s.as_bytes();
    let len = bytes.len();
    let i_raw = args.get(1).and_then(LuaValue::as_i64).unwrap_or(1);
    let j_raw = args.get(2).and_then(LuaValue::as_i64).unwrap_or(-1);
    let start = resolve_byte_index(i_raw, len).max(1) as usize;
    let end = resolve_byte_index(j_raw, len).min(len as i64);
    if end < start as i64 || start > len {
        return Ok(vec![LuaValue::Str(String::new())]);
    }
    let slice = &bytes[start - 1..end as usize];
    Ok(vec![LuaValue::Str(
        String::from_utf8_lossy(slice).into_owned(),
    )])
}

/// Переводит строку в верхний регистр (`string.upper(s)`).
fn fn_upper(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    Ok(vec![LuaValue::Str(
        require_str(args, 0, "upper")?.to_uppercase(),
    )])
}

/// Переводит строку в нижний регистр (`string.lower(s)`).
fn fn_lower(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    Ok(vec![LuaValue::Str(
        require_str(args, 0, "lower")?.to_lowercase(),
    )])
}

/// Повторяет строку `n` раз с опциональным разделителем (`string.rep(s, n, sep)`).
fn fn_rep(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let s = require_str(args, 0, "rep")?;
    let n = args.get(1).and_then(LuaValue::as_i64).unwrap_or(0);
    if n <= 0 {
        return Ok(vec![LuaValue::Str(String::new())]);
    }
    let sep = args.get(2).and_then(LuaValue::as_str).unwrap_or("");
    let parts: Vec<&str> = std::iter::repeat_n(s.as_str(), n as usize).collect();
    Ok(vec![LuaValue::Str(parts.join(sep))])
}

/// Разворачивает строку по символам (`string.reverse(s)`).
fn fn_reverse(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let s = require_str(args, 0, "reverse")?;
    Ok(vec![LuaValue::Str(s.chars().rev().collect())])
}

/// Возвращает числовые коды байтов в диапазоне `i..=j` (`string.byte(s, i, j)`).
fn fn_byte(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let s = require_str(args, 0, "byte")?;
    let bytes = s.as_bytes();
    let len = bytes.len();
    let i_raw = args.get(1).and_then(LuaValue::as_i64).unwrap_or(1);
    let j_raw = args.get(2).and_then(LuaValue::as_i64).unwrap_or(i_raw);
    let start = resolve_byte_index(i_raw, len).max(1) as usize;
    let end = resolve_byte_index(j_raw, len).min(len as i64);
    if end < start as i64 || start > len {
        return Ok(Vec::new());
    }
    let out = bytes[start - 1..end as usize]
        .iter()
        .map(|&b| LuaValue::Int(b as i64))
        .collect();
    Ok(out)
}

/// Собирает строку из числовых кодов байтов (`string.char(...)`).
fn fn_char(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let mut bytes = Vec::with_capacity(args.len());
    for arg in args {
        let code = arg
            .as_i64()
            .ok_or_else(|| runtime_err("bad argument to 'string.char' (integer expected)"))?;
        if !(0..=255).contains(&code) {
            return Err(runtime_err(
                "bad argument to 'string.char' (value out of range)",
            ));
        }
        bytes.push(code as u8);
    }
    Ok(vec![LuaValue::Str(
        String::from_utf8_lossy(&bytes).into_owned(),
    )])
}

/// Ищет подстроку и возвращает 1-based `(start, end)` или `nil`.
fn fn_find(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let hay = require_str(args, 0, "find")?;
    let needle = require_str(args, 1, "find")?;
    let init_raw = args.get(2).and_then(LuaValue::as_i64).unwrap_or(1);
    let init = resolve_byte_index(init_raw, hay.len()).max(1) as usize;
    if init > hay.len() + 1 {
        return Ok(vec![LuaValue::Nil]);
    }
    let offset = init - 1;
    let slice = hay.get(offset..).unwrap_or("");
    let Some(pos) = slice.find(&needle) else {
        return Ok(vec![LuaValue::Nil]);
    };
    let start = offset + pos + 1;
    let end = start + needle.len().saturating_sub(1);
    Ok(vec![LuaValue::Int(start as i64), LuaValue::Int(end as i64)])
}

/// Форматирует строку с поддержкой `%s`, `%d`, `%i`, `%f`, `%x`, `%X`, `%o`, `%q`, `%%`.
fn fn_format(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let fmt = require_str(args, 0, "format")?;
    let mut out = String::new();
    let mut chars = fmt.chars().peekable();
    let mut arg_idx = 1;
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        if chars.peek() == Some(&'%') {
            chars.next();
            out.push('%');
            continue;
        }
        let spec = read_format_spec(&mut chars);
        let val = args.get(arg_idx).unwrap_or(&LuaValue::Nil);
        arg_idx += 1;
        out.push_str(&apply_format_spec(spec.0, spec.1, val)?);
    }
    Ok(vec![LuaValue::Str(out)])
}

/// Считывает опциональную точность `.N` и спецификатор символа после `%`.
fn read_format_spec(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> (char, Option<usize>) {
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() || matches!(c, '-' | '+' | ' ' | '0') {
            chars.next();
        } else {
            break;
        }
    }
    let precision = read_precision(chars);
    let kind = chars.next().unwrap_or('%');
    (kind, precision)
}

/// Считывает необязательную часть `.N` (точность вывода чисел) из формата.
fn read_precision(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<usize> {
    if chars.peek() != Some(&'.') {
        return None;
    }
    chars.next();
    let mut digits = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            digits.push(c);
            chars.next();
        } else {
            break;
        }
    }
    digits.parse::<usize>().ok()
}

/// Применяет один спецификатор форматирования к значению Lua.
fn apply_format_spec(kind: char, precision: Option<usize>, val: &LuaValue) -> LuaResult<String> {
    match kind {
        's' => Ok(val.to_lua_string()),
        'd' | 'i' => Ok(format_int_spec(val)?),
        'x' => Ok(format!("{:x}", as_int_arg(val, "x")?)),
        'X' => Ok(format!("{:X}", as_int_arg(val, "X")?)),
        'o' => Ok(format!("{:o}", as_int_arg(val, "o")?)),
        'f' => Ok(format_float_spec(val, precision.unwrap_or(6))?),
        'q' => Ok(format_quoted(val)),
        other => Err(runtime_err(format!(
            "invalid option '%{other}' to 'format'"
        ))),
    }
}

/// Форматирует целочисленный аргумент для `%d` / `%i`.
fn format_int_spec(val: &LuaValue) -> LuaResult<String> {
    Ok(as_int_arg(val, "d")?.to_string())
}

/// Преобразует значение к `i64` для целочисленных спецификаторов `format`.
fn as_int_arg(val: &LuaValue, spec: &str) -> LuaResult<i64> {
    match val {
        LuaValue::Int(i) => Ok(*i),
        LuaValue::Float(f) => Ok(*f as i64),
        _ => Err(runtime_err(format!(
            "bad argument to 'format' (number expected for '%{spec}')"
        ))),
    }
}

/// Форматирует вещественное число с заданной точностью для `%f`.
fn format_float_spec(val: &LuaValue, prec: usize) -> LuaResult<String> {
    let f = val
        .as_f64()
        .ok_or_else(|| runtime_err("bad argument to 'format' (number expected for '%f')"))?;
    Ok(format!("{f:.prec$}"))
}

/// Форматирует значение в виде Lua-литерала для `%q`.
fn format_quoted(val: &LuaValue) -> String {
    match val {
        LuaValue::Str(s) => format!("{s:?}"),
        other => other.to_lua_string(),
    }
}
