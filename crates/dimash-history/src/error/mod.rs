//! Типизированная модель ошибок крейта `dimash-history`.
//!
//! Стабильные коды `E0601`–`E0607` позволяют верхним слоям (`dimash-eval`,
//! `dimash-cli`, `dimash-lua`) надёжно различать ошибки ввода-вывода,
//! повреждения JSONL, невалидного UTF-8, преобразования моделей и политик.

use std::fmt;

use dimash_data::DataError;

/// Стабильный код ошибки подсистемы `dimash-history`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HistoryErrorCode {
    /// Ошибка ввода-вывода при работе с файлом истории или снимков (`E0601`).
    Io,
    /// Повреждённая строка JSON/JSONL (`E0602`).
    CorruptJsonl,
    /// Некорректная последовательность UTF-8 (`E0603`).
    InvalidUtf8,
    /// Отсутствует обязательное поле или неверный тип в записи (`E0604`).
    InvalidEntry,
    /// Ошибка кодирования данных через `dimash-data` (`E0605`).
    Codec,
    /// Ошибка настройки прав доступа или атомарной ротации (`E0606`).
    Storage,
    /// Ошибка пользовательского хука фильтрации или политики (`E0607`).
    Hook,
}

impl HistoryErrorCode {
    /// Возвращает стабильный строковый код формата `E06XX`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Io => "E0601",
            Self::CorruptJsonl => "E0602",
            Self::InvalidUtf8 => "E0603",
            Self::InvalidEntry => "E0604",
            Self::Codec => "E0605",
            Self::Storage => "E0606",
            Self::Hook => "E0607",
        }
    }
}

impl fmt::Display for HistoryErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Укрупнённая категория ошибки для маршрутизации и логирования.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HistoryErrorKind {
    /// Системная ошибка чтения, записи или переименования файла.
    Io,
    /// Нарушение формата хранения или схемы записи.
    Format,
    /// Ошибка кодирования/декодирования UTF-8 или JSON.
    Codec,
    /// Ошибка управления хранилищем (права, ротация).
    Storage,
    /// Ошибка расширения (Lua/хук).
    Hook,
}

/// Структурированная ошибка операций истории и снимков сбоев.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryError {
    /// Стабильный код ошибки `E06XX`.
    pub code: HistoryErrorCode,
    /// Укрупнённая категория ошибки.
    pub kind: HistoryErrorKind,
    /// Человекочитаемое описание причины сбоя.
    pub message: String,
    /// Опциональный номер строки (1-индексированный) в JSONL-файле.
    pub line: Option<usize>,
}

impl HistoryError {
    /// Создаёт ошибку без указания строки.
    pub fn new(code: HistoryErrorCode, kind: HistoryErrorKind, message: impl Into<String>) -> Self {
        Self {
            code,
            kind,
            message: message.into(),
            line: None,
        }
    }

    /// Прикрепляет 1-индексированный номер строки к ошибке.
    pub fn with_line(mut self, line: usize) -> Self {
        self.line = Some(line);
        self
    }

    /// Создаёт ошибку ввода-вывода с контекстом операции.
    pub fn io(context: &str, err: &std::io::Error) -> Self {
        let msg = format!("{context}: {err}");
        Self::new(HistoryErrorCode::Io, HistoryErrorKind::Io, msg)
    }

    /// Создаёт ошибку повреждённой строки JSONL.
    pub fn corrupt_jsonl(message: impl Into<String>, line: usize) -> Self {
        Self::new(
            HistoryErrorCode::CorruptJsonl,
            HistoryErrorKind::Format,
            message,
        )
        .with_line(line)
    }

    /// Создаёт ошибку некорректной последовательности UTF-8.
    pub fn invalid_utf8(message: impl Into<String>) -> Self {
        Self::new(
            HistoryErrorCode::InvalidUtf8,
            HistoryErrorKind::Codec,
            message,
        )
    }

    /// Создаёт ошибку некорректной схемы записи или снимка.
    pub fn invalid_entry(message: impl Into<String>) -> Self {
        Self::new(
            HistoryErrorCode::InvalidEntry,
            HistoryErrorKind::Format,
            message,
        )
    }

    /// Создаёт ошибку кодека на основе ошибки [`DataError`].
    pub fn codec(err: &DataError) -> Self {
        Self::new(
            HistoryErrorCode::Codec,
            HistoryErrorKind::Codec,
            err.to_string(),
        )
    }

    /// Создаёт ошибку хранилища (права файла или атомарная ротация).
    pub fn storage(message: impl Into<String>) -> Self {
        Self::new(
            HistoryErrorCode::Storage,
            HistoryErrorKind::Storage,
            message,
        )
    }

    /// Создаёт ошибку пользовательского хука.
    pub fn hook(message: impl Into<String>) -> Self {
        Self::new(HistoryErrorCode::Hook, HistoryErrorKind::Hook, message)
    }
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "[{}] {} (строка {line})", self.code, self.message),
            None => write!(f, "[{}] {}", self.code, self.message),
        }
    }
}

impl std::error::Error for HistoryError {}

/// Псевдоним результата для всех операций крейта `dimash-history`.
pub type HistoryResult<T> = Result<T, HistoryError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_error_with_and_without_line() {
        let plain = HistoryError::invalid_entry("missing field cmd");
        assert_eq!(plain.to_string(), "[E0604] missing field cmd");

        let with_line = HistoryError::corrupt_jsonl("bad json", 7);
        assert_eq!(with_line.to_string(), "[E0602] bad json (строка 7)");
    }

    #[test]
    fn exposes_stable_codes() {
        assert_eq!(HistoryErrorCode::Io.as_str(), "E0601");
        assert_eq!(HistoryErrorCode::CorruptJsonl.as_str(), "E0602");
        assert_eq!(HistoryErrorCode::InvalidUtf8.as_str(), "E0603");
        assert_eq!(HistoryErrorCode::InvalidEntry.as_str(), "E0604");
        assert_eq!(HistoryErrorCode::Codec.as_str(), "E0605");
        assert_eq!(HistoryErrorCode::Storage.as_str(), "E0606");
        assert_eq!(HistoryErrorCode::Hook.as_str(), "E0607");
    }
}
