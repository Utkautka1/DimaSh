//! Режимы работы статического анализатора безопасности (`GuardMode`).
//!
//! Управляет реакцией оболочки на найденные потенциально опасные команды:
//! `off` (проверка отключена), `warn` (предупреждение с подтверждением)
//! и `block` (жёсткая блокировка выполнения).

use std::fmt;
use std::str::FromStr;

use crate::error::{ContextError, ContextResult};

/// Режим работы встроенной защиты AST-guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GuardMode {
    /// Защита выключена — команды выполняются без проверки.
    Off,
    /// Предупреждение с показом целей и запросом подтверждения.
    #[default]
    Warn,
    /// Немедленная блокировка любой опасной команды без подтверждения.
    Block,
}

impl GuardMode {
    /// Возвращает каноническое строковое имя режима для CLI и Lua API.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Warn => "warn",
            Self::Block => "block",
        }
    }

    /// Разбирает строковое представление режима без учёта регистра.
    pub fn parse(raw: &str) -> ContextResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" => Ok(Self::Off),
            "warn" => Ok(Self::Warn),
            "block" => Ok(Self::Block),
            _ => Err(ContextError::invalid_guard_mode(raw)),
        }
    }
}

impl fmt::Display for GuardMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for GuardMode {
    type Err = ContextError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}
