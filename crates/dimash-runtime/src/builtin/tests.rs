//! Модульные тесты всех стандартных встроенных команд и переопределения через хуки.

use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::hooks::{NoopRuntimeHooks, RuntimeHooks};
use crate::job::JobState;

/// Мьютекс для сериализации тестов, меняющих рабочий каталог процесса.
static CWD_LOCK: Mutex<()> = Mutex::new(());

struct CwdGuard(PathBuf);

impl CwdGuard {
    fn capture() -> Self {
        Self(std::env::current_dir().unwrap())
    }
}

impl Drop for CwdGuard {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

#[derive(Default)]
struct CustomBuiltinHook {
    calls: Vec<(String, Vec<String>)>,
}

impl RuntimeHooks for CustomBuiltinHook {
    fn has_custom_builtin(&self, name: &str) -> bool {
        name == "pwd" || name == "lua_cmd"
    }

    fn call_custom_builtin(
        &mut self,
        name: &str,
        args: &[String],
    ) -> Option<Result<i32, RuntimeError>> {
        if self.has_custom_builtin(name) {
            self.calls.push((name.to_string(), args.to_vec()));
            return Some(Ok(77));
        }
        None
    }
}

#[derive(Default)]
struct MockMetaPorts {
    called: Vec<String>,
}

impl MetaPorts for MockMetaPorts {
    fn run_history(&mut self, args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        self.called.push(format!("history:{}", args.join(",")));
        writeln!(out, "mock-history")?;
        Ok(0)
    }

    fn run_guard(&mut self, args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        self.called.push(format!("guard:{}", args.join(",")));
        writeln!(out, "mock-guard")?;
        Ok(0)
    }

    fn run_report(&mut self, args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        self.called.push(format!("report:{}", args.join(",")));
        writeln!(out, "mock-report")?;
        Ok(0)
    }

    fn run_context(&mut self, args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        self.called.push(format!("context:{}", args.join(",")));
        writeln!(out, "mock-context")?;
        Ok(0)
    }
}

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| (*i).to_string()).collect()
}

#[allow(clippy::too_many_arguments)]
fn run(
    registry: &BuiltinRegistry,
    name: &str,
    args: &[&str],
    env: &mut InMemoryEnv,
    jobs: &mut JobTable,
    cache: &mut PathCache,
    hooks: &mut dyn RuntimeHooks,
    meta: &mut dyn MetaPorts,
    last_exit_code: i32,
) -> (Option<Result<BuiltinOutcome, RuntimeError>>, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut ctx = BuiltinContext {
        env,
        jobs,
        path_cache: cache,
        hooks,
        meta,
        stdout: &mut out,
        stderr: &mut err,
        last_exit_code,
    };
    let res = registry.execute(name, &s(args), &mut ctx);
    (
        res,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

#[test]
fn registry_lists_all_standard_builtins() {
    let reg = BuiltinRegistry::new();
    for expected in [
        "cd", "pwd", "export", "unset", "alias", "unalias", "jobs", "fg", "bg", "exit", "true",
        "false", "printf", "history", "guard", "report", "context",
    ] {
        assert!(reg.is_builtin(expected), "missing builtin {expected}");
    }
    assert!(!reg.is_builtin("definitely_not_a_builtin"));
    assert_eq!(reg.names().len(), 17);
}

#[test]
fn cd_and_pwd_update_env_and_trigger_hook() {
    let _lock = CWD_LOCK.lock().unwrap();
    let _guard = CwdGuard::capture();

    #[derive(Default)]
    struct CdRecorder(Vec<(String, String)>);
    impl RuntimeHooks for CdRecorder {
        fn on_cd(&mut self, old_cwd: &str, new_cwd: &str) {
            self.0.push((old_cwd.to_string(), new_cwd.to_string()));
        }
    }

    let tmp = std::env::temp_dir();
    let reg = BuiltinRegistry::new();
    let mut env = InMemoryEnv::new();
    env.set_exported("HOME".to_string(), tmp.to_string_lossy().into_owned());
    let mut jobs = JobTable::new();
    let mut cache = PathCache::new();
    let mut hooks = CdRecorder::default();
    let mut meta = NoopMetaPorts;

    let (res, _, err) = run(
        &reg,
        "cd",
        &[],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert!(err.is_empty());
    assert_eq!(res.unwrap().unwrap(), BuiltinOutcome::Continue(0));
    assert_eq!(hooks.0.len(), 1);

    let (res_pwd, out_pwd, _) = run(
        &reg,
        "pwd",
        &[],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res_pwd.unwrap().unwrap(), BuiltinOutcome::Continue(0));
    assert_eq!(
        PathBuf::from(out_pwd.trim()),
        std::fs::canonicalize(&tmp).unwrap()
    );

    let (res_back, out_back, _) = run(
        &reg,
        "cd",
        &["-"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res_back.unwrap().unwrap(), BuiltinOutcome::Continue(0));
    assert!(!out_back.trim().is_empty());
}

#[test]
fn cd_reports_missing_dir_and_tilde_without_home() {
    let _lock = CWD_LOCK.lock().unwrap();
    let _guard = CwdGuard::capture();

    let reg = BuiltinRegistry::new();
    let mut env = InMemoryEnv::new();
    let mut jobs = JobTable::new();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let mut meta = NoopMetaPorts;

    let (res, _, err) = run(
        &reg,
        "cd",
        &["~/sub"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res.unwrap().unwrap(), BuiltinOutcome::Continue(1));
    assert!(err.contains("HOME"));

    let (res2, _, err2) = run(
        &reg,
        "cd",
        &["/no_such_dimash_dir_12345"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res2.unwrap().unwrap(), BuiltinOutcome::Continue(1));
    assert!(!err2.is_empty());
}

#[test]
fn export_unset_alias_and_unalias_manage_env() {
    let reg = BuiltinRegistry::new();
    let mut env = InMemoryEnv::new();
    let mut jobs = JobTable::new();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let mut meta = NoopMetaPorts;

    run(
        &reg,
        "export",
        &["FOO=bar", "AAA=1"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    let (res, out, _) = run(
        &reg,
        "export",
        &[],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res.unwrap().unwrap(), BuiltinOutcome::Continue(0));
    assert_eq!(out, "AAA=1\nFOO=bar\n");

    let (res_bad, _, err_bad) = run(
        &reg,
        "export",
        &["1INVALID=x"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res_bad.unwrap().unwrap(), BuiltinOutcome::Continue(1));
    assert!(!err_bad.is_empty());

    run(
        &reg,
        "unset",
        &["FOO"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert!(env.get_var("FOO").is_none());

    run(
        &reg,
        "alias",
        &["ll=ls -la"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    let (_, alias_out, _) = run(
        &reg,
        "alias",
        &["ll"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(alias_out, "ll='ls -la'\n");

    let (res_un, _, _) = run(
        &reg,
        "unalias",
        &["ll"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res_un.unwrap().unwrap(), BuiltinOutcome::Continue(0));
    let (res_miss, _, _) = run(
        &reg,
        "unalias",
        &["ll"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res_miss.unwrap().unwrap(), BuiltinOutcome::Continue(1));
}

#[test]
fn status_builtins_exit_true_false() {
    let reg = BuiltinRegistry::new();
    let mut env = InMemoryEnv::new();
    let mut jobs = JobTable::new();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let mut meta = NoopMetaPorts;

    assert_eq!(
        run(
            &reg,
            "true",
            &[],
            &mut env,
            &mut jobs,
            &mut cache,
            &mut hooks,
            &mut meta,
            7
        )
        .0
        .unwrap()
        .unwrap(),
        BuiltinOutcome::Continue(0)
    );
    assert_eq!(
        run(
            &reg,
            "false",
            &[],
            &mut env,
            &mut jobs,
            &mut cache,
            &mut hooks,
            &mut meta,
            0
        )
        .0
        .unwrap()
        .unwrap(),
        BuiltinOutcome::Continue(1)
    );
    assert_eq!(
        run(
            &reg,
            "exit",
            &[],
            &mut env,
            &mut jobs,
            &mut cache,
            &mut hooks,
            &mut meta,
            9
        )
        .0
        .unwrap()
        .unwrap(),
        BuiltinOutcome::Exit(9)
    );
    assert_eq!(
        run(
            &reg,
            "exit",
            &["42"],
            &mut env,
            &mut jobs,
            &mut cache,
            &mut hooks,
            &mut meta,
            0
        )
        .0
        .unwrap()
        .unwrap(),
        BuiltinOutcome::Exit(42)
    );
    let (res_bad, _, err) = run(
        &reg,
        "exit",
        &["abc"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res_bad.unwrap().unwrap(), BuiltinOutcome::Exit(2));
    assert!(!err.is_empty());
}

#[test]
fn jobs_fg_bg_handle_listing_and_missing_jobs() {
    let reg = BuiltinRegistry::new();
    let mut env = InMemoryEnv::new();
    let mut jobs = JobTable::new();
    jobs.add(100, vec![100], "sleep 10", true, JobState::Running);
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let mut meta = NoopMetaPorts;

    let (res, out, _) = run(
        &reg,
        "jobs",
        &[],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res.unwrap().unwrap(), BuiltinOutcome::Continue(0));
    assert!(out.contains("sleep 10"));

    let (res_fg, _, err_fg) = run(
        &reg,
        "fg",
        &["%99"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res_fg.unwrap().unwrap(), BuiltinOutcome::Continue(1));
    assert!(!err_fg.is_empty());

    let (res_bg, _, err_bg) = run(
        &reg,
        "bg",
        &["99"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res_bg.unwrap().unwrap(), BuiltinOutcome::Continue(1));
    assert!(!err_bg.is_empty());
}

#[test]
fn meta_builtins_delegate_to_ports_and_noop_ports() {
    let reg = BuiltinRegistry::new();
    let mut env = InMemoryEnv::new();
    let mut jobs = JobTable::new();
    let mut cache = PathCache::new();
    let mut hooks = NoopRuntimeHooks;
    let mut meta = MockMetaPorts::default();

    for name in ["history", "guard", "report", "context"] {
        let (res, out, _) = run(
            &reg,
            name,
            &["arg1"],
            &mut env,
            &mut jobs,
            &mut cache,
            &mut hooks,
            &mut meta,
            0,
        );
        assert_eq!(res.unwrap().unwrap(), BuiltinOutcome::Continue(0));
        assert!(out.contains(&format!("mock-{name}")));
    }
    assert_eq!(
        meta.called,
        vec!["history:arg1", "guard:arg1", "report:arg1", "context:arg1"]
    );

    let mut noop = NoopMetaPorts;
    let (res_noop, out_noop, _) = run(
        &reg,
        "history",
        &[],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut noop,
        0,
    );
    assert_eq!(res_noop.unwrap().unwrap(), BuiltinOutcome::Continue(1));
    assert!(out_noop.contains("не подключён"));
}

#[test]
fn custom_builtin_hook_overrides_standard_and_adds_new() {
    let reg = BuiltinRegistry::new();
    let mut env = InMemoryEnv::new();
    let mut jobs = JobTable::new();
    let mut cache = PathCache::new();
    let mut hooks = CustomBuiltinHook::default();
    let mut meta = NoopMetaPorts;

    let (res1, _, _) = run(
        &reg,
        "pwd",
        &["x"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res1.unwrap().unwrap(), BuiltinOutcome::Continue(77));

    let (res2, _, _) = run(
        &reg,
        "lua_cmd",
        &["y"],
        &mut env,
        &mut jobs,
        &mut cache,
        &mut hooks,
        &mut meta,
        0,
    );
    assert_eq!(res2.unwrap().unwrap(), BuiltinOutcome::Continue(77));

    assert_eq!(hooks.calls.len(), 2);
}
