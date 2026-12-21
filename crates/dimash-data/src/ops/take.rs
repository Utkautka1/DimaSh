//! Оператор ограничения длины `take` для списков и таблиц.
//!
//! Отклоняет отрицательные значения `count` с ошибкой `DataError::invalid_argument`
//! и безопасно обрабатывает пустые или короткие коллекции.

use crate::error::{DataError, DataResult};
use crate::value::{DataValue, TableData};

/// Оставляет не более `count` первых элементов `List` или строк `Table`.
///
/// Возвращает `DataError::invalid_argument`, если `count < 0`, и
/// `DataError::type_mismatch` для значений, отличных от списка или таблицы.
pub fn op_take(input: &DataValue, count: i64) -> DataResult<DataValue> {
    if count < 0 {
        return Err(DataError::invalid_argument(format!(
            "take requires non-negative count, got {count}"
        )));
    }
    let limit = usize::try_from(count).unwrap_or(usize::MAX);
    match input {
        DataValue::List(items) => Ok(DataValue::List(items.iter().take(limit).cloned().collect())),
        DataValue::Table(table) => Ok(DataValue::Table(TableData::new(
            table.columns.clone(),
            table.rows.iter().take(limit).cloned().collect(),
        ))),
        other => Err(DataError::type_mismatch("list or table", other.type_name())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_negative_count_and_handles_short_and_long_inputs() {
        let list = DataValue::List(vec![DataValue::Int(1), DataValue::Int(2)]);
        assert!(op_take(&list, -1).is_err());
        assert_eq!(op_take(&list, 0).unwrap(), DataValue::List(vec![]));
        assert_eq!(
            op_take(&list, 1).unwrap(),
            DataValue::List(vec![DataValue::Int(1)])
        );
        assert_eq!(op_take(&list, 10).unwrap(), list);
    }

    #[test]
    fn preserves_table_schema_on_zero_take() {
        let table = DataValue::Table(TableData::new(
            vec!["a".into()],
            vec![vec![DataValue::Int(1)]],
        ));
        assert_eq!(
            op_take(&table, 0).unwrap(),
            DataValue::Table(TableData::empty(vec!["a".into()]))
        );
    }
}
