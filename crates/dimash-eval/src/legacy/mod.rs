//! Явный мост выполнения legacy-скриптов через `/bin/sh -c`.
//!
//! Существует для обратной совместимости со старыми POSIX-скриптами, когда
//! пользователь сам запрашивает исполнение через `sh` / legacy-режим.
//! Никогда не вызывается неявно при синтаксических ошибках `dimash`.

#[cfg(test)]
mod tests;

use dimash_syntax::Span;

use crate::error::EvalError;
use crate::executor::{CommandExecutor, CommandOutput};
use crate::scope::ScopeStack;

/// Стандартный путь к системному POSIX-интерпретатору.
pub const LEGACY_SHELL_PATH: &str = "/bin/sh";

/// Явно передаёт скрипт и аргументы в `/bin/sh -c` через [`CommandExecutor`].
///
/// Пробрасывает только явно экспортированные переменные из [`ScopeStack`],
/// сохраняя лексическую изоляцию локальных переменных `let`.
pub fn run_legacy_sh(
    executor: &mut dyn CommandExecutor,
    scope: &ScopeStack,
    script: &str,
    args: &[String],
    cwd: Option<&str>,
    span: Span,
) -> Result<CommandOutput, EvalError> {
    let env = scope.exported_pairs();
    executor.execute_legacy_sh(script, args, &env, cwd, span)
}
