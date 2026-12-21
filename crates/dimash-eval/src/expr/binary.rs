//! Вычисление бинарных операторов с коротким замыканием для `and` / `or`.
//!
//! Арифметические и сравнительные операции делегируются в [`crate::value::ops`],
//! чтобы правила типизации и защиты от переполнения оставались в одном месте.

use dimash_syntax::ast::BinaryOp;
use dimash_syntax::{Expr, Span};

use crate::error::EvalError;
use crate::value::{EvalValue, ops};

use super::{ExprContext, eval_expr};

/// Вычисляет бинарное выражение, соблюдая короткое замыкание для `and` и `or`.
///
/// Правый операнд не вычисляется, если левый уже однозначно определяет
/// результат логического оператора (это критично для охранных проверок).
pub fn eval_binary(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    span: Span,
    ctx: &mut ExprContext<'_>,
) -> Result<EvalValue, EvalError> {
    let lhs = eval_expr(left, ctx)?;
    match op {
        BinaryOp::And => {
            if !lhs.is_truthy() {
                return Ok(EvalValue::Bool(false));
            }
            Ok(EvalValue::Bool(eval_expr(right, ctx)?.is_truthy()))
        }
        BinaryOp::Or => {
            if lhs.is_truthy() {
                return Ok(EvalValue::Bool(true));
            }
            Ok(EvalValue::Bool(eval_expr(right, ctx)?.is_truthy()))
        }
        other => {
            let rhs = eval_expr(right, ctx)?;
            eval_binary_eager(other, &lhs, &rhs, span)
        }
    }
}

/// Применяет энергичный бинарный оператор к уже вычисленным значениям.
///
/// Выделен отдельно, чтобы [`crate::Evaluator`] мог переиспользовать ту же
/// таблицу операций без дублирования кода.
pub fn eval_binary_eager(
    op: BinaryOp,
    lhs: &EvalValue,
    rhs: &EvalValue,
    span: Span,
) -> Result<EvalValue, EvalError> {
    match op {
        BinaryOp::Add => ops::eval_add(lhs, rhs, span),
        BinaryOp::Sub => ops::eval_sub(lhs, rhs, span),
        BinaryOp::Mul => ops::eval_mul(lhs, rhs, span),
        BinaryOp::Div => ops::eval_div(lhs, rhs, span),
        BinaryOp::Mod => ops::eval_mod(lhs, rhs, span),
        BinaryOp::Eq => Ok(EvalValue::Bool(ops::eval_eq(lhs, rhs))),
        BinaryOp::Ne => Ok(EvalValue::Bool(ops::eval_ne(lhs, rhs))),
        BinaryOp::Lt => ops::eval_lt(lhs, rhs, span).map(EvalValue::Bool),
        BinaryOp::Le => ops::eval_le(lhs, rhs, span).map(EvalValue::Bool),
        BinaryOp::Gt => ops::eval_gt(lhs, rhs, span).map(EvalValue::Bool),
        BinaryOp::Ge => ops::eval_ge(lhs, rhs, span).map(EvalValue::Bool),
        BinaryOp::And => Ok(EvalValue::Bool(lhs.is_truthy() && rhs.is_truthy())),
        BinaryOp::Or => Ok(EvalValue::Bool(lhs.is_truthy() || rhs.is_truthy())),
    }
}
