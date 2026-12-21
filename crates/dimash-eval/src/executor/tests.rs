//! Модульные тесты контракта `CommandExecutor` и реализаций по умолчанию.

use dimash_syntax::Span;

use super::{
    CommandExecutor, CommandOutput, CommandRequest, RedirectSpec, RedirectSpecKind,
    RedirectSpecTarget,
};
use crate::error::EvalError;

#[derive(Default)]
struct RecordingExecutor {
    requests: Vec<CommandRequest>,
}

impl CommandExecutor for RecordingExecutor {
    fn execute(&mut self, request: &CommandRequest) -> Result<CommandOutput, EvalError> {
        self.requests.push(request.clone());
        Ok(CommandOutput {
            exit_code: self.requests.len() as i32 - 1,
            stdout: request.name.as_bytes().to_vec(),
            stderr: Vec::new(),
        })
    }
}

fn simple_request(name: &str) -> CommandRequest {
    CommandRequest {
        name: name.into(),
        args: Vec::new(),
        env: Vec::new(),
        redirects: vec![RedirectSpec {
            kind: RedirectSpecKind::Write,
            target: RedirectSpecTarget::Path("out.txt".into()),
            span: Span::empty(0),
        }],
        background: false,
        capture_stdout: false,
        span: Span::empty(0),
    }
}

#[test]
fn default_pipeline_runs_stages_and_returns_last_output() {
    let mut exec = RecordingExecutor::default();
    let empty = exec.execute_pipeline(&[]).unwrap();
    assert_eq!(empty, CommandOutput::default());

    let out = exec
        .execute_pipeline(&[simple_request("cat"), simple_request("wc")])
        .unwrap();
    assert_eq!(exec.requests.len(), 2);
    assert_eq!(out.exit_code, 1);
    assert_eq!(out.stdout, b"wc");
}

#[test]
fn default_legacy_sh_builds_bin_sh_request() {
    let mut exec = RecordingExecutor::default();
    let args = vec!["one".into(), "two".into()];
    let env = vec![("FOO".into(), "bar".into())];
    let out = exec
        .execute_legacy_sh("echo $1", &args, &env, Some("/tmp"), Span::new(1, 8))
        .unwrap();

    assert_eq!(out.stdout, b"/bin/sh");
    let req = &exec.requests[0];
    assert_eq!(req.name, "/bin/sh");
    assert_eq!(req.args, vec!["-c", "echo $1", "dimash-sh", "one", "two"]);
    assert_eq!(req.env, env);
    assert!(req.capture_stdout);
    assert_eq!(req.span, Span::new(1, 8));
}
