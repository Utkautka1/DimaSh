//! Строгое и lossy-преобразование сырых байтов в строки UTF-8.
//!
//! Вынесено в отдельный модуль, чтобы все кодеки (`json_decode`, `jsonl`,
//! потоковые мосты) использовали единую политику обработки битого UTF-8 и
//! возвращали стабильный код ошибки `E0403` (`DataErrorCode::InvalidUtf8`).

use crate::error::{DataError, DataResult};

/// Декодирует байты в `String`, возвращая ошибку при любом битом UTF-8.
///
/// Подходит для строгих API и конфигураций, где тихая замена на `U+FFFD`
/// могла бы скрыть повреждение данных.
pub fn bytes_to_string_strict(bytes: &[u8]) -> DataResult<String> {
    let text = std::str::from_utf8(bytes).map_err(|err| {
        DataError::invalid_utf8(format!(
            "invalid UTF-8 at byte {}: {err}",
            err.valid_up_to()
        ))
    })?;
    Ok(text.to_owned())
}

/// Декодирует байты в `String`, заменяя битые последовательности на `U+FFFD`.
///
/// Используется в человекочитаемом выводе и при чтении произвольных байтовых
/// потоков внешних утилит, когда падение из-за одного байта нежелательно.
pub fn bytes_to_string_lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Внутренний помощник для выбора строгого или lossy-режима декодирования.
pub(crate) fn decode_bytes(bytes: &[u8], strict_utf8: bool) -> DataResult<String> {
    if strict_utf8 {
        bytes_to_string_strict(bytes)
    } else {
        Ok(bytes_to_string_lossy(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DataErrorCode;

    #[test]
    fn decodes_valid_ascii_and_cyrillic_strictly() {
        assert_eq!(bytes_to_string_strict(b"hello").unwrap(), "hello");
        assert_eq!(
            bytes_to_string_strict("привет".as_bytes()).unwrap(),
            "привет"
        );
    }

    #[test]
    fn rejects_invalid_utf8_in_strict_mode() {
        let err = bytes_to_string_strict(&[0x66, 0x6f, 0xff, 0x6f]).unwrap_err();
        assert_eq!(err.code, DataErrorCode::InvalidUtf8);
    }

    #[test]
    fn replaces_invalid_utf8_in_lossy_mode() {
        assert_eq!(
            bytes_to_string_lossy(&[0x66, 0x6f, 0xff, 0x6f]),
            "fo\u{FFFD}o"
        );
    }
}
