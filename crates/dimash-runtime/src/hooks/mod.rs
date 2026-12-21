//! Trait-хуки рантайма для полной кастомизации исполнения через Lua.
//!
//! Модуль определяет абстрактный интерфейс [`RuntimeHooks`], позволяющий
//! верхним слоям (`dimash-lua`, `dimash-cli`) перехватывать запуск команд,
//! смену каталога и переопределять встроенные команды без циклической
//! зависимости `dimash-runtime` от скриптового движка.

use crate::error::RuntimeError;

/// Контекст, передаваемый в хук [`RuntimeHooks::preexec`] перед запуском команды.
#[derive(Debug, Clone, Copy)]
pub struct ExecContext<'a> {
    /// Имя запускаемой команды или путь к исполняемому файлу.
    pub name: &'a str,
    /// Аргументы командной строки без нулевого элемента (`argv[1..]`).
    pub args: &'a [String],
    /// Рабочий каталог на момент запуска.
    pub cwd: &'a str,
    /// Снимок экспортированных переменных окружения `(KEY, VALUE)`.
    pub env: &'a [(String, String)],
    /// Признак запуска команды в фоновом режиме (`&`).
    pub background: bool,
}

/// Контекст, передаваемый в хук [`RuntimeHooks::postexec`] после завершения команды.
#[derive(Debug, Clone, Copy)]
pub struct PostExecContext<'a> {
    /// Имя выполненной команды.
    pub name: &'a str,
    /// Аргументы командной строки, с которыми запускалась команда.
    pub args: &'a [String],
    /// Код завершения процесса или встроенной команды.
    pub exit_code: i32,
    /// Длительность выполнения в миллисекундах.
    pub duration_ms: u64,
}

/// Набор точек расширения жизненного цикла исполнения команд в рантайме.
///
/// Реализации по умолчанию являются no-op, поэтому подключать можно только
/// нужные хуки.
pub trait RuntimeHooks {
    /// Вызывается перед запуском внешней команды.
    ///
    /// Возврат `Err(...)` (обычно [`crate::RuntimeErrorKind::Cancelled`])
    /// отменяет запуск команды.
    fn preexec(&mut self, _ctx: &ExecContext<'_>) -> Result<(), RuntimeError> {
        Ok(())
    }

    /// Вызывается после завершения команды с её кодом выхода и длительностью.
    fn postexec(&mut self, _ctx: &PostExecContext<'_>) {}

    /// Вызывается встроенной командой `cd` после успешной смены каталога.
    fn on_cd(&mut self, _old_cwd: &str, _new_cwd: &str) {}

    /// Вызывает пользовательскую встроенную команду, зарегистрированную извне.
    ///
    /// Возвращает `None`, если команда не обработана хуком.
    fn call_custom_builtin(
        &mut self,
        _name: &str,
        _args: &[String],
    ) -> Option<Result<i32, RuntimeError>> {
        None
    }

    /// Проверяет, зарегистрирована ли пользовательская встроенная команда `name`.
    fn has_custom_builtin(&self, _name: &str) -> bool {
        false
    }
}

/// Пустая реализация [`RuntimeHooks`] для запуска без Lua-интеграции и тестов.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopRuntimeHooks;

impl RuntimeHooks for NoopRuntimeHooks {}

#[cfg(test)]
mod tests;
