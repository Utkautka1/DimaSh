//! RAII-охранник владения управляющим терминалом (`tcsetpgrp` / `termios`).
//!
//! Передаёт foreground-группу терминала целевому заданию на время его работы
//! и гарантированно возвращает терминал и сохранённые настройки `termios`
//! оболочке при выходе из области видимости (даже при ошибке).

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::sys;

/// RAII-охранник foreground-группы и настроек `termios` управляющего терминала.
#[derive(Debug)]
pub struct TtyGuard {
    /// Файловый дескриптор управляющего терминала.
    tty_fd: i32,
    /// Идентификатор группы процессов самой оболочки для возврата.
    shell_pgid: i32,
    /// Сохранённое состояние `termios`, если оно было снято через [`Self::save_termios`].
    saved_termios: Option<sys::Termios>,
    /// Признак активного владения (false для не-TTY дескрипторов или после `restore`).
    active: bool,
    /// Были ли изменены флаги `termios` (чтобы не звать лишний `tcsetattr` в `restore`).
    termios_modified: bool,
}

impl TtyGuard {
    /// Передаёт управляющий терминал `tty_fd` группе `target_pgid`.
    ///
    /// Если `tty_fd` не относится к терминалу (например, pipe или `/dev/null`),
    /// возвращает неактивный no-op охранник без ошибки — это позволяет одинаково
    /// запускать команды в интерактивном режиме и в неинтерактивных тестах.
    pub fn acquire(tty_fd: i32, shell_pgid: i32, target_pgid: i32) -> Result<Self, RuntimeError> {
        if tty_fd < 0 || !is_terminal(tty_fd) {
            return Ok(Self::inactive(tty_fd, shell_pgid));
        }
        if !set_foreground_pgid(tty_fd, target_pgid)? {
            return Ok(Self::inactive(tty_fd, shell_pgid));
        }
        Ok(Self {
            tty_fd,
            shell_pgid,
            saved_termios: None,
            active: true,
            termios_modified: false,
        })
    }

    /// Возвращает `true`, если охранник реально владеет терминалом и восстановит его.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Сохраняет текущие настройки `termios` терминала для последующего восстановления.
    pub fn save_termios(&mut self) -> Result<(), RuntimeError> {
        if !self.active {
            return Ok(());
        }
        let mut termios = sys::Termios::default();
        // SAFETY: `termios` — полностью инициализированная `#[repr(C)]` структура.
        let rc = unsafe { sys::tcgetattr(self.tty_fd, &mut termios) };
        if rc == -1 {
            return Err(RuntimeError::last_errno(
                RuntimeErrorKind::JobControl,
                &format!("ошибка tcgetattr для fd={}", self.tty_fd),
            ));
        }
        self.saved_termios = Some(termios);
        Ok(())
    }

    /// Включает cooked mode для команды, пока REPL использует raw mode.
    ///
    /// Переиспользует сохранённый `saved_termios` и пропускает `tcsetattr`,
    /// если `ICANON | ECHO | ISIG` уже включены (экономит 2 сисколла и избегает
    /// `EIO` в фоновых/тестовых TTY).
    pub fn enable_job_control(&mut self) -> Result<(), RuntimeError> {
        if !self.active {
            return Ok(());
        }
        let needed = sys::ICANON | sys::ECHO | sys::ISIG;
        let mut termios = match self.saved_termios {
            Some(saved) => saved,
            None => read_termios(self.tty_fd)?,
        };
        if (termios.c_lflag & needed) == needed {
            return Ok(());
        }
        termios.c_lflag |= needed;
        // SAFETY: передаём tcsetattr снимок, заполненный tcgetattr выше.
        if unsafe { sys::tcsetattr(self.tty_fd, sys::TCSANOW, &termios) } == -1 {
            return Err(RuntimeError::last_errno(
                RuntimeErrorKind::JobControl,
                "ошибка включения job-control mode",
            ));
        }
        self.termios_modified = true;
        Ok(())
    }

    /// Идемпотентно возвращает терминал группе оболочки и восстанавливает `termios`.
    pub fn restore(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        // SAFETY: возвращаем foreground-группу оболочки; ошибки игнорируются,
        // так как восстановление выполняется и из `Drop`.
        let _ = unsafe { sys::tcsetpgrp(self.tty_fd, self.shell_pgid) };
        if self.termios_modified
            && let Some(ref termios) = self.saved_termios
        {
            // SAFETY: `termios` содержит снимок, полученный от `tcgetattr`.
            let _ = unsafe { sys::tcsetattr(self.tty_fd, sys::TCSANOW, termios) };
        }
    }

    /// Создаёт неактивный охранник-заглушку для не-TTY дескрипторов.
    fn inactive(tty_fd: i32, shell_pgid: i32) -> Self {
        Self {
            tty_fd,
            shell_pgid,
            saved_termios: None,
            active: false,
            termios_modified: false,
        }
    }
}

fn read_termios(tty_fd: i32) -> Result<sys::Termios, RuntimeError> {
    let mut termios = sys::Termios::default();
    // SAFETY: termios — writable C-compatible buffer для tcgetattr.
    if unsafe { sys::tcgetattr(tty_fd, &mut termios) } == -1 {
        return Err(RuntimeError::last_errno(
            RuntimeErrorKind::JobControl,
            "ошибка чтения termios",
        ));
    }
    Ok(termios)
}

impl Drop for TtyGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Проверяет, связан ли дескриптор с терминальным устройством.
fn is_terminal(fd: i32) -> bool {
    // SAFETY: `isatty` принимает скалярный дескриптор и безопасно возвращает 0/1.
    unsafe { sys::isatty(fd) == 1 }
}

/// Назначает foreground-группу процессов для управляющего терминала.
///
/// Возвращает `Ok(false)`, если дескриптор не является управляющим TTY (`ENOTTY`),
/// чтобы неинтерактивные и вложенные PTY-сессии работали без ложных сбоев.
fn set_foreground_pgid(tty_fd: i32, pgid: i32) -> Result<bool, RuntimeError> {
    // SAFETY: `tcsetpgrp` принимает скалярные `fd` и `pgid` без указателей.
    let rc = unsafe { sys::tcsetpgrp(tty_fd, pgid) };
    if rc == -1 {
        let errno = sys::last_errno();
        if errno == sys::ENOTTY {
            return Ok(false);
        }
        return Err(RuntimeError::from_errno(
            RuntimeErrorKind::JobControl,
            &format!("ошибка tcsetpgrp(fd={tty_fd}, pgid={pgid})"),
            errno,
        ));
    }
    Ok(true)
}
