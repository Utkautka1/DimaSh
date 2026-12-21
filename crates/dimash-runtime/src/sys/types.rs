//! C-совместимые структуры и макросы декодирования статуса `waitpid`.
//!
//! Размеры и смещения соответствуют glibc Linux x86_64 (`sigaction` = 152 Б,
//! `sigset_t` = 128 Б, `termios` = 60 Б, `winsize` = 8 Б).

use core::ffi::c_int;

/// Маска сигналов POSIX (`sigset_t`, 128 байт на Linux glibc).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SigSet {
    /// Сырые слова битовой маски сигналов.
    pub val: [u64; 16],
}

impl Default for SigSet {
    fn default() -> Self {
        Self::empty()
    }
}

impl SigSet {
    /// Возвращает пустую маску сигналов.
    pub const fn empty() -> Self {
        Self { val: [0u64; 16] }
    }
}

/// Описание обработчика сигнала `struct sigaction` (Linux glibc x86_64).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SigAction {
    /// Адрес функции-обработчика либо `SIG_DFL` / `SIG_IGN`.
    pub sa_handler: usize,
    /// Маска сигналов, блокируемых на время работы обработчика.
    pub sa_mask: SigSet,
    /// Флаги поведения (`SA_RESTART`, `SA_NOCLDSTOP`).
    pub sa_flags: c_int,
    /// Системный указатель restorer (обнуляется при установке из user-space).
    pub sa_restorer: usize,
}

impl Default for SigAction {
    fn default() -> Self {
        Self::new(0, 0)
    }
}

impl SigAction {
    /// Формирует `SigAction` для указанного обработчика и флагов.
    pub const fn new(handler: usize, flags: c_int) -> Self {
        Self {
            sa_handler: handler,
            sa_mask: SigSet::empty(),
            sa_flags: flags,
            sa_restorer: 0,
        }
    }
}

/// Сохранённое состояние терминала `struct termios` (Linux glibc).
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

/// Размер окна терминала `struct winsize`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Winsize {
    /// Количество строк символов.
    pub ws_row: u16,
    /// Количество столбцов символов.
    pub ws_col: u16,
    /// Ширина в пикселях (если поддерживается терминалом).
    pub ws_xpixel: u16,
    /// Высота в пикселях (если поддерживается терминалом).
    pub ws_ypixel: u16,
}

/// Проверяет, завершился ли процесс штатным вызовом `exit` (`WIFEXITED`).
pub const fn wifexited(status: c_int) -> bool {
    (status & 0x7f) == 0
}

/// Извлекает код завершения `0..=255` для `WIFEXITED` (`WEXITSTATUS`).
pub const fn wexitstatus(status: c_int) -> c_int {
    (status >> 8) & 0xff
}

/// Проверяет, завершился ли процесс по сигналу (`WIFSIGNALED`).
pub const fn wifsignaled(status: c_int) -> bool {
    let sig = status & 0x7f;
    sig != 0 && sig != 0x7f
}

/// Возвращает номер сигнала, убившего процесс (`WTERMSIG`).
pub const fn wtermsig(status: c_int) -> c_int {
    status & 0x7f
}

/// Проверяет, остановлен ли процесс сигналом (`WIFSTOPPED`).
pub const fn wifstopped(status: c_int) -> bool {
    (status & 0xff) == 0x7f
}

/// Возвращает номер сигнала, остановившего процесс (`WSTOPSIG`).
pub const fn wstopsig(status: c_int) -> c_int {
    (status >> 8) & 0xff
}

/// Проверяет, возобновлён ли процесс по `SIGCONT` (`WIFCONTINUED`).
pub const fn wifcontinued(status: c_int) -> bool {
    status == 0xffff
}
