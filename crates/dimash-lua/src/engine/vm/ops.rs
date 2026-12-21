//! Вспомогательные операции над значениями, таблицами и числовыми циклами VM.
//!
//! Вынос арифметики, сравнений и шагов `ForPrep`/`ForLoop` удерживает основной
//! цикл диспетчеризации компактным и позволяет легко читать каждую инструкцию.

use crate::engine::bytecode::OpCode;
use crate::engine::value::{
    LuaValue, lock_table, lua_add, lua_concat, lua_div, lua_idiv, lua_le, lua_len, lua_lt, lua_mod,
    lua_mul, lua_neg, lua_pow, lua_sub,
};
use crate::error::{LuaError, LuaErrorCode, LuaResult};

/// Выполняет бинарную арифметическую, строковую или сравнительную инструкцию.
pub(crate) fn eval_binary_op(op: OpCode, lhs: &LuaValue, rhs: &LuaValue) -> LuaResult<LuaValue> {
    match op {
        OpCode::Add => lua_add(lhs, rhs),
        OpCode::Sub => lua_sub(lhs, rhs),
        OpCode::Mul => lua_mul(lhs, rhs),
        OpCode::Div => lua_div(lhs, rhs),
        OpCode::IDiv => lua_idiv(lhs, rhs),
        OpCode::Mod => lua_mod(lhs, rhs),
        OpCode::Pow => lua_pow(lhs, rhs),
        OpCode::Concat => lua_concat(lhs, rhs),
        OpCode::Eq => Ok(LuaValue::Bool(lhs.lua_eq(rhs))),
        OpCode::Ne => Ok(LuaValue::Bool(!lhs.lua_eq(rhs))),
        OpCode::Lt => Ok(LuaValue::Bool(lua_lt(lhs, rhs)?)),
        OpCode::Le => Ok(LuaValue::Bool(lua_le(lhs, rhs)?)),
        OpCode::Gt => Ok(LuaValue::Bool(lua_lt(rhs, lhs)?)),
        OpCode::Ge => Ok(LuaValue::Bool(lua_le(rhs, lhs)?)),
        _ => Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            "invalid binary opcode",
        )),
    }
}

/// Выполняет унарную инструкцию (`-`, `not`, `#`).
pub(crate) fn eval_unary_op(op: OpCode, val: &LuaValue) -> LuaResult<LuaValue> {
    match op {
        OpCode::Neg => lua_neg(val),
        OpCode::Not => Ok(LuaValue::Bool(!val.is_truthy())),
        OpCode::Len => lua_len(val),
        _ => Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            "invalid unary opcode",
        )),
    }
}

/// Читает `table[key]` или возвращает ошибку индексации не-таблицы.
pub(crate) fn table_get(target: &LuaValue, key: &LuaValue) -> LuaResult<LuaValue> {
    let Some(tbl) = target.as_table() else {
        return Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            format!("attempt to index a {} value", target.type_name()),
        ));
    };
    Ok(lock_table(tbl).get(key))
}

/// Записывает `table[key] = val` или возвращает ошибку индексации не-таблицы.
pub(crate) fn table_set(target: &LuaValue, key: LuaValue, val: LuaValue) -> LuaResult<()> {
    let Some(tbl) = target.as_table() else {
        return Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            format!("attempt to index a {} value", target.type_name()),
        ));
    };
    lock_table(tbl).set(key, val)
}

/// Приводит границу/шаг числового цикла `for` к числу (с парсингом строк).
pub(crate) fn coerce_for_num(val: &LuaValue, label: &str) -> LuaResult<LuaValue> {
    match val {
        LuaValue::Int(i) => Ok(LuaValue::Int(*i)),
        LuaValue::Float(f) => Ok(LuaValue::Float(*f)),
        LuaValue::Str(s) => parse_for_str(s.trim(), label),
        _ => Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            format!("'for' {label} must be a number"),
        )),
    }
}

/// Разбирает строковое представление числа для заголовка цикла `for`.
fn parse_for_str(raw: &str, label: &str) -> LuaResult<LuaValue> {
    if let Ok(i) = raw.parse::<i64>() {
        return Ok(LuaValue::Int(i));
    }
    if let Ok(f) = raw.parse::<f64>() {
        return Ok(LuaValue::Float(f));
    }
    Err(LuaError::new(
        LuaErrorCode::RuntimeError,
        format!("'for' {label} must be a number"),
    ))
}

/// Проверяет, следует ли пропустить тело числового цикла `for` при инициализации.
pub(crate) fn for_should_enter(
    var: &LuaValue,
    limit: &LuaValue,
    step: &LuaValue,
) -> LuaResult<bool> {
    if let (Some(v), Some(l), Some(s)) = (var.as_i64(), limit.as_i64(), step.as_i64()) {
        if s == 0 {
            return Err(step_zero_err());
        }
        return Ok(if s > 0 { v <= l } else { v >= l });
    }
    let (Some(v), Some(l), Some(s)) = (var.as_f64(), limit.as_f64(), step.as_f64()) else {
        return Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            "invalid numeric 'for' bounds",
        ));
    };
    if s == 0.0 {
        return Err(step_zero_err());
    }
    Ok(if s > 0.0 { v <= l } else { v >= l })
}

/// Вычисляет следующее значение переменной цикла `for`; `None` означает выход.
pub(crate) fn for_step_next(var: &LuaValue, limit: &LuaValue, step: &LuaValue) -> Option<LuaValue> {
    if let (Some(v), Some(l), Some(s)) = (var.as_i64(), limit.as_i64(), step.as_i64()) {
        let next = v.checked_add(s)?;
        let keep = if s > 0 { next <= l } else { next >= l };
        return keep.then_some(LuaValue::Int(next));
    }
    let v = var.as_f64()?;
    let l = limit.as_f64()?;
    let s = step.as_f64()?;
    let next = v + s;
    let keep = if s > 0.0 { next <= l } else { next >= l };
    keep.then_some(LuaValue::Float(next))
}

/// Формирует ошибку нулевого шага числового цикла `for`.
fn step_zero_err() -> LuaError {
    LuaError::new(LuaErrorCode::RuntimeError, "'for' step is zero")
}
