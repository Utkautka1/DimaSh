//! Управление сигналами POSIX и async-signal-safe флаги для `dimash-runtime`.
//!
//! Обработчики сигналов регистрируются через [`sys::sigaction`] и внутри себя
//! выполняют исключительно запись в статические [`AtomicBool`] с порядком
//! `Ordering::Release` — никаких аллокаций, блокировок или форматирования.
//! Для дочерних процессов перед `execve` предусмотрен async-signal-safe метод
//! [`SignalController::restore_child_defaults`].

use core::ffi::c_int;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::sys;

/// Глобальный флаг получения `SIGINT` (Ctrl-C).
static SIGINT_FLAG: AtomicBool = AtomicBool::new(false);
/// Глобальный флаг получения `SIGCHLD` (изменение состояния потомка).
static SIGCHLD_FLAG: AtomicBool = AtomicBool::new(false);
/// Глобальный флаг получения `SIGWINCH` (изменение размера терминала).
static SIGWINCH_FLAG: AtomicBool = AtomicBool::new(false);

/// Сигналы, которые интерактивная оболочка обязана игнорировать.
const SHELL_IGNORED_SIGNALS: [c_int; 5] = [
    sys::SIGTTOU,
    sys::SIGTTIN,
    sys::SIGTSTP,
    sys::SIGQUIT,
    sys::SIGPIPE,
];

/// Сигналы, для которых в дочернем процессе восстанавливается `SIG_DFL`.
const CHILD_DEFAULT_SIGNALS: [c_int; 8] = [
    sys::SIGINT,
    sys::SIGQUIT,
    sys::SIGTSTP,
    sys::SIGTTIN,
    sys::SIGTTOU,
    sys::SIGPIPE,
    sys::SIGCHLD,
    sys::SIGWINCH,
];

/// Async-signal-safe обработчик `SIGINT`: только выставляет атомарный флаг.
extern "C" fn handle_sigint(_sig: c_int) {
    SIGINT_FLAG.store(true, Ordering::Release);
}

/// Async-signal-safe обработчик `SIGCHLD`: только выставляет атомарный флаг.
extern "C" fn handle_sigchld(_sig: c_int) {
    SIGCHLD_FLAG.store(true, Ordering::Release);
}

/// Async-signal-safe обработчик `SIGWINCH`: только выставляет атомарный флаг.
extern "C" fn handle_sigwinch(_sig: c_int) {
    SIGWINCH_FLAG.store(true, Ordering::Release);
}

/// Регистрирует обработчик сигнала через системный вызов `sigaction`.
fn install_action(signum: c_int, handler: usize, flags: c_int) -> Result<(), RuntimeError> {
    let action = sys::SigAction::new(handler, flags);
    // SAFETY: `action` — полностью инициализированная структура `#[repr(C)]`,
    // `oldact` равен null (предыдущий обработчик не запрашивается).
    let rc = unsafe { sys::sigaction(signum, &action, core::ptr::null_mut()) };
    if rc == -1 {
        let name = sys::signal_name(signum);
        return Err(RuntimeError::last_errno(
            RuntimeErrorKind::SignalError,
            &format!("ошибка sigaction({name})"),
        ));
    }
    Ok(())
}

/// Интерфейс доступа к атомарным флагам полученных сигналов.
///
/// Позволяет главному циклу оболочки безопасно считывать и сбрасывать флаги,
/// выставленные из обработчиков сигналов без гонок и блокировок.
pub struct SignalFlags;

impl SignalFlags {
    /// Возвращает и атомарно сбрасывает флаг `SIGINT`.
    pub fn take_sigint() -> bool {
        SIGINT_FLAG.swap(false, Ordering::AcqRel)
    }

    /// Проверяет, установлен ли флаг `SIGINT`, без его сброса.
    pub fn has_sigint() -> bool {
        SIGINT_FLAG.load(Ordering::Acquire)
    }

    /// Принудительно устанавливает флаг `SIGINT`.
    pub fn mark_sigint() {
        SIGINT_FLAG.store(true, Ordering::Release);
    }

    /// Возвращает и атомарно сбрасывает флаг `SIGCHLD`.
    pub fn take_sigchld() -> bool {
        SIGCHLD_FLAG.swap(false, Ordering::AcqRel)
    }

    /// Проверяет, установлен ли флаг `SIGCHLD`, без его сброса.
    pub fn has_sigchld() -> bool {
        SIGCHLD_FLAG.load(Ordering::Acquire)
    }

    /// Принудительно устанавливает флаг `SIGCHLD`.
    pub fn mark_sigchld() {
        SIGCHLD_FLAG.store(true, Ordering::Release);
    }

    /// Возвращает и атомарно сбрасывает флаг `SIGWINCH`.
    pub fn take_sigwinch() -> bool {
        SIGWINCH_FLAG.swap(false, Ordering::AcqRel)
    }

    /// Проверяет, установлен ли флаг `SIGWINCH`, без его сброса.
    pub fn has_sigwinch() -> bool {
        SIGWINCH_FLAG.load(Ordering::Acquire)
    }

    /// Принудительно устанавливает флаг `SIGWINCH`.
    pub fn mark_sigwinch() {
        SIGWINCH_FLAG.store(true, Ordering::Release);
    }

    /// Сбрасывает все флаги сигналов.
    pub fn clear_all() {
        SIGINT_FLAG.store(false, Ordering::Release);
        SIGCHLD_FLAG.store(false, Ordering::Release);
        SIGWINCH_FLAG.store(false, Ordering::Release);
    }
}

/// Контроллер установки, сброса и отправки сигналов оболочки.
#[derive(Debug, Default, Clone, Copy)]
pub struct SignalController;

impl SignalController {
    /// Создаёт новый экземпляр контроллера сигналов.
    pub const fn new() -> Self {
        Self
    }

    /// Настраивает обработчики сигналов интерактивной оболочки.
    ///
    /// Игнорирует сигналы управления терминалом (`SIGTTOU`, `SIGTTIN`, `SIGTSTP`,
    /// `SIGQUIT`, `SIGPIPE`). Для `SIGCHLD` и `SIGWINCH` задаётся `SA_RESTART`,
    /// а для `SIGINT` флаги обнулены, чтобы блокирующие вызовы могли прерываться.
    pub fn install_shell_handlers(&self) -> Result<(), RuntimeError> {
        for sig in SHELL_IGNORED_SIGNALS {
            install_action(sig, sys::SIG_IGN, 0)?;
        }
        install_action(sys::SIGINT, handle_sigint as *const () as usize, 0)?;
        install_action(
            sys::SIGCHLD,
            handle_sigchld as *const () as usize,
            sys::SA_RESTART,
        )?;
        install_action(
            sys::SIGWINCH,
            handle_sigwinch as *const () as usize,
            sys::SA_RESTART,
        )?;
        Ok(())
    }

    /// Восстанавливает поведение сигналов по умолчанию (`SIG_DFL`) для потомка.
    ///
    /// Вызывается в дочернем процессе между `fork` и `execve`. Не выполняет
    /// аллокаций, форматирования и других не async-signal-safe операций.
    pub fn restore_child_defaults() {
        let action = sys::SigAction::new(sys::SIG_DFL, 0);
        for sig in CHILD_DEFAULT_SIGNALS {
            // SAFETY: `action` — валидная инициализированная структура `#[repr(C)]`,
            // вызов `sigaction` async-signal-safe и безопасен после `fork`.
            let _ = unsafe { sys::sigaction(sig, &action, core::ptr::null_mut()) };
        }
    }

    /// Запрашивает текущий размер окна терминала через `ioctl(TIOCGWINSZ)`.
    pub fn query_winsize(fd: i32) -> Result<sys::Winsize, RuntimeError> {
        let mut ws = sys::Winsize::default();
        // SAFETY: `ws` — валидная структура `Winsize` (8 байт) в стеке; ядро
        // записывает результат `TIOCGWINSZ` строго в пределах её размера.
        let rc = unsafe { sys::ioctl(fd, sys::TIOCGWINSZ, &mut ws as *mut sys::Winsize) };
        if rc == -1 {
            return Err(RuntimeError::last_errno(
                RuntimeErrorKind::SignalError,
                &format!("ошибка ioctl(TIOCGWINSZ) для fd={fd}"),
            ));
        }
        Ok(ws)
    }

    /// Отправляет сигнал `sig` процессу с идентификатором `pid`.
    pub fn send_signal(pid: i32, sig: i32) -> Result<(), RuntimeError> {
        // SAFETY: `kill` принимает скалярные целые аргументы и не разыменовывает указателей.
        let rc = unsafe { sys::kill(pid, sig) };
        if rc == -1 {
            let name = sys::signal_name(sig);
            return Err(RuntimeError::last_errno(
                RuntimeErrorKind::SignalError,
                &format!("ошибка kill({pid}, {name})"),
            ));
        }
        Ok(())
    }

    /// Отправляет сигнал `sig` всей группе процессов `pgid` (`kill(-pgid, sig)`).
    ///
    /// Отклоняет `pgid <= 0`, чтобы исключить случайную рассылку сигнала
    /// собственной группе или всем процессам пользователя.
    pub fn send_group_signal(pgid: i32, sig: i32) -> Result<(), RuntimeError> {
        if pgid <= 0 {
            return Err(RuntimeError::new(
                RuntimeErrorKind::SignalError,
                format!("некорректный pgid для отправки сигнала группе: {pgid}"),
            ));
        }
        Self::send_signal(-pgid, sig)
    }
}

#[cfg(test)]
mod tests;
