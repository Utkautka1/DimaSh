//! Модульные тесты поведения [`NoopEvalHooks`].

use dimash_syntax::Span;

use crate::error::{EvalError, EvalErrorCode, EvalErrorKind};

use super::{EvalHooks, NoopEvalHooks};

#[test]
fn noop_hooks_preserve_default_behavior() {
    let mut hooks = NoopEvalHooks;
    let span = Span::empty(0);
    let err = EvalError::new(
        EvalErrorCode::UndefinedVariable,
        EvalErrorKind::Variable,
        "missing x",
        span,
    );

    assert_eq!(hooks.on_eval_start("let", span), Ok(()));
    hooks.on_eval_error(&err);
    assert_eq!(hooks.on_var_missing("x", span), None);
    assert_eq!(hooks.strict_errors_override(), None);
    assert!(hooks.call_external_fn("ext", &[], span).is_none());
}
