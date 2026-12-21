//! Модульные тесты таблицы алиасов, цепочек, циклов и лимитов глубины.

use dimash_syntax::Span;

use super::{AliasTable, MAX_ALIAS_DEPTH};
use crate::error::{EvalErrorCode, EvalErrorKind};

#[test]
fn alias_crud_and_passthrough() {
    let mut aliases = AliasTable::new();
    aliases.set("ll", "ls -la");
    assert_eq!(aliases.get("ll"), Some("ls -la"));
    assert_eq!(aliases.entries().len(), 1);
    assert_eq!(
        aliases.expand("echo", MAX_ALIAS_DEPTH, Span::empty(0)).ok(),
        Some("echo".into())
    );
    assert!(aliases.unset("ll"));
    assert!(!aliases.unset("ll"));
    assert_eq!(aliases.get("ll"), None);
}

#[test]
fn alias_chain_preserves_trailing_arguments() {
    let mut aliases = AliasTable::new();
    aliases.set("a", "b --outer");
    aliases.set("b", "echo hello");

    let expanded = aliases.expand("a", MAX_ALIAS_DEPTH, Span::new(0, 1));
    assert_eq!(expanded.ok(), Some("echo hello --outer".into()));
}

#[test]
fn alias_detects_direct_and_indirect_cycles() {
    let mut aliases = AliasTable::new();
    aliases.set("self", "self --loop");
    let err = aliases
        .expand("self", MAX_ALIAS_DEPTH, Span::new(0, 4))
        .err()
        .unwrap();
    assert_eq!(err.code, EvalErrorCode::AliasCycleDetected);
    assert_eq!(err.kind, EvalErrorKind::Alias);

    aliases.set("a", "b");
    aliases.set("b", "a");
    let err = aliases
        .expand("a", MAX_ALIAS_DEPTH, Span::new(1, 2))
        .err()
        .unwrap();
    assert_eq!(err.code, EvalErrorCode::AliasCycleDetected);
}

#[test]
fn alias_enforces_max_depth() {
    let mut aliases = AliasTable::new();
    aliases.set("c1", "c2");
    aliases.set("c2", "c3");
    aliases.set("c3", "echo");

    let err = aliases.expand("c1", 2, Span::new(0, 2)).err().unwrap();
    assert_eq!(err.code, EvalErrorCode::MaxAliasDepthExceeded);
    assert_eq!(err.kind, EvalErrorKind::Alias);
    assert_eq!(
        aliases.expand("c1", 3, Span::new(0, 2)).ok(),
        Some("echo".into())
    );
}

#[test]
fn alias_handles_whitespace_only_expansion() {
    let mut aliases = AliasTable::new();
    aliases.set("empty", "   ");
    assert_eq!(
        aliases
            .expand("empty", MAX_ALIAS_DEPTH, Span::empty(0))
            .ok(),
        Some(String::new())
    );
}
