//! Модель записи истории команд и её JSON/JSONL-сериализация.
//!
//! Кодирование и декодирование опираются напрямую на нативный кодек
//! [`dimash_data`], сохраняя порядок полей и исключая внешние зависимости
//! (`serde`/`serde_json`).

use dimash_data::{DataValue, decode_json, encode_json_compact};

use crate::error::{HistoryError, HistoryResult};

/// Одна запись журнала истории выполненных команд.
///
/// Порядок полей фиксирован при сериализации в JSONL, чтобы diff'ы файлов
/// и потоковая обработка через `dimash-data` оставались детерминированными.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Монотонный идентификатор записи внутри хранилища.
    pub id: u64,
    /// Временная метка запуска в секундах Unix epoch.
    pub ts: u64,
    /// Исходный текст выполненной команды (полностью UTF-8).
    pub cmd: String,
    /// Рабочий каталог на момент запуска команды.
    pub cwd: String,
    /// Код возврата процесса (`0` — успех).
    pub exit_code: i32,
    /// Длительность выполнения команды в миллисекундах.
    pub duration_ms: u64,
    /// Имя активного контекста/профиля оболочки.
    pub context: String,
    /// Имя хоста, на котором выполнена команда.
    pub host: String,
}

impl HistoryEntry {
    /// Преобразует запись в структурированное значение [`DataValue::Record`].
    pub fn to_data_value(&self) -> DataValue {
        DataValue::Record(vec![
            (
                "id".to_string(),
                DataValue::Int(i64::try_from(self.id).unwrap_or(i64::MAX)),
            ),
            (
                "ts".to_string(),
                DataValue::Int(i64::try_from(self.ts).unwrap_or(i64::MAX)),
            ),
            ("cmd".to_string(), DataValue::String(self.cmd.clone())),
            ("cwd".to_string(), DataValue::String(self.cwd.clone())),
            (
                "exit_code".to_string(),
                DataValue::Int(i64::from(self.exit_code)),
            ),
            (
                "duration_ms".to_string(),
                DataValue::Int(i64::try_from(self.duration_ms).unwrap_or(i64::MAX)),
            ),
            (
                "context".to_string(),
                DataValue::String(self.context.clone()),
            ),
            ("host".to_string(), DataValue::String(self.host.clone())),
        ])
    }

    /// Проверяемо преобразует запись в [`DataValue::Record`], отклоняя
    /// переполнение `u64` -> `i64`.
    pub(crate) fn try_to_data_value(&self) -> HistoryResult<DataValue> {
        Ok(DataValue::Record(vec![
            ("id".to_string(), DataValue::Int(u64_to_i64(self.id, "id")?)),
            ("ts".to_string(), DataValue::Int(u64_to_i64(self.ts, "ts")?)),
            ("cmd".to_string(), DataValue::String(self.cmd.clone())),
            ("cwd".to_string(), DataValue::String(self.cwd.clone())),
            (
                "exit_code".to_string(),
                DataValue::Int(i64::from(self.exit_code)),
            ),
            (
                "duration_ms".to_string(),
                DataValue::Int(u64_to_i64(self.duration_ms, "duration_ms")?),
            ),
            (
                "context".to_string(),
                DataValue::String(self.context.clone()),
            ),
            ("host".to_string(), DataValue::String(self.host.clone())),
        ]))
    }

    /// Восстанавливает запись из [`DataValue::Record`], проверяя типы полей.
    pub fn from_data_value(value: &DataValue) -> HistoryResult<Self> {
        if !matches!(value, DataValue::Record(_)) {
            return Err(HistoryError::invalid_entry(
                "ожидался JSON-объект для записи истории",
            ));
        }
        Ok(Self {
            id: req_u64(value, "id")?,
            ts: req_u64(value, "ts")?,
            cmd: req_string(value, "cmd")?,
            cwd: req_string(value, "cwd")?,
            exit_code: req_i32(value, "exit_code")?,
            duration_ms: req_u64(value, "duration_ms")?,
            context: req_string(value, "context")?,
            host: req_string(value, "host")?,
        })
    }

    /// Кодирует запись в одну компактную строку JSONL без завершающего `\n`.
    pub fn to_jsonl_line(&self) -> HistoryResult<String> {
        encode_json_compact(&self.try_to_data_value()?).map_err(|err| HistoryError::codec(&err))
    }

    /// Разбирает одну строку JSONL обратно в [`HistoryEntry`].
    pub fn from_jsonl_line(line: &str) -> HistoryResult<Self> {
        let value = decode_json(line).map_err(|err| HistoryError::codec(&err))?;
        Self::from_data_value(&value)
    }
}

pub(crate) fn u64_to_i64(value: u64, key: &str) -> HistoryResult<i64> {
    i64::try_from(value)
        .map_err(|_| HistoryError::invalid_entry(format!("выход за пределы i64 в поле: {key}")))
}

pub(crate) fn req_string(value: &DataValue, key: &str) -> HistoryResult<String> {
    value
        .record_get(key)
        .and_then(DataValue::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| HistoryError::invalid_entry(format!("отсутствует или не строка: {key}")))
}

pub(crate) fn req_u64(value: &DataValue, key: &str) -> HistoryResult<u64> {
    let raw = value
        .record_get(key)
        .and_then(DataValue::as_i64)
        .ok_or_else(|| HistoryError::invalid_entry(format!("отсутствует или не целое: {key}")))?;
    u64::try_from(raw)
        .map_err(|_| HistoryError::invalid_entry(format!("отрицательное значение поля: {key}")))
}

pub(crate) fn req_i32(value: &DataValue, key: &str) -> HistoryResult<i32> {
    let raw = value
        .record_get(key)
        .and_then(DataValue::as_i64)
        .ok_or_else(|| HistoryError::invalid_entry(format!("отсутствует или не целое: {key}")))?;
    i32::try_from(raw)
        .map_err(|_| HistoryError::invalid_entry(format!("выход за пределы i32 в поле: {key}")))
}

pub(crate) fn req_string_list(value: &DataValue, key: &str) -> HistoryResult<Vec<String>> {
    let Some(DataValue::List(items)) = value.record_get(key) else {
        return Err(HistoryError::invalid_entry(format!(
            "отсутствует или не массив строк: {key}"
        )));
    };
    items
        .iter()
        .map(|item| {
            item.as_str()
                .map(ToOwned::to_owned)
                .ok_or_else(|| HistoryError::invalid_entry(format!("элемент {key} не строка")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_entry_with_unicode_command() {
        let entry = HistoryEntry {
            id: 42,
            ts: 1_700_000_000,
            cmd: "echo \"Привет, мир! 🚀\"".to_string(),
            cwd: "/home/user/проект".to_string(),
            exit_code: 0,
            duration_ms: 17,
            context: "работа".to_string(),
            host: "dev-box".to_string(),
        };
        let line = entry.to_jsonl_line().unwrap();
        let decoded = HistoryEntry::from_jsonl_line(&line).unwrap();
        assert_eq!(decoded, entry);
    }

    #[test]
    fn rejects_missing_or_wrong_field_types() {
        let bad = r#"{"id":-1,"ts":1,"cmd":"ls","cwd":"/","exit_code":0,"duration_ms":1,"context":"c","host":"h"}"#;
        let err = HistoryEntry::from_jsonl_line(bad).unwrap_err();
        assert_eq!(err.code, crate::error::HistoryErrorCode::InvalidEntry);

        let non_obj = "42";
        let err2 = HistoryEntry::from_jsonl_line(non_obj).unwrap_err();
        assert_eq!(err2.code, crate::error::HistoryErrorCode::InvalidEntry);
    }

    #[test]
    fn rejects_u64_overflow_in_to_jsonl_line() {
        let entry = HistoryEntry {
            id: u64::MAX,
            ts: 1,
            cmd: "ls".to_string(),
            cwd: "/".to_string(),
            exit_code: 0,
            duration_ms: 1,
            context: "c".to_string(),
            host: "h".to_string(),
        };
        let err = entry.to_jsonl_line().unwrap_err();
        assert_eq!(err.code, crate::error::HistoryErrorCode::InvalidEntry);
    }
}
