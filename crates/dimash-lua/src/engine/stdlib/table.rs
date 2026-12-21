//! Библиотека `table` стандартной библиотеки Lua.
//!
//! Реализует базовые операции над массивной частью таблицы: `insert`, `remove`,
//! `concat` и `unpack`.

use std::sync::{Arc, Mutex};

use crate::engine::value::{LuaTable, LuaValue, lock_table};
use crate::error::LuaResult;

use super::core::runtime_err;

/// Собирает таблицу `table` с нативными функциями.
pub fn build_table() -> Arc<Mutex<LuaTable>> {
    let mut t = LuaTable::new();
    t.set_str("insert", LuaValue::from_native("table.insert", fn_insert));
    t.set_str("remove", LuaValue::from_native("table.remove", fn_remove));
    t.set_str("concat", LuaValue::from_native("table.concat", fn_concat));
    t.set_str("unpack", LuaValue::from_native("table.unpack", fn_unpack));
    Arc::new(Mutex::new(t))
}

/// Проверяет первый аргумент как таблицу.
fn require_table<'a>(args: &'a [LuaValue], name: &str) -> LuaResult<&'a Arc<Mutex<LuaTable>>> {
    args.first().and_then(LuaValue::as_table).ok_or_else(|| {
        runtime_err(format!(
            "bad argument #1 to 'table.{name}' (table expected)"
        ))
    })
}

/// Вставляет элемент в конец (`insert(t, v)`) или по позиции (`insert(t, pos, v)`).
fn fn_insert(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl_arc = require_table(args, "insert")?;
    let mut tbl = lock_table(tbl_arc);
    let len = tbl.array_len() as i64;
    let (pos, val) = if args.len() >= 3 {
        let p = args[1]
            .as_i64()
            .ok_or_else(|| runtime_err("bad argument #2 to 'table.insert' (integer expected)"))?;
        (p, args[2].clone())
    } else {
        (len + 1, args.get(1).cloned().unwrap_or(LuaValue::Nil))
    };
    if pos < 1 || pos > len + 1 {
        return Err(runtime_err("position out of bounds"));
    }
    for i in (pos..=len).rev() {
        let item = tbl.get_int(i);
        tbl.set(LuaValue::Int(i + 1), item)?;
    }
    tbl.set(LuaValue::Int(pos), val)?;
    Ok(Vec::new())
}

/// Удаляет и возвращает элемент с позиции `pos` (по умолчанию последний).
fn fn_remove(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl_arc = require_table(args, "remove")?;
    let mut tbl = lock_table(tbl_arc);
    let len = tbl.array_len() as i64;
    let pos = args.get(1).and_then(LuaValue::as_i64).unwrap_or(len);
    if len == 0 && (pos == 0 || pos == 1) {
        return Ok(vec![LuaValue::Nil]);
    }
    if pos < 1 || pos > len {
        return Err(runtime_err("position out of bounds"));
    }
    let removed = tbl.get_int(pos);
    for i in pos..len {
        let next = tbl.get_int(i + 1);
        tbl.set(LuaValue::Int(i), next)?;
    }
    tbl.set(LuaValue::Int(len), LuaValue::Nil)?;
    Ok(vec![removed])
}

/// Объединяет строковые и числовые элементы диапазона `i..=j` через `sep`.
fn fn_concat(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl_arc = require_table(args, "concat")?;
    let tbl = lock_table(tbl_arc);
    let sep = args.get(1).and_then(LuaValue::as_str).unwrap_or("");
    let i = args.get(2).and_then(LuaValue::as_i64).unwrap_or(1);
    let j = args
        .get(3)
        .and_then(LuaValue::as_i64)
        .unwrap_or(tbl.array_len() as i64);
    let mut parts = Vec::new();
    for idx in i..=j {
        parts.push(concat_entry(&tbl.get_int(idx), idx)?);
    }
    Ok(vec![LuaValue::Str(parts.join(sep))])
}

/// Преобразует элемент таблицы в строку для `table.concat`.
fn concat_entry(val: &LuaValue, idx: i64) -> LuaResult<String> {
    match val {
        LuaValue::Str(s) => Ok(s.clone()),
        LuaValue::Int(i) => Ok(i.to_string()),
        LuaValue::Float(f) => Ok(f.to_string()),
        other => Err(runtime_err(format!(
            "invalid value ({}) at index {idx} in table for 'concat'",
            other.type_name()
        ))),
    }
}

/// Возвращает элементы таблицы `t[i..=j]` как множественный возврат.
fn fn_unpack(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let tbl_arc = require_table(args, "unpack")?;
    let tbl = lock_table(tbl_arc);
    let i = args.get(1).and_then(LuaValue::as_i64).unwrap_or(1);
    let j = args
        .get(2)
        .and_then(LuaValue::as_i64)
        .unwrap_or(tbl.array_len() as i64);
    let mut out = Vec::new();
    for idx in i..=j {
        out.push(tbl.get_int(idx));
    }
    Ok(out)
}
