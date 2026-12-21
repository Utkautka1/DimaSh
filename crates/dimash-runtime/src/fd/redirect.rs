//! Применение и безопасное восстановление перенаправлений ввода-вывода.
//!
//! Для встроенных команд (`builtins`) в родительском процессе используется
//! RAII-страж [`FdRestoreGuard`], сохраняющий исходные дескрипторы перед
//! `dup2` и восстанавливающий их в обратном порядке в `Drop`.
//! В дочернем процессе перед `execve` вызывается [`apply_redirects_in_child`].

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::fd::owned::{OwnedFd, dup_cloexec_raw, dup_to_raw};
use crate::sys;

/// Тип перенаправления стандартных потоков процесса.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectKind {
    /// Перенаправление `stdin` из файла или fd (`<`).
    Read,
    /// Перезапись `stdout` (`>`).
    Write,
    /// Дозапись в `stdout` (`>>`).
    Append,
    /// Перезапись `stderr` (`2>`).
    WriteErr,
    /// Направление `stderr` в `stdout` (`2>&1`).
    ErrToOut,
    /// Направление и `stdout`, и `stderr` в одну цель (`&>`).
    WriteAll,
}

/// Цель перенаправления: путь к файлу или уже открытый дескриптор.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirectTarget {
    /// Открыть файл по указанному пути.
    Path(String),
    /// Использовать существующий файловый дескриптор.
    Fd(i32),
}

/// Описание одного перенаправления потока.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    /// Направление и режим перенаправления.
    pub kind: RedirectKind,
    /// Источник или приёмник перенаправления.
    pub target: RedirectTarget,
}

/// RAII-страж, восстанавливающий исходные файловые дескрипторы при выходе.
#[derive(Debug)]
pub struct FdRestoreGuard {
    saved: Vec<(i32, OwnedFd)>,
}

impl FdRestoreGuard {
    /// Сохраняет исходные дескрипторы и применяет список перенаправлений.
    ///
    /// При ошибке на любом шаге уже сохранённые дескрипторы будут автоматически
    /// восстановлены при уничтожении локального `guard`.
    pub fn apply_redirects(redirects: &[Redirect]) -> Result<Self, RuntimeError> {
        let mut guard = Self {
            saved: Vec::with_capacity(redirects.len()),
        };
        for redirect in redirects {
            guard.apply_one(redirect)?;
        }
        Ok(guard)
    }

    /// Сохраняет исходный дескриптор `target` и заменяет его копией `replacement`.
    pub fn save_and_dup(target: i32, replacement: i32) -> Result<Self, RuntimeError> {
        let backup = dup_cloexec_raw(target)?;
        let guard = Self {
            saved: vec![(target, backup)],
        };
        dup_to_raw(replacement, target)?;
        Ok(guard)
    }

    /// Явно восстанавливает все сохранённые дескрипторы и потребляет страж.
    pub fn restore(mut self) {
        self.restore_inner();
    }

    fn apply_one(&mut self, redirect: &Redirect) -> Result<(), RuntimeError> {
        let targets = target_fds(redirect.kind);
        for &dst in targets {
            let backup = dup_cloexec_raw(dst)?;
            self.saved.push((dst, backup));
        }
        apply_single_redirect(redirect, targets)
    }

    fn restore_inner(&mut self) {
        while let Some((dst, original)) = self.saved.pop() {
            let _ = original.dup_to(dst);
        }
    }
}

impl Drop for FdRestoreGuard {
    fn drop(&mut self) {
        self.restore_inner();
    }
}

/// Применяет перенаправления в дочернем процессе без сохранения оригиналов.
pub fn apply_redirects_in_child(redirects: &[Redirect]) -> Result<(), RuntimeError> {
    for redirect in redirects {
        let targets = target_fds(redirect.kind);
        apply_single_redirect(redirect, targets)?;
    }
    Ok(())
}

fn target_fds(kind: RedirectKind) -> &'static [i32] {
    match kind {
        RedirectKind::Read => &[sys::STDIN_FD],
        RedirectKind::Write | RedirectKind::Append => &[sys::STDOUT_FD],
        RedirectKind::WriteErr | RedirectKind::ErrToOut => &[sys::STDERR_FD],
        RedirectKind::WriteAll => &[sys::STDOUT_FD, sys::STDERR_FD],
    }
}

fn open_flags_for(kind: RedirectKind) -> i32 {
    match kind {
        RedirectKind::Read => sys::O_RDONLY,
        RedirectKind::Append => sys::O_WRONLY | sys::O_CREAT | sys::O_APPEND,
        RedirectKind::Write
        | RedirectKind::WriteErr
        | RedirectKind::ErrToOut
        | RedirectKind::WriteAll => sys::O_WRONLY | sys::O_CREAT | sys::O_TRUNC,
    }
}

fn apply_single_redirect(redirect: &Redirect, targets: &[i32]) -> Result<(), RuntimeError> {
    match &redirect.target {
        RedirectTarget::Path(path) => {
            let flags = open_flags_for(redirect.kind);
            let opened = OwnedFd::open_cloexec(path, flags, sys::DEFAULT_FILE_MODE)?;
            dup_into_all(opened.as_raw(), targets)
        }
        RedirectTarget::Fd(src) => {
            if *src < 0 {
                return Err(RuntimeError::new(
                    RuntimeErrorKind::FdError,
                    format!("некорректный исходный fd: {src}"),
                ));
            }
            dup_into_all(*src, targets)
        }
    }
}

fn dup_into_all(src: i32, targets: &[i32]) -> Result<(), RuntimeError> {
    for &dst in targets {
        dup_to_raw(src, dst)?;
    }
    Ok(())
}
