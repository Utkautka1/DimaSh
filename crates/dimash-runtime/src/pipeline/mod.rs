//! Сборка и исполнение конвейеров `cmd1 | cmd2 | ... | cmdN` в одной группе `pgid`.
//!
//! Гарантирует:
//! - все промежуточные pipe создаются с `O_CLOEXEC`;
//! - ненужные концы pipe закрываются в родителе сразу после запуска каждой стадии;
//! - все стадии получают общий `pgid` (равный PID первой стадии) для корректного
//!   управления задачами и сигналами;
//! - при раннем закрытии потребителя (`yes | head -n 1`) писатель получает
//!   `SIGPIPE` и завершается без паники shell;
//! - модель `pipefail`: итоговый код равен последнему ненулевому коду среди стадий
//!   (либо `0`, если все стадии завершились успешно).

use std::time::Instant;

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::fd::{OwnedFd, Redirect};
use crate::hooks::{ExecContext, PostExecContext, RuntimeHooks};
use crate::job::TtyGuard;
use crate::path_cache::PathCache;
use crate::process::{
    DEFAULT_MAX_CAPTURE_BYTES, ExitStatus, PreparedExec, drain_pipe_pair, preopen_redirects,
    wait_for_pid,
};

/// Описание одной стадии конвейера.
#[derive(Debug, Clone)]
pub struct PipelineStage {
    /// Имя исполняемого файла или прямой путь.
    pub program: String,
    /// Позиционные аргументы (`argv[1..]`).
    pub args: Vec<String>,
    /// Переменные окружения стадии.
    pub env: Vec<(String, String)>,
    /// Рабочий каталог стадии.
    pub cwd: Option<String>,
    /// Перенаправления ввода-вывода конкретной стадии.
    pub redirects: Vec<Redirect>,
}

impl PipelineStage {
    /// Создаёт стадию конвейера с указанным именем и аргументами.
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            env: Vec::new(),
            cwd: None,
            redirects: Vec::new(),
        }
    }
}

/// Описание конвейера целиком.
#[derive(Debug, Clone)]
pub struct PipelineSpec {
    /// Упорядоченный список стадий конвейера.
    pub stages: Vec<PipelineStage>,
    /// Захватывать ли `stdout` последней стадии.
    pub capture_stdout: bool,
    /// Захватывать ли `stderr` стадий.
    pub capture_stderr: bool,
    /// Максимальный размер захвата на поток.
    pub max_capture_bytes: usize,
    /// Включает ли конвейер строгий `pipefail` (первый/последний ненулевой код).
    pub pipefail: bool,
    /// Предварительно сформированные данные для `stdin` первой стадии (без лишнего `fork`).
    pub inline_stdin: Option<Vec<u8>>,
}

impl PipelineSpec {
    /// Создаёт конвейер с настройками по умолчанию (`pipefail = true`).
    pub fn new(stages: Vec<PipelineStage>) -> Self {
        Self {
            stages,
            capture_stdout: false,
            capture_stderr: false,
            max_capture_bytes: DEFAULT_MAX_CAPTURE_BYTES,
            pipefail: true,
            inline_stdin: None,
        }
    }
}

/// Итоговый статус одной стадии конвейера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageStatus {
    /// PID процесса этой стадии.
    pub pid: i32,
    /// Статус завершения стадии.
    pub status: ExitStatus,
}

/// Результат выполнения всего конвейера.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineResult {
    /// Общий идентификатор группы процессов (`pgid`).
    pub pgid: i32,
    /// Статус каждой стадии в порядке следования.
    pub stages: Vec<StageStatus>,
    /// Итоговый код завершения конвейера (с учётом `pipefail`).
    pub exit_code: i32,
    /// Захваченный `stdout` последней стадии.
    pub stdout: Vec<u8>,
    /// Захваченный `stderr` стадий.
    pub stderr: Vec<u8>,
    /// Полная длительность выполнения конвейера (мс).
    pub duration_ms: u64,
}

/// Запускает конвейер из N стадий в единой группе процессов и возвращает результат.
pub fn run_pipeline(
    spec: &PipelineSpec,
    path_cache: &mut PathCache,
    hooks: &mut dyn RuntimeHooks,
) -> Result<PipelineResult, RuntimeError> {
    if spec.stages.is_empty() {
        return Err(RuntimeError::new(
            RuntimeErrorKind::ProcessError,
            "конвейер не содержит ни одной стадии",
        ));
    }
    let start = Instant::now();
    let (err_r, err_w) = make_opt_pipe(spec.capture_stderr)?;
    let (pids, pgid, last_out_r) = spawn_all_stages(spec, path_cache, hooks, err_w)?;
    let mut tty = TtyGuard::acquire(0, current_process_group(), pgid)?;
    tty.save_termios()?;
    tty.enable_job_control()?;
    let (stdout, stderr) = drain_pipe_pair(last_out_r, err_r, spec.max_capture_bytes)?;
    let statuses = wait_all_stages(&pids)?;
    drop(tty);
    let exit_code = aggregate_exit_code(&statuses, spec.pipefail);
    let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    notify_postexec(hooks, spec, &statuses, duration_ms);
    Ok(PipelineResult {
        pgid,
        stages: statuses,
        exit_code,
        stdout,
        stderr,
        duration_ms,
    })
}

fn spawn_all_stages(
    spec: &PipelineSpec,
    path_cache: &mut PathCache,
    hooks: &mut dyn RuntimeHooks,
    shared_err_w: Option<OwnedFd>,
) -> Result<(Vec<i32>, i32, Option<OwnedFd>), RuntimeError> {
    let total = spec.stages.len();
    let mut pids = Vec::with_capacity(total);
    let mut pgid: Option<i32> = None;
    let mut prev_read: Option<OwnedFd> = match spec.inline_stdin.as_deref() {
        Some(bytes) => {
            let (r, w) = OwnedFd::pipe_cloexec()?;
            let _ = w.write_all_epipe(bytes);
            drop(w);
            Some(r)
        }
        None => None,
    };
    let mut capture_out_r: Option<OwnedFd> = None;
    // Вычисляем cwd и PATH один раз на весь конвейер вместо N сисколлов getcwd/getenv.
    let shared_cwd = if spec.stages.iter().any(|s| s.cwd.is_none()) {
        current_dir_lossy()
    } else {
        String::new()
    };
    let shared_path = std::env::var("PATH").unwrap_or_default();

    for (idx, stage) in spec.stages.iter().enumerate() {
        let is_last = idx + 1 == total;
        let (next_r, out_w) = stage_output_pipe(is_last, spec.capture_stdout)?;
        let pid = spawn_single_stage(
            stage,
            path_cache,
            hooks,
            pgid.unwrap_or(0),
            prev_read.as_ref().map(OwnedFd::as_raw),
            out_w.as_ref().map(OwnedFd::as_raw),
            shared_err_w.as_ref().map(OwnedFd::as_raw),
            &shared_cwd,
            &shared_path,
        )?;
        // Немедленно закрываем отработанные концы pipe в родителе.
        prev_read = None;
        drop(out_w);
        if pgid.is_none() {
            pgid = Some(pid);
        }
        pids.push(pid);
        if is_last {
            capture_out_r = next_r;
        } else {
            prev_read = next_r;
        }
    }
    drop(shared_err_w);
    Ok((pids, pgid.unwrap_or(0), capture_out_r))
}

#[allow(clippy::too_many_arguments)]
fn spawn_single_stage(
    stage: &PipelineStage,
    path_cache: &mut PathCache,
    hooks: &mut dyn RuntimeHooks,
    pgid: i32,
    stdin_fd: Option<i32>,
    stdout_fd: Option<i32>,
    stderr_fd: Option<i32>,
    shared_cwd: &str,
    shared_path: &str,
) -> Result<i32, RuntimeError> {
    let cwd = stage.cwd.as_deref().unwrap_or(shared_cwd);
    hooks.preexec(&ExecContext {
        name: &stage.program,
        args: &stage.args,
        cwd,
        env: &stage.env,
        background: false,
    })?;
    let path_var = lookup_path_var(&stage.env, shared_path);
    let resolved = path_cache.resolve(&stage.program, path_var)?;
    let prep = PreparedExec::build(
        &resolved,
        &stage.program,
        &stage.args,
        &stage.env,
        stage.cwd.as_deref(),
    )?;
    let redirects = preopen_redirects(&stage.redirects)?;
    let pid = prep.spawn(Some(pgid), stdin_fd, stdout_fd, stderr_fd, &redirects)?;
    drop(redirects);
    Ok(pid)
}

fn stage_output_pipe(
    is_last: bool,
    capture_stdout: bool,
) -> Result<(Option<OwnedFd>, Option<OwnedFd>), RuntimeError> {
    if !is_last || capture_stdout {
        let (r, w) = OwnedFd::pipe_cloexec()?;
        Ok((Some(r), Some(w)))
    } else {
        Ok((None, None))
    }
}

fn make_opt_pipe(enabled: bool) -> Result<(Option<OwnedFd>, Option<OwnedFd>), RuntimeError> {
    if !enabled {
        return Ok((None, None));
    }
    let (r, w) = OwnedFd::pipe_cloexec()?;
    Ok((Some(r), Some(w)))
}

fn wait_all_stages(pids: &[i32]) -> Result<Vec<StageStatus>, RuntimeError> {
    let mut results = Vec::with_capacity(pids.len());
    for &pid in pids {
        let status = wait_for_pid(pid, crate::sys::WUNTRACED)?;
        results.push(StageStatus { pid, status });
    }
    Ok(results)
}

fn current_process_group() -> i32 {
    // SAFETY: getpgrp has no arguments and returns the caller's process group.
    unsafe { crate::sys::getpgrp() }
}

fn aggregate_exit_code(statuses: &[StageStatus], pipefail: bool) -> i32 {
    if !pipefail {
        return statuses.last().map_or(0, |s| s.status.code());
    }
    let mut code = 0;
    for stage in statuses {
        let c = stage.status.code();
        if c != 0 {
            code = c;
        }
    }
    code
}

fn notify_postexec(
    hooks: &mut dyn RuntimeHooks,
    spec: &PipelineSpec,
    statuses: &[StageStatus],
    duration_ms: u64,
) {
    for (stage, status) in spec.stages.iter().zip(statuses.iter()) {
        hooks.postexec(&PostExecContext {
            name: &stage.program,
            args: &stage.args,
            exit_code: status.status.code(),
            duration_ms,
        });
    }
}

fn lookup_path_var<'a>(env: &'a [(String, String)], fallback: &'a str) -> &'a str {
    env.iter()
        .find(|(k, _)| k == "PATH")
        .map_or(fallback, |(_, v)| v.as_str())
}

fn current_dir_lossy() -> String {
    std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}
