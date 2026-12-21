//! Структурированные значения конвейера `dimash-data`.
//!
//! Тип [`DataValue`] представляет данные без потерь: примитивы, бинарные
//! байты, списки, записи (`Record`) с сохранением порядка ключей и таблицы
//! (`Table`) с явной схемой колонок. Для безопасного доступа к вложенным
//! полям `a.b.c` предусмотрен [`get_nested_path`], а для детерминированной
//! сортировки смешанных типов — [`compare_values`].

pub mod compare;
pub mod path;

pub use compare::compare_values;
pub use path::get_nested_path;

/// Таблица со схемой колонок и упорядоченными строками значений.
///
/// Вынесена в отдельную структуру, чтобы операторы `where`, `select`, `sort`
/// и `take` сохраняли порядок и имена колонок даже для пустых результатов.
#[derive(Debug, Clone, PartialEq)]
pub struct TableData {
    /// Упорядоченный список имён колонок таблицы.
    pub columns: Vec<String>,
    /// Строки таблицы; длина строки может быть меньше числа колонок.
    pub rows: Vec<Vec<DataValue>>,
}

impl TableData {
    /// Создаёт таблицу с указанной схемой колонок и строками.
    pub fn new(columns: Vec<String>, rows: Vec<Vec<DataValue>>) -> Self {
        Self { columns, rows }
    }

    /// Создаёт пустую таблицу с заданной схемой колонок.
    pub fn empty(columns: Vec<String>) -> Self {
        Self {
            columns,
            rows: Vec::new(),
        }
    }

    /// Возвращает индекс колонки по имени, если она присутствует в схеме.
    pub fn column_index(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|col| col == name)
    }

    /// Преобразует таблицу в список записей с сохранением порядка колонок.
    pub fn to_records(&self) -> Vec<DataValue> {
        self.rows
            .iter()
            .map(|row| self.row_to_record(row))
            .collect()
    }

    /// Преобразует одну строку таблицы в запись `DataValue::Record`.
    pub fn row_to_record(&self, row: &[DataValue]) -> DataValue {
        let pairs = self
            .columns
            .iter()
            .enumerate()
            .map(|(idx, col)| {
                let val = row.get(idx).cloned().unwrap_or(DataValue::Null);
                (col.clone(), val)
            })
            .collect();
        DataValue::Record(pairs)
    }

    /// Строит таблицу из списка записей, объединяя уникальные ключи в порядке появления.
    pub fn from_records(records: &[DataValue]) -> Self {
        let columns = collect_record_columns(records);
        let rows = records
            .iter()
            .map(|item| project_record_row(item, &columns))
            .collect();
        Self { columns, rows }
    }
}

fn collect_record_columns(records: &[DataValue]) -> Vec<String> {
    let mut columns = Vec::new();
    for item in records {
        if let DataValue::Record(entries) = item {
            for (key, _) in entries {
                if !columns.iter().any(|existing| existing == key) {
                    columns.push(key.clone());
                }
            }
        }
    }
    columns
}

fn project_record_row(item: &DataValue, columns: &[String]) -> Vec<DataValue> {
    columns
        .iter()
        .map(|col| item.record_get(col).cloned().unwrap_or(DataValue::Null))
        .collect()
}

/// Универсальное значение структурированного потока `dimash`.
///
/// Для `Record` используется `Vec<(String, DataValue)>` вместо `HashMap`,
/// чтобы гарантировать детерминированный порядок ключей при выводе в JSON,
/// JSONL и таблицы без внешних зависимостей вроде `indexmap`.
#[derive(Debug, Clone, PartialEq)]
pub enum DataValue {
    /// Отсутствующее значение (`null`).
    Null,
    /// Логическое значение.
    Bool(bool),
    /// 64-битное знаковое целое.
    Int(i64),
    /// Число с плавающей точкой двойной точности.
    Float(f64),
    /// Валидная строка UTF-8.
    String(String),
    /// Сырые байты (в том числе потенциально невалидный UTF-8).
    Bytes(Vec<u8>),
    /// Упорядоченный список значений.
    List(Vec<DataValue>),
    /// Упорядоченная запись `ключ -> значение`.
    Record(Vec<(String, DataValue)>),
    /// Таблица со схемой колонок и строками.
    Table(TableData),
}

impl DataValue {
    /// Возвращает имя типа для диагностики и сравнений.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::String(_) => "string",
            Self::Bytes(_) => "bytes",
            Self::List(_) => "list",
            Self::Record(_) => "record",
            Self::Table(_) => "table",
        }
    }

    /// Проверяет, является ли значение `Null`.
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// Возвращает логическое значение, если это `Bool`.
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Возвращает целое число, если это `Int`.
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// Возвращает число с плавающей точкой для `Int` или `Float`.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(v) => Some(*v as f64),
            Self::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// Возвращает срез строки, если это `String`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(v) => Some(v.as_str()),
            _ => None,
        }
    }

    /// Возвращает срез байтов, если это `Bytes` или `String`.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(v) => Some(v.as_slice()),
            Self::String(v) => Some(v.as_bytes()),
            _ => None,
        }
    }

    /// Возвращает поле записи по точному имени ключа.
    pub fn record_get(&self, key: &str) -> Option<&DataValue> {
        let Self::Record(entries) = self else {
            return None;
        };
        entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Вставляет или обновляет поле записи с сохранением порядка ключей.
    pub fn record_insert(&mut self, key: String, value: DataValue) -> bool {
        let Self::Record(entries) = self else {
            return false;
        };
        if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| k == &key) {
            *existing = value;
        } else {
            entries.push((key, value));
        }
        true
    }

    /// Безопасно возвращает значение по вложенному пути вида `a.b.c`.
    pub fn get_path(&self, path: &str) -> Option<&DataValue> {
        get_nested_path(self, path)
    }

    /// Возвращает строковое представление значения для ячеек таблиц.
    pub fn display_scalar(&self) -> String {
        match self {
            Self::Null => String::from("null"),
            Self::Bool(v) => v.to_string(),
            Self::Int(v) => v.to_string(),
            Self::Float(v) => format!("{v}"),
            Self::String(v) => v.clone(),
            Self::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
            Self::List(items) => format!("[{} items]", items.len()),
            Self::Record(entries) => format!("{{{} keys}}", entries.len()),
            Self::Table(t) => format!("<table {}x{}>", t.rows.len(), t.columns.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_preserves_insertion_order_and_updates_in_place() {
        let mut rec = DataValue::Record(vec![
            ("b".into(), DataValue::Int(1)),
            ("a".into(), DataValue::Int(2)),
        ]);
        assert!(rec.record_insert("c".into(), DataValue::Int(3)));
        assert!(rec.record_insert("b".into(), DataValue::Int(10)));

        let DataValue::Record(entries) = rec else {
            panic!("expected record");
        };
        let keys: Vec<&str> = entries.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["b", "a", "c"]);
        assert_eq!(entries[0].1, DataValue::Int(10));
    }

    #[test]
    fn table_converts_round_trip_with_records() {
        let records = vec![
            DataValue::Record(vec![
                ("id".into(), DataValue::Int(1)),
                ("name".into(), DataValue::String("alice".into())),
            ]),
            DataValue::Record(vec![
                ("id".into(), DataValue::Int(2)),
                ("role".into(), DataValue::String("admin".into())),
            ]),
        ];
        let table = TableData::from_records(&records);
        assert_eq!(table.columns, vec!["id", "name", "role"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0][2], DataValue::Null);
        assert_eq!(table.rows[1][1], DataValue::Null);
    }
}
