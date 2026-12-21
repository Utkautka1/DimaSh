//! Модульные тесты вычисления выражений `expr`.

use dimash_syntax::ast::{BinaryOp, UnaryOp};
use dimash_syntax::{Expr, Span};

use crate::error::{EvalError, EvalErrorCode};
use crate::executor::{CommandExecutor, CommandOutput, CommandRequest};
use crate::expand::MAX_SUBST_BYTES;
use crate::hooks::{EvalHooks, NoopEvalHooks};
use crate::scope::ScopeStack;
use crate::value::EvalValue;

use super::{ExprContext, eval_expr};

/// Тестовый исполнитель, возвращающий заранее заданный stdout.
struct EchoMock {
    calls: usize,
    output: Vec<u8>,
}

impl CommandExecutor for EchoMock {
    fn execute(&mut self, _req: &CommandRequest) -> Result<CommandOutput, EvalError> {
        self.calls += 1;
        Ok(CommandOutput {
            exit_code: 0,
            stdout: self.output.clone(),
            stderr: Vec::new(),
        })
    }
}

/// Тестовый хук с одной внешней функцией `double` и подстановкой отсутствующей переменной.
struct StubHooks;

impl EvalHooks for StubHooks {
    fn on_var_missing(&mut self, name: &str, _span: Span) -> Option<EvalValue> {
        (name == "fallback").then_some(EvalValue::Int(99))
    }

    fn call_external_fn(
        &mut self,
        name: &str,
        args: &[EvalValue],
        _span: Span,
    ) -> Option<Result<EvalValue, EvalError>> {
        if name == "double" {
            if let Some(EvalValue::Int(n)) = args.first() {
                return Some(Ok(EvalValue::Int(n * 2)));
            }
        }
        None
    }
}

fn s() -> Span {
    Span::new(0, 0)
}

#[test]
fn evals_literals_and_vars() {
    let mut scope = ScopeStack::new();
    scope.define_local("x", EvalValue::Int(42));
    let mut exec = EchoMock {
        calls: 0,
        output: Vec::new(),
    };
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExprContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: true,
        max_subst_bytes: MAX_SUBST_BYTES,
    };

    assert_eq!(
        eval_expr(
            &Expr::Int {
                value: 7,
                span: s()
            },
            &mut ctx
        )
        .unwrap(),
        EvalValue::Int(7)
    );
    assert_eq!(
        eval_expr(
            &Expr::Float {
                value: 1.5,
                span: s()
            },
            &mut ctx
        )
        .unwrap(),
        EvalValue::Float(1.5)
    );
    assert_eq!(
        eval_expr(
            &Expr::Bool {
                value: true,
                span: s()
            },
            &mut ctx
        )
        .unwrap(),
        EvalValue::Bool(true)
    );
    assert_eq!(
        eval_expr(
            &Expr::Str {
                value: "hi".into(),
                span: s()
            },
            &mut ctx
        )
        .unwrap(),
        EvalValue::Str("hi".into())
    );
    assert_eq!(
        eval_expr(&Expr::Null { span: s() }, &mut ctx).unwrap(),
        EvalValue::Null
    );
    assert_eq!(
        eval_expr(
            &Expr::Var {
                name: "x".into(),
                span: s()
            },
            &mut ctx
        )
        .unwrap(),
        EvalValue::Int(42)
    );
}

#[test]
fn undefined_var_respects_flag_and_hook() {
    let scope = ScopeStack::new();
    let mut exec = EchoMock {
        calls: 0,
        output: Vec::new(),
    };
    let mut hooks = StubHooks;
    let mut ctx = ExprContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: true,
        max_subst_bytes: MAX_SUBST_BYTES,
    };

    let from_hook = eval_expr(
        &Expr::Var {
            name: "fallback".into(),
            span: s(),
        },
        &mut ctx,
    )
    .unwrap();
    assert_eq!(from_hook, EvalValue::Int(99));

    let err = eval_expr(
        &Expr::Var {
            name: "missing".into(),
            span: s(),
        },
        &mut ctx,
    )
    .unwrap_err();
    assert_eq!(err.code, EvalErrorCode::UndefinedVariable);

    ctx.unset_var_is_error = false;
    assert_eq!(
        eval_expr(
            &Expr::Var {
                name: "missing".into(),
                span: s()
            },
            &mut ctx
        )
        .unwrap(),
        EvalValue::Null
    );
}

#[test]
fn binary_short_circuits_and_or() {
    let scope = ScopeStack::new();
    let mut exec = EchoMock {
        calls: 0,
        output: b"boom\n".to_vec(),
    };
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExprContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: true,
        max_subst_bytes: MAX_SUBST_BYTES,
    };

    let div_zero = Expr::Binary {
        op: BinaryOp::Div,
        left: Box::new(Expr::Int {
            value: 1,
            span: s(),
        }),
        right: Box::new(Expr::Int {
            value: 0,
            span: s(),
        }),
        span: s(),
    };
    let and_expr = Expr::Binary {
        op: BinaryOp::And,
        left: Box::new(Expr::Bool {
            value: false,
            span: s(),
        }),
        right: Box::new(div_zero.clone()),
        span: s(),
    };
    let or_expr = Expr::Binary {
        op: BinaryOp::Or,
        left: Box::new(Expr::Bool {
            value: true,
            span: s(),
        }),
        right: Box::new(div_zero),
        span: s(),
    };

    assert_eq!(
        eval_expr(&and_expr, &mut ctx).unwrap(),
        EvalValue::Bool(false)
    );
    assert_eq!(
        eval_expr(&or_expr, &mut ctx).unwrap(),
        EvalValue::Bool(true)
    );
}

#[test]
fn unary_and_indexing_work() {
    let scope = ScopeStack::new();
    let mut exec = EchoMock {
        calls: 0,
        output: Vec::new(),
    };
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExprContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: true,
        max_subst_bytes: MAX_SUBST_BYTES,
    };

    let neg = Expr::Unary {
        op: UnaryOp::Neg,
        expr: Box::new(Expr::Int {
            value: 5,
            span: s(),
        }),
        span: s(),
    };
    assert_eq!(eval_expr(&neg, &mut ctx).unwrap(), EvalValue::Int(-5));

    let list_idx = Expr::Index {
        target: Box::new(Expr::List {
            items: vec![
                Expr::Int {
                    value: 10,
                    span: s(),
                },
                Expr::Int {
                    value: 20,
                    span: s(),
                },
            ],
            span: s(),
        }),
        index: Box::new(Expr::Int {
            value: 1,
            span: s(),
        }),
        span: s(),
    };
    assert_eq!(eval_expr(&list_idx, &mut ctx).unwrap(), EvalValue::Int(20));

    let oob = Expr::Index {
        target: Box::new(Expr::List {
            items: vec![],
            span: s(),
        }),
        index: Box::new(Expr::Int {
            value: 0,
            span: s(),
        }),
        span: s(),
    };
    assert_eq!(
        eval_expr(&oob, &mut ctx).unwrap_err().code,
        EvalErrorCode::IndexOutOfBounds
    );

    let map_idx = Expr::Index {
        target: Box::new(Expr::Record {
            fields: vec![(
                "k".into(),
                Expr::Str {
                    value: "v".into(),
                    span: s(),
                },
            )],
            span: s(),
        }),
        index: Box::new(Expr::Str {
            value: "k".into(),
            span: s(),
        }),
        span: s(),
    };
    assert_eq!(
        eval_expr(&map_idx, &mut ctx).unwrap(),
        EvalValue::Str("v".into())
    );

    let map_miss = Expr::Index {
        target: Box::new(Expr::Record {
            fields: vec![],
            span: s(),
        }),
        index: Box::new(Expr::Str {
            value: "missing".into(),
            span: s(),
        }),
        span: s(),
    };
    assert_eq!(eval_expr(&map_miss, &mut ctx).unwrap(), EvalValue::Null);

    let str_idx = Expr::Index {
        target: Box::new(Expr::Str {
            value: "abc".into(),
            span: s(),
        }),
        index: Box::new(Expr::Int {
            value: 1,
            span: s(),
        }),
        span: s(),
    };
    assert_eq!(
        eval_expr(&str_idx, &mut ctx).unwrap(),
        EvalValue::Str("b".into())
    );
}

#[test]
fn external_call_and_cmd_subst() {
    let scope = ScopeStack::new();
    let mut exec = EchoMock {
        calls: 0,
        output: b"hello\n".to_vec(),
    };
    let mut hooks = StubHooks;
    let mut ctx = ExprContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: true,
        max_subst_bytes: MAX_SUBST_BYTES,
    };

    let call = Expr::Call {
        callee: Box::new(Expr::Var {
            name: "double".into(),
            span: s(),
        }),
        args: vec![Expr::Int {
            value: 21,
            span: s(),
        }],
        span: s(),
    };
    assert_eq!(eval_expr(&call, &mut ctx).unwrap(), EvalValue::Int(42));

    let missing_call = Expr::Call {
        callee: Box::new(Expr::Var {
            name: "nope".into(),
            span: s(),
        }),
        args: vec![],
        span: s(),
    };
    assert_eq!(
        eval_expr(&missing_call, &mut ctx).unwrap_err().code,
        EvalErrorCode::UndefinedFunction
    );

    let subst = Expr::CmdSubst {
        raw: "echo hi".into(),
        span: s(),
    };
    assert_eq!(
        eval_expr(&subst, &mut ctx).unwrap(),
        EvalValue::Str("hello".into())
    );
    assert_eq!(exec.calls, 1);
}
