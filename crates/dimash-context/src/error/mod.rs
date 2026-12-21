//! Типизированная модель ошибок крейта `dimash-context`.
//!
//! Каждая ошибка получает стабильный код `E0501`–`E0508`, чтобы верхние слои
//! (`dimash-eval`, `dimash-cli`, `dimash-lua`) могли точно различать отказы
//! доверия к локальному конфигу, блокировки AST-guard и ошибки ввода-вывода.

use std::fmt;
use std::path::PathBuf;

/// Стабильный код ошибки подсистемы `dimash-context`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextErrorCode {
    /// Некорректный режим защиты guard (`E0501`).
    InvalidGuardMode,
    /// Файл локальной конфигурации не найден или недоступен (`E0502`).
    ConfigNotFound,
    /// Конфигурация не входит в список доверенных или её хэш изменился (`E0503`).
    UntrustedConfig,
    /// Некорректный формат файла списка доверенных (`E0504`).
    InvalidTrustStore,
    /// Ошибка ввода-вывода при работе с файловой системой или хранилищем (`E0505`).
    Io,
    /// Команда заблокирована статическим AST-анализатором безопасности (`E0506`).
    GuardBlocked,
    /// Превышена максимальная глубина обхода каталогов или рекурсии AST (`E0507`).
    DepthLimitExceeded,
    /// Ошибка пользовательского хука контекста или правила guard (`E0508`).
    HookError,
}

impl ContextErrorCode {
    /// Возвращает стабильный строковый код формата `E05XX`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidGuardMode => "E0501",
            Self::ConfigNotFound => "E0502",
            Self::UntrustedConfig => "E0503",
            Self::InvalidTrustStore => "E0504",
            Self::Io => "E0505",
            Self::GuardBlocked => "E0506",
            Self::DepthLimitExceeded => "E0507",
            Self::HookError => "E0508",
        }
    }
}

impl fmt::Display for ContextErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Укрупнённая категория ошибки для маршрутизации и хуков.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextErrorKind {
    /// Ошибка обнаружения контекста или обхода каталогов.
    Detect,
    /// Ошибка доверия, SHA-256 проверки или хранилища allowlist.
    Trust,
    /// Ошибка режима или блокировки AST-guard.
    Guard,
    /// Ошибка ввода-вывода файловой системы.
    Io,
    /// Ошибка пользовательского расширения (Lua/хук).
    Hook,
}

/// Структурированная ошибка подсистемы контекста и защиты команд.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextError {
    /// Стабильный код ошибки.
    pub code: ContextErrorCode,
    /// Категория ошибки.
    pub kind: ContextErrorKind,
    /// Человекочитаемое описание проблемы.
    pub message: String,
    /// Необязательный путь, к которому относится ошибка.
    pub path: Option<PathBuf>,
}

impl ContextError {
    /// Создаёт новую ошибку без привязки к пути.
    pub fn new(code: ContextErrorCode, kind: ContextErrorKind, message: impl Into<String>) -> Self {
        Self {
            code,
            kind,
            message: message.into(),
            path: None,
        }
    }

    /// Прикрепляет путь к файлу или каталогу к существующей ошибке.
    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Создаёт ошибку некорректного режима `guard`.
    pub fn invalid_guard_mode(raw: &str) -> Self {
        Self::new(
            ContextErrorCode::InvalidGuardMode,
            ContextErrorKind::Guard,
            format!("неизвестный режим guard '{raw}': ожидается off, warn или block"),
        )
    }

    /// Создаёт ошибку отсутствующего файла конфигурации.
    pub fn config_not_found(path: impl Into<PathBuf>) -> Self {
        let p = path.into();
        let msg = format!("файл конфигурации не найден: {}", p.display());
        Self::new(
            ContextErrorCode::ConfigNotFound,
            ContextErrorKind::Trust,
            msg,
        )
        .with_path(p)
    }

    /// Создаёт ошибку недоверенного или изменённого файла конфигурации.
    pub fn untrusted_config(path: impl Into<PathBuf>, reason: impl Into<String>) -> Self {
        let p = path.into();
        Self::new(
            ContextErrorCode::UntrustedConfig,
            ContextErrorKind::Trust,
            reason,
        )
        .with_path(p)
    }

    /// Создаёт ошибку разбора хранилища доверенных файлов.
    pub fn invalid_trust_store(message: impl Into<String>) -> Self {
        Self::new(
            ContextErrorCode::InvalidTrustStore,
            ContextErrorKind::Trust,
            message,
        )
    }

    /// Создаёт ошибку ввода-вывода файловой системы.
    pub fn io(err: &std::io::Error, path: Option<PathBuf>) -> Self {
        let base = Self::new(ContextErrorCode::Io, ContextErrorKind::Io, err.to_string());
        match path {
            Some(p) => base.with_path(p),
            None => base,
        }
    }

    /// Создаёт ошибку блокировки команды AST-guard.
    pub fn guard_blocked(message: impl Into<String>) -> Self {
        Self::new(
            ContextErrorCode::GuardBlocked,
            ContextErrorKind::Guard,
            message,
        )
    }

    /// Создаёт ошибку превышения лимита глубины обхода или рекурсии.
    pub fn depth_limit(limit: usize, context: &str) -> Self {
        Self::new(
            ContextErrorCode::DepthLimitExceeded,
            ContextErrorKind::Detect,
            format!("превышен лимит глубины ({limit}) при операции: {context}"),
        )
    }

    /// Создаёт ошибку пользовательского хука.
    pub fn hook(message: impl Into<String>) -> Self {
        Self::new(ContextErrorCode::HookError, ContextErrorKind::Hook, message)
    }
}

impl fmt::Display for ContextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.path {
            Some(p) => write!(f, "[{}] {} ({})", self.code, self.message, p.display()),
            None => write!(f, "[{}] {}", self.code, self.message),
        }
    }
}

impl std::error::Error for ContextError {}

/// Псевдоним результата для всех операций крейта `dimash-context`.
pub type ContextResult<T> = Result<T, ContextError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_error_with_and_without_path() {
        let mode = ContextError::invalid_guard_mode("strict");
        assert_eq!(
            mode.to_string(),
            "[E0501] неизвестный режим guard 'strict': ожидается off, warn или block"
        );

        let untrusted = ContextError::untrusted_config("/tmp/.dimash.lua", "хэш не совпадает");
        assert_eq!(
            untrusted.to_string(),
            "[E0503] хэш не совпадает (/tmp/.dimash.lua)"
        );
    }

    #[test]
    fn exposes_stable_codes() {
        assert_eq!(ContextErrorCode::InvalidGuardMode.as_str(), "E0501");
        assert_eq!(ContextErrorCode::ConfigNotFound.as_str(), "E0502");
        assert_eq!(ContextErrorCode::UntrustedConfig.as_str(), "E0503");
        assert_eq!(ContextErrorCode::InvalidTrustStore.as_str(), "E0504");
        assert_eq!(ContextErrorCode::Io.as_str(), "E0505");
        assert_eq!(ContextErrorCode::GuardBlocked.as_str(), "E0506");
        assert_eq!(ContextErrorCode::DepthLimitExceeded.as_str(), "E0507");
        assert_eq!(ContextErrorCode::HookError.as_str(), "E0508");
    }
}
