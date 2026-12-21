//! Подсистема терминала: изолированный `termios`-слой, RAII-охранник, клавиши и рендерер.

pub mod key;
pub mod raw_guard;
pub mod render;
pub mod sys;

pub use key::{Key, KeyDecoder, KeyEvent, PASTE_END, PASTE_START, retry_on_eintr};
pub use raw_guard::RawModeGuard;
pub use render::{BRACKETED_PASTE_DISABLE, BRACKETED_PASTE_ENABLE, DiffRenderer, WinSize};
pub use sys::{TerminalBackend, Termios, UnixTerminalBackend, Winsize};
