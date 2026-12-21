//! Модульные тесты подсистемы сигналов [`crate::signal`].

use super::*;
use crate::sys;

#[test]
fn atomic_flags_mark_has_take_and_clear() {
    SignalFlags::clear_all();
    assert!(!SignalFlags::has_sigint());
    assert!(!SignalFlags::has_sigchld());
    assert!(!SignalFlags::has_sigwinch());

    SignalFlags::mark_sigint();
    assert!(SignalFlags::has_sigint());
    assert!(SignalFlags::take_sigint());
    assert!(!SignalFlags::take_sigint());

    SignalFlags::mark_sigchld();
    SignalFlags::mark_sigwinch();
    assert!(SignalFlags::has_sigchld());
    assert!(SignalFlags::has_sigwinch());
    assert!(SignalFlags::take_sigchld());
    assert!(!SignalFlags::has_sigchld());
    assert!(SignalFlags::has_sigwinch());

    SignalFlags::clear_all();
    assert!(!SignalFlags::has_sigwinch());
}

#[test]
fn restore_child_defaults_resets_handlers_without_error() {
    SignalController::restore_child_defaults();

    let mut current = sys::SigAction::new(sys::SIG_IGN, 0);
    // SAFETY: передаём валидный указатель на инициализированный `SigAction`.
    let rc = unsafe { sys::sigaction(sys::SIGPIPE, core::ptr::null(), &mut current) };
    assert_eq!(rc, 0);
    assert_eq!(current.sa_handler, sys::SIG_DFL);
}

#[test]
fn send_group_signal_rejects_non_positive_pgid() {
    let err_zero = SignalController::send_group_signal(0, sys::SIGCONT);
    assert!(err_zero.is_err());
    let err_neg = SignalController::send_group_signal(-42, sys::SIGCONT);
    assert!(err_neg.is_err());
}

#[test]
fn query_winsize_fails_on_invalid_fd() {
    let err = SignalController::query_winsize(-1);
    assert!(err.is_err());
}

#[test]
fn install_shell_handlers_sets_expected_actions() {
    let controller = SignalController::new();
    let result = controller.install_shell_handlers();
    assert!(result.is_ok());

    let mut ign = sys::SigAction::new(0, 0);
    // SAFETY: указатель `ign` валиден, `act` равен null (только чтение).
    let rc = unsafe { sys::sigaction(sys::SIGTTOU, core::ptr::null(), &mut ign) };
    assert_eq!(rc, 0);
    assert_eq!(ign.sa_handler, sys::SIG_IGN);

    // Восстанавливаем значения по умолчанию, чтобы не влиять на другие тесты.
    SignalController::restore_child_defaults();
}
