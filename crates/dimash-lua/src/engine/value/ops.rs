//! Арифметические, строковые и сравнительные операции над `LuaValue`.
//!
//! Модуль реализует семантику Lua 5.4: автоматическое приведение числовых строк
//! в арифметике, сохранение целых типов при операциях над `Int` и явные ошибки
//! [`LuaErrorCode::RuntimeError`] для несовместимых типов и деления на ноль.

use crate::error::{LuaError, LuaErrorCode, LuaResult};

use super::LuaValue;
use super::table::lock_table;

/// Внутреннее представление приведённого числа для арифметических операций.
enum Num {
    Int(i64),
    Float(f64),
}

/// Приводит `LuaValue` к числу (с парсингом числовых строк, как в Lua).
fn to_num(val: &LuaValue, op: &str) -> LuaResult<Num> {
    match val {
        LuaValue::Int(i) => Ok(Num::Int(*i)),
        LuaValue::Float(f) => Ok(Num::Float(*f)),
        LuaValue::Str(s) => parse_numeric_str(s, op),
        other => Err(type_err(op, other.type_name())),
    }
}

/// Парсит строку сначала как целое `i64`, затем как `f64`.
fn parse_numeric_str(raw: &str, op: &str) -> LuaResult<Num> {
    let trimmed = raw.trim();
    if let Ok(i) = trimmed.parse::<i64>() {
        return Ok(Num::Int(i));
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        return Ok(Num::Float(f));
    }
    Err(LuaError::new(
        LuaErrorCode::RuntimeError,
        format!("attempt to perform '{op}' on a non-numeric string '{raw}'"),
    ))
}

/// Формирует типовую ошибку арифметической или сравнительной операции.
fn type_err(op: &str, kind: &str) -> LuaError {
    LuaError::new(
        LuaErrorCode::RuntimeError,
        format!("attempt to perform '{op}' on a {kind} value"),
    )
}

/// Выполняет бинарную операцию с сохранением `Int`, если оба операнда целые.
fn bin_num_op(
    lhs: &LuaValue,
    rhs: &LuaValue,
    op: &str,
    int_fn: fn(i64, i64) -> i64,
    float_fn: fn(f64, f64) -> f64,
) -> LuaResult<LuaValue> {
    match (to_num(lhs, op)?, to_num(rhs, op)?) {
        (Num::Int(a), Num::Int(b)) => Ok(LuaValue::Int(int_fn(a, b))),
        (Num::Int(a), Num::Float(b)) => Ok(LuaValue::Float(float_fn(a as f64, b))),
        (Num::Float(a), Num::Int(b)) => Ok(LuaValue::Float(float_fn(a, b as f64))),
        (Num::Float(a), Num::Float(b)) => Ok(LuaValue::Float(float_fn(a, b))),
    }
}

/// Приводит `Num` к `f64` для операций с плавающей точкой (`/`, `^`).
fn num_as_f64(n: Num) -> f64 {
    match n {
        Num::Int(i) => i as f64,
        Num::Float(f) => f,
    }
}

/// Сложение Lua (`+`).
pub fn lua_add(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    bin_num_op(lhs, rhs, "add", i64::wrapping_add, |a, b| a + b)
}

/// Вычитание Lua (`-`).
pub fn lua_sub(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    bin_num_op(lhs, rhs, "sub", i64::wrapping_sub, |a, b| a - b)
}

/// Умножение Lua (`*`).
pub fn lua_mul(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    bin_num_op(lhs, rhs, "mul", i64::wrapping_mul, |a, b| a * b)
}

/// Вещественное деление Lua (`/`) — всегда возвращает `Float`.
pub fn lua_div(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    let a = num_as_f64(to_num(lhs, "div")?);
    let b = num_as_f64(to_num(rhs, "div")?);
    Ok(LuaValue::Float(a / b))
}

/// Целочисленное деление с округлением вниз по семантике Lua (`//`).
pub fn lua_idiv(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    match (to_num(lhs, "idiv")?, to_num(rhs, "idiv")?) {
        (Num::Int(_), Num::Int(0)) => Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            "attempt to divide by zero",
        )),
        (Num::Int(a), Num::Int(b)) => Ok(LuaValue::Int(int_floor_div(a, b))),
        (a, b) => Ok(LuaValue::Float((num_as_f64(a) / num_as_f64(b)).floor())),
    }
}

/// Остаток от деления по семантике Lua (`%`).
pub fn lua_mod(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    match (to_num(lhs, "mod")?, to_num(rhs, "mod")?) {
        (Num::Int(_), Num::Int(0)) => Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            "attempt to perform 'n%0'",
        )),
        (Num::Int(a), Num::Int(b)) => Ok(LuaValue::Int(int_lua_mod(a, b))),
        (a, b) => {
            let af = num_as_f64(a);
            let bf = num_as_f64(b);
            Ok(LuaValue::Float(af - (af / bf).floor() * bf))
        }
    }
}

/// Возведение в степень Lua (`^`) — всегда возвращает `Float`.
pub fn lua_pow(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    let a = num_as_f64(to_num(lhs, "pow")?);
    let b = num_as_f64(to_num(rhs, "pow")?);
    Ok(LuaValue::Float(a.powf(b)))
}

/// Унарный минус Lua (`-x`).
pub fn lua_neg(val: &LuaValue) -> LuaResult<LuaValue> {
    match to_num(val, "unm")? {
        Num::Int(i) => Ok(LuaValue::Int(i.wrapping_neg())),
        Num::Float(f) => Ok(LuaValue::Float(-f)),
    }
}

/// Конкатенация строк/чисел Lua (`..`).
pub fn lua_concat(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    let left = concat_part(lhs)?;
    let right = concat_part(rhs)?;
    Ok(LuaValue::Str(format!("{left}{right}")))
}

/// Приводит операнд к строке для `..` (допускаются только строки и числа).
fn concat_part(val: &LuaValue) -> LuaResult<String> {
    match val {
        LuaValue::Str(s) => Ok(s.clone()),
        LuaValue::Int(i) => Ok(i.to_string()),
        LuaValue::Float(f) => Ok(f.to_string()),
        other => Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            format!("attempt to concatenate a {} value", other.type_name()),
        )),
    }
}

/// Оператор длины Lua (`#x`) для строк и таблиц.
pub fn lua_len(val: &LuaValue) -> LuaResult<LuaValue> {
    match val {
        LuaValue::Str(s) => Ok(LuaValue::Int(s.len() as i64)),
        LuaValue::Table(tbl) => Ok(LuaValue::Int(lock_table(tbl).array_len() as i64)),
        other => Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            format!("attempt to get length of a {} value", other.type_name()),
        )),
    }
}

/// Сравнение "меньше" Lua (`<`) для чисел и строк.
pub fn lua_lt(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<bool> {
    match (lhs, rhs) {
        (LuaValue::Int(a), LuaValue::Int(b)) => Ok(a < b),
        (LuaValue::Int(a), LuaValue::Float(b)) => Ok((*a as f64) < *b),
        (LuaValue::Float(a), LuaValue::Int(b)) => Ok(*a < (*b as f64)),
        (LuaValue::Float(a), LuaValue::Float(b)) => Ok(a < b),
        (LuaValue::Str(a), LuaValue::Str(b)) => Ok(a < b),
        _ => Err(compare_err(lhs, rhs)),
    }
}

/// Сравнение "меньше или равно" Lua (`<=`) для чисел и строк.
pub fn lua_le(lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<bool> {
    match (lhs, rhs) {
        (LuaValue::Int(a), LuaValue::Int(b)) => Ok(a <= b),
        (LuaValue::Int(a), LuaValue::Float(b)) => Ok((*a as f64) <= *b),
        (LuaValue::Float(a), LuaValue::Int(b)) => Ok(*a <= (*b as f64)),
        (LuaValue::Float(a), LuaValue::Float(b)) => Ok(a <= b),
        (LuaValue::Str(a), LuaValue::Str(b)) => Ok(a <= b),
        _ => Err(compare_err(lhs, rhs)),
    }
}

/// Формирует ошибку несовместимого сравнения двух типов.
fn compare_err(lhs: &LuaValue, rhs: &LuaValue) -> LuaError {
    LuaError::new(
        LuaErrorCode::RuntimeError,
        format!(
            "attempt to compare {} with {}",
            lhs.type_name(),
            rhs.type_name()
        ),
    )
}

/// Вычисляет `a // b` с округлением к `-∞`, совпадающим с Lua 5.3/5.4.
fn int_floor_div(a: i64, b: i64) -> i64 {
    let q = a.wrapping_div(b);
    let r = a.wrapping_rem(b);
    if r != 0 && (r ^ b) < 0 {
        q.wrapping_sub(1)
    } else {
        q
    }
}

/// Вычисляет `a % b` со знаком делителя, как в Lua 5.3/5.4.
fn int_lua_mod(a: i64, b: i64) -> i64 {
    let r = a.wrapping_rem(b);
    if r != 0 && (r ^ b) < 0 {
        r.wrapping_add(b)
    } else {
        r
    }
}
