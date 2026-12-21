//! Константы POSIX/Linux для системных вызовов `dimash-runtime`.
//!
//! Значения сверены с системными заголовками glibc Linux (x86_64), чтобы
//! обходиться без внешней зависимости от crate `libc`.

use core::ffi::{c_int, c_ulong};

/// Дескриптор стандартного ввода (`stdin`).
pub const STDIN_FD: c_int = 0;
/// Дескриптор стандартного вывода (`stdout`).
pub const STDOUT_FD: c_int = 1;
/// Дескриптор стандартного потока ошибок (`stderr`).
pub const STDERR_FD: c_int = 2;

/// Открытие файла только для чтения.
pub const O_RDONLY: c_int = 0x0;
/// Открытие файла только для записи.
pub const O_WRONLY: c_int = 0x1;
/// Открытие файла для чтения и записи.
pub const O_RDWR: c_int = 0x2;
/// Создание файла, если он не существует.
pub const O_CREAT: c_int = 0x40;
/// Усечение файла до нулевой длины.
pub const O_TRUNC: c_int = 0x200;
/// Дозапись в конец файла.
pub const O_APPEND: c_int = 0x400;
/// Закрытие дескриптора при `execve` (защита от утечек fd).
pub const O_CLOEXEC: c_int = 0x80000;
/// Неблокирующий режим ввода-вывода.
pub const O_NONBLOCK: c_int = 0x800;

/// Команда `fcntl`: получить флаги дескриптора (`FD_*`).
pub const F_GETFD: c_int = 1;
/// Команда `fcntl`: установить флаги дескриптора (`FD_*`).
pub const F_SETFD: c_int = 2;
/// Команда `fcntl`: получить флаги статуса файла (`O_*`).
pub const F_GETFL: c_int = 3;
/// Команда `fcntl`: установить флаги статуса файла (`O_*`).
pub const F_SETFL: c_int = 4;
/// Флаг дескриптора `close-on-exec`.
pub const FD_CLOEXEC: c_int = 1;

/// Код `errno`: прервано сигналом.
pub const EINTR: c_int = 4;
/// Код `errno`: запись в закрытый канал (broken pipe).
pub const EPIPE: c_int = 32;
/// Код `errno`: ресурс временно недоступен (`EWOULDBLOCK`).
pub const EAGAIN: c_int = 11;
/// Код `errno`: недостаточно прав доступа.
pub const EACCES: c_int = 13;
/// Код `errno`: файл или каталог не найден.
pub const ENOENT: c_int = 2;
/// Код `errno`: ожидался файл, но найден каталог.
pub const EISDIR: c_int = 21;
/// Код `errno`: нет дочерних процессов.
pub const ECHILD: c_int = 10;
/// Код `errno`: процесс или группа не найдены.
pub const ESRCH: c_int = 3;
/// Код `errno`: некорректный файловый дескриптор.
pub const EBADF: c_int = 9;
/// Код `errno`: некорректный аргумент.
pub const EINVAL: c_int = 22;
/// Код `errno`: дескриптор не относится к терминалу.
pub const ENOTTY: c_int = 25;

/// Сигнал прерывания с терминала (`Ctrl-C`).
pub const SIGINT: c_int = 2;
/// Сигнал завершения с дампом (`Ctrl-\`).
pub const SIGQUIT: c_int = 3;
/// Сигнал записи в закрытый канал.
pub const SIGPIPE: c_int = 13;
/// Безусловное завершение процесса.
pub const SIGKILL: c_int = 9;
/// Безусловная остановка процесса.
pub const SIGSTOP: c_int = 19;
/// Интерактивная остановка (`Ctrl-Z`).
pub const SIGTSTP: c_int = 20;
/// Возобновление остановленного процесса.
pub const SIGCONT: c_int = 18;
/// Изменение состояния дочернего процесса.
pub const SIGCHLD: c_int = 17;
/// Фоновое чтение с управляющего терминала.
pub const SIGTTIN: c_int = 21;
/// Фоновая запись в управляющий терминал.
pub const SIGTTOU: c_int = 22;
/// Изменение размера окна терминала.
pub const SIGWINCH: c_int = 28;
/// Вежливый запрос на завершение.
pub const SIGTERM: c_int = 15;

/// Флаг `waitpid`: не блокироваться, если статус ещё не готов.
pub const WNOHANG: c_int = 1;
/// Флаг `waitpid`: сообщать об остановленных процессах.
pub const WUNTRACED: c_int = 2;
/// Флаг `waitpid`: сообщать о возобновлённых процессах.
pub const WCONTINUED: c_int = 8;

/// Применить настройки `termios` немедленно.
pub const TCSANOW: c_int = 0;
/// Флаг `termios.c_lflag`: канонический построчный ввод.
pub const ICANON: u32 = 0x0002;
/// Флаг `termios.c_lflag`: эхо ввода в терминале.
pub const ECHO: u32 = 0x0008;
/// Флаг `termios.c_lflag`: генерация сигналов на управляющих клавишах.
pub const ISIG: u32 = 0x0001;
/// `ioctl`-запрос размера окна терминала.
pub const TIOCGWINSZ: c_ulong = 0x5413;

/// Флаг `sigaction`: автоматически повторять прерываемые сисколлы.
pub const SA_RESTART: c_int = 0x1000_0000;
/// Флаг `sigaction`: не слать `SIGCHLD` при остановке/возобновлении.
pub const SA_NOCLDSTOP: c_int = 0x1;

/// Обработчик сигнала по умолчанию (`SIG_DFL`).
pub const SIG_DFL: usize = 0;
/// Игнорирование сигнала (`SIG_IGN`).
pub const SIG_IGN: usize = 1;

/// Режим создания файлов по умолчанию (`0o644`).
pub const DEFAULT_FILE_MODE: u32 = 0o644;
