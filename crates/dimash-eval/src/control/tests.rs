//! Модульные тесты управляющих конструкций и модели выполнения `control`.

use dimash_syntax::parse_source;

use crate::error::{EvalError, EvalErrorCode};
use crate::executor::{CommandExecutor, CommandOutput, CommandRequest};
use crate::hooks::NoopEvalHooks;
use crate::value::EvalValue;

use super::{EvalConfig, Evaluator, evaluate_program};

/// Простой тестовый исполнитель с журналом запущенных команд.
#[derive(Default)]
struct RecordingExecutor {
    calls: Vec<CommandRequest>,
    fail_on: Vec<String>,
}

impl CommandExecutor for RecordingExecutor {
    fn execute(&mut self, request: &CommandRequest) -> Result<CommandOutput, EvalError> {
        self.calls.push(request.clone());
        let code = if self.fail_on.contains(&request.name) {
            7
        } else {
            0
        };
        Ok(CommandOutput {
            exit_code: code,
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

#[test]
fn top_level_return_and_break_error() {
    let parsed = parse_source("return 42");
    let res = evaluate_program(
        &parsed.program,
        RecordingExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    )
    .unwrap();
    assert_eq!(res, EvalValue::Int(42));

    let bad = parse_source("break");
    let err = evaluate_program(
        &bad.program,
        RecordingExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    )
    .unwrap_err();
    assert_eq!(err.code, EvalErrorCode::InvalidControlFlow);
}

#[test]
fn alias_and_user_function_in_command_position() {
    let parsed = parse_source("ll a b");
    let mut eval = Evaluator::new(
        RecordingExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.aliases.set("ll", "ls -la");
    eval.eval_program(&parsed.program).unwrap();
    assert_eq!(eval.executor.calls[0].name, "ls");
    assert_eq!(eval.executor.calls[0].args, vec!["-la", "a", "b"]);
}

#[test]
fn pipeline_invokes_all_stages() {
    let parsed = parse_source("echo hi | cat | wc");
    let mut eval = Evaluator::new(
        RecordingExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.eval_program(&parsed.program).unwrap();
    let names: Vec<&str> = eval
        .executor
        .calls
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, vec!["echo", "cat", "wc"]);
}

#[test]
fn try_catch_recovers_from_command_failure() {
    let parsed = parse_source("try { fail } catch err { return err }");
    let exec = RecordingExecutor {
        calls: Vec::new(),
        fail_on: vec!["fail".into()],
    };
    let val =
        evaluate_program(&parsed.program, exec, NoopEvalHooks, EvalConfig::default()).unwrap();
    match val {
        EvalValue::Map(map) => {
            assert_eq!(map.get("exit_code"), Some(&EvalValue::Int(7)));
            assert!(matches!(map.get("message"), Some(EvalValue::Str(s)) if s.contains("fail")));
        }
        other => panic!("expected error map from catch block, got {other:?}"),
    }
}
