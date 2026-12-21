//! Мета-команды, делегируемые через порты [`crate::builtin::MetaPorts`].

use crate::builtin::{BuiltinContext, BuiltinOutcome};
use crate::error::RuntimeError;

/// Реализация встроенной команды `history`.
pub(crate) fn cmd_history(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let code = ctx.meta.run_history(args, ctx.stdout)?;
    Ok(BuiltinOutcome::Continue(code))
}

/// Реализация встроенной команды `guard`.
pub(crate) fn cmd_guard(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let code = ctx.meta.run_guard(args, ctx.stdout)?;
    Ok(BuiltinOutcome::Continue(code))
}

/// Реализация встроенной команды `report`.
pub(crate) fn cmd_report(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let code = ctx.meta.run_report(args, ctx.stdout)?;
    Ok(BuiltinOutcome::Continue(code))
}

/// Реализация встроенной команды `context`.
pub(crate) fn cmd_context(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let code = ctx.meta.run_context(args, ctx.stdout)?;
    Ok(BuiltinOutcome::Continue(code))
}
