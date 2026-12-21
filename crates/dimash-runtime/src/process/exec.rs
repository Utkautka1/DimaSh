//! Подготовка `argv`/`envp`/файловых дескрипторов до `fork` и exec без аллокаций.
//!
//! Весь сбор `CString` и открытие файлов редиректов происходят в родительском
//! процессе до вызова `fork()`. В дочерней ветке выполняются исключительно
//! async-signal-safe системные вызовы (`setpgid`, `sigaction`, `chdir`,
//! `dup2`, `execve`, `_exit`) без единой аллокации и без паник.

use std::ffi::{CString, c_char};
use std::path::Path;

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::fd::{OwnedFd, Redirect, RedirectKind, RedirectTarget};
use crate::signal::SignalController;
use crate::sys;

/// Заранее открытое перенаправление: `source_fd` дублируется в `target_fd` в child.
pub struct OpenedRedirect {
    /// Дескриптор открытого файла (держится живым в родителе до конца `fork`).
    pub _owner: Option<OwnedFd>,
    /// Исходный номер дескриптора для `dup2`.
    pub source_fd: i32,
    /// Целевой стандартный дескриптор (`STDIN_FD`/`STDOUT_FD`/`STDERR_FD`).
    pub target_fd: i32,
}

/// Подготовленный набор C-указателей для вызова `execve` без аллокаций после `fork`.
pub struct PreparedExec {
    path: CString,
    _argv_owned: Vec<CString>,
    argv_ptrs: Vec<*const c_char>,
    _env_owned: Vec<CString>,
    env_ptrs: Vec<*const c_char>,
    cwd: Option<CString>,
}

impl PreparedExec {
    /// Собирает `CString`-буферы для `path`, `argv`, `envp` и опционального `cwd`.
    pub fn build(
        resolved_path: &Path,
        program: &str,
        args: &[String],
        env: &[(String, String)],
        cwd: Option<&str>,
    ) -> Result<Self, RuntimeError> {
        let path = to_cstring(&resolved_path.to_string_lossy(), "path")?;
        let (argv_owned, argv_ptrs) = build_argv(program, args)?;
        let (env_owned, env_ptrs) = build_env(env)?;
        let cwd = match cwd {
            Some(dir) => Some(to_cstring(dir, "cwd")?),
            None => None,
        };
        Ok(Self {
            path,
            _argv_owned: argv_owned,
            argv_ptrs,
            _env_owned: env_owned,
            env_ptrs,
            cwd,
        })
    }

    /// Выполняет `fork`, настраивает группу процессов, дескрипторы и вызывает `execve`.
    ///
    /// Возвращает PID дочернего процесса в родителе. При ошибке внутри дочернего
    /// процесса вызывает `_exit(126|127|1)` без раскрутки стека.
    pub fn spawn(
        &self,
        pgid: Option<i32>,
        stdin_fd: Option<i32>,
        stdout_fd: Option<i32>,
        stderr_fd: Option<i32>,
        redirects: &[OpenedRedirect],
    ) -> Result<i32, RuntimeError> {
        // SAFETY: `fork` безопасно вызывается дочерней веткой, которая ниже
        // использует только async-signal-safe сисколлы и завершается через `_exit`.
        let pid = unsafe { sys::fork() };
        if pid < 0 {
            return Err(RuntimeError::last_errno(
                RuntimeErrorKind::ProcessError,
                "fork",
            ));
        }
        if pid == 0 {
            child_exec(self, pgid, stdin_fd, stdout_fd, stderr_fd, redirects);
        }
        if let Some(target) = pgid {
            let group = if target == 0 { pid } else { target };
            // SAFETY: `setpgid` на свежем дочернем PID исключает гонку с родителем.
            let _ = unsafe { sys::setpgid(pid, group) };
        }
        Ok(pid)
    }
}

/// Открывает файловые редиректы заранее до `fork()`, чтобы в child не было аллокаций.
pub fn preopen_redirects(redirects: &[Redirect]) -> Result<Vec<OpenedRedirect>, RuntimeError> {
    let mut out = Vec::with_capacity(redirects.len());
    for redir in redirects {
        push_opened_redirect(redir, &mut out)?;
    }
    Ok(out)
}

fn push_opened_redirect(
    redir: &Redirect,
    out: &mut Vec<OpenedRedirect>,
) -> Result<(), RuntimeError> {
    match (&redir.kind, &redir.target) {
        (RedirectKind::ErrToOut, RedirectTarget::Fd(fd)) => {
            out.push(OpenedRedirect {
                _owner: None,
                source_fd: *fd,
                target_fd: sys::STDERR_FD,
            });
            Ok(())
        }
        (RedirectKind::WriteAll, RedirectTarget::Path(path)) => {
            let file =
                OwnedFd::open_cloexec(path, redirect_flags(redir.kind), sys::DEFAULT_FILE_MODE)?;
            let raw = file.as_raw();
            out.push(OpenedRedirect {
                _owner: Some(file),
                source_fd: raw,
                target_fd: sys::STDOUT_FD,
            });
            out.push(OpenedRedirect {
                _owner: None,
                source_fd: raw,
                target_fd: sys::STDERR_FD,
            });
            Ok(())
        }
        (kind, RedirectTarget::Path(path)) => {
            let file = OwnedFd::open_cloexec(path, redirect_flags(*kind), sys::DEFAULT_FILE_MODE)?;
            let raw = file.as_raw();
            out.push(OpenedRedirect {
                _owner: Some(file),
                source_fd: raw,
                target_fd: redirect_target_fd(*kind),
            });
            Ok(())
        }
        (kind, RedirectTarget::Fd(fd)) => {
            out.push(OpenedRedirect {
                _owner: None,
                source_fd: *fd,
                target_fd: redirect_target_fd(*kind),
            });
            Ok(())
        }
    }
}

fn redirect_flags(kind: RedirectKind) -> i32 {
    match kind {
        RedirectKind::Read => sys::O_RDONLY,
        RedirectKind::Write | RedirectKind::WriteErr | RedirectKind::WriteAll => {
            sys::O_WRONLY | sys::O_CREAT | sys::O_TRUNC
        }
        RedirectKind::Append => sys::O_WRONLY | sys::O_CREAT | sys::O_APPEND,
        RedirectKind::ErrToOut => sys::O_WRONLY,
    }
}

const fn redirect_target_fd(kind: RedirectKind) -> i32 {
    match kind {
        RedirectKind::Read => sys::STDIN_FD,
        RedirectKind::Write | RedirectKind::Append | RedirectKind::WriteAll => sys::STDOUT_FD,
        RedirectKind::WriteErr | RedirectKind::ErrToOut => sys::STDERR_FD,
    }
}

/// Замещает образ дочернего процесса без аллокаций и паник.
fn child_exec(
    prep: &PreparedExec,
    pgid: Option<i32>,
    stdin_fd: Option<i32>,
    stdout_fd: Option<i32>,
    stderr_fd: Option<i32>,
    redirects: &[OpenedRedirect],
) -> ! {
    if let Some(target) = pgid {
        // SAFETY: `setpgid(0, target)` async-signal-safe и выравнивает pgid до exec.
        let _ = unsafe { sys::setpgid(0, target) };
    }
    SignalController::restore_child_defaults();
    if let Some(cwd) = &prep.cwd {
        // SAFETY: `cwd` — валидная null-terminated C-строка, `chdir` async-signal-safe.
        if unsafe { sys::chdir(cwd.as_ptr()) } != 0 {
            // SAFETY: немедленный выход из дочернего процесса без atexit.
            unsafe { sys::_exit(1) };
        }
    }
    dup_opt(stdin_fd, sys::STDIN_FD);
    dup_opt(stdout_fd, sys::STDOUT_FD);
    dup_opt(stderr_fd, sys::STDERR_FD);
    for redir in redirects {
        dup_exact(redir.source_fd, redir.target_fd);
    }
    // SAFETY: `path`, `argv_ptrs` и `env_ptrs` подготовлены до `fork` и
    // оканчиваются нулевыми указателями.
    unsafe {
        sys::execve(
            prep.path.as_ptr(),
            prep.argv_ptrs.as_ptr(),
            prep.env_ptrs.as_ptr(),
        );
        let code = match sys::last_errno() {
            sys::ENOENT => 127,
            sys::EACCES | sys::EISDIR => 126,
            _ => 127,
        };
        sys::_exit(code);
    }
}

fn dup_opt(src: Option<i32>, dst: i32) {
    if let Some(fd) = src {
        dup_exact(fd, dst);
    }
}

fn dup_exact(src: i32, dst: i32) {
    if src == dst {
        return;
    }
    loop {
        // SAFETY: дескрипторы валидны в дочернем процессе до `execve`.
        let rc = unsafe { sys::dup2(src, dst) };
        if rc >= 0 {
            return;
        }
        if sys::last_errno() != sys::EINTR {
            // SAFETY: ошибка дублирования дескриптора — аварийный выход child.
            unsafe { sys::_exit(1) };
        }
    }
}

fn build_argv(
    program: &str,
    args: &[String],
) -> Result<(Vec<CString>, Vec<*const c_char>), RuntimeError> {
    let mut owned = Vec::with_capacity(args.len() + 1);
    owned.push(to_cstring(program, "argv[0]")?);
    for arg in args {
        owned.push(to_cstring(arg, "arg")?);
    }
    let ptrs = to_null_terminated_ptrs(&owned);
    Ok((owned, ptrs))
}

fn build_env(env: &[(String, String)]) -> Result<(Vec<CString>, Vec<*const c_char>), RuntimeError> {
    let mut owned = Vec::with_capacity(env.len());
    for (k, v) in env {
        owned.push(to_cstring(&format!("{k}={v}"), "env")?);
    }
    let ptrs = to_null_terminated_ptrs(&owned);
    Ok((owned, ptrs))
}

fn to_null_terminated_ptrs(items: &[CString]) -> Vec<*const c_char> {
    let mut ptrs = Vec::with_capacity(items.len() + 1);
    for item in items {
        ptrs.push(item.as_ptr());
    }
    ptrs.push(core::ptr::null());
    ptrs
}

fn to_cstring(value: &str, label: &str) -> Result<CString, RuntimeError> {
    CString::new(value).map_err(|_| {
        RuntimeError::new(
            RuntimeErrorKind::ProcessError,
            format!("{label} содержит нулевой байт"),
        )
    })
}
