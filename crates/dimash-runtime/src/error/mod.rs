//! Единая модель ошибок рантайма и маппинг в стабильные коды завершения POSIX.
//!
//! Все системные сбои (`ENOENT`, `EACCES`, `EPIPE`, `EINTR`, ошибки `fork`/
//! `execve`/`pipe2`/`dup2`) возвращаются как типизированный [`RuntimeError`]
//! без паник и без скрытых `unwrap()`.

use std::fmt;
use std::io;

use crate::sys;

/// Категория ошибки уровня ОС и исполнения процессов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeErrorKind {
    /// Команда или исполняемый файл не найдены (`ENOENT`, exit code `127`).
    CommandNotFound,
    /// Недостаточно прав для запуска или это директория (`EACCES`/`EISDIR`, exit code `126`).
    PermissionDenied,
    /// Ошибка работы с файловым дескриптором, pipe или редиректом.
    FdError,
    /// Ошибка создания или ожидания дочернего процесса (`fork`/`exec`/`waitpid`).
    ProcessError,
    /// Ошибка управления задачами или терминалом (`pgid`/`tcsetpgrp`/`termios`).
    JobControl,
    /// Ошибка регистрации или отправки сигнала.
    SignalError,
    /// Ошибка выполнения встроенной команды (неверные аргументы, несуществующий путь).
    BuiltinError,
    /// Прерывание выполнения пользователем или хуком `preexec`.
    Cancelled,
    /// Общая ошибка ввода-вывода ОС.
    Io,
}

/// Структурированная ошибка исполнения в `dimash-runtime`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError {
    /// Высокоуровневая категория ошибки.
    pub kind: RuntimeErrorKind,
    /// Пояснение причины сбоя для пользователя и диагностики.
    pub message: String,
    /// Код `errno`, если ошибка пришла напрямую из системного вызова.
    pub errno: Option<i32>,
}

impl RuntimeError {
    /// Создаёт ошибку указанной категории с произвольным сообщением.
    pub fn new(kind: RuntimeErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            errno: None,
        }
    }

    /// Создаёт ошибку из системного кода `errno`.
    pub fn from_errno(kind: RuntimeErrorKind, context: &str, errno: i32) -> Self {
        let os_msg = io::Error::from_raw_os_error(errno).to_string();
        Self {
            kind,
            message: format!("{context}: {os_msg} (errno={errno})"),
            errno: Some(errno),
        }
    }

    /// Создаёт ошибку, забирая текущий `errno` потока.
    pub fn last_errno(kind: RuntimeErrorKind, context: &str) -> Self {
        Self::from_errno(kind, context, sys::last_errno())
    }

    /// Создаёт ошибку «команда не найдена» (код выхода `127`).
    pub fn command_not_found(name: &str) -> Self {
        Self::new(
            RuntimeErrorKind::CommandNotFound,
            format!("команда не найдена: {name}"),
        )
    }

    /// Создаёт ошибку отказа в запуске / отсутствии прав (код выхода `126`).
    pub fn permission_denied(path: &str, reason: &str) -> Self {
        Self::new(
            RuntimeErrorKind::PermissionDenied,
            format!("нет прав на выполнение {path}: {reason}"),
        )
    }

    /// Преобразует ошибку в стабильный POSIX-совместимый код завершения.
    pub fn exit_code(&self) -> i32 {
        match self.kind {
            RuntimeErrorKind::CommandNotFound => 127,
            RuntimeErrorKind::PermissionDenied => 126,
            RuntimeErrorKind::Cancelled => 130,
            RuntimeErrorKind::FdError
            | RuntimeErrorKind::ProcessError
            | RuntimeErrorKind::JobControl
            | RuntimeErrorKind::SignalError
            | RuntimeErrorKind::BuiltinError
            | RuntimeErrorKind::Io => 1,
        }
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeError {}

impl From<io::Error> for RuntimeError {
    fn from(err: io::Error) -> Self {
        let errno = err.raw_os_error();
        let kind = match errno {
            Some(sys::ENOENT) => RuntimeErrorKind::CommandNotFound,
            Some(sys::EACCES) | Some(sys::EISDIR) => RuntimeErrorKind::PermissionDenied,
            _ => RuntimeErrorKind::Io,
        };
        Self {
            kind,
            message: err.to_string(),
            errno,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_kinds_to_posix_exit_codes() {
        assert_eq!(RuntimeError::command_not_found("nope").exit_code(), 127);
        assert_eq!(
            RuntimeError::permission_denied("/etc", "directory").exit_code(),
            126
        );
        assert_eq!(
            RuntimeError::new(RuntimeErrorKind::Cancelled, "stop").exit_code(),
            130
        );
        assert_eq!(
            RuntimeError::new(RuntimeErrorKind::FdError, "bad fd").exit_code(),
            1
        );
    }

    #[test]
    fn converts_io_error_with_errno() {
        let err = RuntimeError::from(io::Error::from_raw_os_error(sys::ENOENT));
        assert_eq!(err.kind, RuntimeErrorKind::CommandNotFound);
        assert_eq!(err.errno, Some(sys::ENOENT));
    }
}
