//! Изолированный слой `extern "C"` привязок для `termios`, `winsize` и чтения.
//!
//! Это единственный модуль в `dimash-line`, содержащий `unsafe`-код. Все
//! остальные компоненты редактора работают через безопасный трейт
//! [`TerminalBackend`], благодаря чему восстановление raw-режима и разбор
//! ввода полностью покрываются unit-тестами без реального PTY.

use core::ffi::{c_int, c_ulong, c_void};

use crate::error::{LineError, LineResult};

/// Дескриптор стандартного ввода (`stdin`).
pub const STDIN_FD: c_int = 0;
/// Дескриптор стандартного вывода (`stdout`).
pub const STDOUT_FD: c_int = 1;
/// Немедленное применение настроек `termios`.
pub const TCSANOW: c_int = 0;
/// `ioctl`-запрос размера окна терминала на Linux.
pub const TIOCGWINSZ: c_ulong = 0x5413;
/// Код `errno`: системный вызов прерван сигналом.
pub const EINTR: c_int = 4;

/// Маска `c_iflag`: отключаем прерывание `BRKINT`, преобразование `CR->NL`,
/// проверку чётности `INPCK`, обрезку 8-го бита `ISTRIP` и software flow `IXON`.
const RAW_IFLAG_CLEAR: u32 = 0x0002 | 0x0100 | 0x0010 | 0x0020 | 0x0400;
/// Маска `c_oflag`: отключаем постобработку вывода (`OPOST`).
const RAW_OFLAG_CLEAR: u32 = 0x0001;
/// Маска `c_cflag`: устанавливаем 8-битный символ (`CS8`).
const RAW_CFLAG_SET: u32 = 0x0030;
/// Маска `c_lflag`: отключаем `ECHO`, `ICANON`, `IEXTEN`, `ISIG`.
const RAW_LFLAG_CLEAR: u32 = 0x0008 | 0x0002 | 0x8000 | 0x0001;
/// Индекс `VMIN` в `c_cc` (Linux glibc).
const VMIN_INDEX: usize = 6;
/// Индекс `VTIME` в `c_cc` (Linux glibc).
const VTIME_INDEX: usize = 5;

/// Сохранённое состояние терминала `struct termios` (Linux glibc, 60 байт).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Termios {
    /// Флаги режимов ввода.
    pub c_iflag: u32,
    /// Флаги режимов вывода.
    pub c_oflag: u32,
    /// Управляющие флаги линии.
    pub c_cflag: u32,
    /// Локальные флаги (эхо, канонический режим, сигналы).
    pub c_lflag: u32,
    /// Дисциплина линии.
    pub c_line: u8,
    /// Специальные управляющие символы.
    pub c_cc: [u8; 32],
    /// Скорость ввода.
    pub c_ispeed: u32,
    /// Скорость вывода.
    pub c_ospeed: u32,
}

impl Termios {
    /// Преобразует копию настроек терминала в raw-режим с посимвольным чтением.
    pub fn into_raw(mut self) -> Self {
        self.c_iflag &= !RAW_IFLAG_CLEAR;
        self.c_oflag &= !RAW_OFLAG_CLEAR;
        self.c_cflag |= RAW_CFLAG_SET;
        self.c_lflag &= !RAW_LFLAG_CLEAR;
        self.c_cc[VMIN_INDEX] = 1;
        self.c_cc[VTIME_INDEX] = 0;
        self
    }
}

/// Размер окна терминала `struct winsize` (8 байт).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Winsize {
    /// Количество строк символов.
    pub ws_row: u16,
    /// Количество столбцов символов.
    pub ws_col: u16,
    /// Ширина в пикселях.
    pub ws_xpixel: u16,
    /// Высота в пикселях.
    pub ws_ypixel: u16,
}

unsafe extern "C" {
    fn __errno_location() -> *mut c_int;
    fn tcgetattr(fd: c_int, termios_p: *mut Termios) -> c_int;
    fn tcsetattr(fd: c_int, optional_actions: c_int, termios_p: *const Termios) -> c_int;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn isatty(fd: c_int) -> c_int;
}

/// Возвращает значение `errno` текущего потока.
pub fn last_errno() -> c_int {
    // SAFETY: `__errno_location` на Linux/glibc всегда возвращает валидный
    // ненулевой указатель на thread-local переменную `errno`.
    unsafe { *__errno_location() }
}

/// Абстракция операций терминала для безопасного тестирования `RawModeGuard`.
pub trait TerminalBackend {
    /// Проверяет, относится ли дескриптор к интерактивному терминалу.
    fn is_tty(&self) -> bool;
    /// Читает текущие настройки `termios`.
    fn get_termios(&self) -> LineResult<Termios>;
    /// Немедленно применяет указанные настройки `termios`.
    fn set_termios(&mut self, termios: &Termios) -> LineResult<()>;
    /// Запрашивает текущий размер окна терминала (`rows`, `cols`).
    fn window_size(&self) -> LineResult<Winsize>;
    /// Читает байты в `buf` с автоматическим повтором при `EINTR`.
    fn read_bytes(&mut self, buf: &mut [u8]) -> LineResult<usize>;
}

/// Боевая реализация [`TerminalBackend`] поверх POSIX-вызовов для заданного `fd`.
#[derive(Debug, Clone, Copy)]
pub struct UnixTerminalBackend {
    input_fd: c_int,
    output_fd: c_int,
}

impl Default for UnixTerminalBackend {
    fn default() -> Self {
        Self::stdio()
    }
}

impl UnixTerminalBackend {
    /// Создаёт backend для стандартных потоков `stdin` (0) и `stdout` (1).
    pub const fn stdio() -> Self {
        Self {
            input_fd: STDIN_FD,
            output_fd: STDOUT_FD,
        }
    }

    /// Создаёт backend для явно указанных файловых дескрипторов.
    pub const fn new(input_fd: c_int, output_fd: c_int) -> Self {
        Self {
            input_fd,
            output_fd,
        }
    }
}

impl TerminalBackend for UnixTerminalBackend {
    fn is_tty(&self) -> bool {
        // SAFETY: `isatty` безопасен для любого целого значения `fd`.
        unsafe { isatty(self.input_fd) == 1 }
    }

    fn get_termios(&self) -> LineResult<Termios> {
        let mut termios = Termios::default();
        // SAFETY: `termios` — валидный выровненный объект на стеке размером `Termios`.
        let rc = unsafe { tcgetattr(self.input_fd, &mut termios) };
        if rc != 0 {
            return Err(LineError::termios(
                "tcgetattr завершился с ошибкой",
                last_errno(),
            ));
        }
        Ok(termios)
    }

    fn set_termios(&mut self, termios: &Termios) -> LineResult<()> {
        // SAFETY: указатель `termios` ссылается на инициализированную структуру
        // `Termios` и не сохраняется ядром после возврата `tcsetattr`.
        let rc = unsafe { tcsetattr(self.input_fd, TCSANOW, termios) };
        if rc != 0 {
            return Err(LineError::termios(
                "tcsetattr завершился с ошибкой",
                last_errno(),
            ));
        }
        Ok(())
    }

    fn window_size(&self) -> LineResult<Winsize> {
        let mut ws = Winsize::default();
        // SAFETY: `TIOCGWINSZ` записывает ровно `struct winsize` в переданный буфер.
        let rc = unsafe { ioctl(self.output_fd, TIOCGWINSZ, &mut ws) };
        if rc != 0 {
            return Err(LineError::winsize(
                "ioctl(TIOCGWINSZ) завершился с ошибкой",
                last_errno(),
            ));
        }
        Ok(ws)
    }

    fn read_bytes(&mut self, buf: &mut [u8]) -> LineResult<usize> {
        loop {
            // SAFETY: `buf.as_mut_ptr()` валиден на запись в пределах `buf.len()` байт.
            let n = unsafe { read(self.input_fd, buf.as_mut_ptr().cast::<c_void>(), buf.len()) };
            if n >= 0 {
                return usize::try_from(n).map_err(|_| {
                    LineError::read_failed("некорректное число прочитанных байт", last_errno())
                });
            }
            let err = last_errno();
            if err == EINTR {
                continue;
            }
            return Err(LineError::read_failed("read завершился с ошибкой", err));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_sizes_match_linux_glibc() {
        assert_eq!(core::mem::size_of::<Termios>(), 60);
        assert_eq!(core::mem::size_of::<Winsize>(), 8);
    }

    #[test]
    fn into_raw_clears_echo_icanon_and_sets_vmin() {
        let orig = Termios {
            c_iflag: u32::MAX,
            c_oflag: u32::MAX,
            c_cflag: 0,
            c_lflag: u32::MAX,
            ..Termios::default()
        };
        let raw = orig.into_raw();
        assert_eq!(raw.c_lflag & RAW_LFLAG_CLEAR, 0);
        assert_eq!(raw.c_oflag & RAW_OFLAG_CLEAR, 0);
        assert_eq!(raw.c_iflag & RAW_IFLAG_CLEAR, 0);
        assert_eq!(raw.c_cflag & RAW_CFLAG_SET, RAW_CFLAG_SET);
        assert_eq!(raw.c_cc[VMIN_INDEX], 1);
        assert_eq!(raw.c_cc[VTIME_INDEX], 0);
    }
}
