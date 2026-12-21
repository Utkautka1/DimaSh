//! Строгая модель значений времени выполнения `dimash`.
//!
//! В отличие от классического POSIX shell, где всё является нетипизированной
//! строкой с неявными приведениями (`"" == 0`, `false == 0`), [`EvalValue`]
//! явно хранит тип значения. Это устраняет целый класс скрытых ошибок
//! в условиях и арифметике и даёт предсказуемый мост к Lua-хукам.

pub mod ops;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;

pub use ops::{
    eval_add, eval_div, eval_eq, eval_ge, eval_gt, eval_le, eval_lt, eval_mod, eval_mul, eval_ne,
    eval_neg, eval_not, eval_sub,
};

/// Динамически типизированное значение вычислителя `dimash`.
///
/// Для словаря используется [`BTreeMap`], чтобы равенство и строковое
/// представление не зависели от случайного состояния хеш-генератора.
#[derive(Debug, Clone, PartialEq)]
pub enum EvalValue {
    /// Отсутствие значения (`null`).
    Null,
    /// Логическое значение (`true` / `false`).
    Bool(bool),
    /// Знаковое 64-битное целое число.
    Int(i64),
    /// Число с плавающей точкой двойной точности.
    Float(f64),
    /// UTF-8 строка.
    Str(String),
    /// Упорядоченный список значений.
    List(Vec<EvalValue>),
    /// Ассоциативный словарь с детерминированным порядком ключей.
    Map(BTreeMap<String, EvalValue>),
}

impl EvalValue {
    /// Возвращает каноническое имя типа для диагностики ошибок несовпадения типов.
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Str(_) => "str",
            Self::List(_) => "list",
            Self::Map(_) => "map",
        }
    }

    /// Проверяет истинность значения по строгим правилам без строковой магии.
    ///
    /// Значение `NaN` считается ложным, чтобы некорректные вычисления не
    /// активировали ветки `if` неожиданно.
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Int(n) => *n != 0,
            Self::Float(f) => *f != 0.0 && !f.is_nan(),
            Self::Str(s) => !s.is_empty(),
            Self::List(items) => !items.is_empty(),
            Self::Map(entries) => !entries.is_empty(),
        }
    }

    /// Преобразует значение в строковый аргумент для передачи внешней команде.
    ///
    /// Списки и словари форматируются через [`fmt::Display`], а `null` даёт
    /// пустую строку, чтобы не подставлять литерал `"null"` в CLI-аргументы.
    pub fn to_arg_string(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Str(s) => s.clone(),
            other => other.to_string(),
        }
    }

    /// Переводит результат вычисления в POSIX-совместимый код завершения `0..=255`.
    ///
    /// Логическое `true` отображается в `0` (успех), `false` — в `1` (ошибка),
    /// а целые числа ограничиваются диапазоном `[0, 255]` без переполнения.
    pub fn to_exit_code(&self) -> i32 {
        match self {
            Self::Bool(true) | Self::Null => 0,
            Self::Bool(false) => 1,
            Self::Int(n) => (*n).clamp(0, 255) as i32,
            _ => 0,
        }
    }
}

impl fmt::Display for EvalValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Int(n) => write!(f, "{n}"),
            Self::Float(x) => write!(f, "{x}"),
            Self::Str(s) => f.write_str(s),
            Self::List(items) => fmt_list(f, items),
            Self::Map(entries) => fmt_map(f, entries),
        }
    }
}

/// Форматирует список значений в читаемом виде `[a, b, c]`.
fn fmt_list(f: &mut fmt::Formatter<'_>, items: &[EvalValue]) -> fmt::Result {
    f.write_str("[")?;
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{item}")?;
    }
    f.write_str("]")
}

/// Форматирует словарь в детерминированном порядке ключей `{k: v, ...}`.
fn fmt_map(f: &mut fmt::Formatter<'_>, entries: &BTreeMap<String, EvalValue>) -> fmt::Result {
    f.write_str("{")?;
    for (idx, (key, val)) in entries.iter().enumerate() {
        if idx > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{key}: {val}")?;
    }
    f.write_str("}")
}
