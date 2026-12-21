//! Модульные тесты явного моста к `/bin/sh -c`.

use dimash_syntax::Span;

use super::{LEGACY_SHELL_PATH, run_legacy_sh};
use crate::error::EvalError;
use crate::executor::{CommandExecutor, CommandOutput, CommandRequest};
use crate::scope::ScopeStack;
use crate::value::EvalValue;

#[derive(Default)]
struct RecordingExecutor {
    script: Option<String>,
    args: Vec<String>,
    env: Vec<(String, String)>,
    cwd: Option<String>,
}

impl CommandExecutor for RecordingExecutor {
    fn execute(&mut self, _request: &CommandRequest) -> Result<CommandOutput, EvalError> {
        Ok(CommandOutput {
            exit_code: 0,
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }

    fn execute_legacy_sh(
        &mut self,
        script: &str,
        args: &[String],
        env: &[(String, String)],
        cwd: Option<&str>,
        _span: Span,
    ) -> Result<CommandOutput, EvalError> {
        self.script = Some(script.to_owned());
        self.args = args.to_vec();
        self.env = env.to_vec();
        self.cwd = cwd.map(str::to_owned);
        Ok(CommandOutput {
            exit_code: 0,
            stdout: b"legacy-ok\n".to_vec(),
            stderr: Vec::new(),
        })
    }
}

#[test]
fn legacy_bridge_forwards_script_args_cwd_and_exported_env() {
    assert_eq!(LEGACY_SHELL_PATH, "/bin/sh");
    let mut scope = ScopeStack::new();
    scope.define_local("LOCAL_ONLY", EvalValue::Str("secret".into()));
    scope.export("EXPORTED", Some(EvalValue::Str("visible".into())));
    let mut exec = RecordingExecutor::default();
    let args = vec!["one".into(), "two".into()];

    let out = run_legacy_sh(
        &mut exec,
        &scope,
        "echo \"$1\"",
        &args,
        Some("/tmp"),
        Span::new(0, 10),
    )
    .expect("legacy run");

    assert_eq!(out.exit_code, 0);
    assert_eq!(out.stdout, b"legacy-ok\n");
    assert_eq!(exec.script.as_deref(), Some("echo \"$1\""));
    assert_eq!(exec.args, args);
    assert_eq!(exec.cwd.as_deref(), Some("/tmp"));
    assert!(exec.env.contains(&("EXPORTED".into(), "visible".into())));
    assert!(!exec.env.iter().any(|(k, _)| k == "LOCAL_ONLY"));
}
