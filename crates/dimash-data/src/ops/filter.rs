//! Оператор фильтрации `where` для списков и таблиц.
//!
//! Сохраняет схему колонок при фильтрации [`DataValue::Table`], даже если
//! ни одна строка не удовлетворяет предикату.

use crate::error::{DataError, DataResult};
use crate::predicate::{Predicate, eval_predicate};
use crate::value::{DataValue, TableData};

/// Фильтрует элементы `List` или строки `Table` по предикату [`Predicate`].
///
/// Возвращает `DataError::type_mismatch` для значений других типов.
pub fn op_where(input: &DataValue, predicate: &Predicate) -> DataResult<DataValue> {
    match input {
        DataValue::List(items) => Ok(filter_list(items, predicate)),
        DataValue::Table(table) => Ok(filter_table(table, predicate)),
        other => Err(DataError::type_mismatch("list or table", other.type_name())),
    }
}

fn filter_list(items: &[DataValue], predicate: &Predicate) -> DataValue {
    let filtered = items
        .iter()
        .filter(|item| eval_predicate(predicate, item))
        .cloned()
        .collect();
    DataValue::List(filtered)
}

fn filter_table(table: &TableData, predicate: &Predicate) -> DataValue {
    let rows = table
        .rows
        .iter()
        .filter(|row| {
            let record = table.row_to_record(row);
            eval_predicate(predicate, &record)
        })
        .cloned()
        .collect();
    DataValue::Table(TableData::new(table.columns.clone(), rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::predicate::parse_predicate;

    #[test]
    fn filters_table_and_preserves_schema_when_empty() {
        let table = DataValue::Table(TableData::new(
            vec!["id".into(), "role".into()],
            vec![
                vec![DataValue::Int(1), DataValue::String("admin".into())],
                vec![DataValue::Int(2), DataValue::String("user".into())],
            ],
        ));
        let pred = parse_predicate("role == root").unwrap();
        let out = op_where(&table, &pred).unwrap();
        assert_eq!(
            out,
            DataValue::Table(TableData::empty(vec!["id".into(), "role".into()]))
        );
    }

    #[test]
    fn rejects_non_collection_input() {
        let pred = parse_predicate("id == 1").unwrap();
        assert!(op_where(&DataValue::Int(42), &pred).is_err());
    }
}
