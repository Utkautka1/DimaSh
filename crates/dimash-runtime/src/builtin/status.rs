//! Встроенные команды статуса и выхода: `exit`, `true`, `false`.

use crate::builtin::{BuiltinContext, BuiltinOutcome};
use crate::error::RuntimeError;

/// Код выхода при некорректном числовом аргументе команды `exit`.
const EXIT_INVALID_ARG_CODE: i32 = 2;

/// Реализация встроенной команды `exit [код]`.
///
/// Без аргументов завершает оболочку с [`BuiltinContext::last_exit_code`].
pub(crate) fn cmd_exit(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    if args.len() > 1 {
        writeln!(ctx.stderr, "exit: слишком много аргументов")?;
        return Ok(BuiltinOutcome::Continue(1));
    }
    let Some(raw) = args.first() else {
        return Ok(BuiltinOutcome::Exit(ctx.last_exit_code));
    };
    match raw.parse::<i32>() {
        Ok(code) => Ok(BuiltinOutcome::Exit(code)),
        Err(_) => {
            writeln!(ctx.stderr, "exit: некорректный код завершения: {raw}")?;
            Ok(BuiltinOutcome::Exit(EXIT_INVALID_ARG_CODE))
        }
    }
}

/// Реализация встроенной команды `true` (всегда код `0`).
pub(crate) fn cmd_true(
    _args: &[String],
    _ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    Ok(BuiltinOutcome::Continue(0))
}

/// Реализация встроенной команды `false` (всегда код `1`).
pub(crate) fn cmd_false(
    _args: &[String],
    _ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    Ok(BuiltinOutcome::Continue(1))
}
