//! Безопасная RAII-обёртка над файловым дескриптором ОС (`OwnedFd`).
//!
//! Гарантирует закрытие дескриптора при выходе из области видимости,
//! проставляет `O_CLOEXEC`/`FD_CLOEXEC` по умолчанию для защиты от утечек
//! дескрипторов в дочерние процессы и корректно обрабатывает `EINTR`/`EPIPE`.

use std::ffi::CString;

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::sys;

/// Владеющий файловый дескриптор, автоматически закрываемый в `Drop`.
#[derive(Debug)]
pub struct OwnedFd(i32);

impl OwnedFd {
    /// Оборачивает «сырой» дескриптор, отвергая отрицательные значения.
    ///
    /// Переданный `fd` должен быть валидным открытым дескриптором,
    /// владение которым переходит к созданному [`OwnedFd`].
    pub fn from_raw(fd: i32) -> Result<Self, RuntimeError> {
        if fd < 0 {
            return Err(RuntimeError::new(
                RuntimeErrorKind::FdError,
                format!("некорректный файловый дескриптор: {fd}"),
            ));
        }
        Ok(Self(fd))
    }

    /// Возвращает числовое значение дескриптора без передачи владения.
    pub fn as_raw(&self) -> i32 {
        self.0
    }

    /// Освобождает владение и возвращает «сырой» дескриптор без закрытия.
    pub fn into_raw(self) -> i32 {
        let fd = self.0;
        core::mem::forget(self);
        fd
    }

    /// Дублирует дескриптор с обязательным флагом `FD_CLOEXEC`.
    pub fn try_clone(&self) -> Result<Self, RuntimeError> {
        dup_cloexec_raw(self.0)
    }

    /// Включает или снимает флаг `FD_CLOEXEC` на дескрипторе.
    pub fn set_cloexec(&self, enabled: bool) -> Result<(), RuntimeError> {
        let current = fcntl_getfd(self.0)?;
        let updated = if enabled {
            current | sys::FD_CLOEXEC
        } else {
            current & !sys::FD_CLOEXEC
        };
        fcntl_setfd(self.0, updated)
    }

    /// Проверяет, установлен ли флаг `FD_CLOEXEC` на дескрипторе.
    pub fn is_cloexec(&self) -> Result<bool, RuntimeError> {
        Ok((fcntl_getfd(self.0)? & sys::FD_CLOEXEC) != 0)
    }

    /// Дублирует этот дескриптор в номер `target` с повтором при `EINTR`.
    pub fn dup_to(&self, target: i32) -> Result<(), RuntimeError> {
        dup_to_raw(self.0, target)
    }

    /// Читает доступные байты в `buf`, автоматически повторяя вызов при `EINTR`.
    pub fn read_eintr(&self, buf: &mut [u8]) -> Result<usize, RuntimeError> {
        loop {
            // SAFETY: `buf` — валидный изменяемый срез длиной `buf.len()`,
            // а `self.0` является открытым дескриптором, принадлежащим `self`.
            let n = unsafe { sys::read(self.0, buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                return Ok(n as usize);
            }
            let errno = sys::last_errno();
            if errno == sys::EINTR {
                continue;
            }
            return Err(RuntimeError::from_errno(
                RuntimeErrorKind::FdError,
                "ошибка чтения из fd",
                errno,
            ));
        }
    }

    /// Записывает весь буфер `data`, возвращая `Ok(false)` при `EPIPE`.
    ///
    /// При `EINTR` запись продолжается с оставшегося хвоста буфера.
    pub fn write_all_epipe(&self, data: &[u8]) -> Result<bool, RuntimeError> {
        let mut written = 0usize;
        while written < data.len() {
            let chunk = &data[written..];
            match write_once(self.0, chunk)? {
                WriteStep::Written(0) => {
                    return Err(RuntimeError::new(
                        RuntimeErrorKind::FdError,
                        "неожиданная запись 0 байт в fd",
                    ));
                }
                WriteStep::Written(n) => written += n,
                WriteStep::BrokenPipe => return Ok(false),
            }
        }
        Ok(true)
    }

    /// Создаёт пару pipe-дескрипторов с атомарным флагом `O_CLOEXEC`.
    pub fn pipe_cloexec() -> Result<(OwnedFd, OwnedFd), RuntimeError> {
        let mut fds = [-1i32; 2];
        // SAFETY: `fds` указывает на валидный массив из двух `c_int`,
        // который `pipe2` полностью инициализирует при успешном возврате `0`.
        let rc = unsafe { sys::pipe2(fds.as_mut_ptr(), sys::O_CLOEXEC) };
        if rc < 0 {
            return Err(RuntimeError::last_errno(
                RuntimeErrorKind::FdError,
                "ошибка pipe2(O_CLOEXEC)",
            ));
        }
        let read_end = OwnedFd::from_raw(fds[0])?;
        let write_end = OwnedFd::from_raw(fds[1])?;
        Ok((read_end, write_end))
    }

    /// Открывает файл с принудительным флагом `O_CLOEXEC`.
    pub fn open_cloexec(path: &str, flags: i32, mode: u32) -> Result<OwnedFd, RuntimeError> {
        let c_path = CString::new(path).map_err(|_| {
            RuntimeError::new(
                RuntimeErrorKind::FdError,
                format!("путь содержит нулевой байт: {path}"),
            )
        })?;
        open_cstr_cloexec(&c_path, flags, mode)
    }
}

impl Drop for OwnedFd {
    fn drop(&mut self) {
        if self.0 >= 0 {
            // SAFETY: `self.0` принадлежит исключительно этому `OwnedFd`.
            // На Linux `close` освобождает дескриптор даже при возврате `EINTR`,
            // поэтому повторный вызов опасен (может закрыть переиспользованный fd).
            let _ = unsafe { sys::close(self.0) };
        }
    }
}

/// Результат одной попытки записи в дескриптор.
enum WriteStep {
    Written(usize),
    BrokenPipe,
}

fn write_once(fd: i32, chunk: &[u8]) -> Result<WriteStep, RuntimeError> {
    loop {
        // SAFETY: `chunk` — валидный срез для чтения длиной `chunk.len()`.
        let n = unsafe { sys::write(fd, chunk.as_ptr().cast(), chunk.len()) };
        if n >= 0 {
            return Ok(WriteStep::Written(n as usize));
        }
        let errno = sys::last_errno();
        if errno == sys::EINTR {
            continue;
        }
        if errno == sys::EPIPE {
            return Ok(WriteStep::BrokenPipe);
        }
        return Err(RuntimeError::from_errno(
            RuntimeErrorKind::FdError,
            "ошибка записи в fd",
            errno,
        ));
    }
}

fn open_cstr_cloexec(c_path: &CString, flags: i32, mode: u32) -> Result<OwnedFd, RuntimeError> {
    let cloexec_flags = flags | sys::O_CLOEXEC;
    loop {
        // SAFETY: `c_path` — корректная нуль-терминированная C-строка;
        // `mode` передаётся как третий аргумент согласно POSIX для `O_CREAT`.
        let fd = unsafe { sys::open(c_path.as_ptr(), cloexec_flags, mode) };
        if fd >= 0 {
            return OwnedFd::from_raw(fd);
        }
        let errno = sys::last_errno();
        if errno == sys::EINTR {
            continue;
        }
        return Err(RuntimeError::from_errno(
            RuntimeErrorKind::FdError,
            "ошибка открытия файла",
            errno,
        ));
    }
}

/// Дублирует `fd` и сразу выставляет `FD_CLOEXEC`.
pub(crate) fn dup_cloexec_raw(fd: i32) -> Result<OwnedFd, RuntimeError> {
    // SAFETY: `dup` безопасен для любого числа; при ошибке вернёт `-1`.
    let raw = unsafe { sys::dup(fd) };
    if raw < 0 {
        return Err(RuntimeError::last_errno(
            RuntimeErrorKind::FdError,
            "ошибка dup",
        ));
    }
    let cloned = OwnedFd::from_raw(raw)?;
    cloned.set_cloexec(true)?;
    Ok(cloned)
}

/// Дублирует `old_fd` в `target` с повтором вызова при `EINTR`.
pub(crate) fn dup_to_raw(old_fd: i32, target: i32) -> Result<(), RuntimeError> {
    if target < 0 {
        return Err(RuntimeError::new(
            RuntimeErrorKind::FdError,
            format!("некорректный целевой fd: {target}"),
        ));
    }
    loop {
        // SAFETY: `dup2` атомарно заменяет `target` копией `old_fd` либо
        // возвращает `-1` с кодом ошибки в `errno`.
        let rc = unsafe { sys::dup2(old_fd, target) };
        if rc >= 0 {
            return Ok(());
        }
        let errno = sys::last_errno();
        if errno == sys::EINTR {
            continue;
        }
        return Err(RuntimeError::from_errno(
            RuntimeErrorKind::FdError,
            "ошибка dup2",
            errno,
        ));
    }
}

fn fcntl_getfd(fd: i32) -> Result<i32, RuntimeError> {
    // SAFETY: команда `F_GETFD` не требует дополнительных аргументов.
    let flags = unsafe { sys::fcntl(fd, sys::F_GETFD) };
    if flags < 0 {
        return Err(RuntimeError::last_errno(
            RuntimeErrorKind::FdError,
            "ошибка fcntl(F_GETFD)",
        ));
    }
    Ok(flags)
}

fn fcntl_setfd(fd: i32, flags: i32) -> Result<(), RuntimeError> {
    // SAFETY: команда `F_SETFD` принимает один целочисленный аргумент `flags`.
    let rc = unsafe { sys::fcntl(fd, sys::F_SETFD, flags) };
    if rc < 0 {
        return Err(RuntimeError::last_errno(
            RuntimeErrorKind::FdError,
            "ошибка fcntl(F_SETFD)",
        ));
    }
    Ok(())
}
