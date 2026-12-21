//! Типы описания процесса, кода завершения и результата выполнения.

use crate::fd::Redirect;
use crate::sys;

/// Лимит захвата stdout/stderr по умолчанию (16 МиБ на поток).
pub const DEFAULT_MAX_CAPTURE_BYTES: usize = 16 * 1024 * 1024;

/// Описание одного запускаемого процесса без промежуточного `/bin/sh`.
#[derive(Debug, Clone)]
pub struct ProcessSpec {
    /// Имя команды или прямой путь к исполняемому файлу.
    pub program: String,
    /// Позиционные аргументы (`argv[1..]`).
    pub args: Vec<String>,
    /// Явное окружение дочернего процесса (`KEY=VALUE`).
    pub env: Vec<(String, String)>,
    /// Рабочий каталог дочернего процесса (если нужно сменить).
    pub cwd: Option<String>,
    /// Целевая группа процессов: `Some(0)` создаёт новую группу `pgid == pid`.
    pub pgid: Option<i32>,
    /// Перенаправления ввода-вывода, применяемые до `execve`.
    pub redirects: Vec<Redirect>,
    /// Захватывать ли `stdout` в буфер родителя.
    pub capture_stdout: bool,
    /// Захватывать ли `stderr` в буфер родителя.
    pub capture_stderr: bool,
    /// Верхний предел байт для захвата вывода (защита от OOM).
    pub max_capture_bytes: usize,
}

impl ProcessSpec {
    /// Создаёт минимальное описание запуска с явными аргументами.
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            env: Vec::new(),
            cwd: None,
            pgid: None,
            redirects: Vec::new(),
            capture_stdout: false,
            capture_stderr: false,
            max_capture_bytes: DEFAULT_MAX_CAPTURE_BYTES,
        }
    }
}

/// Декодированный статус завершения или остановки процесса (`waitpid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitStatus {
    /// Штатное завершение вызовом `exit(code)`.
    Exited(i32),
    /// Завершение сигналом (`128 + sig`).
    Signaled(i32),
    /// Остановка сигналом (например, `SIGTSTP`).
    Stopped(i32),
}

impl ExitStatus {
    /// Декодирует сырое значение статуса из `waitpid`.
    pub fn from_raw(raw: i32) -> Self {
        if sys::wifexited(raw) {
            Self::Exited(sys::wexitstatus(raw))
        } else if sys::wifstopped(raw) {
            Self::Stopped(sys::wstopsig(raw))
        } else {
            Self::Signaled(sys::wtermsig(raw))
        }
    }

    /// Возвращает POSIX-совместимый числовой код (`0..=255`).
    pub const fn code(self) -> i32 {
        match self {
            Self::Exited(c) => c,
            Self::Signaled(s) | Self::Stopped(s) => 128 + s,
        }
    }

    /// Проверяет, завершился ли процесс успешно (`Exited(0)`).
    pub const fn is_success(self) -> bool {
        matches!(self, Self::Exited(0))
    }
}

/// Полный результат завершения процесса.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutput {
    /// PID дочернего процесса.
    pub pid: i32,
    /// Группа процессов, в которой исполнялась команда.
    pub pgid: i32,
    /// Статус завершения (`Exited`, `Signaled`, `Stopped`).
    pub status: ExitStatus,
    /// Захваченные байты `stdout` (пусто, если `capture_stdout == false`).
    pub stdout: Vec<u8>,
    /// Захваченные байты `stderr` (пусто, если `capture_stderr == false`).
    pub stderr: Vec<u8>,
    /// Длительность выполнения в миллисекундах.
    pub duration_ms: u64,
}

/// PID и process group процесса, запущенного без синхронного ожидания.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessLaunch {
    /// PID созданного дочернего процесса.
    pub pid: i32,
    /// Группа процессов, используемая `jobs`, `fg` и `bg`.
    pub pgid: i32,
}
