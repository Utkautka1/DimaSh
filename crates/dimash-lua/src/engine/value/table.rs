//! Хранилище таблиц Lua с сохранением порядка вставки и поддержкой массивов.
//!
//! Вектор `entries` гарантирует детерминированный порядок обхода для `pairs`
//! и `next`, а вспомогательный индекс `HashMap<LuaKey, usize>` даёт O(1) доступ
//! при чтении и перезаписи ключей.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use crate::error::{LuaError, LuaErrorCode, LuaResult};

use super::LuaValue;

/// Хэшируемый ключ таблицы Lua (все типы кроме `nil` и `NaN`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LuaKey {
    /// Целочисленный ключ (включая целые `Float` вида `1.0`).
    Int(i64),
    /// Строковый ключ.
    Str(String),
    /// Логический ключ.
    Bool(bool),
    /// Битовое представление конечного нецелого `f64` (либо `±inf`).
    FloatBits(u64),
}

impl LuaKey {
    /// Преобразует `LuaValue` в ключ таблицы с ошибкой для `nil` и `NaN`.
    pub fn from_value(value: &LuaValue) -> LuaResult<Self> {
        match value {
            LuaValue::Nil => Err(LuaError::new(
                LuaErrorCode::RuntimeError,
                "table index is nil",
            )),
            LuaValue::Bool(b) => Ok(Self::Bool(*b)),
            LuaValue::Int(i) => Ok(Self::Int(*i)),
            LuaValue::Float(f) => key_from_float(*f),
            LuaValue::Str(s) => Ok(Self::Str(s.clone())),
            other => Err(LuaError::new(
                LuaErrorCode::RuntimeError,
                format!(
                    "table index of type '{}' is not supported",
                    other.type_name()
                ),
            )),
        }
    }

    /// Пытается преобразовать `LuaValue` в ключ без создания ошибки (для чтения).
    pub fn from_value_opt(value: &LuaValue) -> Option<Self> {
        Self::from_value(value).ok()
    }

    /// Восстанавливает `LuaValue` из ключа таблицы при итерации (`next`, `pairs`).
    pub fn to_lua_value(&self) -> LuaValue {
        match self {
            Self::Int(i) => LuaValue::Int(*i),
            Self::Str(s) => LuaValue::Str(s.clone()),
            Self::Bool(b) => LuaValue::Bool(*b),
            Self::FloatBits(bits) => LuaValue::Float(f64::from_bits(*bits)),
        }
    }
}

/// Нормализует `f64` в `LuaKey`: `NaN` отклоняется, целые числа сводятся к `Int`.
fn key_from_float(value: f64) -> LuaResult<LuaKey> {
    if value.is_nan() {
        return Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            "table index is NaN",
        ));
    }
    let normalized = if value == 0.0 { 0.0 } else { value };
    if let Some(int_val) = exact_i64(normalized) {
        return Ok(LuaKey::Int(int_val));
    }
    Ok(LuaKey::FloatBits(normalized.to_bits()))
}

/// Возвращает `Some(i)` если `f64` точно представим в диапазоне `i64`.
fn exact_i64(value: f64) -> Option<i64> {
    if !value.is_finite() || value.fract() != 0.0 {
        return None;
    }
    // 2^63 не представим в i64, поэтому верхняя граница строго меньше.
    if value < -9_223_372_036_854_775_808.0 || value >= 9_223_372_036_854_775_808.0 {
        return None;
    }
    Some(value as i64)
}

/// Таблица Lua, объединяющая 1-индексируемый массив и упорядоченный словарь.
#[derive(Debug, Clone, Default)]
pub struct LuaTable {
    entries: Vec<(LuaKey, LuaValue)>,
    index: HashMap<LuaKey, usize>,
}

impl LuaTable {
    /// Создаёт пустую таблицу.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }

    /// Создаёт зарегистрированную разделяемую таблицу для циклической GC.
    pub fn shared(self) -> Arc<Mutex<Self>> {
        let table = Arc::new(Mutex::new(self));
        register_table(&table);
        table
    }

    /// Очищает все записи для sweep недостижимых таблиц.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }

    /// Возвращает значение по ключу `LuaValue` или `LuaValue::Nil`, если его нет.
    pub fn get(&self, key: &LuaValue) -> LuaValue {
        let Some(k) = LuaKey::from_value_opt(key) else {
            return LuaValue::Nil;
        };
        self.get_key(&k)
    }

    /// Устанавливает значение по ключу; присваивание `Nil` удаляет запись.
    pub fn set(&mut self, key: LuaValue, val: LuaValue) -> LuaResult<()> {
        let k = LuaKey::from_value(&key)?;
        if matches!(val, LuaValue::Nil) {
            self.remove_key(&k);
            return Ok(());
        }
        self.upsert_key(k, val);
        Ok(())
    }

    /// Возвращает длину последовательной части массива (`1..=len`).
    pub fn array_len(&self) -> usize {
        let mut len: i64 = 0;
        while let Some(pos) = self.index.get(&LuaKey::Int(len + 1)) {
            if matches!(self.entries.get(*pos), Some((_, v)) if !matches!(v, LuaValue::Nil)) {
                len += 1;
            } else {
                break;
            }
        }
        len.max(0) as usize
    }

    /// Добавляет элемент в конец последовательной части массива (`#t + 1`).
    pub fn push_array(&mut self, val: LuaValue) {
        if matches!(val, LuaValue::Nil) {
            return;
        }
        let next_idx = self.array_len() as i64 + 1;
        self.upsert_key(LuaKey::Int(next_idx), val);
    }

    /// Читает элемент по целочисленному индексу (возвращает `Nil`, если отсутствует).
    pub fn get_int(&self, idx: i64) -> LuaValue {
        self.get_key(&LuaKey::Int(idx))
    }

    /// Читает элемент по строковому ключу (возвращает `Nil`, если отсутствует).
    pub fn get_str(&self, key: &str) -> LuaValue {
        self.get_key(&LuaKey::Str(key.to_string()))
    }

    /// Записывает значение по строковому ключу (или удаляет запись при `Nil`).
    pub fn set_str(&mut self, key: impl Into<String>, val: LuaValue) {
        let k = LuaKey::Str(key.into());
        if matches!(val, LuaValue::Nil) {
            self.remove_key(&k);
        } else {
            self.upsert_key(k, val);
        }
    }

    /// Возвращает срез всех пар `(ключ, значение)` в порядке вставки.
    pub fn entries(&self) -> &[(LuaKey, LuaValue)] {
        &self.entries
    }

    /// Возвращает следующую пару `(ключ, значение)` для реализации Lua `next(t, k)`.
    pub fn next_key(&self, key: &LuaValue) -> Option<(LuaValue, LuaValue)> {
        let target_idx = match key {
            LuaValue::Nil => 0,
            other => {
                let k = LuaKey::from_value_opt(other)?;
                self.index.get(&k)?.checked_add(1)?
            }
        };
        let (next_k, next_v) = self.entries.get(target_idx)?;
        Some((next_k.to_lua_value(), next_v.clone()))
    }

    /// Возвращает `true`, если в таблице нет ни одной записи.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Возвращает копию значения по уже нормализованному ключу.
    fn get_key(&self, key: &LuaKey) -> LuaValue {
        self.index
            .get(key)
            .and_then(|pos| self.entries.get(*pos))
            .map(|(_, val)| val.clone())
            .unwrap_or(LuaValue::Nil)
    }

    /// Вставляет новую пару или обновляет существующее значение на месте.
    fn upsert_key(&mut self, key: LuaKey, val: LuaValue) {
        if let Some(&pos) = self.index.get(&key) {
            if let Some(slot) = self.entries.get_mut(pos) {
                slot.1 = val;
            }
            return;
        }
        let pos = self.entries.len();
        self.entries.push((key.clone(), val));
        self.index.insert(key, pos);
    }

    /// Удаляет ключ, сохраняя порядок оставшихся записей и обновляя индексы.
    fn remove_key(&mut self, key: &LuaKey) {
        let Some(pos) = self.index.remove(key) else {
            return;
        };
        self.entries.remove(pos);
        for (idx, (k, _)) in self.entries.iter().enumerate().skip(pos) {
            self.index.insert(k.clone(), idx);
        }
    }
}

/// Захватывает мьютекс таблицы без паники при poisoned-состоянии.
pub fn lock_table(tbl: &Arc<Mutex<LuaTable>>) -> MutexGuard<'_, LuaTable> {
    tbl.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Возвращает стабильный числовой идентификатор экземпляра таблицы по адресу.
pub fn table_ptr_id(tbl: &Arc<Mutex<LuaTable>>) -> usize {
    Arc::as_ptr(tbl) as usize
}

/// Слабый глобальный список таблиц, существующих в разных VM.
static TABLE_REGISTRY: OnceLock<Mutex<Vec<Weak<Mutex<LuaTable>>>>> = OnceLock::new();

/// Добавляет только слабую ссылку, не меняя время жизни Lua-таблицы.
fn register_table(table: &Arc<Mutex<LuaTable>>) {
    let registry = TABLE_REGISTRY.get_or_init(|| Mutex::new(Vec::new()));
    registry
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(Arc::downgrade(table));
}

/// Снимок живых таблиц для цикла mark/sweep.
pub(crate) fn registered_tables() -> Vec<Arc<Mutex<LuaTable>>> {
    let registry = TABLE_REGISTRY.get_or_init(|| Mutex::new(Vec::new()));
    let mut entries = registry
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let tables = entries.iter().filter_map(Weak::upgrade).collect();
    entries.retain(|table| table.strong_count() > 0);
    tables
}
