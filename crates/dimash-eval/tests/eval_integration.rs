//! Интеграционные тесты полного цикла `dimash_syntax::parse_source` -> `dimash_eval`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use dimash_eval::{
    CommandExecutor, CommandOutput, CommandRequest, EvalConfig, EvalError, EvalErrorCode,
    EvalHooks, EvalValue, Evaluator, NoopEvalHooks, evaluate_program,
};
use dimash_syntax::{Span, parse_source};

/// Детерминированный мок-исполнитель для проверки запросов и имитации сбоев.
#[derive(Default)]
struct MockExecutor {
    calls: Vec<CommandRequest>,
    exit_codes: BTreeMap<String, i32>,
    stdouts: BTreeMap<String, Vec<u8>>,
}

impl MockExecutor {
    fn failing(cmd: &str, code: i32) -> Self {
        let mut mock = Self::default();
        mock.exit_codes.insert(cmd.to_owned(), code);
        mock
    }

    fn command_names(&self) -> Vec<&str> {
        self.calls.iter().map(|c| c.name.as_str()).collect()
    }
}

impl CommandExecutor for MockExecutor {
    fn execute(&mut self, request: &CommandRequest) -> Result<CommandOutput, EvalError> {
        self.calls.push(request.clone());
        let exit_code = self.exit_codes.get(&request.name).copied().unwrap_or(0);
        let stdout = self.stdouts.get(&request.name).cloned().unwrap_or_default();
        Ok(CommandOutput {
            exit_code,
            stdout,
            stderr: Vec::new(),
        })
    }
}

/// Тестовый хук, проверяющий перехват старта, ошибок, переменных и внешних функций.
#[derive(Default)]
struct RecordingHooks {
    started: Vec<String>,
    errors: Vec<EvalErrorCode>,
    abort_on: Option<String>,
}

impl EvalHooks for RecordingHooks {
    fn on_eval_start(&mut self, stmt_kind: &str, _span: Span) -> Result<(), String> {
        self.started.push(stmt_kind.to_owned());
        if self.abort_on.as_deref() == Some(stmt_kind) {
            return Err("aborted by hook".to_owned());
        }
        Ok(())
    }

    fn on_eval_error(&mut self, error: &EvalError) {
        self.errors.push(error.code);
    }

    fn on_var_missing(&mut self, name: &str, _span: Span) -> Option<EvalValue> {
        (name == "hook_var").then(|| EvalValue::Str("from-hook".to_owned()))
    }

    fn call_external_fn(
        &mut self,
        name: &str,
        args: &[EvalValue],
        _span: Span,
    ) -> Option<Result<EvalValue, EvalError>> {
        if name == "add_one" {
            if let Some(EvalValue::Int(n)) = args.first() {
                return Some(Ok(EvalValue::Int(n + 1)));
            }
        }
        None
    }
}

fn parse_ok(src: &str) -> dimash_syntax::Program {
    let parsed = parse_source(src);
    assert!(
        parsed.diagnostics.is_empty(),
        "unexpected parse diagnostics for `{src}`: {:?}",
        parsed.diagnostics
    );
    parsed.program
}

#[test]
fn strict_error_aborts_block_before_next_command() {
    let prog = parse_ok("first\nfail\nnever");
    let mut eval = Evaluator::new(
        MockExecutor::failing("fail", 42),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    let err = eval.eval_program(&prog).unwrap_err();
    assert_eq!(err.code, EvalErrorCode::CommandFailed);
    assert_eq!(err.exit_code, 42);
    assert_eq!(eval.executor.command_names(), vec!["first", "fail"]);
}

#[test]
fn try_catch_exposes_exit_code_and_message() {
    let prog = parse_ok("try { fail } catch err { return err }");
    let exec = MockExecutor::failing("fail", 13);
    let result = evaluate_program(&prog, exec, NoopEvalHooks, EvalConfig::default()).unwrap();
    match result {
        EvalValue::Map(map) => {
            assert_eq!(map.get("exit_code"), Some(&EvalValue::Int(13)));
            assert!(
                matches!(map.get("message"), Some(EvalValue::Str(msg)) if msg.contains("fail"))
            );
        }
        other => panic!("expected map from catch block, got {other:?}"),
    }
}

#[test]
fn or_runs_fallback_without_aborting_following_stmt() {
    let prog = parse_ok("fail || fallback\nafter");
    let mut eval = Evaluator::new(
        MockExecutor::failing("fail", 1),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.eval_program(&prog).unwrap();
    assert_eq!(
        eval.executor.command_names(),
        vec!["fail", "fallback", "after"]
    );
}

#[test]
fn and_skips_right_without_aborting_following_stmt() {
    let prog = parse_ok("fail && skipped\nafter");
    let mut eval = Evaluator::new(
        MockExecutor::failing("fail", 2),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.eval_program(&prog).unwrap();
    assert_eq!(eval.executor.command_names(), vec!["fail", "after"]);
}

#[test]
fn scope_isolates_let_and_exports_to_child_env() {
    let prog = parse_ok(
        "if true { let secret = 1 }\nfn mk() { let inner = 2 }\nmk()\nexport APP_MODE=prod\nrun_app",
    );
    let mut eval = Evaluator::new(
        MockExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.eval_program(&prog).unwrap();
    assert!(eval.scope.get("secret").is_none());
    assert!(eval.scope.get("inner").is_none());
    assert_eq!(eval.executor.calls.len(), 1);
    assert!(
        eval.executor.calls[0]
            .env
            .contains(&("APP_MODE".to_owned(), "prod".to_owned()))
    );
}

#[test]
fn recursive_function_hits_max_call_depth_with_stack_trace() {
    let prog =
        parse_ok("fn loop_forever(n) { return loop_forever(n + 1) }\nreturn loop_forever(0)");
    let cfg = EvalConfig {
        max_call_depth: 8,
        ..EvalConfig::default()
    };
    let err = evaluate_program(&prog, MockExecutor::default(), NoopEvalHooks, cfg).unwrap_err();
    assert_eq!(err.code, EvalErrorCode::MaxCallDepthExceeded);
    assert_eq!(err.stack_trace.len(), 8);
    assert!(
        err.stack_trace
            .iter()
            .all(|f| f.function_name == "loop_forever")
    );
}

#[test]
fn cyclic_aliases_fail_with_cycle_error() {
    let prog = parse_ok("a");
    let mut eval = Evaluator::new(
        MockExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.aliases.set("a", "b");
    eval.aliases.set("b", "a");
    let err = eval.eval_program(&prog).unwrap_err();
    assert_eq!(err.code, EvalErrorCode::AliasCycleDetected);
}

#[test]
fn no_word_splitting_for_quoted_and_var_args() {
    let prog = parse_ok("let msg = \"one two three\"\necho \"a b\"\necho $msg");
    let mut eval = Evaluator::new(
        MockExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.eval_program(&prog).unwrap();
    assert_eq!(eval.executor.calls[0].args, vec!["a b"]);
    assert_eq!(eval.executor.calls[1].args, vec!["one two three"]);
}

#[test]
fn quoted_wildcards_never_glob() {
    let prog = parse_ok("echo \"*.rs\"");
    let mut eval = Evaluator::new(
        MockExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.eval_program(&prog).unwrap();
    assert_eq!(eval.executor.calls[0].args, vec!["*.rs"]);
}

#[test]
fn hooks_intercept_start_error_var_and_external_fn() {
    let prog = parse_ok("return [hook_var, add_one(41)]");
    let mut eval = Evaluator::new(
        MockExecutor::default(),
        RecordingHooks::default(),
        EvalConfig::default(),
    );
    let val = eval.eval_program(&prog).unwrap();
    assert_eq!(
        val,
        EvalValue::List(vec![
            EvalValue::Str("from-hook".to_owned()),
            EvalValue::Int(42),
        ])
    );
    assert!(!eval.hooks.started.is_empty());

    let abort_prog = parse_ok("echo hi");
    let abort_hooks = RecordingHooks {
        abort_on: Some("command".to_owned()),
        ..RecordingHooks::default()
    };
    let mut abort_eval =
        Evaluator::new(MockExecutor::default(), abort_hooks, EvalConfig::default());
    let err = abort_eval.eval_program(&abort_prog).unwrap_err();
    assert_eq!(err.code, EvalErrorCode::HookAborted);
    assert!(
        abort_eval
            .hooks
            .errors
            .contains(&EvalErrorCode::HookAborted)
    );
}

#[test]
fn loops_break_continue_and_match_with_guard() {
    let for_prog = parse_ok(
        "for item in [1, 2, 3, 4] {\n  if item == 2 { continue }\n  if item == 4 { break }\n  echo $item\n}",
    );
    let mut eval = Evaluator::new(
        MockExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    );
    eval.eval_program(&for_prog).unwrap();
    let seen: Vec<&str> = eval
        .executor
        .calls
        .iter()
        .map(|c| c.args[0].as_str())
        .collect();
    assert_eq!(seen, vec!["1", "3"]);

    let while_prog = parse_ok("while false { echo never }\nreturn 7");
    let val = evaluate_program(
        &while_prog,
        MockExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    )
    .unwrap();
    assert_eq!(val, EvalValue::Int(7));

    let match_prog = parse_ok(
        "let n = 10\nmatch n {\n  x if x > 20 => { return \"big\" }\n  x if x > 5 => { return \"mid\" }\n  _ => { return \"small\" }\n}",
    );
    let matched = evaluate_program(
        &match_prog,
        MockExecutor::default(),
        NoopEvalHooks,
        EvalConfig::default(),
    )
    .unwrap();
    assert_eq!(matched, EvalValue::Str("mid".to_owned()));
}
