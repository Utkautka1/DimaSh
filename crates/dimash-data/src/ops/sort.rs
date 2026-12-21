//! Оператор сортировки `sort` для списков и таблиц.
//!
//! Использует устойчивую сортировку `slice::sort_by` и полный порядок
//! [`compare_values`], что гарантирует детерминированность на `null` и
//! смешанных типах данных.

use std::cmp::Ordering;

use crate::error::{DataError, DataResult};
use crate::predicate::SortKey;
use crate::value::{DataValue, TableData, compare_values, get_nested_path};

/// Сортирует элементы `List` или строки `Table` по ключу [`SortKey`].
///
/// Возвращает `DataError::type_mismatch` для остальных типов значений.
pub fn op_sort(input: &DataValue, key: &SortKey) -> DataResult<DataValue> {
    match input {
        DataValue::List(items) => Ok(sort_list(items, key)),
        DataValue::Table(table) => Ok(sort_table(table, key)),
        other => Err(DataError::type_mismatch("list or table", other.type_name())),
    }
}

fn sort_list(items: &[DataValue], key: &SortKey) -> DataValue {
    let mut sorted = items.to_vec();
    sorted.sort_by(|left, right| {
        let lval = get_nested_path(left, &key.field).unwrap_or(&DataValue::Null);
        let rval = get_nested_path(right, &key.field).unwrap_or(&DataValue::Null);
        compare_directed(lval, rval, key.desc)
    });
    DataValue::List(sorted)
}

fn sort_table(table: &TableData, key: &SortKey) -> DataValue {
    let col_idx = table.column_index(&key.field);
    let mut keyed: Vec<(DataValue, Vec<DataValue>)> = table
        .rows
        .iter()
        .map(|row| {
            (
                extract_table_key(table, row, col_idx, &key.field),
                row.clone(),
            )
        })
        .collect();
    keyed.sort_by(|(lkey, _), (rkey, _)| compare_directed(lkey, rkey, key.desc));
    let rows = keyed.into_iter().map(|(_, row)| row).collect();
    DataValue::Table(TableData::new(table.columns.clone(), rows))
}

fn extract_table_key(
    table: &TableData,
    row: &[DataValue],
    col_idx: Option<usize>,
    field: &str,
) -> DataValue {
    if let Some(idx) = col_idx {
        return row.get(idx).cloned().unwrap_or(DataValue::Null);
    }
    let record = table.row_to_record(row);
    get_nested_path(&record, field)
        .cloned()
        .unwrap_or(DataValue::Null)
}

fn compare_directed(left: &DataValue, right: &DataValue, desc: bool) -> Ordering {
    let ord = compare_values(left, right);
    if desc { ord.reverse() } else { ord }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_list_with_nulls_and_mixed_types_deterministically() {
        let input = DataValue::List(vec![
            DataValue::Record(vec![("v".into(), DataValue::String("z".into()))]),
            DataValue::Record(vec![("v".into(), DataValue::Int(2))]),
            DataValue::Record(vec![("v".into(), DataValue::Null)]),
        ]);
        let asc = op_sort(&input, &SortKey::new("v", false)).unwrap();
        let desc = op_sort(&input, &SortKey::new("v", true)).unwrap();
        let DataValue::List(asc_items) = asc else {
            panic!("expected list");
        };
        let DataValue::List(desc_items) = desc else {
            panic!("expected list");
        };
        assert_eq!(asc_items[0].record_get("v"), Some(&DataValue::Null));
        assert_eq!(asc_items[1].record_get("v"), Some(&DataValue::Int(2)));
        assert_eq!(
            desc_items[0].record_get("v"),
            Some(&DataValue::String("z".into()))
        );
    }

    #[test]
    fn sorts_table_by_column_descending() {
        let table = DataValue::Table(TableData::new(
            vec!["id".into(), "score".into()],
            vec![
                vec![DataValue::Int(1), DataValue::Int(10)],
                vec![DataValue::Int(2), DataValue::Int(30)],
                vec![DataValue::Int(3), DataValue::Int(20)],
            ],
        ));
        let out = op_sort(&table, &SortKey::new("score", true)).unwrap();
        let DataValue::Table(sorted) = out else {
            panic!("expected table");
        };
        let ids: Vec<&DataValue> = sorted.rows.iter().map(|r| &r[0]).collect();
        assert_eq!(
            ids,
            vec![&DataValue::Int(2), &DataValue::Int(3), &DataValue::Int(1)]
        );
    }
}
