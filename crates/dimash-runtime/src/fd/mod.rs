//! Управление файловыми дескрипторами, pipe и перенаправлениями вывода.
//!
//! Предоставляет владеющий [`OwnedFd`], RAII-страж [`FdRestoreGuard`],
//! утилиты для дочерних процессов и подсчёт открытых дескрипторов для тестов
//! на отсутствие утечек.

mod owned;
mod redirect;

#[cfg(test)]
mod tests;

use std::fs;

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::sys;

pub use owned::OwnedFd;
pub use redirect::{
    FdRestoreGuard, Redirect, RedirectKind, RedirectTarget, apply_redirects_in_child,
};

/// Подсчитывает количество открытых файловых дескрипторов текущего процесса.
///
/// Читает каталог `/proc/self/fd`; используется в диагностике и тестах
/// на отсутствие утечек `fd`.
pub fn count_open_fds() -> Result<usize, RuntimeError> {
    let entries = fs::read_dir("/proc/self/fd").map_err(|err| {
        RuntimeError::new(
            RuntimeErrorKind::FdError,
            format!("не удалось прочитать /proc/self/fd: {err}"),
        )
    })?;
    let mut count = 0usize;
    for entry in entries {
        if entry.is_ok() {
            count += 1;
        }
    }
    Ok(count)
}

/// Включает или выключает флаг `O_NONBLOCK` на произвольном дескрипторе.
pub fn set_nonblocking(fd: i32, enabled: bool) -> Result<(), RuntimeError> {
    let current = fcntl_getfl(fd)?;
    let updated = if enabled {
        current | sys::O_NONBLOCK
    } else {
        current & !sys::O_NONBLOCK
    };
    // SAFETY: команда `F_SETFL` принимает один целочисленный аргумент `updated`.
    let rc = unsafe { sys::fcntl(fd, sys::F_SETFL, updated) };
    if rc < 0 {
        return Err(RuntimeError::last_errno(
            RuntimeErrorKind::FdError,
            "ошибка fcntl(F_SETFL)",
        ));
    }
    Ok(())
}

fn fcntl_getfl(fd: i32) -> Result<i32, RuntimeError> {
    // SAFETY: команда `F_GETFL` не требует дополнительных аргументов.
    let flags = unsafe { sys::fcntl(fd, sys::F_GETFL) };
    if flags < 0 {
        return Err(RuntimeError::last_errno(
            RuntimeErrorKind::FdError,
            "ошибка fcntl(F_GETFL)",
        ));
    }
    Ok(flags)
}
