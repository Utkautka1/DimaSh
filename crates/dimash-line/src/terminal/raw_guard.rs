//! RAII-охранник raw-режима терминала.
//!
//! [`RawModeGuard`] сохраняет исходную структуру `Termios` при входе в raw-режим
//! и гарантированно восстанавливает её при выходе из области видимости (`Drop`),
//! включая досрочный возврат по ошибке или отмену ввода.

use crate::error::{LineError, LineResult};
use crate::terminal::sys::{TerminalBackend, Termios};

/// RAII-охранник, удерживающий терминал в raw-режиме на время редактирования.
pub struct RawModeGuard<'a, B: TerminalBackend> {
    backend: &'a mut B,
    original: Termios,
    restored: bool,
}

impl<'a, B: TerminalBackend> RawModeGuard<'a, B> {
    /// Проверяет, что дескриптор — TTY, сохраняет `termios` и включает raw-режим.
    pub fn enter(backend: &'a mut B) -> LineResult<Self> {
        if !backend.is_tty() {
            return Err(LineError::not_a_terminal(
                "входной поток не является терминалом (TTY)",
            ));
        }
        let original = backend.get_termios()?;
        let raw = original.into_raw();
        backend.set_termios(&raw)?;
        Ok(Self {
            backend,
            original,
            restored: false,
        })
    }

    /// Возвращает сохранённые исходные настройки терминала.
    pub const fn original_termios(&self) -> &Termios {
        &self.original
    }

    /// Возвращает изменяемую ссылку на нижележащий backend для чтения ввода.
    pub fn backend_mut(&mut self) -> &mut B {
        self.backend
    }

    /// Явно восстанавливает исходные настройки `termios`, возвращая возможную ошибку.
    pub fn restore(&mut self) -> LineResult<()> {
        if self.restored {
            return Ok(());
        }
        self.restored = true;
        self.backend.set_termios(&self.original)
    }

    /// Повторно включает raw-режим после временного возврата в обычный режим.
    pub fn reenter(&mut self) -> LineResult<()> {
        if !self.restored {
            return Ok(());
        }
        let raw = self.original.into_raw();
        self.backend.set_termios(&raw)?;
        self.restored = false;
        Ok(())
    }
}

impl<B: TerminalBackend> Drop for RawModeGuard<'_, B> {
    fn drop(&mut self) {
        if !self.restored {
            // При выходе через Drop возврат ошибки невозможен — делаем best-effort восстановление.
            let _ = self.backend.set_termios(&self.original);
            self.restored = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::sys::Winsize;

    struct MockBackend {
        is_tty: bool,
        current: Termios,
        writes: Vec<Termios>,
        fail_set: bool,
    }

    impl MockBackend {
        fn new(is_tty: bool, initial: Termios) -> Self {
            Self {
                is_tty,
                current: initial,
                writes: Vec::new(),
                fail_set: false,
            }
        }
    }

    impl TerminalBackend for MockBackend {
        fn is_tty(&self) -> bool {
            self.is_tty
        }

        fn get_termios(&self) -> LineResult<Termios> {
            Ok(self.current)
        }

        fn set_termios(&mut self, termios: &Termios) -> LineResult<()> {
            if self.fail_set {
                return Err(LineError::termios("mock fail", 5));
            }
            self.current = *termios;
            self.writes.push(*termios);
            Ok(())
        }

        fn window_size(&self) -> LineResult<Winsize> {
            Ok(Winsize {
                ws_row: 24,
                ws_col: 80,
                ws_xpixel: 0,
                ws_ypixel: 0,
            })
        }

        fn read_bytes(&mut self, _buf: &mut [u8]) -> LineResult<usize> {
            Ok(0)
        }
    }

    #[test]
    fn restores_termios_on_drop() {
        let initial = Termios {
            c_lflag: 0x000a,
            ..Termios::default()
        };
        let mut backend = MockBackend::new(true, initial);
        {
            let _guard = RawModeGuard::enter(&mut backend).unwrap();
            assert_ne!(backend_lflag_after_enter(), initial.c_lflag);
        }
        assert_eq!(backend.current, initial);
        assert_eq!(backend.writes.len(), 2);
    }

    fn backend_lflag_after_enter() -> u32 {
        Termios {
            c_lflag: 0x000a,
            ..Termios::default()
        }
        .into_raw()
        .c_lflag
    }

    #[test]
    fn restores_termios_on_early_error_return() {
        let initial = Termios {
            c_lflag: 0x000f,
            ..Termios::default()
        };
        let mut backend = MockBackend::new(true, initial);
        let res = (|| -> LineResult<()> {
            let _guard = RawModeGuard::enter(&mut backend)?;
            Err(LineError::provider("имитация сбоя"))
        })();
        assert!(res.is_err());
        assert_eq!(backend.current, initial);
    }

    #[test]
    fn restores_and_reenters_raw_mode_cleanly() {
        let initial = Termios {
            c_lflag: 0x000a,
            ..Termios::default()
        };
        let mut backend = MockBackend::new(true, initial);
        let mut guard = RawModeGuard::enter(&mut backend).unwrap();
        guard.restore().unwrap();
        assert_eq!(guard.backend_mut().current, initial);
        guard.reenter().unwrap();
        assert_eq!(
            guard.backend_mut().current.c_lflag,
            backend_lflag_after_enter()
        );
        drop(guard);
        assert_eq!(backend.current, initial);
        assert_eq!(backend.writes.len(), 4);
    }

    #[test]
    fn rejects_non_tty_without_changing_termios() {
        let initial = Termios::default();
        let mut backend = MockBackend::new(false, initial);
        let err = match RawModeGuard::enter(&mut backend) {
            Ok(_) => panic!("ожидалась ошибка NotATerminal"),
            Err(err) => err,
        };
        assert_eq!(err.code, crate::error::LineErrorCode::NotATerminal);
        assert!(backend.writes.is_empty());
    }
}
