//! Стабильные коды диагностических сообщений синтаксического крейта.
//!
//! Коды не меняются между версиями, чтобы плагины на Lua, автотесты
//! и пользовательские скрипты могли надёжно сопоставлять ошибки.

use std::fmt;

/// Стабильный идентификатор лексической или синтаксической ошибки `dimash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticCode {
    /// Незакрытый строковый литерал (`"..."`, `'...'` или сырая строка).
    UnterminatedString,
    /// Токен, недопустимый в текущей грамматической позиции.
    UnexpectedToken,
    /// Превышен безопасный лимит глубины вложенности парсера.
    MaxDepthExceeded,
    /// Пустая или оборванная ступень конвейера (`|`).
    EmptyPipeline,
    /// Некорректный оператор или отсутствующая цель перенаправления.
    InvalidRedirect,
    /// Ошибка в синтаксисе подстановки переменной или команды (`$`, `$(...)`).
    InvalidSubstitution,
    /// Неожиданный конец файла или ввода до завершения конструкции.
    UnexpectedEof,
    /// Некорректная запись числового литерала.
    InvalidNumber,
    /// Общая синтаксическая ошибка, не попадающая в узкие категории.
    InvalidSyntax,
}

impl DiagnosticCode {
    /// Возвращает стабильный строковый код формата `E010X`.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::UnterminatedString => "E0101",
            Self::UnexpectedToken => "E0102",
            Self::MaxDepthExceeded => "E0103",
            Self::EmptyPipeline => "E0104",
            Self::InvalidRedirect => "E0105",
            Self::InvalidSubstitution => "E0106",
            Self::UnexpectedEof => "E0107",
            Self::InvalidNumber => "E0108",
            Self::InvalidSyntax => "E0109",
        }
    }

    /// Возвращает встроенную подсказку по исправлению для этого кода.
    pub const fn default_hint(&self) -> &'static str {
        match self {
            Self::UnterminatedString => "add the matching closing quote before end of input",
            Self::UnexpectedToken => "check the syntax around this token",
            Self::MaxDepthExceeded => "simplify or split deeply nested expressions",
            Self::EmptyPipeline => "provide a command on both sides of '|'",
            Self::InvalidRedirect => {
                "specify a valid file path or file descriptor after the redirect"
            }
            Self::InvalidSubstitution => {
                "ensure variable and command substitutions are properly closed"
            }
            Self::UnexpectedEof => "close any open blocks, parentheses, or quotes",
            Self::InvalidNumber => "check the numeric literal format and base prefix",
            Self::InvalidSyntax => "review the command or statement syntax",
        }
    }
}

impl fmt::Display for DiagnosticCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
