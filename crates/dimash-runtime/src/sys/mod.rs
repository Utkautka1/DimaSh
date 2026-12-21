//! Минимальный изолированный слой прямых `extern "C"` привязок к системному `libc`.
//!
//! Этот модуль — единственное место во всём workspace, где объявлены системные
//! вызовы POSIX/Linux (`pipe2`, `dup`, `dup2`, `fork`, `execve`, `waitpid`,
//! `setpgid`, `tcsetpgrp`, `sigaction`, `termios`, `ioctl`). Все остальные
//! модули `dimash-runtime` работают через безопасные обёртки с `// SAFETY:`.

mod consts;
mod types;

use core::ffi::{c_char, c_int, c_uint, c_ulong, c_void};

pub use consts::*;
pub use types::*;

/// Сигнатура C-обработчика сигнала.
pub type SignalHandler = extern "C" fn(c_int);

unsafe extern "C" {
    /// Возвращает указатель на thread-local переменную `errno`.
    pub fn __errno_location() -> *mut c_int;
    /// Создаёт пару файловых дескрипторов с флагами (`O_CLOEXEC`).
    pub fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
    /// Дублирует файловый дескриптор.
    pub fn dup(oldfd: c_int) -> c_int;
    /// Дублирует файловый дескриптор в конкретный номер `newfd`.
    pub fn dup2(oldfd: c_int, newfd: c_int) -> c_int;
    /// Открывает файл с заданными флагами и правами.
    pub fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    /// Закрывает файловый дескриптор.
    pub fn close(fd: c_int) -> c_int;
    /// Читает байты из файлового дескриптора.
    pub fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    /// Записывает байты в файловый дескриптор.
    pub fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
    /// Управляет флагами файлового дескриптора.
    pub fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    /// Создаёт дочерний процесс.
    pub fn fork() -> c_int;
    /// Заменяет образ текущего процесса новым исполняемым файлом.
    pub fn execve(
        path: *const c_char,
        argv: *const *const c_char,
        envp: *const *const c_char,
    ) -> c_int;
    /// Немедленно завершает процесс без запуска atexit-обработчиков.
    pub fn _exit(status: c_int) -> !;
    /// Ожидает изменения состояния дочернего процесса или группы.
    pub fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    /// Изменяет рабочий каталог процесса (async-signal-safe).
    pub fn chdir(path: *const c_char) -> c_int;
    /// Возвращает PID текущего процесса.
    pub fn getpid() -> c_int;
    /// Возвращает идентификатор группы процессов текущего процесса.
    pub fn getpgrp() -> c_int;
    /// Устанавливает идентификатор группы процессов (`pgid`).
    pub fn setpgid(pid: c_int, pgid: c_int) -> c_int;
    /// Проверяет, относится ли дескриптор к терминалу.
    pub fn isatty(fd: c_int) -> c_int;
    /// Передаёт foreground-группу управляющего терминала.
    pub fn tcsetpgrp(fd: c_int, pgrp: c_int) -> c_int;
    /// Возвращает текущую foreground-группу терминала.
    pub fn tcgetpgrp(fd: c_int) -> c_int;
    /// Читает настройки терминала `termios`.
    pub fn tcgetattr(fd: c_int, termios_p: *mut Termios) -> c_int;
    /// Записывает настройки терминала `termios`.
    pub fn tcsetattr(fd: c_int, optional_actions: c_int, termios_p: *const Termios) -> c_int;
    /// Выполняет управляющий `ioctl`-запрос к дескриптору.
    pub fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    /// Устанавливает обработчик сигнала через `sigaction`.
    pub fn sigaction(signum: c_int, act: *const SigAction, oldact: *mut SigAction) -> c_int;
    /// Отправляет сигнал процессу или группе (`-pgid`).
    pub fn kill(pid: c_int, sig: c_int) -> c_int;
    /// Проверяет права доступа к файлу (`R_OK`, `W_OK`, `X_OK`, `F_OK`).
    pub fn access(path: *const c_char, mode: c_int) -> c_int;
    /// Возвращает `umask` — оставлено только для явного режима при необходимости.
    pub fn getuid() -> c_uint;
}

/// Возвращает значение `errno` текущего потока.
pub fn last_errno() -> c_int {
    // SAFETY: `__errno_location` на Linux/glibc всегда возвращает валидный
    // ненулевой указатель на thread-local `c_int` текущего потока.
    unsafe { *__errno_location() }
}

/// Сбрасывает значение `errno` текущего потока в `0`.
pub fn clear_errno() {
    // SAFETY: `__errno_location` всегда возвращает валидный указатель на
    // thread-local `c_int` текущего потока.
    unsafe {
        *__errno_location() = 0;
    }
}

/// Возвращает строковое описание сигнала для сообщений об ошибках.
pub const fn signal_name(sig: c_int) -> &'static str {
    match sig {
        SIGINT => "SIGINT",
        SIGQUIT => "SIGQUIT",
        SIGPIPE => "SIGPIPE",
        SIGKILL => "SIGKILL",
        SIGSTOP => "SIGSTOP",
        SIGTSTP => "SIGTSTP",
        SIGCONT => "SIGCONT",
        SIGCHLD => "SIGCHLD",
        SIGTTIN => "SIGTTIN",
        SIGTTOU => "SIGTTOU",
        SIGWINCH => "SIGWINCH",
        SIGTERM => "SIGTERM",
        _ => "SIGUNKNOWN",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_wait_status_variants() {
        assert!(wifexited(0));
        assert_eq!(wexitstatus(0), 0);
        assert!(wifexited(42 << 8));
        assert_eq!(wexitstatus(42 << 8), 42);
        assert!(wifsignaled(SIGKILL));
        assert_eq!(wtermsig(SIGKILL), SIGKILL);
        assert!(wifstopped((SIGTSTP << 8) | 0x7f));
        assert_eq!(wstopsig((SIGTSTP << 8) | 0x7f), SIGTSTP);
        assert!(wifcontinued(0xffff));
    }

    #[test]
    fn struct_sizes_match_linux_glibc() {
        assert_eq!(core::mem::size_of::<SigSet>(), 128);
        assert_eq!(core::mem::size_of::<SigAction>(), 152);
        assert_eq!(core::mem::size_of::<Termios>(), 60);
        assert_eq!(core::mem::size_of::<Winsize>(), 8);
    }
}
