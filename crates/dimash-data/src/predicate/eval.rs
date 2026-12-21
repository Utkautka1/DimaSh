//! Безопасный интерпретатор предикатов над значениями `DataValue`.
//!
//! Гарантирует отсутствие паник на `null`, отсутствующих вложенных путях
//! и смешанных типах. Упорядоченные сравнения `<`, `<=`, `>`, `>=` возвращают
//! `false`, если поле отсутствует или любая из сторон равна `null`.

use std::cmp::Ordering;

use crate::value::{DataValue, compare_values, get_nested_path};

use super::{CompareOp, Predicate};

/// Вычисляет предикат [`Predicate`] для заданного значения [`DataValue`].
///
/// Возвращает `false` при отсутствии поля или несовместимых типах, не вызывая паник.
pub fn eval_predicate(predicate: &Predicate, value: &DataValue) -> bool {
    match predicate {
        Predicate::Compare {
            field,
            op,
            value: target,
        } => eval_compare(value, field, *op, target),
        Predicate::IsNull { field } => {
            matches!(get_nested_path(value, field), None | Some(DataValue::Null))
        }
        Predicate::NotNull { field } => {
            matches!(get_nested_path(value, field), Some(v) if !v.is_null())
        }
        Predicate::Exists { field } => get_nested_path(value, field).is_some(),
        Predicate::And(left, right) => eval_predicate(left, value) && eval_predicate(right, value),
        Predicate::Or(left, right) => eval_predicate(left, value) || eval_predicate(right, value),
        Predicate::Not(inner) => !eval_predicate(inner, value),
    }
}

fn eval_compare(root: &DataValue, field: &str, op: CompareOp, target: &DataValue) -> bool {
    let Some(actual) = get_nested_path(root, field) else {
        return false;
    };
    match op {
        CompareOp::Eq => compare_values(actual, target) == Ordering::Equal,
        CompareOp::Ne => compare_values(actual, target) != Ordering::Equal,
        CompareOp::Lt | CompareOp::Le | CompareOp::Gt | CompareOp::Ge => {
            eval_ordering(actual, op, target)
        }
        CompareOp::Contains | CompareOp::StartsWith | CompareOp::EndsWith => {
            eval_string_op(actual, op, target)
        }
    }
}

fn eval_ordering(actual: &DataValue, op: CompareOp, target: &DataValue) -> bool {
    if actual.is_null() || target.is_null() {
        return false;
    }
    let ord = compare_values(actual, target);
    match op {
        CompareOp::Lt => ord == Ordering::Less,
        CompareOp::Le => ord != Ordering::Greater,
        CompareOp::Gt => ord == Ordering::Greater,
        CompareOp::Ge => ord != Ordering::Less,
        _ => false,
    }
}

fn eval_string_op(actual: &DataValue, op: CompareOp, target: &DataValue) -> bool {
    let (DataValue::String(hay), DataValue::String(needle)) = (actual, target) else {
        return false;
    };
    match op {
        CompareOp::Contains => hay.contains(needle.as_str()),
        CompareOp::StartsWith => hay.starts_with(needle.as_str()),
        CompareOp::EndsWith => hay.ends_with(needle.as_str()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::predicate::parse_predicate;

    fn sample_record() -> DataValue {
        DataValue::Record(vec![
            ("name".into(), DataValue::String("dimash-core".into())),
            ("age".into(), DataValue::Int(20)),
            ("empty".into(), DataValue::Null),
            (
                "meta".into(),
                DataValue::Record(vec![("score".into(), DataValue::Float(4.5))]),
            ),
        ])
    }

    #[test]
    fn evaluates_nested_and_string_predicates() {
        let rec = sample_record();
        let pred =
            parse_predicate("name starts-with dimash and name ends-with core and meta.score > 4")
                .unwrap();
        assert!(eval_predicate(&pred, &rec));

        let miss = parse_predicate("name contains missing or age < 10").unwrap();
        assert!(!eval_predicate(&miss, &rec));
    }

    #[test]
    fn handles_null_missing_and_mixed_types_safely() {
        let rec = sample_record();
        assert!(eval_predicate(
            &parse_predicate("is-null empty").unwrap(),
            &rec
        ));
        assert!(eval_predicate(
            &parse_predicate("is-null absent").unwrap(),
            &rec
        ));
        assert!(eval_predicate(
            &parse_predicate("exists empty").unwrap(),
            &rec
        ));
        assert!(!eval_predicate(
            &parse_predicate("not-null empty").unwrap(),
            &rec
        ));
        assert!(!eval_predicate(
            &parse_predicate("empty > 0").unwrap(),
            &rec
        ));
        assert!(!eval_predicate(
            &parse_predicate("absent < 5").unwrap(),
            &rec
        ));
        assert!(eval_predicate(
            &parse_predicate("empty == null").unwrap(),
            &rec
        ));
        assert!(!eval_predicate(
            &parse_predicate("age contains 2").unwrap(),
            &rec
        ));
    }
}
