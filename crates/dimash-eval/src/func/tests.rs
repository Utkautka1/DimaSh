//! Модульные тесты таблицы функций и ограничителя глубины вызовов.

use dimash_syntax::{Block, Span};

use super::{CallDepthGuard, FunctionDef, FunctionTable, MAX_CALL_DEPTH};
use crate::error::{EvalErrorCode, EvalErrorKind};

fn sample_fn(name: &str) -> FunctionDef {
    FunctionDef {
        name: name.into(),
        params: vec!["arg".into()],
        body: Block {
            stmts: Vec::new(),
            span: Span::empty(0),
        },
        span: Span::new(0, name.len()),
    }
}

#[test]
fn function_table_register_lookup_and_remove() {
    let mut table = FunctionTable::new();
    table.register(sample_fn("beta"));
    table.register(sample_fn("alpha"));

    assert_eq!(table.names(), vec!["alpha", "beta"]);
    assert_eq!(table.get("alpha").map(|f| f.name.as_str()), Some("alpha"));
    assert!(table.remove("alpha"));
    assert!(!table.remove("alpha"));
    assert_eq!(table.get("alpha"), None);
}

#[test]
fn call_depth_guard_enforces_limit_and_recovers() {
    let mut guard = CallDepthGuard::new(2);
    assert_eq!(guard.max(), 2);
    assert_eq!(guard.current(), 0);
    assert!(guard.enter("f1", Span::empty(0)).is_ok());
    assert!(guard.enter("f2", Span::empty(1)).is_ok());
    assert_eq!(guard.current(), 2);

    let err = guard.enter("f3", Span::new(2, 4)).err().unwrap();
    assert_eq!(err.code, EvalErrorCode::MaxCallDepthExceeded);
    assert_eq!(err.kind, EvalErrorKind::Recursion);

    guard.exit();
    guard.exit();
    guard.exit();
    assert_eq!(guard.current(), 0);
    const { assert!(MAX_CALL_DEPTH >= 16) };
}
