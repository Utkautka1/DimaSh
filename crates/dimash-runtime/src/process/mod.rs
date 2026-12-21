//! Запуск внешних процессов напрямую через `fork`/`execve`, `waitpid` и захват вывода.
//!
//! Обеспечивает:
//! - отсутствие промежуточного `/bin/sh`;
//! - нулевые аллокации и паники между `fork` и `execve`;
//! - retry на `EINTR` в `waitpid` и чтении пайпов;
//! - защиту от дедлока при одновременном захвате `stdout` и `stderr`;
//! - вызов `RuntimeHooks::{preexec, postexec}`.

mod exec;
mod spec;

use std::thread;
use std::time::{Duration, Instant};

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::fd::{OwnedFd, set_nonblocking};
use crate::hooks::{ExecContext, PostExecContext, RuntimeHooks};
use crate::job::TtyGuard;
use crate::path_cache::PathCache;
use crate::sys;

pub use exec::{OpenedRedirect, PreparedExec, preopen_redirects};
pub use spec::{DEFAULT_MAX_CAPTURE_BYTES, ExitStatus, ProcessLaunch, ProcessOutput, ProcessSpec};

/// Размер временного буфера чтения из pipe.
const READ_CHUNK_SIZE: usize = 4096;

/// Ожидает изменения состояния указанного PID с автоматическим retry при `EINTR`.
pub fn wait_for_pid(pid: i32, options: i32) -> Result<ExitStatus, RuntimeError> {
    let mut raw_status: i32 = 0;
    loop {
        // SAFETY: `raw_status` указывает на локальный `i32` текущего кадра.
        let rc = unsafe { sys::waitpid(pid, &mut raw_status, options) };
        if rc < 0 {
            let err = sys::last_errno();
            if err == sys::EINTR {
                continue;
            }
            return Err(RuntimeError::from_errno(
                RuntimeErrorKind::ProcessError,
                "waitpid",
                err,
            ));
        }
        return Ok(ExitStatus::from_raw(raw_status));
    }
}

/// Запускает один процесс с кэшем `PATH`, хуками `preexec`/`postexec` и ожиданием.
pub fn run_process(
    spec: &ProcessSpec,
    path_cache: &mut PathCache,
    hooks: &mut dyn RuntimeHooks,
) -> Result<ProcessOutput, RuntimeError> {
    let cwd_owned = spec.cwd.clone().unwrap_or_else(current_dir_lossy);
    let exec_ctx = ExecContext {
        name: &spec.program,
        args: &spec.args,
        cwd: &cwd_owned,
        env: &spec.env,
        background: false,
    };
    hooks.preexec(&exec_ctx)?;

    let path_var = lookup_path_var(&spec.env);
    let resolved = path_cache.resolve(&spec.program, &path_var)?;
    let prep = PreparedExec::build(
        &resolved,
        &spec.program,
        &spec.args,
        &spec.env,
        spec.cwd.as_deref(),
    )?;
    let redirects = preopen_redirects(&spec.redirects)?;

    let (out_r, out_w) = make_optional_pipe(spec.capture_stdout)?;
    let (err_r, err_w) = make_optional_pipe(spec.capture_stderr)?;
    let start = Instant::now();
    let pid = prep.spawn(
        spec.pgid,
        None,
        out_w.as_ref().map(OwnedFd::as_raw),
        err_w.as_ref().map(OwnedFd::as_raw),
        &redirects,
    )?;
    // Закрываем концы записи в родителе сразу после fork, чтобы читатель получил EOF.
    drop(out_w);
    drop(err_w);
    drop(redirects);
    let pgid = spec.pgid.map_or(pid, |g| if g == 0 { pid } else { g });
    let tty = if spec.pgid.is_some() {
        Some(foreground_guard(pgid)?)
    } else {
        None
    };
    let (stdout, stderr, status) = drain_process(pid, out_r, err_r, spec.max_capture_bytes)?;
    drop(tty);
    let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    hooks.postexec(&PostExecContext {
        name: &spec.program,
        args: &spec.args,
        exit_code: status.code(),
        duration_ms,
    });
    Ok(ProcessOutput {
        pid,
        pgid,
        status,
        stdout,
        stderr,
        duration_ms,
    })
}

fn drain_process(
    pid: i32,
    stdout_fd: Option<OwnedFd>,
    stderr_fd: Option<OwnedFd>,
    max_bytes: usize,
) -> Result<(Vec<u8>, Vec<u8>, ExitStatus), RuntimeError> {
    if stdout_fd.is_none() && stderr_fd.is_none() {
        let status = wait_for_pid_untraced(pid)?;
        return Ok((Vec::new(), Vec::new(), status));
    }
    drain_process_with_pipes(pid, stdout_fd, stderr_fd, max_bytes)
}

fn drain_process_with_pipes(
    pid: i32,
    stdout_fd: Option<OwnedFd>,
    stderr_fd: Option<OwnedFd>,
    max_bytes: usize,
) -> Result<(Vec<u8>, Vec<u8>, ExitStatus), RuntimeError> {
    let mut out = PipeReader::new(stdout_fd, max_bytes)?;
    let mut err = PipeReader::new(stderr_fd, max_bytes)?;
    let mut status = None;
    let mut idle_spins = 0u8;
    loop {
        let progressed = out.step()? | err.step()?;
        if status.is_none() {
            status = try_wait_process(pid)?;
        }
        if let Some(done) = finished_status(status, &out, &err) {
            return Ok((out.buf, err.buf, done));
        }
        pause_after_poll(progressed, &mut idle_spins);
    }
}

fn finished_status(
    status: Option<ExitStatus>,
    out: &PipeReader,
    err: &PipeReader,
) -> Option<ExitStatus> {
    let st = status?;
    if matches!(st, ExitStatus::Stopped(_)) || (!out.is_open() && !err.is_open()) {
        return Some(st);
    }
    None
}

fn pause_after_poll(progressed: bool, idle_spins: &mut u8) {
    if progressed {
        *idle_spins = 0;
        return;
    }
    if *idle_spins < 8 {
        *idle_spins += 1;
        thread::yield_now();
    } else {
        thread::sleep(Duration::from_micros(50));
    }
}

fn wait_for_pid_untraced(pid: i32) -> Result<ExitStatus, RuntimeError> {
    wait_for_pid(pid, sys::WUNTRACED)
}

fn try_wait_process(pid: i32) -> Result<Option<ExitStatus>, RuntimeError> {
    loop {
        let mut raw = 0;
        // SAFETY: raw is a writable local status word for waitpid.
        let rc = unsafe { sys::waitpid(pid, &mut raw, sys::WNOHANG | sys::WUNTRACED) };
        if rc > 0 {
            return Ok(Some(ExitStatus::from_raw(raw)));
        }
        if rc == 0 {
            return Ok(None);
        }
        let error = sys::last_errno();
        if error != sys::EINTR {
            return Err(RuntimeError::from_errno(
                RuntimeErrorKind::ProcessError,
                "waitpid",
                error,
            ));
        }
    }
}

fn foreground_guard(pgid: i32) -> Result<TtyGuard, RuntimeError> {
    let mut guard = TtyGuard::acquire(sys::STDIN_FD, current_process_group(), pgid)?;
    guard.save_termios()?;
    guard.enable_job_control()?;
    Ok(guard)
}

fn current_process_group() -> i32 {
    // SAFETY: getpgrp has no arguments and returns the caller's process group.
    unsafe { sys::getpgrp() }
}

/// Создаёт отдельную фоновую process group и сразу возвращает управление shell.
pub fn spawn_background(
    spec: &ProcessSpec,
    path_cache: &mut PathCache,
    hooks: &mut dyn RuntimeHooks,
) -> Result<ProcessLaunch, RuntimeError> {
    let cwd = spec.cwd.clone().unwrap_or_else(current_dir_lossy);
    hooks.preexec(&ExecContext {
        name: &spec.program,
        args: &spec.args,
        cwd: &cwd,
        env: &spec.env,
        background: true,
    })?;
    let resolved = path_cache.resolve(&spec.program, &lookup_path_var(&spec.env))?;
    let prep = PreparedExec::build(
        &resolved,
        &spec.program,
        &spec.args,
        &spec.env,
        spec.cwd.as_deref(),
    )?;
    let redirects = preopen_redirects(&spec.redirects)?;
    let pid = prep.spawn(Some(0), None, None, None, &redirects)?;
    Ok(ProcessLaunch { pid, pgid: pid })
}

/// Читает одновременно из пары pipe-дескрипторов без дедлока и с ограничением памяти.
pub fn drain_pipe_pair(
    stdout_fd: Option<OwnedFd>,
    stderr_fd: Option<OwnedFd>,
    max_bytes: usize,
) -> Result<(Vec<u8>, Vec<u8>), RuntimeError> {
    let mut out_state = PipeReader::new(stdout_fd, max_bytes)?;
    let mut err_state = PipeReader::new(stderr_fd, max_bytes)?;
    while out_state.is_open() || err_state.is_open() {
        let progressed = out_state.step()? | err_state.step()?;
        if !progressed {
            thread::sleep(Duration::from_micros(200));
        }
    }
    Ok((out_state.buf, err_state.buf))
}

struct PipeReader {
    fd: Option<OwnedFd>,
    buf: Vec<u8>,
    max_bytes: usize,
}

impl PipeReader {
    fn new(fd: Option<OwnedFd>, max_bytes: usize) -> Result<Self, RuntimeError> {
        if let Some(ref inner) = fd {
            set_nonblocking(inner.as_raw(), true)?;
        }
        Ok(Self {
            fd,
            buf: Vec::new(),
            max_bytes,
        })
    }

    const fn is_open(&self) -> bool {
        self.fd.is_some()
    }

    fn step(&mut self) -> Result<bool, RuntimeError> {
        let Some(ref fd) = self.fd else {
            return Ok(false);
        };
        let mut chunk = [0u8; READ_CHUNK_SIZE];
        // SAFETY: `chunk` валиден для записи `READ_CHUNK_SIZE` байт.
        let n = unsafe { sys::read(fd.as_raw(), chunk.as_mut_ptr().cast(), chunk.len()) };
        if n > 0 {
            self.append_bounded(&chunk[..usize::try_from(n).unwrap_or(0)]);
            return Ok(true);
        }
        if n == 0 {
            self.fd = None;
            return Ok(true);
        }
        let errno = sys::last_errno();
        if errno == sys::EINTR || errno == sys::EAGAIN {
            return Ok(false);
        }
        self.fd = None;
        Err(RuntimeError::from_errno(
            RuntimeErrorKind::FdError,
            "read pipe",
            errno,
        ))
    }

    fn append_bounded(&mut self, bytes: &[u8]) {
        if self.buf.len() >= self.max_bytes {
            return;
        }
        let room = self.max_bytes - self.buf.len();
        let take = bytes.len().min(room);
        self.buf.extend_from_slice(&bytes[..take]);
    }
}

fn make_optional_pipe(enabled: bool) -> Result<(Option<OwnedFd>, Option<OwnedFd>), RuntimeError> {
    if !enabled {
        return Ok((None, None));
    }
    let (r, w) = OwnedFd::pipe_cloexec()?;
    Ok((Some(r), Some(w)))
}

fn lookup_path_var(env: &[(String, String)]) -> String {
    env.iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var("PATH").ok())
        .unwrap_or_default()
}

fn current_dir_lossy() -> String {
    std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}
