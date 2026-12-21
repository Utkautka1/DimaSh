//! Базовые глобальные функции стандартной библиотеки Lua.
//!
//! Содержит функции интроспекции, приведения типов, итераторов, сырого доступа
//! к таблицам, генерации ошибок и вывода через `print`.

use crate::engine::value::{LuaTable, LuaValue, lock_table};
use crate::error::{LuaError, LuaErrorCode, LuaResult};

use super::{OutputSinkCell, write_output};

/// Регистрирует базовые функции Lua в таблице глобалов.
pub fn install(globals: &mut LuaTable, sink: OutputSinkCell) {
    globals.set_str("type", LuaValue::from_native("type", fn_type));
    globals.set_str("tostring", LuaValue::from_native("tostring", fn_tostring));
    globals.set_str("tonumber", LuaValue::from_native("tonumber", fn_tonumber));
    globals.set_str("next", LuaValue::from_native("next", fn_next));
    globals.set_str("pairs", LuaValue::from_native("pairs", fn_pairs));
    globals.set_str("ipairs", LuaValue::from_native("ipairs", fn_ipairs));
    globals.set_str("error", LuaValue::from_native("error", fn_error));
    globals.set_str("assert", LuaValue::from_native("assert", fn_assert));
    globals.set_str("select", LuaValue::from_native("select", fn_select));
    install_raw_ops(globals);
    globals.set_str(
        "print",
        LuaValue::from_native("print", move |args| fn_print(&sink, args)),
    );
}

/// Регистрирует функции прямого доступа к таблицам (`raw*`).
fn install_raw_ops(globals: &mut LuaTable) {
    globals.set_str("rawget", LuaValue::from_native("rawget", fn_rawget));
    globals.set_str("rawset", LuaValue::from_native("rawset", fn_rawset));
    globals.set_str("rawequal", LuaValue::from_native("rawequal", fn_rawequal));
    globals.set_str("rawlen", LuaValue::from_native("rawlen", fn_rawlen));
}

/// Возвращает имя типа первого аргумента (`type(v)`).
fn fn_type(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let val = args.first().unwrap_or(&LuaValue::Nil);
    Ok(vec![LuaValue::Str(val.type_name().to_string())])
}

/// Преобразует первый аргумент в строку (`tostring(v)`).
fn fn_tostring(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let val = args.first().unwrap_or(&LuaValue::Nil);
    Ok(vec![LuaValue::Str(val.to_lua_string())])
}

/// Преобразует число или строку в число с опциональным основанием `2..=36`.
fn fn_tonumber(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let val = args.first().unwrap_or(&LuaValue::Nil);
    if let Some(base_val) = args.get(1) {
        if !matches!(base_val, LuaValue::Nil) {
            return parse_with_base(val, base_val);
        }
    }
    Ok(vec![parse_number_default(val)])
}

/// Разбирает значение без явного основания системы счисления.
fn parse_number_default(val: &LuaValue) -> LuaValue {
    match val {
        LuaValue::Int(i) => LuaValue::Int(*i),
        LuaValue::Float(f) => LuaValue::Float(*f),
        LuaValue::Str(s) => parse_str_auto(s.trim()),
        _ => LuaValue::Nil,
    }
}

/// Пытается разобрать строку сначала как `i64`, затем как `f64`.
fn parse_str_auto(trimmed: &str) -> LuaValue {
    if let Ok(i) = trimmed.parse::<i64>() {
        return LuaValue::Int(i);
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        return LuaValue::Float(f);
    }
    LuaValue::Nil
}

/// Разбирает строковое представление целого числа в системе счисления `2..=36`.
fn parse_with_base(val: &LuaValue, base_val: &LuaValue) -> LuaResult<Vec<LuaValue>> {
    let base = base_val.as_i64().unwrap_or(-1);
    if !(2..=36).contains(&base) {
        return Err(runtime_err("base out of range"));
    }
    let Some(raw) = val.as_str() else {
        return Ok(vec![LuaValue::Nil]);
    };
    let parsed = i64::from_str_radix(raw.trim(), base as u32)
        .map(LuaValue::Int)
        .unwrap_or(LuaValue::Nil);
    Ok(vec![parsed])
}

/// Возвращает следующую пару `(ключ, значение)` таблицы (`next(t, k)`).
fn fn_next(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl = require_table(args.first(), "next")?;
    let key = args.get(1).unwrap_or(&LuaValue::Nil);
    let next = lock_table(tbl).next_key(key);
    match next {
        Some((k, v)) => Ok(vec![k, v]),
        None => Ok(vec![LuaValue::Nil]),
    }
}

/// Возвращает тройку `(next, t, nil)` для цикла `for k, v in pairs(t)`.
fn fn_pairs(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl = args.first().cloned().unwrap_or(LuaValue::Nil);
    require_table(Some(&tbl), "pairs")?;
    Ok(vec![
        LuaValue::from_native("next", fn_next),
        tbl,
        LuaValue::Nil,
    ])
}

/// Возвращает тройку `(ipairs_iter, t, 0)` для цикла `for i, v in ipairs(t)`.
fn fn_ipairs(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl = args.first().cloned().unwrap_or(LuaValue::Nil);
    require_table(Some(&tbl), "ipairs")?;
    Ok(vec![
        LuaValue::from_native("ipairs_iter", fn_ipairs_iter),
        tbl,
        LuaValue::Int(0),
    ])
}

/// Шаг итератора `ipairs`: возвращает `(idx + 1, t[idx + 1])` либо `nil`.
fn fn_ipairs_iter(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl = require_table(args.first(), "ipairs")?;
    let idx = args.get(1).and_then(LuaValue::as_i64).unwrap_or(0) + 1;
    let val = lock_table(tbl).get_int(idx);
    if matches!(val, LuaValue::Nil) {
        return Ok(vec![LuaValue::Nil]);
    }
    Ok(vec![LuaValue::Int(idx), val])
}

/// Немедленно прерывает выполнение с ошибкой `RuntimeError`.
fn fn_error(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let msg = args
        .first()
        .map(LuaValue::to_lua_string)
        .unwrap_or_else(|| "error".to_string());
    Err(runtime_err(msg))
}

/// Проверяет истинность первого аргумента и возвращает все аргументы при успехе.
fn fn_assert(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let cond = args.first().unwrap_or(&LuaValue::Nil);
    if cond.is_truthy() {
        return Ok(args.to_vec());
    }
    let msg = args
        .get(1)
        .map(LuaValue::to_lua_string)
        .unwrap_or_else(|| "assertion failed!".to_string());
    Err(runtime_err(msg))
}

/// Возвращает число аргументов (`"#"`) либо срез начиная с позиции `index`.
fn fn_select(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let first = args.first().unwrap_or(&LuaValue::Nil);
    let rest = if args.len() > 1 { &args[1..] } else { &[] };
    if first.as_str() == Some("#") {
        return Ok(vec![LuaValue::Int(rest.len() as i64)]);
    }
    let Some(idx) = first.as_i64() else {
        return Err(runtime_err("bad argument #1 to 'select' (number expected)"));
    };
    let start = resolve_select_index(idx, rest.len())?;
    Ok(rest[start..].to_vec())
}

/// Вычисляет 0-based смещение для `select`, поддерживая отрицательные индексы.
fn resolve_select_index(idx: i64, len: usize) -> LuaResult<usize> {
    if idx == 0 {
        return Err(runtime_err(
            "bad argument #1 to 'select' (index out of range)",
        ));
    }
    if idx < 0 {
        let pos = len as i64 + idx;
        return if pos < 0 {
            Err(runtime_err(
                "bad argument #1 to 'select' (index out of range)",
            ))
        } else {
            Ok(pos as usize)
        };
    }
    let pos = (idx - 1) as usize;
    Ok(pos.min(len))
}

/// Читает значение таблицы без метатаблиц (`rawget(t, k)`).
fn fn_rawget(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl = require_table(args.first(), "rawget")?;
    let key = args.get(1).unwrap_or(&LuaValue::Nil);
    Ok(vec![lock_table(tbl).get(key)])
}

/// Записывает значение в таблицу без метатаблиц и возвращает её (`rawset(t, k, v)`).
fn fn_rawset(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl_val = args.first().cloned().unwrap_or(LuaValue::Nil);
    let tbl = require_table(Some(&tbl_val), "rawset")?;
    let key = args.get(1).cloned().unwrap_or(LuaValue::Nil);
    let val = args.get(2).cloned().unwrap_or(LuaValue::Nil);
    lock_table(tbl).set(key, val)?;
    Ok(vec![tbl_val])
}

/// Проверяет равенство без метаметодов (`rawequal(a, b)`).
fn fn_rawequal(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let lhs = args.first().unwrap_or(&LuaValue::Nil);
    let rhs = args.get(1).unwrap_or(&LuaValue::Nil);
    Ok(vec![LuaValue::Bool(lhs.lua_eq(rhs))])
}

/// Возвращает длину строки или массивной части таблицы (`rawlen(v)`).
fn fn_rawlen(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let val = args.first().unwrap_or(&LuaValue::Nil);
    match val {
        LuaValue::Str(s) => Ok(vec![LuaValue::Int(s.len() as i64)]),
        LuaValue::Table(t) => Ok(vec![LuaValue::Int(lock_table(t).array_len() as i64)]),
        other => Err(runtime_err(format!(
            "bad argument #1 to 'rawlen' (table or string expected, got {})",
            other.type_name()
        ))),
    }
}

/// Выводит аргументы через табуляцию и перевод строки в настроенный приёмник.
fn fn_print(sink: &OutputSinkCell, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let parts: Vec<String> = args.iter().map(LuaValue::to_lua_string).collect();
    let mut line = parts.join("\t");
    line.push('\n');
    write_output(sink, line.as_bytes());
    Ok(Vec::new())
}

/// Проверяет, что аргумент является таблицей, и возвращает ссылку на её `Arc`.
fn require_table<'a>(
    val: Option<&'a LuaValue>,
    fn_name: &str,
) -> LuaResult<&'a std::sync::Arc<std::sync::Mutex<LuaTable>>> {
    val.and_then(LuaValue::as_table)
        .ok_or_else(|| runtime_err(format!("bad argument #1 to '{fn_name}' (table expected)")))
}

/// Создаёт `LuaError` с кодом `RuntimeError`.
pub(crate) fn runtime_err(msg: impl Into<String>) -> LuaError {
    LuaError::new(LuaErrorCode::RuntimeError, msg)
}
