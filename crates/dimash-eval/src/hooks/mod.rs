//! Точки расширения (хуки) вычислителя для Lua и пользовательских плагинов.
//!
//! Крейт `dimash-eval` не зависит от Lua напрямую: все политики, перехваты
//! отсутствующих переменных и внешние функции подключаются через trait
//! [`EvalHooks`]. Это сохраняет нулевые внешние зависимости и упрощает тесты.

#[cfg(test)]
mod tests;

use dimash_syntax::Span;

use crate::error::EvalError;
use crate::value::EvalValue;

/// Интерфейс перехвата ключевых событий вычисления AST.
///
/// Все методы имеют реализации по умолчанию (no-op), поэтому подписчик
/// переопределяет только нужные точки расширения.
pub trait EvalHooks {
    /// Вызывается перед исполнением оператора; `Err` прерывает выполнение с [`crate::EvalErrorCode::HookAborted`].
    fn on_eval_start(&mut self, stmt_kind: &str, span: Span) -> Result<(), String> {
        let _ = (stmt_kind, span);
        Ok(())
    }

    /// Уведомляет подписчика о возникшей ошибке времени выполнения.
    fn on_eval_error(&mut self, error: &EvalError) {
        let _ = error;
    }

    /// Позволяет вернуть значение вместо ошибки [`crate::EvalErrorCode::UndefinedVariable`].
    fn on_var_missing(&mut self, name: &str, span: Span) -> Option<EvalValue> {
        let _ = (name, span);
        None
    }

    /// Позволяет динамически переопределить строгий режим обработки ошибок команд.
    fn strict_errors_override(&self) -> Option<bool> {
        None
    }

    /// Вызывается для разрешения внешних функций (например, зарегистрированных в Lua).
    fn call_external_fn(
        &mut self,
        name: &str,
        args: &[EvalValue],
        span: Span,
    ) -> Option<Result<EvalValue, EvalError>> {
        let _ = (name, args, span);
        None
    }
}

/// Пустая реализация [`EvalHooks`], не вмешивающаяся в работу вычислителя.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopEvalHooks;

impl EvalHooks for NoopEvalHooks {}
