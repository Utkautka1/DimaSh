//! Модульные тесты строгих значений и арифметики `dimash-eval`.

use std::collections::BTreeMap;

use dimash_syntax::Span;

use crate::error::EvalErrorCode;

use super::{
    EvalValue, eval_add, eval_div, eval_eq, eval_ge, eval_gt, eval_le, eval_lt, eval_mod, eval_mul,
    eval_ne, eval_neg, eval_not, eval_sub,
};

#[test]
fn strict_truthiness_and_type_names() {
    assert!(!EvalValue::Null.is_truthy());
    assert!(!EvalValue::Bool(false).is_truthy());
    assert!(EvalValue::Bool(true).is_truthy());
    assert!(!EvalValue::Int(0).is_truthy());
    assert!(EvalValue::Int(-1).is_truthy());
    assert!(!EvalValue::Float(0.0).is_truthy());
    assert!(!EvalValue::Float(f64::NAN).is_truthy());
    assert!(EvalValue::Float(0.5).is_truthy());
    assert!(!EvalValue::Str(String::new()).is_truthy());
    assert!(EvalValue::Str("0".into()).is_truthy());
    assert!(!EvalValue::List(vec![]).is_truthy());
    assert!(!EvalValue::Map(BTreeMap::new()).is_truthy());
    assert_eq!(EvalValue::Str("hi".into()).type_name(), "str");
}

#[test]
fn strict_equality_forbids_shell_magic() {
    assert!(!eval_eq(&EvalValue::Str(String::new()), &EvalValue::Int(0)));
    assert!(!eval_eq(&EvalValue::Bool(false), &EvalValue::Int(0)));
    assert!(!eval_eq(&EvalValue::Bool(true), &EvalValue::Int(1)));
    assert!(!eval_eq(&EvalValue::Null, &EvalValue::Bool(false)));
    assert!(eval_ne(&EvalValue::Str("1".into()), &EvalValue::Int(1)));
    assert!(eval_eq(&EvalValue::Int(2), &EvalValue::Float(2.0)));
}

#[test]
fn checked_arithmetic_handles_overflow_and_div_by_zero() {
    let span = Span::new(0, 5);
    let max = EvalValue::Int(i64::MAX);
    let min = EvalValue::Int(i64::MIN);
    assert_eq!(
        eval_add(&max, &EvalValue::Int(1), span).unwrap_err().code,
        EvalErrorCode::IntegerOverflow
    );
    assert_eq!(
        eval_sub(&min, &EvalValue::Int(1), span).unwrap_err().code,
        EvalErrorCode::IntegerOverflow
    );
    assert_eq!(
        eval_mul(&max, &EvalValue::Int(2), span).unwrap_err().code,
        EvalErrorCode::IntegerOverflow
    );
    assert_eq!(
        eval_neg(&min, span).unwrap_err().code,
        EvalErrorCode::IntegerOverflow
    );
    assert_eq!(
        eval_div(&EvalValue::Int(10), &EvalValue::Int(0), span)
            .unwrap_err()
            .code,
        EvalErrorCode::DivisionByZero
    );
    assert_eq!(
        eval_mod(&EvalValue::Int(10), &EvalValue::Int(0), span)
            .unwrap_err()
            .code,
        EvalErrorCode::DivisionByZero
    );
}

#[test]
fn comparisons_display_and_conversions() {
    let span = Span::empty(0);
    assert_eq!(
        eval_lt(&EvalValue::Int(1), &EvalValue::Float(1.5), span),
        Ok(true)
    );
    assert_eq!(
        eval_le(&EvalValue::Int(2), &EvalValue::Int(2), span),
        Ok(true)
    );
    assert_eq!(
        eval_gt(
            &EvalValue::Str("b".into()),
            &EvalValue::Str("a".into()),
            span
        ),
        Ok(true)
    );
    assert_eq!(
        eval_ge(&EvalValue::Int(3), &EvalValue::Int(3), span),
        Ok(true)
    );
    assert_eq!(eval_not(&EvalValue::Bool(true)), EvalValue::Bool(false));
    assert_eq!(EvalValue::Bool(true).to_exit_code(), 0);
    assert_eq!(EvalValue::Bool(false).to_exit_code(), 1);
    assert_eq!(EvalValue::Int(999).to_exit_code(), 255);
    assert_eq!(EvalValue::Int(-5).to_exit_code(), 0);
    assert_eq!(EvalValue::Null.to_arg_string(), "");
    assert_eq!(
        EvalValue::List(vec![EvalValue::Int(1), EvalValue::Str("a".into())]).to_string(),
        "[1, a]"
    );
}
