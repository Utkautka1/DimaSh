//! Стабильные коды ошибок времени выполнения вычислителя `dimash`.
//!
//! Диапазон `E0201`–`E0214` не пересекается с кодами парсера (`E010X`),
//! чтобы скрипты, тесты и Lua-хуки могли однозначно классифицировать сбой.

use std::fmt;

/// Стабильный код ошибки вычислителя `dimash-eval`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EvalErrorCode {
    /// Внешняя команда завершилась с ненулевым кодом.
    CommandFailed,
    /// Обращение к необъявленной переменной.
    UndefinedVariable,
    /// Несовместимый тип операнда для операции или конструкции.
    TypeMismatch,
    /// Деление или взятие остатка от деления на ноль.
    DivisionByZero,
    /// Переполнение знакового целого числа `i64`.
    IntegerOverflow,
    /// Выход за границы списка при индексировании.
    IndexOutOfBounds,
    /// Превышен безопасный лимит вложенности вызовов функций.
    MaxCallDepthExceeded,
    /// Превышен безопасный лимит раскрытия алиасов.
    MaxAliasDepthExceeded,
    /// Обнаружен цикл в определении алиасов.
    AliasCycleDetected,
    /// Неверное количество аргументов при вызове функции.
    ArityMismatch,
    /// Вызов несуществующей функции.
    UndefinedFunction,
    /// Подстановка вывода команды превысила лимит байт.
    SubstLimitExceeded,
    /// Хук [`crate::EvalHooks`] явно прервал вычисление.
    HookAborted,
    /// Использование `break`/`continue`/`return` вне допустимого контекста.
    InvalidControlFlow,
}

impl EvalErrorCode {
    /// Возвращает стабильный строковый идентификатор формата `E02XX`.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::CommandFailed => "E0201",
            Self::UndefinedVariable => "E0202",
            Self::TypeMismatch => "E0203",
            Self::DivisionByZero => "E0204",
            Self::IntegerOverflow => "E0205",
            Self::IndexOutOfBounds => "E0206",
            Self::MaxCallDepthExceeded => "E0207",
            Self::MaxAliasDepthExceeded => "E0208",
            Self::AliasCycleDetected => "E0209",
            Self::ArityMismatch => "E0210",
            Self::UndefinedFunction => "E0211",
            Self::SubstLimitExceeded => "E0212",
            Self::HookAborted => "E0213",
            Self::InvalidControlFlow => "E0214",
        }
    }

    /// Возвращает краткую встроенную подсказку по устранению ошибки.
    pub const fn default_hint(&self) -> &'static str {
        match self {
            Self::CommandFailed => "check command exit status or wrap with try/catch",
            Self::UndefinedVariable => "declare the variable with 'let' before use",
            Self::TypeMismatch => "check operand types; implicit shell coercions are disabled",
            Self::DivisionByZero => "guard the divisor against zero before dividing",
            Self::IntegerOverflow => "use smaller integer values or floating-point arithmetic",
            Self::IndexOutOfBounds => "ensure the index is within the collection length",
            Self::MaxCallDepthExceeded => "add a base case or reduce recursion depth",
            Self::MaxAliasDepthExceeded => "simplify nested alias chains",
            Self::AliasCycleDetected => "remove the recursive reference between aliases",
            Self::ArityMismatch => "pass the exact number of arguments expected",
            Self::UndefinedFunction => "define the function before calling it",
            Self::SubstLimitExceeded => "filter command output before capturing it",
            Self::HookAborted => "review the active Lua hook policy",
            Self::InvalidControlFlow => "use break/continue inside loops and return in functions",
        }
    }
}

impl fmt::Display for EvalErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
