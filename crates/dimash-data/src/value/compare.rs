//! Детерминированное сравнение значений `DataValue` без паник на смешанных типах.
//!
//! Задаёт полный порядок для сортировки (`sort`), чтобы колонки с `null`,
//! числами (`Int`/`Float`) и строками сортировались предсказуемо.

use std::cmp::Ordering;

use super::DataValue;

/// Сравнивает два значения `DataValue` с детерминированным порядком.
///
/// Порядок рангов типов: `Null < Bool < Int/Float < String < Bytes < List < Record < Table`.
/// Значения `NaN` считаются больше обычных чисел и равны между собой,
/// чтобы сортировка никогда не паниковала.
pub fn compare_values(left: &DataValue, right: &DataValue) -> Ordering {
    match (left, right) {
        (DataValue::Null, DataValue::Null) => Ordering::Equal,
        (DataValue::Bool(a), DataValue::Bool(b)) => a.cmp(b),
        (DataValue::Int(a), DataValue::Int(b)) => a.cmp(b),
        (DataValue::Float(a), DataValue::Float(b)) => compare_f64(*a, *b),
        (DataValue::Int(a), DataValue::Float(b)) => compare_int_float(*a, *b),
        (DataValue::Float(a), DataValue::Int(b)) => compare_int_float(*b, *a).reverse(),
        (DataValue::String(a), DataValue::String(b)) => a.cmp(b),
        (DataValue::Bytes(a), DataValue::Bytes(b)) => a.cmp(b),
        (DataValue::List(a), DataValue::List(b)) => compare_slices(a, b),
        (DataValue::Record(a), DataValue::Record(b)) => compare_records(a, b),
        (DataValue::Table(a), DataValue::Table(b)) => a
            .columns
            .cmp(&b.columns)
            .then_with(|| a.rows.len().cmp(&b.rows.len())),
        _ => type_rank(left).cmp(&type_rank(right)),
    }
}

fn type_rank(value: &DataValue) -> u8 {
    match value {
        DataValue::Null => 0,
        DataValue::Bool(_) => 1,
        DataValue::Int(_) | DataValue::Float(_) => 2,
        DataValue::String(_) => 3,
        DataValue::Bytes(_) => 4,
        DataValue::List(_) => 5,
        DataValue::Record(_) => 6,
        DataValue::Table(_) => 7,
    }
}

fn compare_f64(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
    }
}

fn compare_int_float(int_val: i64, float_val: f64) -> Ordering {
    if float_val.is_nan() {
        return Ordering::Less;
    }
    compare_f64(int_val as f64, float_val)
}

fn compare_slices(a: &[DataValue], b: &[DataValue]) -> Ordering {
    for (left, right) in a.iter().zip(b.iter()) {
        let ord = compare_values(left, right);
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

fn compare_records(a: &[(String, DataValue)], b: &[(String, DataValue)]) -> Ordering {
    for ((ka, va), (kb, vb)) in a.iter().zip(b.iter()) {
        let ord = ka.cmp(kb).then_with(|| compare_values(va, vb));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_null_numbers_strings_and_nan_deterministically() {
        assert_eq!(
            compare_values(&DataValue::Null, &DataValue::Int(0)),
            Ordering::Less
        );
        assert_eq!(
            compare_values(&DataValue::Int(2), &DataValue::Float(2.5)),
            Ordering::Less
        );
        assert_eq!(
            compare_values(&DataValue::Float(f64::NAN), &DataValue::Float(f64::NAN)),
            Ordering::Equal
        );
        assert_eq!(
            compare_values(&DataValue::Float(1.0), &DataValue::Float(f64::NAN)),
            Ordering::Less
        );
        assert_eq!(
            compare_values(&DataValue::Int(1), &DataValue::String("a".into())),
            Ordering::Less
        );
    }
}
