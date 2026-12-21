//! Модульные тесты типов ошибок и форматирования диагностики `dimash-eval`.

use dimash_syntax::{SourceFile, SourceId, Span};

use crate::value::EvalValue;

use super::{EvalError, EvalErrorCode, EvalErrorKind, format_eval_error};

#[test]
fn error_to_value_exposes_expected_fields() {
    let err = EvalError::command_failed("boom", Span::new(4, 12), 42);
    let EvalValue::Map(map) = err.to_value() else {
        panic!("expected EvalValue::Map");
    };
    assert_eq!(map.get("code"), Some(&EvalValue::Str("E0201".into())));
    assert_eq!(map.get("message"), Some(&EvalValue::Str("boom".into())));
    assert_eq!(map.get("exit_code"), Some(&EvalValue::Int(42)));
    assert_eq!(map.get("span_start"), Some(&EvalValue::Int(4)));
    assert_eq!(map.get("span_end"), Some(&EvalValue::Int(12)));
}

#[test]
fn format_eval_error_includes_location_underline_stack_and_hint() {
    let src = SourceFile::new(SourceId(0), "script.dsh", "let x = 1\nlet y = 10 / 0\n");
    let zero_pos = src.text().rfind('0').unwrap_or(0);
    let err = EvalError::new(
        EvalErrorCode::DivisionByZero,
        EvalErrorKind::Arithmetic,
        "division by zero",
        Span::new(zero_pos, zero_pos + 1),
    )
    .with_frame("calc", Span::new(0, 3))
    .with_frame("main", Span::new(10, 14));

    let rendered = format_eval_error(&err, &src);
    assert!(rendered.contains("error[E0204]: division by zero"));
    assert!(rendered.contains("script.dsh:2:14"));
    assert!(rendered.contains("let y = 10 / 0"));
    assert!(rendered.contains("^"));
    assert!(rendered.contains("at calc (script.dsh:1:1)"));
    assert!(rendered.contains("at main (script.dsh:2:1)"));
    assert!(rendered.contains("hint:"));
}

#[test]
fn error_codes_are_unique_and_stable() {
    let codes = [
        (EvalErrorCode::CommandFailed, "E0201"),
        (EvalErrorCode::UndefinedVariable, "E0202"),
        (EvalErrorCode::TypeMismatch, "E0203"),
        (EvalErrorCode::DivisionByZero, "E0204"),
        (EvalErrorCode::IntegerOverflow, "E0205"),
        (EvalErrorCode::IndexOutOfBounds, "E0206"),
        (EvalErrorCode::MaxCallDepthExceeded, "E0207"),
        (EvalErrorCode::MaxAliasDepthExceeded, "E0208"),
        (EvalErrorCode::AliasCycleDetected, "E0209"),
        (EvalErrorCode::ArityMismatch, "E0210"),
        (EvalErrorCode::UndefinedFunction, "E0211"),
        (EvalErrorCode::SubstLimitExceeded, "E0212"),
        (EvalErrorCode::HookAborted, "E0213"),
        (EvalErrorCode::InvalidControlFlow, "E0214"),
    ];
    for (code, expected) in codes {
        assert_eq!(code.as_str(), expected);
        assert!(!code.default_hint().is_empty());
    }
}
