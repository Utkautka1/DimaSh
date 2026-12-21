//! Вычисление строго типизированных выражений [`Expr`] языка `dimash`.
//!
//! Модуль изолирует вычисление выражений от управляющих конструкций и
//! исполнения команд: доступ к переменным, внешним командам и хукам
//! передаётся через [`ExprContext`]. Такое разделение упрощает тестирование
//! и предотвращает циклические зависимости между `expr` и `control`.

pub mod binary;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use dimash_syntax::ast::UnaryOp;
use dimash_syntax::{Expr, Span, WordExpr, WordPart};

use crate::error::{EvalError, EvalErrorCode, EvalErrorKind};
use crate::executor::CommandExecutor;
use crate::expand::{ExpandContext, expand_word};
use crate::hooks::EvalHooks;
use crate::scope::ScopeStack;
use crate::value::{EvalValue, ops};

pub use binary::{eval_binary, eval_binary_eager};

/// Контекст вычисления одного выражения без прямой зависимости от [`crate::Evaluator`].
pub struct ExprContext<'a> {
    /// Лексический стек областей видимости для чтения переменных.
    pub scope: &'a ScopeStack,
    /// Абстрактный исполнитель внешних команд для подстановок `$(...)`.
    pub executor: &'a mut dyn CommandExecutor,
    /// Пользовательские хуки для отсутствующих переменных и внешних функций.
    pub hooks: &'a mut dyn EvalHooks,
    /// При `true` обращение к неопределённой переменной возвращает ошибку.
    pub unset_var_is_error: bool,
    /// Максимально допустимый размер stdout подстановки команды в байтах.
    pub max_subst_bytes: usize,
}

/// Вычисляет произвольное выражение AST в строго типизированное [`EvalValue`].
///
/// Для логических операторов `and`/`or` применяется короткое замыкание,
/// а внешние функции в `Call` делегируются хуку [`EvalHooks::call_external_fn`].
pub fn eval_expr(expr: &Expr, ctx: &mut ExprContext<'_>) -> Result<EvalValue, EvalError> {
    match expr {
        Expr::Int { value, .. } => Ok(EvalValue::Int(*value)),
        Expr::Float { value, .. } => Ok(EvalValue::Float(*value)),
        Expr::Bool { value, .. } => Ok(EvalValue::Bool(*value)),
        Expr::Str { value, .. } => Ok(EvalValue::Str(value.clone())),
        Expr::Null { .. } => Ok(EvalValue::Null),
        Expr::Var { name, span } => eval_var(name, *span, ctx),
        Expr::Unary { op, expr, span } => eval_unary(*op, expr, *span, ctx),
        Expr::Binary {
            op,
            left,
            right,
            span,
        } => eval_binary(*op, left, right, *span, ctx),
        Expr::List { items, .. } => eval_list(items, ctx),
        Expr::Record { fields, .. } => eval_record(fields, ctx),
        Expr::Index {
            target,
            index,
            span,
        } => eval_index(target, index, *span, ctx),
        Expr::Call { callee, args, span } => eval_call(callee, args, *span, ctx),
        Expr::CmdSubst { raw, span } => eval_cmd_subst(raw, *span, ctx),
    }
}

/// Ищет переменную в стеке областей, затем в хуке `on_var_missing`.
pub fn eval_var(name: &str, span: Span, ctx: &mut ExprContext<'_>) -> Result<EvalValue, EvalError> {
    if let Some(value) = ctx.scope.get(name) {
        return Ok(value.clone());
    }
    if let Some(value) = ctx.hooks.on_var_missing(name, span) {
        return Ok(value);
    }
    if ctx.unset_var_is_error {
        return Err(EvalError::new(
            EvalErrorCode::UndefinedVariable,
            EvalErrorKind::Variable,
            format!("неопределённая переменная '{name}'"),
            span,
        ));
    }
    Ok(EvalValue::Null)
}

/// Выполняет унарную операцию над вычисленным операндом.
fn eval_unary(
    op: UnaryOp,
    inner: &Expr,
    span: Span,
    ctx: &mut ExprContext<'_>,
) -> Result<EvalValue, EvalError> {
    let val = eval_expr(inner, ctx)?;
    match op {
        UnaryOp::Not => Ok(ops::eval_not(&val)),
        UnaryOp::Neg => ops::eval_neg(&val, span),
    }
}

/// Вычисляет все элементы литерала списка слева направо.
fn eval_list(items: &[Expr], ctx: &mut ExprContext<'_>) -> Result<EvalValue, EvalError> {
    let mut values = Vec::with_capacity(items.len());
    for item in items {
        values.push(eval_expr(item, ctx)?);
    }
    Ok(EvalValue::List(values))
}

/// Вычисляет поля литерала записи в детерминированный [`BTreeMap`].
fn eval_record(
    fields: &[(String, Expr)],
    ctx: &mut ExprContext<'_>,
) -> Result<EvalValue, EvalError> {
    let mut map = BTreeMap::new();
    for (key, value_expr) in fields {
        let value = eval_expr(value_expr, ctx)?;
        map.insert(key.clone(), value);
    }
    Ok(EvalValue::Map(map))
}

/// Вычисляет целевой объект и индекс, затем выполняет безопасную выборку элемента.
fn eval_index(
    target: &Expr,
    index: &Expr,
    span: Span,
    ctx: &mut ExprContext<'_>,
) -> Result<EvalValue, EvalError> {
    let target_val = eval_expr(target, ctx)?;
    let index_val = eval_expr(index, ctx)?;
    index_value(&target_val, &index_val, span)
}

/// Индексирует список, строку или словарь с явной проверкой типов и границ.
pub fn index_value(
    target: &EvalValue,
    index: &EvalValue,
    span: Span,
) -> Result<EvalValue, EvalError> {
    match (target, index) {
        (EvalValue::List(items), EvalValue::Int(idx)) => index_list(items, *idx, span),
        (EvalValue::Str(text), EvalValue::Int(idx)) => index_str(text, *idx, span),
        (EvalValue::Map(entries), EvalValue::Str(key)) => {
            Ok(entries.get(key).cloned().unwrap_or(EvalValue::Null))
        }
        _ => Err(EvalError::new(
            EvalErrorCode::TypeMismatch,
            EvalErrorKind::Type,
            format!(
                "недопустимое индексирование {}[{}]",
                target.type_name(),
                index.type_name()
            ),
            span,
        )),
    }
}

/// Возвращает элемент списка по неотрицательному индексу с проверкой границ.
fn index_list(items: &[EvalValue], idx: i64, span: Span) -> Result<EvalValue, EvalError> {
    if idx < 0 {
        return Err(index_oob_err(idx, items.len(), span));
    }
    let pos = idx as usize;
    items
        .get(pos)
        .cloned()
        .ok_or_else(|| index_oob_err(idx, items.len(), span))
}

/// Возвращает Unicode-символ строки как односимвольную строку с проверкой границ.
fn index_str(text: &str, idx: i64, span: Span) -> Result<EvalValue, EvalError> {
    if idx < 0 {
        return Err(index_oob_err(idx, text.chars().count(), span));
    }
    text.chars()
        .nth(idx as usize)
        .map(|ch| EvalValue::Str(ch.to_string()))
        .ok_or_else(|| index_oob_err(idx, text.chars().count(), span))
}

/// Формирует ошибку выхода индекса за пределы коллекции.
fn index_oob_err(idx: i64, len: usize, span: Span) -> EvalError {
    EvalError::new(
        EvalErrorCode::IndexOutOfBounds,
        EvalErrorKind::Runtime,
        format!("индекс {idx} вне границ коллекции длиной {len}"),
        span,
    )
}

/// Вычисляет вызов функции, делегируя разрешение имени хуку [`EvalHooks::call_external_fn`].
fn eval_call(
    callee: &Expr,
    args: &[Expr],
    span: Span,
    ctx: &mut ExprContext<'_>,
) -> Result<EvalValue, EvalError> {
    let Expr::Var { name, .. } = callee else {
        return Err(EvalError::new(
            EvalErrorCode::TypeMismatch,
            EvalErrorKind::Type,
            "вызываемое выражение должно быть именем функции",
            span,
        ));
    };
    let arg_vals = eval_call_args(args, ctx)?;
    match ctx.hooks.call_external_fn(name, &arg_vals, span) {
        Some(result) => result,
        None => Err(EvalError::new(
            EvalErrorCode::UndefinedFunction,
            EvalErrorKind::Runtime,
            format!("неопределённая функция '{name}'"),
            span,
        )),
    }
}

/// Вычисляет аргументы вызова функции слева направо.
fn eval_call_args(args: &[Expr], ctx: &mut ExprContext<'_>) -> Result<Vec<EvalValue>, EvalError> {
    let mut values = Vec::with_capacity(args.len());
    for arg in args {
        values.push(eval_expr(arg, ctx)?);
    }
    Ok(values)
}

/// Выполняет подстановку команды `$(raw)` через существующий [`expand_word`].
pub fn eval_cmd_subst(
    raw: &str,
    span: Span,
    ctx: &mut ExprContext<'_>,
) -> Result<EvalValue, EvalError> {
    let word = WordExpr {
        parts: vec![WordPart::CmdSubst {
            raw: raw.to_owned(),
            span,
        }],
        span,
    };
    let mut expand_ctx = ExpandContext {
        scope: ctx.scope,
        executor: ctx.executor,
        hooks: ctx.hooks,
        unset_var_is_error: ctx.unset_var_is_error,
        max_subst_bytes: ctx.max_subst_bytes,
    };
    expand_word(&word, &mut expand_ctx).map(EvalValue::Str)
}
