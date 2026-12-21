//! Мост между значениями Lua и стабильными данными подсистем `dimash`.
//!
//! Рекурсивный импорт Lua-таблиц ограничен глубиной и отслеживает адреса
//! текущего пути обхода, чтобы циклические таблицы не приводили к зависанию.

use std::collections::{BTreeMap, HashSet};

use dimash_context::{ContextProfile, GuardFinding};
use dimash_data::{DataValue, TableData};
use dimash_eval::EvalValue;
use dimash_history::HistoryEntry;

use crate::engine::value::{LuaKey, LuaTable, LuaValue, lock_table, table_ptr_id};
use crate::error::{LuaError, LuaErrorCode, LuaResult};

/// Максимальная глубина вложенности при преобразовании Lua-таблиц.
pub const MAX_CONVERSION_DEPTH: usize = 64;

/// Преобразует значение вычислителя в нативное значение Lua.
pub fn eval_to_lua(value: &EvalValue) -> LuaValue {
    match value {
        EvalValue::Null => LuaValue::Nil,
        EvalValue::Bool(v) => LuaValue::Bool(*v),
        EvalValue::Int(v) => LuaValue::Int(*v),
        EvalValue::Float(v) => LuaValue::Float(*v),
        EvalValue::Str(v) => LuaValue::Str(v.clone()),
        EvalValue::List(items) => list_to_lua(items.iter().map(eval_to_lua)),
        EvalValue::Map(items) => record_to_lua(items.iter().map(|(k, v)| (k, eval_to_lua(v)))),
    }
}

/// Преобразует значение Lua в `EvalValue`, отклоняя циклы и избыточную глубину.
pub fn lua_to_eval(value: &LuaValue) -> LuaResult<EvalValue> {
    lua_to_eval_inner(value, 0, &mut HashSet::new())
}

/// Преобразует структурированное значение данных в Lua-значение.
pub fn data_to_lua(value: &DataValue) -> LuaValue {
    match value {
        DataValue::Null => LuaValue::Nil,
        DataValue::Bool(v) => LuaValue::Bool(*v),
        DataValue::Int(v) => LuaValue::Int(*v),
        DataValue::Float(v) => LuaValue::Float(*v),
        DataValue::String(v) => LuaValue::Str(v.clone()),
        DataValue::Bytes(v) => LuaValue::Str(String::from_utf8_lossy(v).into_owned()),
        DataValue::List(items) => list_to_lua(items.iter().map(data_to_lua)),
        DataValue::Record(items) => record_to_lua(items.iter().map(|(k, v)| (k, data_to_lua(v)))),
        DataValue::Table(table) => table_to_lua(table),
    }
}

/// Представляет finding AST-guard как Lua-таблицу для пользовательских хуков.
pub fn guard_finding_to_lua(finding: &GuardFinding) -> LuaValue {
    let fields = vec![
        (
            "rule_id".to_string(),
            DataValue::String(finding.rule_id.clone()),
        ),
        (
            "severity".to_string(),
            DataValue::String(format!("{:?}", finding.severity).to_lowercase()),
        ),
        (
            "message".to_string(),
            DataValue::String(finding.message.clone()),
        ),
        (
            "targets".to_string(),
            DataValue::List(
                finding
                    .targets
                    .iter()
                    .cloned()
                    .map(DataValue::String)
                    .collect(),
            ),
        ),
        (
            "span_start".to_string(),
            DataValue::Int(finding.span.start as i64),
        ),
        (
            "span_end".to_string(),
            DataValue::Int(finding.span.end as i64),
        ),
    ];
    data_to_lua(&DataValue::Record(fields))
}

/// Представляет профиль контекста как read-only Lua-таблицу.
pub fn context_profile_to_lua(profile: &ContextProfile) -> LuaValue {
    let fields = vec![
        ("id".to_string(), DataValue::String(profile.id.clone())),
        ("name".to_string(), DataValue::String(profile.name.clone())),
        (
            "root".to_string(),
            profile
                .root
                .as_ref()
                .map(|p| DataValue::String(p.to_string_lossy().into_owned()))
                .unwrap_or(DataValue::Null),
        ),
        ("is_prod".to_string(), DataValue::Bool(profile.is_prod)),
        (
            "env_tags".to_string(),
            DataValue::List(
                profile
                    .env_tags
                    .iter()
                    .cloned()
                    .map(DataValue::String)
                    .collect(),
            ),
        ),
        (
            "guard_mode".to_string(),
            DataValue::String(format!("{:?}", profile.guard_mode).to_lowercase()),
        ),
        (
            "source".to_string(),
            DataValue::String(profile.source.as_str().to_string()),
        ),
    ];
    data_to_lua(&DataValue::Record(fields))
}

/// Представляет запись истории как Lua-таблицу без изменения хранилища.
pub fn history_entry_to_lua(entry: &HistoryEntry) -> LuaValue {
    data_to_lua(&entry.to_data_value())
}

/// Преобразует значение Lua в `DataValue`, отклоняя циклы и функции.
pub fn lua_to_data(value: &LuaValue) -> LuaResult<DataValue> {
    lua_to_data_inner(value, 0, &mut HashSet::new())
}

fn lua_to_eval_inner(
    value: &LuaValue,
    depth: usize,
    seen: &mut HashSet<usize>,
) -> LuaResult<EvalValue> {
    check_depth(depth)?;
    match value {
        LuaValue::Nil => Ok(EvalValue::Null),
        LuaValue::Bool(v) => Ok(EvalValue::Bool(*v)),
        LuaValue::Int(v) => Ok(EvalValue::Int(*v)),
        LuaValue::Float(v) => Ok(EvalValue::Float(*v)),
        LuaValue::Str(v) => Ok(EvalValue::Str(v.clone())),
        LuaValue::Table(tbl) => eval_table(tbl, depth, seen),
        _ => conversion_error("функции Lua нельзя преобразовать в EvalValue"),
    }
}

fn eval_table(
    tbl: &std::sync::Arc<std::sync::Mutex<LuaTable>>,
    depth: usize,
    seen: &mut HashSet<usize>,
) -> LuaResult<EvalValue> {
    let id = table_ptr_id(tbl);
    if !seen.insert(id) {
        return conversion_error("обнаружена циклическая Lua-таблица");
    }
    let entries = lock_table(tbl).entries().to_vec();
    let result = eval_entries(entries, depth, seen);
    seen.remove(&id);
    result
}

fn eval_entries(
    entries: Vec<(LuaKey, LuaValue)>,
    depth: usize,
    seen: &mut HashSet<usize>,
) -> LuaResult<EvalValue> {
    if is_array(&entries) {
        return entries
            .into_iter()
            .map(|(_, v)| lua_to_eval_inner(&v, depth + 1, seen))
            .collect::<LuaResult<Vec<_>>>()
            .map(EvalValue::List);
    }
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        let LuaKey::Str(key) = key else { continue };
        map.insert(key, lua_to_eval_inner(&value, depth + 1, seen)?);
    }
    Ok(EvalValue::Map(map))
}

fn is_array(entries: &[(LuaKey, LuaValue)]) -> bool {
    entries
        .iter()
        .enumerate()
        .all(|(i, (k, _))| matches!(k, LuaKey::Int(n) if *n == i as i64 + 1))
}

fn lua_to_data_inner(
    value: &LuaValue,
    depth: usize,
    seen: &mut HashSet<usize>,
) -> LuaResult<DataValue> {
    check_depth(depth)?;
    match value {
        LuaValue::Nil => Ok(DataValue::Null),
        LuaValue::Bool(v) => Ok(DataValue::Bool(*v)),
        LuaValue::Int(v) => Ok(DataValue::Int(*v)),
        LuaValue::Float(v) => Ok(DataValue::Float(*v)),
        LuaValue::Str(v) => Ok(DataValue::String(v.clone())),
        LuaValue::Table(tbl) => data_table(tbl, depth, seen),
        _ => conversion_error("функции Lua нельзя преобразовать в DataValue"),
    }
}

fn data_table(
    tbl: &std::sync::Arc<std::sync::Mutex<LuaTable>>,
    depth: usize,
    seen: &mut HashSet<usize>,
) -> LuaResult<DataValue> {
    let id = table_ptr_id(tbl);
    if !seen.insert(id) {
        return conversion_error("обнаружена циклическая Lua-таблица");
    }
    let entries = lock_table(tbl).entries().to_vec();
    let result = data_entries(entries, depth, seen);
    seen.remove(&id);
    result
}

fn data_entries(
    entries: Vec<(LuaKey, LuaValue)>,
    depth: usize,
    seen: &mut HashSet<usize>,
) -> LuaResult<DataValue> {
    if is_array(&entries) {
        let values = entries
            .into_iter()
            .map(|(_, v)| lua_to_data_inner(&v, depth + 1, seen))
            .collect::<LuaResult<Vec<_>>>()?;
        return Ok(DataValue::List(values));
    }
    let mut fields = Vec::new();
    for (key, value) in entries {
        let name = match key {
            LuaKey::Str(s) => s,
            LuaKey::Int(n) => n.to_string(),
            _ => continue,
        };
        fields.push((name, lua_to_data_inner(&value, depth + 1, seen)?));
    }
    Ok(DataValue::Record(fields))
}

fn list_to_lua(values: impl Iterator<Item = LuaValue>) -> LuaValue {
    let mut table = LuaTable::new();
    for value in values {
        table.push_array(value);
    }
    LuaValue::Table(std::sync::Arc::new(std::sync::Mutex::new(table)))
}

fn record_to_lua<'a>(values: impl Iterator<Item = (&'a String, LuaValue)>) -> LuaValue {
    let mut table = LuaTable::new();
    for (key, value) in values {
        let _ = table.set(LuaValue::Str(key.clone()), value);
    }
    LuaValue::Table(std::sync::Arc::new(std::sync::Mutex::new(table)))
}

fn table_to_lua(table: &TableData) -> LuaValue {
    list_to_lua(table.to_records().iter().map(data_to_lua))
}

fn check_depth(depth: usize) -> LuaResult<()> {
    if depth > MAX_CONVERSION_DEPTH {
        conversion_error("превышена глубина преобразования Lua")
    } else {
        Ok(())
    }
}

fn conversion_error<T>(message: &str) -> LuaResult<T> {
    Err(LuaError::new(LuaErrorCode::RuntimeError, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_nested_data_values() {
        let value = DataValue::List(vec![DataValue::Int(7), DataValue::String("x".into())]);
        let lua = data_to_lua(&value);
        assert_eq!(lua_to_data(&lua).ok(), Some(value));
    }

    #[test]
    fn rejects_cyclic_tables() {
        let table = std::sync::Arc::new(std::sync::Mutex::new(LuaTable::new()));
        let value = LuaValue::Table(table.clone());
        if let Ok(mut guard) = table.lock() {
            let _ = guard.set(LuaValue::Str("self".into()), value.clone());
        }
        assert!(lua_to_data(&value).is_err());
        assert!(lua_to_eval(&value).is_err());
    }
}
