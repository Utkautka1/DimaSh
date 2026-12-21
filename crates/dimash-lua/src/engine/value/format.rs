//! Форматирование `LuaValue` в строку с защитой от циклических таблиц.
//!
//! Пользовательские таблицы могут ссылаться сами на себя (`t.self = t`), поэтому
//! при выводе в строку мы отслеживаем уже посещённые адреса через `HashSet<usize>`.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use super::LuaValue;
use super::table::{LuaKey, LuaTable, lock_table, table_ptr_id};

/// Преобразует значение Lua в человекочитаемую строку с защитой от циклов.
pub fn format_lua_value(val: &LuaValue) -> String {
    let mut seen = HashSet::new();
    format_with_seen(val, &mut seen)
}

/// Рекурсивно форматирует значение, отмечая активные таблицы в `seen`.
fn format_with_seen(val: &LuaValue, seen: &mut HashSet<usize>) -> String {
    match val {
        LuaValue::Nil => "nil".to_string(),
        LuaValue::Bool(b) => b.to_string(),
        LuaValue::Int(i) => i.to_string(),
        LuaValue::Float(f) => format_float(*f),
        LuaValue::Str(s) => s.clone(),
        LuaValue::Table(tbl) => format_table(tbl, seen),
        LuaValue::Function(c) => format!("function: {}", c.proto.name),
        LuaValue::NativeFn(n) => format!("function: native '{}'", n.name),
    }
}

/// Форматирует число с плавающей точкой без лишнего шума.
fn format_float(value: f64) -> String {
    if value == 0.0 && value.is_sign_negative() {
        return "-0".to_string();
    }
    value.to_string()
}

/// Форматирует таблицу, заменяя повторно встреченные ссылки на `<cycle>`.
fn format_table(tbl: &Arc<Mutex<LuaTable>>, seen: &mut HashSet<usize>) -> String {
    let id = table_ptr_id(tbl);
    if !seen.insert(id) {
        return "<cycle>".to_string();
    }
    let snapshot: Vec<(LuaKey, LuaValue)> = lock_table(tbl).entries().to_vec();
    let mut parts = Vec::with_capacity(snapshot.len());
    for (k, v) in &snapshot {
        parts.push(format_entry(k, v, seen));
    }
    seen.remove(&id);
    format!("{{{}}}", parts.join(", "))
}

/// Форматирует одну пару `ключ = значение` для вывода таблицы.
fn format_entry(key: &LuaKey, val: &LuaValue, seen: &mut HashSet<usize>) -> String {
    let key_str = format_with_seen(&key.to_lua_value(), seen);
    let val_str = format_with_seen(val, seen);
    format!("{key_str} = {val_str}")
}
