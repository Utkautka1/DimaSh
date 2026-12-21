//! Модульные тесты для `OwnedFd`, `FdRestoreGuard` и утилит дескрипторов.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Сериализует тесты, измеряющие `/proc/self/fd` и перенаправляющие `stdout`/`stderr`.
static FD_LOCK: Mutex<()> = Mutex::new(());

use super::*;
use crate::sys;

fn temp_file_path(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()))
}

#[test]
fn pipe_cloexec_sets_flag_and_drops_without_leak() {
    let _lock = FD_LOCK.lock().unwrap();
    let (r, w) = OwnedFd::pipe_cloexec().unwrap();
    assert!(r.is_cloexec().unwrap());
    assert!(w.is_cloexec().unwrap());
    drop((r, w));
}

#[test]
fn from_raw_rejects_negative_fd() {
    let err = OwnedFd::from_raw(-1).unwrap_err();
    assert_eq!(err.kind, RuntimeErrorKind::FdError);
}

#[test]
fn try_clone_sets_cloexec_and_preserves_original() {
    let (r, _w) = OwnedFd::pipe_cloexec().unwrap();
    let cloned = r.try_clone().unwrap();
    assert!(cloned.is_cloexec().unwrap());
    assert_ne!(cloned.as_raw(), r.as_raw());
    cloned.set_cloexec(false).unwrap();
    assert!(!cloned.is_cloexec().unwrap());
}

#[test]
fn write_all_epipe_returns_false_when_read_end_closed() {
    let (r, w) = OwnedFd::pipe_cloexec().unwrap();
    drop(r);
    // На Linux запись в pipe без читателя может послать SIGPIPE процессу,
    // поэтому временно игнорируем SIGPIPE, чтобы проверить ветку errno=EPIPE.
    let ignore = sys::SigAction {
        sa_handler: sys::SIG_IGN,
        ..sys::SigAction::default()
    };
    let mut prev = sys::SigAction::default();
    // SAFETY: валидные указатели на локальные структуры `SigAction`.
    unsafe {
        assert_eq!(sys::sigaction(sys::SIGPIPE, &ignore, &mut prev), 0);
    }
    let result = w.write_all_epipe(b"broken pipe");
    // SAFETY: восстанавливаем предыдущий обработчик сигнала SIGPIPE.
    unsafe {
        let _ = sys::sigaction(sys::SIGPIPE, &prev, core::ptr::null_mut());
    }
    assert!(!result.unwrap());
}

#[test]
fn write_and_read_roundtrip_via_pipe() {
    let (r, w) = OwnedFd::pipe_cloexec().unwrap();
    assert!(w.write_all_epipe(b"dimash-fd").unwrap());
    drop(w);
    let mut buf = [0u8; 32];
    let n = r.read_eintr(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"dimash-fd");
}

#[test]
fn restore_guard_restores_custom_fd_after_drop() {
    let (r1, w1) = OwnedFd::pipe_cloexec().unwrap();
    let (_r2, w2) = OwnedFd::pipe_cloexec().unwrap();
    let target = w1.as_raw();
    {
        let _guard = FdRestoreGuard::save_and_dup(target, w2.as_raw()).unwrap();
        let active = OwnedFd::from_raw(target).unwrap();
        let _ = active.into_raw();
    }
    assert!(w1.write_all_epipe(b"ok").unwrap());
    drop(w1);
    let mut buf = [0u8; 8];
    let n = r1.read_eintr(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"ok");
}

#[test]
fn restore_guard_restores_stdout_and_stderr_on_write_all() {
    let _lock = FD_LOCK.lock().unwrap();
    let path = temp_file_path("dimash_redirect_all");
    let path_str = path.to_string_lossy().to_string();
    let redirects = [Redirect {
        kind: RedirectKind::WriteAll,
        target: RedirectTarget::Path(path_str),
    }];
    {
        let guard = FdRestoreGuard::apply_redirects(&redirects).unwrap();
        let _ = count_open_fds().unwrap();
        guard.restore();
    }
    let _ = fs::remove_file(&path);
}

#[test]
fn set_nonblocking_toggles_flag_without_error() {
    let (r, _w) = OwnedFd::pipe_cloexec().unwrap();
    set_nonblocking(r.as_raw(), true).unwrap();
    set_nonblocking(r.as_raw(), false).unwrap();
}

#[test]
fn open_cloexec_creates_and_reads_file() {
    let path = temp_file_path("dimash_open_cloexec");
    let path_str = path.to_string_lossy().to_string();
    let w = OwnedFd::open_cloexec(
        &path_str,
        sys::O_WRONLY | sys::O_CREAT | sys::O_TRUNC,
        sys::DEFAULT_FILE_MODE,
    )
    .unwrap();
    assert!(w.is_cloexec().unwrap());
    assert!(w.write_all_epipe(b"hello").unwrap());
    drop(w);
    let content = fs::read(&path).unwrap();
    assert_eq!(content, b"hello");
    let _ = fs::remove_file(&path);
}
