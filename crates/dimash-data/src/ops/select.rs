//! Оператор проекции `select` для записей, списков и таблиц.
//!
//! Поддерживает вложенные пути `a.b.c`, сохраняет порядок указанных колонок
//! и заполняет отсутствующие поля значением [`DataValue::Null`].

use crate::error::{DataError, DataResult};
use crate::value::{DataValue, TableData, get_nested_path};

/// Проецирует `Record`, `List` или `Table` на указанный набор полей `fields`.
///
/// Возвращает `DataError::type_mismatch` для остальных типов значений.
pub fn op_select(input: &DataValue, fields: &[&str]) -> DataResult<DataValue> {
    match input {
        DataValue::Record(_) => Ok(project_record(input, fields)),
        DataValue::List(items) => Ok(project_list(items, fields)),
        DataValue::Table(table) => Ok(project_table(table, fields)),
        other => Err(DataError::type_mismatch(
            "list, table, or record",
            other.type_name(),
        )),
    }
}

fn project_record(item: &DataValue, fields: &[&str]) -> DataValue {
    let entries = fields
        .iter()
        .map(|field| {
            let val = get_nested_path(item, field)
                .cloned()
                .unwrap_or(DataValue::Null);
            ((*field).to_string(), val)
        })
        .collect();
    DataValue::Record(entries)
}

fn project_list(items: &[DataValue], fields: &[&str]) -> DataValue {
    let projected = items
        .iter()
        .map(|item| project_record(item, fields))
        .collect();
    DataValue::List(projected)
}

fn project_table(table: &TableData, fields: &[&str]) -> DataValue {
    let columns = fields.iter().map(|f| (*f).to_string()).collect();
    let rows = table
        .rows
        .iter()
        .map(|row| project_table_row(table, row, fields))
        .collect();
    DataValue::Table(TableData::new(columns, rows))
}

fn project_table_row(table: &TableData, row: &[DataValue], fields: &[&str]) -> Vec<DataValue> {
    let record = table.row_to_record(row);
    fields
        .iter()
        .map(|field| {
            get_nested_path(&record, field)
                .cloned()
                .unwrap_or(DataValue::Null)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_nested_fields_and_fills_missing_with_null() {
        let rec = DataValue::Record(vec![
            ("id".into(), DataValue::Int(7)),
            (
                "user".into(),
                DataValue::Record(vec![("name".into(), DataValue::String("ana".into()))]),
            ),
        ]);
        let selected = op_select(&rec, &["user.name", "missing", "id"]).unwrap();
        assert_eq!(
            selected,
            DataValue::Record(vec![
                ("user.name".into(), DataValue::String("ana".into())),
                ("missing".into(), DataValue::Null),
                ("id".into(), DataValue::Int(7)),
            ])
        );
    }

    #[test]
    fn projects_table_preserving_column_order() {
        let table = DataValue::Table(TableData::new(
            vec!["a".into(), "b".into()],
            vec![vec![DataValue::Int(1), DataValue::Int(2)]],
        ));
        let out = op_select(&table, &["b", "c", "a"]).unwrap();
        assert_eq!(
            out,
            DataValue::Table(TableData::new(
                vec!["b".into(), "c".into(), "a".into()],
                vec![vec![DataValue::Int(2), DataValue::Null, DataValue::Int(1)]],
            ))
        );
    }
}
