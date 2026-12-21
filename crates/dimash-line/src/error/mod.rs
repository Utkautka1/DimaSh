//! Типизированная модель ошибок редактора строки `dimash-line`.
//!
//! Каждый сбой терминала, разбора ввода, рендеринга или таймаута провайдера
//! получает устойчивый код `E0701`–`E0706`, пригодный для диагностики, логов
//! и обработки из Lua-хуков.

use std::fmt;

/// Псевдоним результата операций крейта `dimash-line`.
pub type LineResult<T> = Result<T, LineError>;

/// Стабильные коды ошибок редактора строки (`E0701`–`E0706`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineErrorCode {
    /// `E0701`: дескриптор ввода не является терминалом (TTY).
    NotATerminal,
    /// `E0702`: ошибка вызова `tcgetattr` / `tcsetattr` при работе с `termios`.
    TermiosFailed,
    /// `E0703`: ошибка определения размера окна терминала (`TIOCGWINSZ`).
    WinSizeFailed,
    /// `E0704`: ошибка чтения байтов из терминала или потока ввода.
    ReadFailed,
    /// `E0705`: таймаут внешнего провайдера промпта или автодополнения.
    ProviderTimeout,
    /// `E0706`: провайдер вернул ошибку при формировании промпта или кандидатов.
    ProviderFailed,
}

impl LineErrorCode {
    /// Возвращает строковый код вида `"E0701"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotATerminal => "E0701",
            Self::TermiosFailed => "E0702",
            Self::WinSizeFailed => "E0703",
            Self::ReadFailed => "E0704",
            Self::ProviderTimeout => "E0705",
            Self::ProviderFailed => "E0706",
        }
    }
}

impl fmt::Display for LineErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Структурированная ошибка подсистемы `dimash-line`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineError {
    /// Устойчивый код ошибки `E0701`–`E0706`.
    pub code: LineErrorCode,
    /// Человекочитаемое описание причины сбоя.
    pub message: String,
    /// Необязательный системный код `errno` (для POSIX-ошибок).
    pub os_errno: Option<i32>,
}

impl LineError {
    /// Создаёт новую ошибку с кодом и описанием.
    pub fn new(code: LineErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            os_errno: None,
        }
    }

    /// Создаёт ошибку с прикреплённым системным кодом `errno`.
    pub fn with_errno(code: LineErrorCode, message: impl Into<String>, errno: i32) -> Self {
        Self {
            code,
            message: message.into(),
            os_errno: Some(errno),
        }
    }

    /// Создаёт ошибку `E0701` (не TTY).
    pub fn not_a_terminal(message: impl Into<String>) -> Self {
        Self::new(LineErrorCode::NotATerminal, message)
    }

    /// Создаёт ошибку `E0702` (`termios`).
    pub fn termios(message: impl Into<String>, errno: i32) -> Self {
        Self::with_errno(LineErrorCode::TermiosFailed, message, errno)
    }

    /// Создаёт ошибку `E0703` (`TIOCGWINSZ`).
    pub fn winsize(message: impl Into<String>, errno: i32) -> Self {
        Self::with_errno(LineErrorCode::WinSizeFailed, message, errno)
    }

    /// Создаёт ошибку `E0704` (чтение из терминала).
    pub fn read_failed(message: impl Into<String>, errno: i32) -> Self {
        Self::with_errno(LineErrorCode::ReadFailed, message, errno)
    }

    /// Создаёт ошибку `E0705` (таймаут провайдера).
    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new(LineErrorCode::ProviderTimeout, message)
    }

    /// Создаёт ошибку `E0706` (ошибка провайдера).
    pub fn provider(message: impl Into<String>) -> Self {
        Self::new(LineErrorCode::ProviderFailed, message)
    }
}

impl fmt::Display for LineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.os_errno {
            Some(errno) => write!(f, "[{}] {} (errno={errno})", self.code, self.message),
            None => write!(f, "[{}] {}", self.code, self.message),
        }
    }
}

impl std::error::Error for LineError {}
