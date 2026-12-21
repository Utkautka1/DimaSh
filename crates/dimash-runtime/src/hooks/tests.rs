//! Модульные тесты контракта [`RuntimeHooks`] и реализации [`NoopRuntimeHooks`].

use super::*;
use crate::error::RuntimeErrorKind;

#[derive(Default)]
struct RecordingHooks {
    preexec_calls: Vec<String>,
    postexec_calls: Vec<(String, i32, u64)>,
    cd_calls: Vec<(String, String)>,
    block_cmd: Option<String>,
}

impl RuntimeHooks for RecordingHooks {
    fn preexec(&mut self, ctx: &ExecContext<'_>) -> Result<(), RuntimeError> {
        self.preexec_calls.push(ctx.name.to_string());
        if self.block_cmd.as_deref() == Some(ctx.name) {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Cancelled,
                "запуск отменён хуком preexec",
            ));
        }
        Ok(())
    }

    fn postexec(&mut self, ctx: &PostExecContext<'_>) {
        self.postexec_calls
            .push((ctx.name.to_string(), ctx.exit_code, ctx.duration_ms));
    }

    fn on_cd(&mut self, old_cwd: &str, new_cwd: &str) {
        self.cd_calls
            .push((old_cwd.to_string(), new_cwd.to_string()));
    }

    fn has_custom_builtin(&self, name: &str) -> bool {
        name == "hello"
    }

    fn call_custom_builtin(
        &mut self,
        name: &str,
        _args: &[String],
    ) -> Option<Result<i32, RuntimeError>> {
        (name == "hello").then_some(Ok(42))
    }
}

#[test]
fn noop_hooks_allow_execution_and_have_no_builtins() {
    let mut hooks = NoopRuntimeHooks;
    let exec_ctx = ExecContext {
        name: "ls",
        args: &[],
        cwd: "/tmp",
        env: &[],
        background: false,
    };
    let post_ctx = PostExecContext {
        name: "ls",
        args: &[],
        exit_code: 0,
        duration_ms: 5,
    };

    assert!(hooks.preexec(&exec_ctx).is_ok());
    hooks.postexec(&post_ctx);
    hooks.on_cd("/a", "/b");
    assert!(!hooks.has_custom_builtin("hello"));
    assert!(hooks.call_custom_builtin("hello", &[]).is_none());
}

#[test]
fn recording_hooks_capture_lifecycle_events() {
    let mut hooks = RecordingHooks::default();
    let args = vec!["-la".to_string()];
    let env = vec![("PATH".to_string(), "/bin".to_string())];
    let exec_ctx = ExecContext {
        name: "ls",
        args: &args,
        cwd: "/tmp",
        env: &env,
        background: true,
    };

    assert!(hooks.preexec(&exec_ctx).is_ok());
    hooks.postexec(&PostExecContext {
        name: "ls",
        args: &args,
        exit_code: 0,
        duration_ms: 12,
    });
    hooks.on_cd("/tmp", "/var");

    assert_eq!(hooks.preexec_calls, vec!["ls"]);
    assert_eq!(hooks.postexec_calls, vec![("ls".to_string(), 0, 12)]);
    assert_eq!(
        hooks.cd_calls,
        vec![("/tmp".to_string(), "/var".to_string())]
    );
}

#[test]
fn preexec_hook_can_cancel_command() {
    let mut hooks = RecordingHooks {
        block_cmd: Some("rm".to_string()),
        ..Default::default()
    };
    let exec_ctx = ExecContext {
        name: "rm",
        args: &[],
        cwd: "/",
        env: &[],
        background: false,
    };

    let err = hooks.preexec(&exec_ctx).unwrap_err();
    assert_eq!(err.kind, RuntimeErrorKind::Cancelled);
    assert_eq!(err.exit_code(), 130);
}

#[test]
fn custom_builtin_hook_dispatches_registered_name() {
    let mut hooks = RecordingHooks::default();
    assert!(hooks.has_custom_builtin("hello"));
    assert!(!hooks.has_custom_builtin("unknown"));
    assert_eq!(hooks.call_custom_builtin("hello", &[]), Some(Ok(42)));
    assert!(hooks.call_custom_builtin("unknown", &[]).is_none());
}
