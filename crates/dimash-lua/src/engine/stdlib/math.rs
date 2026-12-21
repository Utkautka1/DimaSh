//! Библиотека `math` стандартной библиотеки Lua.
//!
//! Предоставляет базовые математические функции и константы `pi`/`huge`
//! с сохранением целочисленного типа (`Int`), где это соответствует Lua 5.4.

use std::sync::{Arc, Mutex};

use crate::engine::value::{LuaTable, LuaValue};
use crate::error::LuaResult;

use super::core::runtime_err;

/// Собирает таблицу `math` с функциями и константами.
pub fn build_table() -> Arc<Mutex<LuaTable>> {
    let mut t = LuaTable::new();
    t.set_str("pi", LuaValue::Float(std::f64::consts::PI));
    t.set_str("huge", LuaValue::Float(f64::INFINITY));
    t.set_str("abs", LuaValue::from_native("math.abs", fn_abs));
    t.set_str("floor", LuaValue::from_native("math.floor", fn_floor));
    t.set_str("ceil", LuaValue::from_native("math.ceil", fn_ceil));
    t.set_str("sqrt", LuaValue::from_native("math.sqrt", fn_sqrt));
    t.set_str("sin", LuaValue::from_native("math.sin", fn_sin));
    t.set_str("cos", LuaValue::from_native("math.cos", fn_cos));
    t.set_str("tan", LuaValue::from_native("math.tan", fn_tan));
    t.set_str("log", LuaValue::from_native("math.log", fn_log));
    t.set_str("exp", LuaValue::from_native("math.exp", fn_exp));
    t.set_str("min", LuaValue::from_native("math.min", fn_min));
    t.set_str("max", LuaValue::from_native("math.max", fn_max));
    t.set_str("type", LuaValue::from_native("math.type", fn_math_type));
    t.set_str(
        "tointeger",
        LuaValue::from_native("math.tointeger", fn_tointeger),
    );
    t.set_str("fmod", LuaValue::from_native("math.fmod", fn_fmod));
    Arc::new(Mutex::new(t))
}

/// Извлекает обязательный числовой аргумент как `f64`.
fn require_f64(args: &[LuaValue], idx: usize, name: &str) -> LuaResult<f64> {
    args.get(idx).and_then(LuaValue::as_f64).ok_or_else(|| {
        runtime_err(format!(
            "bad argument #{} to 'math.{name}' (number expected)",
            idx + 1
        ))
    })
}

/// Абсолютное значение (`math.abs`).
fn fn_abs(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    match args.first() {
        Some(LuaValue::Int(i)) => Ok(vec![LuaValue::Int(i.wrapping_abs())]),
        Some(LuaValue::Float(f)) => Ok(vec![LuaValue::Float(f.abs())]),
        _ => Err(runtime_err(
            "bad argument #1 to 'math.abs' (number expected)",
        )),
    }
}

/// Округление вниз (`math.floor`).
fn fn_floor(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    match args.first() {
        Some(LuaValue::Int(i)) => Ok(vec![LuaValue::Int(*i)]),
        Some(LuaValue::Float(f)) => Ok(vec![float_to_int_or_float(f.floor())]),
        _ => Err(runtime_err(
            "bad argument #1 to 'math.floor' (number expected)",
        )),
    }
}

/// Округление вверх (`math.ceil`).
fn fn_ceil(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    match args.first() {
        Some(LuaValue::Int(i)) => Ok(vec![LuaValue::Int(*i)]),
        Some(LuaValue::Float(f)) => Ok(vec![float_to_int_or_float(f.ceil())]),
        _ => Err(runtime_err(
            "bad argument #1 to 'math.ceil' (number expected)",
        )),
    }
}

/// Преобразует конечный целый `f64` в `LuaValue::Int`, если он помещается в `i64`.
fn float_to_int_or_float(v: f64) -> LuaValue {
    if v.is_finite() && v >= i64::MIN as f64 && v < 9_223_372_036_854_775_808.0 {
        LuaValue::Int(v as i64)
    } else {
        LuaValue::Float(v)
    }
}

/// Квадратный корень (`math.sqrt`).
fn fn_sqrt(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    Ok(vec![LuaValue::Float(require_f64(args, 0, "sqrt")?.sqrt())])
}

/// Синус (`math.sin`).
fn fn_sin(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    Ok(vec![LuaValue::Float(require_f64(args, 0, "sin")?.sin())])
}

/// Косинус (`math.cos`).
fn fn_cos(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    Ok(vec![LuaValue::Float(require_f64(args, 0, "cos")?.cos())])
}

/// Тангенс (`math.tan`).
fn fn_tan(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    Ok(vec![LuaValue::Float(require_f64(args, 0, "tan")?.tan())])
}

/// Логарифм по основанию `e` или переданному основанию (`math.log(x, base)`).
fn fn_log(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let x = require_f64(args, 0, "log")?;
    let val = if let Some(base_val) = args.get(1) {
        if !matches!(base_val, LuaValue::Nil) {
            x.log(require_f64(args, 1, "log")?)
        } else {
            x.ln()
        }
    } else {
        x.ln()
    };
    Ok(vec![LuaValue::Float(val)])
}

/// Экспонента (`math.exp`).
fn fn_exp(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    Ok(vec![LuaValue::Float(require_f64(args, 0, "exp")?.exp())])
}

/// Минимум из одного или более аргументов (`math.min`).
fn fn_min(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    select_extreme(args, "min", true)
}

/// Максимум из одного или более аргументов (`math.max`).
fn fn_max(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    select_extreme(args, "max", false)
}

/// Общая реализация выбора минимума или максимума по набору чисел.
fn select_extreme(args: &[LuaValue], name: &str, want_min: bool) -> LuaResult<Vec<LuaValue>> {
    let Some(first) = args.first() else {
        return Err(runtime_err(format!(
            "bad argument #1 to 'math.{name}' (value expected)"
        )));
    };
    let mut best = first.clone();
    let mut best_f = require_f64(args, 0, name)?;
    for idx in 1..args.len() {
        let cur_f = require_f64(args, idx, name)?;
        let is_better = if want_min {
            cur_f < best_f
        } else {
            cur_f > best_f
        };
        if is_better {
            best = args[idx].clone();
            best_f = cur_f;
        }
    }
    Ok(vec![best])
}

/// Возвращает `"integer"`, `"float"` или `nil` (`math.type`).
fn fn_math_type(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let kind = match args.first() {
        Some(LuaValue::Int(_)) => LuaValue::Str("integer".to_string()),
        Some(LuaValue::Float(_)) => LuaValue::Str("float".to_string()),
        _ => LuaValue::Nil,
    };
    Ok(vec![kind])
}

/// Преобразует число к точному `Int`, иначе возвращает `nil` (`math.tointeger`).
fn fn_tointeger(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let out = match args.first() {
        Some(LuaValue::Int(i)) => LuaValue::Int(*i),
        Some(LuaValue::Float(f)) if f.is_finite() && f.fract() == 0.0 => {
            if *f >= i64::MIN as f64 && *f < 9_223_372_036_854_775_808.0 {
                LuaValue::Int(*f as i64)
            } else {
                LuaValue::Nil
            }
        }
        _ => LuaValue::Nil,
    };
    Ok(vec![out])
}

/// Остаток от деления с округлением к нулю (`math.fmod`).
fn fn_fmod(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let x = require_f64(args, 0, "fmod")?;
    let y = require_f64(args, 1, "fmod")?;
    Ok(vec![LuaValue::Float(x % y)])
}
