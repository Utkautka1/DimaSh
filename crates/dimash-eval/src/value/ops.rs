//! Строгие арифметические, логические и сравнительные операции над [`EvalValue`].
//!
//! Ключевые инварианты безопасности:
//! - целочисленная арифметика всегда проверяется (`checked_*`), возвращая
//!   [`EvalErrorCode::IntegerOverflow`] или [`EvalErrorCode::DivisionByZero`];
//! - равенство строгое: `"" == 0` и `false == 0` всегда дают `false`;
//! - смешивать допускается только числовые типы (`Int` и `Float`), чтобы
//!   недопустимые сравнения не маскировали ошибки в скриптах.

use std::cmp::Ordering;

use dimash_syntax::Span;

use crate::error::{EvalError, EvalErrorCode, EvalErrorKind};

use super::EvalValue;

/// Складывает два числа (с проверкой переполнения) или конкатенирует две строки.
pub fn eval_add(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<EvalValue, EvalError> {
    match (lhs, rhs) {
        (EvalValue::Int(a), EvalValue::Int(b)) => checked_int_op(*a, *b, i64::checked_add, span),
        (EvalValue::Float(a), EvalValue::Float(b)) => Ok(EvalValue::Float(a + b)),
        (EvalValue::Int(a), EvalValue::Float(b)) => Ok(EvalValue::Float(*a as f64 + b)),
        (EvalValue::Float(a), EvalValue::Int(b)) => Ok(EvalValue::Float(a + *b as f64)),
        (EvalValue::Str(a), EvalValue::Str(b)) => Ok(EvalValue::Str(format!("{a}{b}"))),
        _ => Err(type_mismatch("+", lhs, rhs, span)),
    }
}

/// Вычитает правый числовой операнд из левого с защитой от переполнения.
pub fn eval_sub(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<EvalValue, EvalError> {
    match (lhs, rhs) {
        (EvalValue::Int(a), EvalValue::Int(b)) => checked_int_op(*a, *b, i64::checked_sub, span),
        (EvalValue::Float(a), EvalValue::Float(b)) => Ok(EvalValue::Float(a - b)),
        (EvalValue::Int(a), EvalValue::Float(b)) => Ok(EvalValue::Float(*a as f64 - b)),
        (EvalValue::Float(a), EvalValue::Int(b)) => Ok(EvalValue::Float(a - *b as f64)),
        _ => Err(type_mismatch("-", lhs, rhs, span)),
    }
}

/// Умножает два числа с защитой от переполнения `i64`.
pub fn eval_mul(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<EvalValue, EvalError> {
    match (lhs, rhs) {
        (EvalValue::Int(a), EvalValue::Int(b)) => checked_int_op(*a, *b, i64::checked_mul, span),
        (EvalValue::Float(a), EvalValue::Float(b)) => Ok(EvalValue::Float(a * b)),
        (EvalValue::Int(a), EvalValue::Float(b)) => Ok(EvalValue::Float(*a as f64 * b)),
        (EvalValue::Float(a), EvalValue::Int(b)) => Ok(EvalValue::Float(a * *b as f64)),
        _ => Err(type_mismatch("*", lhs, rhs, span)),
    }
}

/// Делит левый числовой операнд на правый, отклоняя деление на ноль.
pub fn eval_div(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<EvalValue, EvalError> {
    match (lhs, rhs) {
        (EvalValue::Int(a), EvalValue::Int(b)) => checked_int_div(*a, *b, i64::checked_div, span),
        (EvalValue::Float(a), EvalValue::Float(b)) => float_div(*a, *b, span),
        (EvalValue::Int(a), EvalValue::Float(b)) => float_div(*a as f64, *b, span),
        (EvalValue::Float(a), EvalValue::Int(b)) => float_div(*a, *b as f64, span),
        _ => Err(type_mismatch("/", lhs, rhs, span)),
    }
}

/// Вычисляет остаток от деления, отклоняя делитель, равный нулю.
pub fn eval_mod(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<EvalValue, EvalError> {
    match (lhs, rhs) {
        (EvalValue::Int(a), EvalValue::Int(b)) => checked_int_div(*a, *b, i64::checked_rem, span),
        (EvalValue::Float(a), EvalValue::Float(b)) => float_rem(*a, *b, span),
        (EvalValue::Int(a), EvalValue::Float(b)) => float_rem(*a as f64, *b, span),
        (EvalValue::Float(a), EvalValue::Int(b)) => float_rem(*a, *b as f64, span),
        _ => Err(type_mismatch("%", lhs, rhs, span)),
    }
}

/// Меняет знак числа, проверяя переполнение при отрицании `i64::MIN`.
pub fn eval_neg(val: &EvalValue, span: Span) -> Result<EvalValue, EvalError> {
    match val {
        EvalValue::Int(n) => n
            .checked_neg()
            .map(EvalValue::Int)
            .ok_or_else(|| overflow_err(span)),
        EvalValue::Float(x) => Ok(EvalValue::Float(-x)),
        _ => Err(unary_mismatch("-", val, span)),
    }
}

/// Логически отрицает значение по строгим правилам [`EvalValue::is_truthy`].
pub fn eval_not(val: &EvalValue) -> EvalValue {
    EvalValue::Bool(!val.is_truthy())
}

/// Проверяет строгое равенство значений без неявных строково-числовых приведений.
///
/// Разные типы всегда неравны, за исключением численного сравнения `Int` и `Float`.
pub fn eval_eq(lhs: &EvalValue, rhs: &EvalValue) -> bool {
    match (lhs, rhs) {
        (EvalValue::Null, EvalValue::Null) => true,
        (EvalValue::Bool(a), EvalValue::Bool(b)) => a == b,
        (EvalValue::Int(a), EvalValue::Int(b)) => a == b,
        (EvalValue::Float(a), EvalValue::Float(b)) => a == b,
        (EvalValue::Int(a), EvalValue::Float(b)) => (*a as f64) == *b,
        (EvalValue::Float(a), EvalValue::Int(b)) => *a == (*b as f64),
        (EvalValue::Str(a), EvalValue::Str(b)) => a == b,
        (EvalValue::List(a), EvalValue::List(b)) => lists_eq(a, b),
        (EvalValue::Map(a), EvalValue::Map(b)) => maps_eq(a, b),
        _ => false,
    }
}

/// Проверяет строгое неравенство значений.
pub fn eval_ne(lhs: &EvalValue, rhs: &EvalValue) -> bool {
    !eval_eq(lhs, rhs)
}

/// Проверяет отношение «строго меньше» для сравнимых типов.
pub fn eval_lt(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<bool, EvalError> {
    Ok(eval_cmp(lhs, rhs, "<", span)? == Some(Ordering::Less))
}

/// Проверяет отношение «меньше или равно» для сравнимых типов.
pub fn eval_le(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<bool, EvalError> {
    Ok(matches!(
        eval_cmp(lhs, rhs, "<=", span)?,
        Some(Ordering::Less | Ordering::Equal)
    ))
}

/// Проверяет отношение «строго больше» для сравнимых типов.
pub fn eval_gt(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<bool, EvalError> {
    Ok(eval_cmp(lhs, rhs, ">", span)? == Some(Ordering::Greater))
}

/// Проверяет отношение «больше или равно» для сравнимых типов.
pub fn eval_ge(lhs: &EvalValue, rhs: &EvalValue, span: Span) -> Result<bool, EvalError> {
    Ok(matches!(
        eval_cmp(lhs, rhs, ">=", span)?,
        Some(Ordering::Greater | Ordering::Equal)
    ))
}

/// Поэлементно сравнивает два списка с учётом строгой семантики [`eval_eq`].
fn lists_eq(a: &[EvalValue], b: &[EvalValue]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| eval_eq(x, y))
}

/// Сравнивает два словаря по ключам и значениям с учётом [`eval_eq`].
fn maps_eq(
    a: &std::collections::BTreeMap<String, EvalValue>,
    b: &std::collections::BTreeMap<String, EvalValue>,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|((ka, va), (kb, vb))| ka == kb && eval_eq(va, vb))
}

/// Вычисляет частичный порядок чисел или строк; возвращает ошибку для остальных пар.
fn eval_cmp(
    lhs: &EvalValue,
    rhs: &EvalValue,
    op: &str,
    span: Span,
) -> Result<Option<Ordering>, EvalError> {
    match (lhs, rhs) {
        (EvalValue::Int(a), EvalValue::Int(b)) => Ok(Some(a.cmp(b))),
        (EvalValue::Float(a), EvalValue::Float(b)) => Ok(a.partial_cmp(b)),
        (EvalValue::Int(a), EvalValue::Float(b)) => Ok((*a as f64).partial_cmp(b)),
        (EvalValue::Float(a), EvalValue::Int(b)) => Ok(a.partial_cmp(&(*b as f64))),
        (EvalValue::Str(a), EvalValue::Str(b)) => Ok(Some(a.cmp(b))),
        _ => Err(type_mismatch(op, lhs, rhs, span)),
    }
}

/// Выполняет проверенную целочисленную бинарную операцию, переводя `None` в ошибку переполнения.
fn checked_int_op(
    a: i64,
    b: i64,
    op: fn(i64, i64) -> Option<i64>,
    span: Span,
) -> Result<EvalValue, EvalError> {
    op(a, b)
        .map(EvalValue::Int)
        .ok_or_else(|| overflow_err(span))
}

/// Выполняет целочисленное деление или остаток, разделяя ошибки нуля и переполнения.
fn checked_int_div(
    a: i64,
    b: i64,
    op: fn(i64, i64) -> Option<i64>,
    span: Span,
) -> Result<EvalValue, EvalError> {
    if b == 0 {
        return Err(div_zero_err(span));
    }
    checked_int_op(a, b, op, span)
}

/// Делит числа с плавающей точкой, отклоняя нулевой делитель вместо тихого `inf`/`NaN`.
fn float_div(a: f64, b: f64, span: Span) -> Result<EvalValue, EvalError> {
    if b == 0.0 {
        return Err(div_zero_err(span));
    }
    Ok(EvalValue::Float(a / b))
}

/// Вычисляет остаток для чисел с плавающей точкой, отклоняя нулевой делитель.
fn float_rem(a: f64, b: f64, span: Span) -> Result<EvalValue, EvalError> {
    if b == 0.0 {
        return Err(div_zero_err(span));
    }
    Ok(EvalValue::Float(a % b))
}

/// Создаёт ошибку переполнения целого числа.
fn overflow_err(span: Span) -> EvalError {
    EvalError::new(
        EvalErrorCode::IntegerOverflow,
        EvalErrorKind::Arithmetic,
        "integer overflow",
        span,
    )
}

/// Создаёт ошибку деления или остатка от деления на ноль.
fn div_zero_err(span: Span) -> EvalError {
    EvalError::new(
        EvalErrorCode::DivisionByZero,
        EvalErrorKind::Arithmetic,
        "division by zero",
        span,
    )
}

/// Создаёт ошибку несовместимых типов для бинарного оператора.
fn type_mismatch(op: &str, lhs: &EvalValue, rhs: &EvalValue, span: Span) -> EvalError {
    EvalError::new(
        EvalErrorCode::TypeMismatch,
        EvalErrorKind::Type,
        format!(
            "operator '{op}' is not supported for {} and {}",
            lhs.type_name(),
            rhs.type_name()
        ),
        span,
    )
}

/// Создаёт ошибку несовместимого типа для унарного оператора.
fn unary_mismatch(op: &str, val: &EvalValue, span: Span) -> EvalError {
    EvalError::new(
        EvalErrorCode::TypeMismatch,
        EvalErrorKind::Type,
        format!(
            "unary operator '{op}' is not supported for {}",
            val.type_name()
        ),
        span,
    )
}
