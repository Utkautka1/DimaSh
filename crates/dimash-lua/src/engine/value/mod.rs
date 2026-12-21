//! Потокобезопасная модель значений Lua без `unsafe`-кода.
//!
//! Все значения реализуют `Clone + Send + Sync` за счёт `Arc<Mutex<...>>` для
//! разделяемых таблиц и upvalue-ячеек замыканий. Это позволяет безопасно хранить
//! `LuaRuntime` между вызовами интерактивных хуков `dimash`.

pub mod format;
pub mod ops;
pub mod table;

use std::fmt;
use std::sync::{Arc, Mutex};

use crate::engine::bytecode::FunctionProto;
use crate::error::LuaResult;

pub use format::format_lua_value;
pub use ops::{
    lua_add, lua_concat, lua_div, lua_idiv, lua_le, lua_len, lua_lt, lua_mod, lua_mul, lua_neg,
    lua_pow, lua_sub,
};
pub(crate) use table::registered_tables;
pub use table::{LuaKey, LuaTable, lock_table, table_ptr_id};

/// Замыкание Lua: байткод-прототип и разделяемые ячейки захваченных переменных.
#[derive(Debug, Clone)]
pub struct LuaClosure {
    /// Скомпилированный прототип функции.
    pub proto: Arc<FunctionProto>,
    /// Разделяемые мутабельные ячейки upvalue, позволяющие замыканиям менять локалы.
    pub upvalues: Vec<Arc<Mutex<LuaValue>>>,
}

impl LuaClosure {
    /// Создаёт замыкание для прототипа и списка ячеек upvalue.
    pub fn new(proto: Arc<FunctionProto>, upvalues: Vec<Arc<Mutex<LuaValue>>>) -> Self {
        Self { proto, upvalues }
    }
}

/// Тип Rust-реализации нативной функции Lua.
type NativeCallback = dyn Fn(&[LuaValue]) -> LuaResult<Vec<LuaValue>> + Send + Sync;

/// Нативная функция, вызываемая из Lua-скрипта.
#[derive(Clone)]
pub struct NativeFunc {
    /// Читаемое имя функции для диагностики и `tostring`.
    pub name: String,
    /// Потокобезопасная ссылка на реализацию функции.
    pub func: Arc<NativeCallback>,
}

impl NativeFunc {
    /// Оборачивает замыкание Rust в вызываемую функцию Lua.
    pub fn new<F>(name: impl Into<String>, func: F) -> Self
    where
        F: Fn(&[LuaValue]) -> LuaResult<Vec<LuaValue>> + Send + Sync + 'static,
    {
        Self {
            name: name.into(),
            func: Arc::new(func),
        }
    }

    /// Вызывает нативную функцию с переданным срезом аргументов.
    pub fn call(&self, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
        (self.func)(args)
    }
}

impl fmt::Debug for NativeFunc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeFunc")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Универсальное значение среды выполнения Lua.
#[derive(Debug, Clone, Default)]
pub enum LuaValue {
    /// Отсутствие значения (`nil`).
    #[default]
    Nil,
    /// Логическое значение (`true`/`false`).
    Bool(bool),
    /// 64-битное целое число.
    Int(i64),
    /// Число с плавающей точкой IEEE 754.
    Float(f64),
    /// UTF-8 строка.
    Str(String),
    /// Разделяемая мутабельная таблица.
    Table(Arc<Mutex<LuaTable>>),
    /// Замыкание Lua с байткодом и upvalue.
    Function(LuaClosure),
    /// Нативная функция Rust, экспортированная в Lua.
    NativeFn(NativeFunc),
}

impl LuaValue {
    /// Возвращает имя типа по стандарту Lua (`type(v)`).
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Nil => "nil",
            Self::Bool(_) => "boolean",
            Self::Int(_) | Self::Float(_) => "number",
            Self::Str(_) => "string",
            Self::Table(_) => "table",
            Self::Function(_) | Self::NativeFn(_) => "function",
        }
    }

    /// Проверяет истинность значения: в Lua ложны только `nil` и `false`.
    pub const fn is_truthy(&self) -> bool {
        !matches!(self, Self::Nil | Self::Bool(false))
    }

    /// Форматирует значение в строку с защитой от циклических таблиц.
    pub fn to_lua_string(&self) -> String {
        format_lua_value(self)
    }

    /// Возвращает значение как `i64`, если это `Int`.
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// Возвращает значение как `f64` для `Int` или `Float`.
    pub const fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(i) => Some(*i as f64),
            Self::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// Возвращает срез строки, если это `Str`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Возвращает ссылку на разделяемую таблицу, если это `Table`.
    pub fn as_table(&self) -> Option<&Arc<Mutex<LuaTable>>> {
        match self {
            Self::Table(tbl) => Some(tbl),
            _ => None,
        }
    }

    /// Возвращает логическое значение, если это `Bool`.
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Создаёт новую пустую таблицу, обёрнутую в `LuaValue::Table`.
    pub fn table_new() -> Self {
        Self::Table(LuaTable::new().shared())
    }

    /// Создаёт `LuaValue::NativeFn` из имени и Rust-замыкания.
    pub fn from_native<F>(name: impl Into<String>, func: F) -> Self
    where
        F: Fn(&[LuaValue]) -> LuaResult<Vec<LuaValue>> + Send + Sync + 'static,
    {
        Self::NativeFn(NativeFunc::new(name, func))
    }

    /// Сравнение значений по семантике Lua (`==`).
    pub fn lua_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nil, Self::Nil) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => a == b,
            (Self::Int(a), Self::Float(b)) => (*a as f64) == *b,
            (Self::Float(a), Self::Int(b)) => *a == (*b as f64),
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::Table(a), Self::Table(b)) => Arc::ptr_eq(a, b),
            (Self::Function(a), Self::Function(b)) => Arc::ptr_eq(&a.proto, &b.proto),
            (Self::NativeFn(a), Self::NativeFn(b)) => Arc::ptr_eq(&a.func, &b.func),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_preserves_order_and_handles_array_ops() {
        let mut tbl = LuaTable::new();
        tbl.set_str("b", LuaValue::Int(2));
        tbl.set_str("a", LuaValue::Int(1));
        tbl.push_array(LuaValue::Str("first".into()));
        tbl.push_array(LuaValue::Str("second".into()));
        assert_eq!(tbl.array_len(), 2);
        assert_eq!(tbl.get_int(1).as_str(), Some("first"));
        let first = tbl.next_key(&LuaValue::Nil);
        assert_eq!(first.as_ref().and_then(|(k, _)| k.as_str()), Some("b"));
    }

    #[test]
    fn table_rejects_nil_and_nan_keys() {
        let mut tbl = LuaTable::new();
        assert!(tbl.set(LuaValue::Nil, LuaValue::Int(1)).is_err());
        assert!(
            tbl.set(LuaValue::Float(f64::NAN), LuaValue::Int(1))
                .is_err()
        );
    }

    #[test]
    fn float_integer_key_matches_int_key() {
        let mut tbl = LuaTable::new();
        assert!(
            tbl.set(LuaValue::Int(1), LuaValue::Str("ok".into()))
                .is_ok()
        );
        assert_eq!(tbl.get(&LuaValue::Float(1.0)).as_str(), Some("ok"));
    }

    #[test]
    fn cyclic_table_formats_without_stack_overflow() {
        let tbl_val = LuaValue::table_new();
        if let Some(tbl) = tbl_val.as_table() {
            lock_table(tbl).set_str("self", tbl_val.clone());
        }
        assert!(tbl_val.to_lua_string().contains("<cycle>"));
    }

    #[test]
    fn lua_equality_and_truthiness() {
        assert!(!LuaValue::Nil.is_truthy());
        assert!(!LuaValue::Bool(false).is_truthy());
        assert!(LuaValue::Int(0).is_truthy());
        assert!(LuaValue::Str(String::new()).is_truthy());
        assert!(LuaValue::Int(4).lua_eq(&LuaValue::Float(4.0)));
        assert!(!LuaValue::Int(1).lua_eq(&LuaValue::Bool(true)));
    }

    #[test]
    fn arithmetic_and_comparisons_match_lua_semantics() {
        assert!(
            lua_add(&LuaValue::Str("2".into()), &LuaValue::Int(3))
                .is_ok_and(|v| v.as_i64() == Some(5))
        );
        assert!(
            lua_idiv(&LuaValue::Int(-7), &LuaValue::Int(2)).is_ok_and(|v| v.as_i64() == Some(-4))
        );
        assert!(
            lua_idiv(&LuaValue::Int(7), &LuaValue::Int(-2)).is_ok_and(|v| v.as_i64() == Some(-4))
        );
        assert!(
            lua_mod(&LuaValue::Int(-7), &LuaValue::Int(3)).is_ok_and(|v| v.as_i64() == Some(2))
        );
        assert!(lua_idiv(&LuaValue::Int(5), &LuaValue::Int(0)).is_err());
        assert!(
            lua_concat(&LuaValue::Str("a".into()), &LuaValue::Int(1))
                .is_ok_and(|v| v.as_str() == Some("a1"))
        );
        assert!(
            lua_lt(&LuaValue::Str("abc".into()), &LuaValue::Str("abd".into())).is_ok_and(|r| r)
        );
    }

    #[test]
    fn value_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<LuaValue>();
    }
}
