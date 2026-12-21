//! Типизированная модель ошибок крейта `dimash-data`.
//!
//! Ошибки кодируются стабильными идентификаторами `E0401`–`E0412`, чтобы
//! верхние слои (`dimash-eval`, `dimash-cli`, `dimash-lua`) могли надёжно
//! отличать ошибки синтаксиса JSON/предикатов, превышения лимитов и `EPIPE`.

use std::fmt;

/// Стабильный код ошибки подсистемы `dimash-data`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataErrorCode {
    /// Некорректный синтаксис JSON или JSONL (`E0401`).
    InvalidJson,
    /// Превышена максимальная глубина вложенности JSON (`E0402`).
    JsonDepthExceeded,
    /// Некорректная последовательность UTF-8 (`E0403`).
    InvalidUtf8,
    /// Недопустимое число с плавающей точкой для JSON (`NaN`/`Infinity`) (`E0404`).
    NonFiniteFloat,
    /// Ошибка разбора предиката или ключа сортировки (`E0405`).
    InvalidPredicate,
    /// Неподдерживаемый тип данных для оператора (`E0406`).
    TypeMismatch,
    /// Некорректный аргумент оператора (например, `take -1`) (`E0407`).
    InvalidArgument,
    /// Превышен лимит буфера или количества элементов потока (`E0408`).
    LimitExceeded,
    /// Ошибка ввода-вывода потока (кроме штатного `EPIPE`) (`E0409`).
    Io,
    /// Ошибка форматирования или пользовательского оператора (`E0410`).
    HookError,
}

impl DataErrorCode {
    /// Возвращает стабильный строковый код формата `E04XX`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidJson => "E0401",
            Self::JsonDepthExceeded => "E0402",
            Self::InvalidUtf8 => "E0403",
            Self::NonFiniteFloat => "E0404",
            Self::InvalidPredicate => "E0405",
            Self::TypeMismatch => "E0406",
            Self::InvalidArgument => "E0407",
            Self::LimitExceeded => "E0408",
            Self::Io => "E0409",
            Self::HookError => "E0410",
        }
    }
}

impl fmt::Display for DataErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Укрупнённая категория ошибки для маршрутизации и хуков.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataErrorKind {
    /// Ошибка сериализации или десериализации.
    Codec,
    /// Ошибка разбора или вычисления предиката.
    Predicate,
    /// Ошибка выполнения оператора пайплайна.
    Operator,
    /// Нарушение лимита памяти, размера или глубины.
    Limit,
    /// Системная ошибка чтения/записи.
    Io,
    /// Ошибка пользовательского расширения (Lua/хук).
    Hook,
}

/// Структурированная ошибка операций над данными и потоками.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataError {
    /// Стабильный код ошибки.
    pub code: DataErrorCode,
    /// Категория ошибки.
    pub kind: DataErrorKind,
    /// Человекочитаемое описание проблемы.
    pub message: String,
    /// Опциональное смещение в байтах или номер строки.
    pub offset: Option<usize>,
}

impl DataError {
    /// Создаёт новую ошибку без смещения.
    pub fn new(code: DataErrorCode, kind: DataErrorKind, message: impl Into<String>) -> Self {
        Self {
            code,
            kind,
            message: message.into(),
            offset: None,
        }
    }

    /// Прикрепляет байтовое смещение или номер строки к ошибке.
    pub fn with_offset(mut self, offset: usize) -> Self {
        self.offset = Some(offset);
        self
    }

    /// Создаёт ошибку некорректного JSON с указанием позиции.
    pub fn invalid_json(message: impl Into<String>, offset: usize) -> Self {
        Self::new(DataErrorCode::InvalidJson, DataErrorKind::Codec, message).with_offset(offset)
    }

    /// Создаёт ошибку превышения глубины вложенности JSON.
    pub fn json_depth(limit: usize, offset: usize) -> Self {
        let msg = format!("JSON nesting depth exceeded limit {limit}");
        Self::new(DataErrorCode::JsonDepthExceeded, DataErrorKind::Limit, msg).with_offset(offset)
    }

    /// Создаёт ошибку некорректного UTF-8.
    pub fn invalid_utf8(message: impl Into<String>) -> Self {
        Self::new(DataErrorCode::InvalidUtf8, DataErrorKind::Codec, message)
    }

    /// Создаёт ошибку нечислового (`NaN`/`Infinity`) `f64` при JSON-кодировании.
    pub fn non_finite_float(value: f64) -> Self {
        let msg = format!("cannot encode non-finite float {value} as JSON");
        Self::new(DataErrorCode::NonFiniteFloat, DataErrorKind::Codec, msg)
    }

    /// Создаёт ошибку разбора предиката.
    pub fn invalid_predicate(message: impl Into<String>) -> Self {
        Self::new(
            DataErrorCode::InvalidPredicate,
            DataErrorKind::Predicate,
            message,
        )
    }

    /// Создаёт ошибку несовпадения типов для оператора.
    pub fn type_mismatch(expected: &str, got: &str) -> Self {
        let msg = format!("expected {expected}, got {got}");
        Self::new(DataErrorCode::TypeMismatch, DataErrorKind::Operator, msg)
    }

    /// Создаёт ошибку недопустимого аргумента оператора.
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(
            DataErrorCode::InvalidArgument,
            DataErrorKind::Operator,
            message,
        )
    }

    /// Создаёт ошибку превышения лимита буфера или количества элементов.
    pub fn limit_exceeded(message: impl Into<String>) -> Self {
        Self::new(DataErrorCode::LimitExceeded, DataErrorKind::Limit, message)
    }

    /// Создаёт ошибку ввода-вывода.
    pub fn io(err: &std::io::Error) -> Self {
        Self::new(DataErrorCode::Io, DataErrorKind::Io, err.to_string())
    }

    /// Создаёт ошибку пользовательского хука или оператора.
    pub fn hook(message: impl Into<String>) -> Self {
        Self::new(DataErrorCode::HookError, DataErrorKind::Hook, message)
    }
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.offset {
            Some(off) => write!(f, "[{}] {} (at offset {off})", self.code, self.message),
            None => write!(f, "[{}] {}", self.code, self.message),
        }
    }
}

impl std::error::Error for DataError {}

/// Псевдоним результата для всех операций `dimash-data`.
pub type DataResult<T> = Result<T, DataError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_error_with_and_without_offset() {
        let plain = DataError::invalid_argument("take requires n >= 0");
        assert_eq!(plain.to_string(), "[E0407] take requires n >= 0");

        let with_off = DataError::invalid_json("unexpected token", 12);
        assert_eq!(
            with_off.to_string(),
            "[E0401] unexpected token (at offset 12)"
        );
    }

    #[test]
    fn exposes_stable_codes() {
        assert_eq!(DataErrorCode::InvalidJson.as_str(), "E0401");
        assert_eq!(DataErrorCode::JsonDepthExceeded.as_str(), "E0402");
        assert_eq!(DataErrorCode::InvalidUtf8.as_str(), "E0403");
        assert_eq!(DataErrorCode::LimitExceeded.as_str(), "E0408");
    }
}
