//! Модульные тесты таблицы заданий [`crate::job::JobTable`] и [`crate::job::TtyGuard`].

use super::*;
use crate::sys;

#[test]
fn add_find_list_and_latest_id() {
    let mut table = JobTable::new();
    assert_eq!(table.latest_id(), None);

    let id1 = table.add(101, vec![101], "sleep 10", true, JobState::Running);
    let id2 = table.add(
        202,
        vec![202, 203],
        "cat | grep x",
        false,
        JobState::Stopped,
    );

    assert_eq!(id1, 1);
    assert_eq!(id2, 2);
    assert_eq!(table.latest_id(), Some(2));
    assert_eq!(table.find_by_pgid(101).map(|j| j.id), Some(id1));
    assert_eq!(table.find_by_pgid_mut(202).map(|j| j.id), Some(id2));

    let listed: Vec<JobId> = table.list().into_iter().map(|j| j.id).collect();
    assert_eq!(listed, vec![id1, id2]);
}

#[test]
fn parses_valid_and_invalid_job_specs() {
    assert_eq!(JobTable::parse_job_spec("%1"), Some(1));
    assert_eq!(JobTable::parse_job_spec("42"), Some(42));
    assert_eq!(JobTable::parse_job_spec("%0"), None);
    assert_eq!(JobTable::parse_job_spec("0"), None);
    assert_eq!(JobTable::parse_job_spec(""), None);
    assert_eq!(JobTable::parse_job_spec("%"), None);
    assert_eq!(JobTable::parse_job_spec("+1"), None);
    assert_eq!(JobTable::parse_job_spec("%abc"), None);
    assert_eq!(JobTable::parse_job_spec("-2"), None);
}

#[test]
fn prune_done_removes_only_finished_jobs() {
    let mut table = JobTable::new();
    let id_run = table.add(10, vec![10], "run", true, JobState::Running);
    let id_done0 = table.add(20, vec![20], "ok", true, JobState::Done(0));
    let id_stop = table.add(30, vec![30], "stop", false, JobState::Stopped);
    let id_done1 = table.add(40, vec![40], "fail", true, JobState::Done(1));

    let pruned: Vec<JobId> = table.prune_done().into_iter().map(|j| j.id).collect();
    assert_eq!(pruned, vec![id_done0, id_done1]);

    let remaining: Vec<JobId> = table.list().into_iter().map(|j| j.id).collect();
    assert_eq!(remaining, vec![id_run, id_stop]);
}

#[test]
fn job_state_predicates_and_format_line() {
    let running = Job {
        id: 1,
        pgid: 100,
        state: JobState::Running,
        command: "sleep 5".to_string(),
        pids: vec![100],
        background: true,
    };
    assert!(running.is_running());
    assert!(!running.is_stopped());
    assert!(!running.is_finished());
    assert!(running.format_line().contains("[1]"));
    assert!(running.format_line().contains("Running"));
    assert!(running.format_line().contains("sleep 5"));

    let done = Job {
        state: JobState::Done(2),
        ..running.clone()
    };
    assert!(done.is_finished());
    assert!(done.format_line().contains("Done(2)"));
}

#[test]
fn resume_validates_missing_and_finished_jobs() {
    let mut table = JobTable::new();
    assert!(table.resume_bg(99).is_err());
    assert!(table.resume_fg(99).is_err());

    let done_id = table.add(500, vec![500], "done", true, JobState::Done(0));
    assert!(table.resume_bg(done_id).is_err());
    assert!(table.resume_fg(done_id).is_err());
}

#[test]
fn tty_guard_is_inactive_noop_on_non_tty_fd() {
    let mut fds = [0i32; 2];
    // SAFETY: `fds` имеет размер 2 элемента `c_int`, `pipe2` записывает оба.
    let rc = unsafe { sys::pipe2(fds.as_mut_ptr(), sys::O_CLOEXEC) };
    assert_eq!(rc, 0);

    let mut guard = TtyGuard::acquire(fds[0], 1, 2).expect("pipe must return noop guard");
    assert!(!guard.is_active());
    assert!(guard.save_termios().is_ok());
    guard.restore();

    // SAFETY: закрываем оба конца созданного pipe.
    unsafe {
        let _ = sys::close(fds[0]);
        let _ = sys::close(fds[1]);
    }
}
