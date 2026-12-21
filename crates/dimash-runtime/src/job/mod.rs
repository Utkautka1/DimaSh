//! Управление фоновыми и приостановленными заданиями оболочки (job control).
//!
//! Хранит таблицу заданий [`JobTable`], отсортированную по идентификатору
//! [`JobId`], умеет неблокирующе собирать статусы дочерних процессов через
//! `waitpid(..., WNOHANG | WUNTRACED | WCONTINUED)` и возобновлять задания по
//! `SIGCONT` в фоне или на переднем плане. Управление терминалом вынесено в
//! RAII-охранник [`tty::TtyGuard`].

mod tty;

use std::collections::BTreeMap;

use crate::error::{RuntimeError, RuntimeErrorKind};
use crate::process::wait_for_pid;
use crate::signal::SignalController;
use crate::sys;

pub use tty::TtyGuard;

/// Порядковый идентификатор задания в таблице (`%1`, `%2`, ...).
pub type JobId = usize;

/// Текущее состояние жизненного цикла задания.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    /// Задание выполняется.
    Running,
    /// Задание остановлено сигналом (`SIGTSTP`, `SIGSTOP`, `SIGTTIN`, `SIGTTOU`).
    Stopped,
    /// Задание завершено с указанным кодом выхода.
    Done(i32),
}

/// Запись об одном задании (процессе или конвейере) в таблице оболочки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Уникальный номер задания внутри текущей сессии оболочки.
    pub id: JobId,
    /// Идентификатор группы процессов задания (`pgid`).
    pub pgid: i32,
    /// Текущее состояние задания.
    pub state: JobState,
    /// Исходная строка команды для отображения пользователю (`jobs`).
    pub command: String,
    /// Список PID всех процессов, входящих в задание.
    pub pids: Vec<i32>,
    /// Признак запуска задания в фоновом режиме (`&`).
    pub background: bool,
}

impl Job {
    /// Возвращает `true`, если задание уже завершилось.
    pub fn is_finished(&self) -> bool {
        matches!(self.state, JobState::Done(_))
    }

    /// Возвращает `true`, если задание остановлено сигналом.
    pub fn is_stopped(&self) -> bool {
        matches!(self.state, JobState::Stopped)
    }

    /// Возвращает `true`, если задание сейчас выполняется.
    pub fn is_running(&self) -> bool {
        matches!(self.state, JobState::Running)
    }

    /// Форматирует строку состояния задания в стиле POSIX `jobs`.
    pub fn format_line(&self) -> String {
        let status = match self.state {
            JobState::Running => "Running".to_string(),
            JobState::Stopped => "Stopped".to_string(),
            JobState::Done(0) => "Done".to_string(),
            JobState::Done(code) => format!("Done({code})"),
        };
        format!("[{}]  {status:<10} {}", self.id, self.command)
    }
}

/// Таблица активных, остановленных и ещё не очищенных завершённых заданий.
#[derive(Debug)]
pub struct JobTable {
    /// Следующий свободный идентификатор задания (начинается с `1`).
    next_id: JobId,
    /// Упорядоченное по `JobId` хранилище записей.
    jobs: BTreeMap<JobId, Job>,
}

impl Default for JobTable {
    fn default() -> Self {
        Self::new()
    }
}

impl JobTable {
    /// Создаёт пустую таблицу заданий с нумерацией от `1`.
    pub fn new() -> Self {
        Self {
            next_id: 1,
            jobs: BTreeMap::new(),
        }
    }

    /// Регистрирует новое задание и возвращает присвоенный [`JobId`].
    pub fn add(
        &mut self,
        pgid: i32,
        pids: Vec<i32>,
        command: impl Into<String>,
        background: bool,
        state: JobState,
    ) -> JobId {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let job = Job {
            id,
            pgid,
            state,
            command: command.into(),
            pids,
            background,
        };
        self.jobs.insert(id, job);
        id
    }

    /// Возвращает ссылку на задание по [`JobId`].
    pub fn get(&self, id: JobId) -> Option<&Job> {
        self.jobs.get(&id)
    }

    /// Возвращает изменяемую ссылку на задание по [`JobId`].
    pub fn get_mut(&mut self, id: JobId) -> Option<&mut Job> {
        self.jobs.get_mut(&id)
    }

    /// Ищет задание по идентификатору группы процессов (`pgid`).
    pub fn find_by_pgid(&self, pgid: i32) -> Option<&Job> {
        self.jobs.values().find(|job| job.pgid == pgid)
    }

    /// Ищет изменяемую запись задания по идентификатору группы процессов (`pgid`).
    pub fn find_by_pgid_mut(&mut self, pgid: i32) -> Option<&mut Job> {
        self.jobs.values_mut().find(|job| job.pgid == pgid)
    }

    /// Разбирает спецификатор задания вида `"%1"` или `"1"` в положительный [`JobId`].
    pub fn parse_job_spec(spec: &str) -> Option<JobId> {
        let raw = spec.strip_prefix('%').unwrap_or(spec);
        if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let id = raw.parse::<JobId>().ok()?;
        (id > 0).then_some(id)
    }

    /// Возвращает идентификатор последнего добавленного задания.
    pub fn latest_id(&self) -> Option<JobId> {
        self.jobs.keys().next_back().copied()
    }

    /// Удаляет и возвращает задание с указанным [`JobId`].
    pub fn remove(&mut self, id: JobId) -> Option<Job> {
        self.jobs.remove(&id)
    }

    /// Возвращает список ссылок на все задания, отсортированный по [`JobId`].
    pub fn list(&self) -> Vec<&Job> {
        self.jobs.values().collect()
    }

    /// Удаляет и возвращает все задания в состоянии [`JobState::Done`].
    pub fn prune_done(&mut self) -> Vec<Job> {
        let done_ids: Vec<JobId> = self
            .jobs
            .iter()
            .filter_map(|(&id, job)| job.is_finished().then_some(id))
            .collect();
        done_ids
            .into_iter()
            .filter_map(|id| self.jobs.remove(&id))
            .collect()
    }

    /// Неблокирующе опрашивает дочерние процессы и обновляет статусы заданий.
    ///
    /// Возвращает задания, которые завершились в ходе этого прохода и были
    /// удалены из таблицы.
    pub fn reap_background(&mut self) -> Vec<Job> {
        let mut finished = Vec::new();
        while let Some((pid, status)) = poll_child_status() {
            if let Some(job) = self.apply_wait_status(pid, status) {
                finished.push(job);
            }
        }
        finished
    }

    /// Возобновляет задание в фоновом режиме (`SIGCONT` группе `-pgid`).
    pub fn resume_bg(&mut self, id: JobId) -> Result<i32, RuntimeError> {
        self.resume_job(id, true)
    }

    /// Возобновляет задание на переднем плане (`SIGCONT` группе `-pgid`).
    pub fn resume_fg(&mut self, id: JobId) -> Result<i32, RuntimeError> {
        let (pgid, pids) = self.foreground_job_details(id)?;
        let mut tty = TtyGuard::acquire(sys::STDIN_FD, current_process_group(), pgid)?;
        tty.save_termios()?;
        tty.enable_job_control()?;
        SignalController::send_group_signal(pgid, sys::SIGCONT)?;
        self.mark_foreground_running(id)?;
        let status = wait_job_processes(&pids)?;
        drop(tty);
        self.finish_foreground_job(id, status)?;
        Ok(status.code())
    }

    fn foreground_job_details(&mut self, id: JobId) -> Result<(i32, Vec<i32>), RuntimeError> {
        let job = self.active_job_mut(id)?;
        Ok((job.pgid, job.pids.clone()))
    }

    fn mark_foreground_running(&mut self, id: JobId) -> Result<(), RuntimeError> {
        let job = self.active_job_mut(id)?;
        job.state = JobState::Running;
        job.background = false;
        Ok(())
    }

    fn active_job_mut(&mut self, id: JobId) -> Result<&mut Job, RuntimeError> {
        let job = self.jobs.get_mut(&id).ok_or_else(|| missing_job(id))?;
        if job.is_finished() {
            return Err(RuntimeError::new(
                RuntimeErrorKind::JobControl,
                format!("задание %{id} уже завершилось"),
            ));
        }
        Ok(job)
    }

    fn finish_foreground_job(
        &mut self,
        id: JobId,
        status: crate::process::ExitStatus,
    ) -> Result<(), RuntimeError> {
        let job = self.jobs.get_mut(&id).ok_or_else(|| missing_job(id))?;
        if matches!(status, crate::process::ExitStatus::Stopped(_)) {
            job.state = JobState::Stopped;
        } else {
            self.jobs.remove(&id);
        }
        Ok(())
    }

    /// Общая логика возобновления задания с отправкой `SIGCONT`.
    fn resume_job(&mut self, id: JobId, background: bool) -> Result<i32, RuntimeError> {
        let job = self.jobs.get_mut(&id).ok_or_else(|| {
            RuntimeError::new(
                RuntimeErrorKind::JobControl,
                format!("задание %{id} не найдено"),
            )
        })?;
        if job.is_finished() {
            return Err(RuntimeError::new(
                RuntimeErrorKind::JobControl,
                format!("задание %{id} уже завершилось"),
            ));
        }
        SignalController::send_group_signal(job.pgid, sys::SIGCONT)?;
        job.state = JobState::Running;
        job.background = background;
        Ok(0)
    }

    /// Применяет результат `waitpid` к заданию, содержащему указанный `pid`.
    fn apply_wait_status(&mut self, pid: i32, status: i32) -> Option<Job> {
        let job_id = self.find_id_by_pid(pid)?;
        let new_state = decode_job_state(status)?;
        let job = self.jobs.get_mut(&job_id)?;
        job.state = new_state;
        if job.is_finished() {
            return self.jobs.remove(&job_id);
        }
        None
    }

    /// Находит [`JobId`] задания по PID одного из его процессов либо по `pgid`.
    fn find_id_by_pid(&self, pid: i32) -> Option<JobId> {
        self.jobs
            .values()
            .find(|job| job.pgid == pid || job.pids.contains(&pid))
            .map(|job| job.id)
    }
}

fn missing_job(id: JobId) -> RuntimeError {
    RuntimeError::new(
        RuntimeErrorKind::JobControl,
        format!("задание %{id} не найдено"),
    )
}

fn wait_job_processes(pids: &[i32]) -> Result<crate::process::ExitStatus, RuntimeError> {
    let mut last = crate::process::ExitStatus::Exited(0);
    for pid in pids {
        last = wait_for_pid(*pid, sys::WUNTRACED)?;
        if matches!(last, crate::process::ExitStatus::Stopped(_)) {
            break;
        }
    }
    Ok(last)
}

fn current_process_group() -> i32 {
    // SAFETY: getpgrp has no arguments and returns the caller's process group.
    unsafe { sys::getpgrp() }
}

/// Декодирует сырой статус `waitpid` в новое состояние [`JobState`].
fn decode_job_state(status: i32) -> Option<JobState> {
    if sys::wifexited(status) {
        Some(JobState::Done(sys::wexitstatus(status)))
    } else if sys::wifsignaled(status) {
        Some(JobState::Done(128 + sys::wtermsig(status)))
    } else if sys::wifstopped(status) {
        Some(JobState::Stopped)
    } else if sys::wifcontinued(status) {
        Some(JobState::Running)
    } else {
        None
    }
}

/// Выполняет один неблокирующий вызов `waitpid(-1, ...)` с повтором при `EINTR`.
fn poll_child_status() -> Option<(i32, i32)> {
    let flags = sys::WNOHANG | sys::WUNTRACED | sys::WCONTINUED;
    loop {
        let mut status: i32 = 0;
        // SAFETY: `status` — валидный локальный `i32`, передаётся для записи ядром.
        let pid = unsafe { sys::waitpid(-1, &mut status, flags) };
        if pid > 0 {
            return Some((pid, status));
        }
        if pid == -1 && sys::last_errno() == sys::EINTR {
            continue;
        }
        return None;
    }
}

#[cfg(test)]
mod tests;
