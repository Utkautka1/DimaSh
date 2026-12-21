//! Интеграционные тесты `dimash-runtime`: реальные процессы, пайплайны,
//! редиректы, `EPIPE`, утечки `fd`, сигналы, `PATH`-кэш и встроенные команды.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Сериализует тесты, создающие дочерние процессы и pipe, чтобы замер
/// `/proc/self/fd` в регрессионном тесте утечек не пересекался с соседними тестами.
static PROC_LOCK: Mutex<()> = Mutex::new(());

use dimash_runtime::builtin::{InMemoryEnv, NoopMetaPorts};
use dimash_runtime::{
    BuiltinContext, BuiltinOutcome, BuiltinRegistry, ExitStatus, JobState, JobTable,
    NoopRuntimeHooks, PathCache, PipelineSpec, PipelineStage, ProcessSpec, Redirect, RedirectKind,
    RedirectTarget, RuntimeErrorKind, SignalController, SignalFlags, count_open_fds, run_pipeline,
    run_process,
};

fn unique_tmp_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("dimash_rt_{name}_{}_{nanos}", std::process::id()))
}

fn os_path_env() -> Vec<(String, String)> {
    let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned());
    vec![("PATH".to_owned(), path)]
}

#[test]
fn stopped_process_can_be_resumed_in_foreground() {
    let _lock = PROC_LOCK.lock().unwrap();
    let mut spec = ProcessSpec::new("/bin/sh", vec!["-c".into(), "kill -STOP $$".into()]);
    spec.pgid = Some(0);
    let output = run_process(&spec, &mut PathCache::new(), &mut NoopRuntimeHooks)
        .unwrap_or_else(|error| panic!("run stopped process: {error}"));
    assert!(matches!(output.status, ExitStatus::Stopped(_)));

    let mut jobs = JobTable::new();
    let id = jobs.add(
        output.pgid,
        vec![output.pid],
        "stop-test",
        false,
        JobState::Stopped,
    );
    assert_eq!(jobs.resume_fg(id).ok(), Some(0));
    assert!(jobs.get(id).is_none());
}

#[test]
fn runs_external_command_with_explicit_env_and_args() {
    let _guard = PROC_LOCK.lock().unwrap();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let mut spec = ProcessSpec::new("env", Vec::new());
    spec.env = vec![
        ("PATH".to_owned(), std::env::var("PATH").unwrap_or_default()),
        ("DIMASH_TEST_VAR".to_owned(), "hello world".to_owned()),
    ];
    spec.capture_stdout = true;

    let out = run_process(&spec, &mut cache, &mut hooks).unwrap();
    assert_eq!(out.status, ExitStatus::Exited(0));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("DIMASH_TEST_VAR=hello world"));
}

#[test]
fn missing_command_returns_127() {
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let mut spec = ProcessSpec::new("definitely_nonexistent_dimash_bin_xyz", Vec::new());
    spec.env = os_path_env();

    let err = run_process(&spec, &mut cache, &mut hooks).unwrap_err();
    assert_eq!(err.kind, RuntimeErrorKind::CommandNotFound);
    assert_eq!(err.exit_code(), 127);
}

#[test]
fn runs_three_stage_pipeline_in_shared_pgid() {
    let _guard = PROC_LOCK.lock().unwrap();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let env = os_path_env();

    let mut s1 = PipelineStage::new("printf", vec!["hello dimash\n".to_owned()]);
    s1.env = env.clone();
    let mut s2 = PipelineStage::new("tr", vec!["a-z".to_owned(), "A-Z".to_owned()]);
    s2.env = env.clone();
    let mut s3 = PipelineStage::new("cat", Vec::new());
    s3.env = env;

    let mut spec = PipelineSpec::new(vec![s1, s2, s3]);
    spec.capture_stdout = true;

    let res = run_pipeline(&spec, &mut cache, &mut hooks).unwrap();
    assert_eq!(res.exit_code, 0);
    assert_eq!(res.stages.len(), 3);
    assert_eq!(res.pgid, res.stages[0].pid);
    assert_eq!(String::from_utf8_lossy(&res.stdout), "HELLO DIMASH\n");
}

#[test]
fn pipeline_respects_pipefail_setting() {
    let _guard = PROC_LOCK.lock().unwrap();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let env = os_path_env();

    let mut s1 = PipelineStage::new("false", Vec::new());
    s1.env = env.clone();
    let mut s2 = PipelineStage::new("true", Vec::new());
    s2.env = env;

    let mut strict = PipelineSpec::new(vec![s1.clone(), s2.clone()]);
    strict.pipefail = true;
    assert_eq!(
        run_pipeline(&strict, &mut cache, &mut hooks)
            .unwrap()
            .exit_code,
        1
    );

    let mut relaxed = PipelineSpec::new(vec![s1, s2]);
    relaxed.pipefail = false;
    assert_eq!(
        run_pipeline(&relaxed, &mut cache, &mut hooks)
            .unwrap()
            .exit_code,
        0
    );
}

#[test]
fn epipe_yes_piped_to_head_finishes_cleanly() {
    let _guard = PROC_LOCK.lock().unwrap();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let env = os_path_env();

    let mut producer = PipelineStage::new("yes", vec!["dimash".to_owned()]);
    producer.env = env.clone();
    let mut consumer = PipelineStage::new("head", vec!["-n".to_owned(), "1".to_owned()]);
    consumer.env = env;

    let mut spec = PipelineSpec::new(vec![producer, consumer]);
    spec.capture_stdout = true;
    spec.pipefail = false;

    let res = run_pipeline(&spec, &mut cache, &mut hooks).unwrap();
    assert_eq!(res.exit_code, 0);
    assert_eq!(String::from_utf8_lossy(&res.stdout), "dimash\n");
    // Писатель `yes` завершён по SIGPIPE (141) или аналогичному сигналу без зависания.
    assert!(!res.stages[0].status.is_success());
}

#[test]
fn redirects_write_append_read_and_err_to_out() {
    let _guard = PROC_LOCK.lock().unwrap();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let out_file = unique_tmp_path("redir_out");
    let out_str = out_file.to_string_lossy().into_owned();

    let mut write_spec = ProcessSpec::new("printf", vec!["line1\n".to_owned()]);
    write_spec.env = os_path_env();
    write_spec.redirects.push(Redirect {
        kind: RedirectKind::Write,
        target: RedirectTarget::Path(out_str.clone()),
    });
    assert_eq!(
        run_process(&write_spec, &mut cache, &mut hooks)
            .unwrap()
            .status
            .code(),
        0
    );

    let mut append_spec = ProcessSpec::new("printf", vec!["line2\n".to_owned()]);
    append_spec.env = os_path_env();
    append_spec.redirects.push(Redirect {
        kind: RedirectKind::Append,
        target: RedirectTarget::Path(out_str.clone()),
    });
    assert_eq!(
        run_process(&append_spec, &mut cache, &mut hooks)
            .unwrap()
            .status
            .code(),
        0
    );

    let mut read_spec = ProcessSpec::new("cat", Vec::new());
    read_spec.env = os_path_env();
    read_spec.capture_stdout = true;
    read_spec.redirects.push(Redirect {
        kind: RedirectKind::Read,
        target: RedirectTarget::Path(out_str),
    });
    let res = run_process(&read_spec, &mut cache, &mut hooks).unwrap();
    assert_eq!(String::from_utf8_lossy(&res.stdout), "line1\nline2\n");

    let _ = fs::remove_file(&out_file);
}

#[test]
fn no_fd_leaks_across_pipelines_redirects_and_errors() {
    let _guard = PROC_LOCK.lock().unwrap();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let env = os_path_env();
    let tmp = unique_tmp_path("leak_check");
    let tmp_str = tmp.to_string_lossy().into_owned();

    // Прогреваем `PATH`-кэш до снятия базовой линии fd.
    let mut warm = ProcessSpec::new("true", Vec::new());
    warm.env = env.clone();
    let _ = run_process(&warm, &mut cache, &mut hooks).unwrap();

    let baseline = count_open_fds().unwrap();

    for _ in 0..8 {
        let mut s1 = PipelineStage::new("printf", vec!["abc\n".to_owned()]);
        s1.env = env.clone();
        let mut s2 = PipelineStage::new("cat", Vec::new());
        s2.env = env.clone();
        let mut pipe_spec = PipelineSpec::new(vec![s1, s2]);
        pipe_spec.capture_stdout = true;
        pipe_spec.capture_stderr = true;
        let _ = run_pipeline(&pipe_spec, &mut cache, &mut hooks).unwrap();

        let mut redir = ProcessSpec::new("printf", vec!["x".to_owned()]);
        redir.env = env.clone();
        redir.redirects.push(Redirect {
            kind: RedirectKind::WriteAll,
            target: RedirectTarget::Path(tmp_str.clone()),
        });
        let _ = run_process(&redir, &mut cache, &mut hooks).unwrap();

        let mut bad = ProcessSpec::new("no_such_cmd_for_fd_test", Vec::new());
        bad.env = env.clone();
        let _ = run_process(&bad, &mut cache, &mut hooks);
    }

    let after = count_open_fds().unwrap();
    let _ = fs::remove_file(&tmp);
    assert_eq!(
        after, baseline,
        "обнаружена утечка дескрипторов: {baseline} -> {after}"
    );
}

#[test]
fn signal_flags_and_controller_work_cleanly() {
    SignalFlags::clear_all();
    assert!(!SignalFlags::has_sigint());
    SignalFlags::mark_sigint();
    assert!(SignalFlags::take_sigint());
    assert!(!SignalFlags::has_sigint());
    SignalController::restore_child_defaults();
}

#[test]
fn builtin_registry_executes_standard_commands() {
    let registry = BuiltinRegistry::new();
    let mut env = InMemoryEnv::new();
    let mut jobs = JobTable::new();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let mut meta = NoopMetaPorts;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let mut ctx = BuiltinContext {
        env: &mut env,
        jobs: &mut jobs,
        path_cache: &mut cache,
        hooks: &mut hooks,
        meta: &mut meta,
        stdout: &mut stdout,
        stderr: &mut stderr,
        last_exit_code: 0,
    };

    let res = registry
        .execute("export", &["FOO=bar".to_owned()], &mut ctx)
        .unwrap()
        .unwrap();
    assert_eq!(res, BuiltinOutcome::Continue(0));
    assert_eq!(ctx.env.get_var("FOO"), Some("bar"));

    let pwd = registry.execute("pwd", &[], &mut ctx).unwrap().unwrap();
    assert_eq!(pwd, BuiltinOutcome::Continue(0));
    assert!(!stdout.is_empty());
}
