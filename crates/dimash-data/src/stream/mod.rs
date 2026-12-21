//! Потоковые контейнеры, лимиты буфера и мост `Value -> Bytes` с обработкой `EPIPE`.
//!
//! Модуль защищает `dimash` от переполнения памяти при чтении неструктурированных
//! потоков ([`read_bytes_limited`], [`StreamLimits`]) и корректно завершает запись
//! в закрытый канал ([`BridgeWriteStatus::BrokenPipe`]) без паник и ложных ошибок.

use std::io::{Cursor, ErrorKind, Read, Write};

use crate::codec::encode_jsonl_to_writer;
use crate::error::{DataError, DataResult};
pub use crate::hooks::BridgeFormat;
use crate::hooks::TableFormatter;
use crate::value::DataValue;

/// Лимит размера байтового потока по умолчанию (16 МиБ) для защиты от OOM.
pub const DEFAULT_MAX_STREAM_BYTES: usize = 16 * 1024 * 1024;

/// Лимит количества элементов в структурированном потоке по умолчанию.
pub const DEFAULT_MAX_STREAM_ITEMS: usize = 100_000;

/// Размер одного буфера чтения при инкрементальном накоплении байтов.
const READ_CHUNK_SIZE: usize = 8192;

/// Ограничения объёма данных для защиты пайплайна от исчерпания памяти.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamLimits {
    /// Максимально допустимый размер байтового буфера (в байтах).
    pub max_bytes: usize,
    /// Максимально допустимое число элементов в списке или таблице.
    pub max_items: usize,
}

impl Default for StreamLimits {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_STREAM_BYTES, DEFAULT_MAX_STREAM_ITEMS)
    }
}

impl StreamLimits {
    /// Создаёт набор ограничений с явными порогами байтов и элементов.
    pub const fn new(max_bytes: usize, max_items: usize) -> Self {
        Self {
            max_bytes,
            max_items,
        }
    }

    /// Проверяет, что размер байтового буфера не превышает `max_bytes`.
    pub fn check_bytes(&self, len: usize) -> DataResult<()> {
        if len > self.max_bytes {
            return Err(DataError::limit_exceeded(format!(
                "stream byte size {len} exceeded limit {}",
                self.max_bytes
            )));
        }
        Ok(())
    }

    /// Проверяет, что количество элементов не превышает `max_items`.
    pub fn check_items(&self, count: usize) -> DataResult<()> {
        if count > self.max_items {
            return Err(DataError::limit_exceeded(format!(
                "stream item count {count} exceeded limit {}",
                self.max_items
            )));
        }
        Ok(())
    }
}

/// Результат записи [`DataValue`] в байтовый приёмник моста.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeWriteStatus {
    /// Все данные успешно записаны в приёмник.
    Completed,
    /// Читатель закрыл канал (`EPIPE` / `BrokenPipe`) — штатное завершение.
    BrokenPipe,
}

/// Гибридный поток между этапами конвейера: сырые байты или структурированное значение.
pub enum DataStream {
    /// Ленивый байтовый поток от внешней команды или файла.
    Bytes(Box<dyn Read + Send>),
    /// Материализованное структурированное значение [`DataValue`].
    Value(DataValue),
}

impl DataStream {
    /// Создаёт байтовый поток из уже прочитанного вектора байтов.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self::Bytes(Box::new(Cursor::new(bytes)))
    }

    /// Оборачивает структурированное значение в [`DataStream`].
    pub fn from_value(value: DataValue) -> Self {
        Self::Value(value)
    }

    /// Возвращает `true`, если поток содержит сырые байты.
    pub fn is_bytes(&self) -> bool {
        matches!(self, Self::Bytes(_))
    }

    /// Возвращает `true`, если поток содержит [`DataValue`].
    pub fn is_value(&self) -> bool {
        matches!(self, Self::Value(_))
    }

    /// Извлекает [`DataValue`], если поток структурированный.
    pub fn into_value(self) -> Option<DataValue> {
        match self {
            Self::Value(value) => Some(value),
            Self::Bytes(_) => None,
        }
    }
}

/// Читает поток чанками с немедленной остановкой при превышении `max_bytes`.
///
/// Повторяет системный вызов при `ErrorKind::Interrupted` (`EINTR`), чтобы
/// сигналы (например, `SIGCHLD` или `SIGWINCH`) не обрывали чтение пайпа.
pub fn read_bytes_limited<R: Read>(reader: &mut R, max_bytes: usize) -> DataResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0_u8; READ_CHUNK_SIZE];
    loop {
        let remaining = max_bytes.saturating_sub(out.len());
        // Запрашиваем на 1 байт больше остатка, чтобы сразу заметить переполнение.
        let chunk_len = READ_CHUNK_SIZE.min(remaining.saturating_add(1));
        let read = read_chunk_retry(reader, &mut buf[..chunk_len])?;
        if read == 0 {
            return Ok(out);
        }
        if read > remaining {
            return Err(DataError::limit_exceeded(format!(
                "stream exceeded byte limit {max_bytes}"
            )));
        }
        out.extend_from_slice(&buf[..read]);
    }
}

/// Выполняет одно чтение в буфер с повтором при прерывании сигналом (`EINTR`).
fn read_chunk_retry<R: Read>(reader: &mut R, buf: &mut [u8]) -> DataResult<usize> {
    loop {
        match reader.read(buf) {
            Ok(n) => return Ok(n),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => return Err(DataError::io(&err)),
        }
    }
}

/// Записывает [`DataValue`] во внешний байтовый поток в выбранном формате моста.
///
/// Для [`BridgeFormat::Jsonl`] делегирует запись в [`encode_jsonl_to_writer`].
/// Для [`BridgeFormat::Table`] использует переданный [`TableFormatter`] и
/// преобразует `ErrorKind::BrokenPipe` в [`BridgeWriteStatus::BrokenPipe`].
pub fn write_value_bridge<W: Write>(
    value: &DataValue,
    format: BridgeFormat,
    writer: &mut W,
    formatter: &dyn TableFormatter,
) -> DataResult<BridgeWriteStatus> {
    match format {
        BridgeFormat::Jsonl => match encode_jsonl_to_writer(value, writer)? {
            true => Ok(BridgeWriteStatus::Completed),
            false => Ok(BridgeWriteStatus::BrokenPipe),
        },
        BridgeFormat::Table => {
            let rendered = formatter.format_table(value)?;
            write_all_handling_epipe(writer, rendered.as_bytes())
        }
    }
}

/// Записывает весь срез байтов, трактуя `BrokenPipe` как штатное закрытие канала.
fn write_all_handling_epipe<W: Write>(
    writer: &mut W,
    data: &[u8],
) -> DataResult<BridgeWriteStatus> {
    match writer.write_all(data) {
        Ok(()) => Ok(BridgeWriteStatus::Completed),
        Err(err) if err.kind() == ErrorKind::BrokenPipe => Ok(BridgeWriteStatus::BrokenPipe),
        Err(err) => Err(DataError::io(&err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DataErrorCode;

    struct StubTableFormatter(&'static str);

    impl TableFormatter for StubTableFormatter {
        fn format_table(&self, _value: &DataValue) -> DataResult<String> {
            Ok(self.0.to_string())
        }
    }

    struct BrokenPipeWriter;

    impl Write for BrokenPipeWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(ErrorKind::BrokenPipe, "pipe closed"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct EintrOnceReader {
        data: Vec<u8>,
        offset: usize,
        interrupted: bool,
    }

    impl Read for EintrOnceReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(std::io::Error::new(ErrorKind::Interrupted, "EINTR"));
            }
            let remaining = &self.data[self.offset..];
            let count = remaining.len().min(buf.len());
            buf[..count].copy_from_slice(&remaining[..count]);
            self.offset += count;
            Ok(count)
        }
    }

    #[test]
    fn stream_limits_enforce_byte_and_item_bounds() {
        let limits = StreamLimits::new(8, 2);
        assert!(limits.check_bytes(8).is_ok());
        assert!(limits.check_items(2).is_ok());

        let byte_err = limits.check_bytes(9).unwrap_err();
        assert_eq!(byte_err.code, DataErrorCode::LimitExceeded);

        let item_err = limits.check_items(3).unwrap_err();
        assert_eq!(item_err.code, DataErrorCode::LimitExceeded);
    }

    #[test]
    fn data_stream_constructors_and_predicates() {
        let bytes_stream = DataStream::from_bytes(b"hi".to_vec());
        assert!(bytes_stream.is_bytes());
        assert!(!bytes_stream.is_value());
        assert!(bytes_stream.into_value().is_none());

        let value_stream = DataStream::from_value(DataValue::Int(7));
        assert!(value_stream.is_value());
        assert!(!value_stream.is_bytes());
        assert_eq!(value_stream.into_value(), Some(DataValue::Int(7)));
    }

    #[test]
    fn read_bytes_limited_exact_and_over_limit() {
        let mut exact = Cursor::new(b"12345".to_vec());
        let data = read_bytes_limited(&mut exact, 5).unwrap();
        assert_eq!(data, b"12345");

        let mut over = Cursor::new(b"123456".to_vec());
        let err = read_bytes_limited(&mut over, 5).unwrap_err();
        assert_eq!(err.code, DataErrorCode::LimitExceeded);

        let mut empty_zero = Cursor::new(Vec::<u8>::new());
        assert_eq!(read_bytes_limited(&mut empty_zero, 0).unwrap(), b"");

        let mut non_empty_zero = Cursor::new(b"x".to_vec());
        assert!(read_bytes_limited(&mut non_empty_zero, 0).is_err());
    }

    #[test]
    fn read_bytes_limited_retries_on_eintr() {
        let mut reader = EintrOnceReader {
            data: b"hello".to_vec(),
            offset: 0,
            interrupted: false,
        };
        let out = read_bytes_limited(&mut reader, 10).unwrap();
        assert_eq!(out, b"hello");
        assert!(reader.interrupted);
    }

    #[test]
    fn write_value_bridge_table_handles_completed_and_epipe() {
        let formatter = StubTableFormatter("col\nval\n");
        let val = DataValue::Null;

        let mut buf = Vec::new();
        let status = write_value_bridge(&val, BridgeFormat::Table, &mut buf, &formatter).unwrap();
        assert_eq!(status, BridgeWriteStatus::Completed);
        assert_eq!(buf, b"col\nval\n");

        let mut broken = BrokenPipeWriter;
        let status =
            write_value_bridge(&val, BridgeFormat::Table, &mut broken, &formatter).unwrap();
        assert_eq!(status, BridgeWriteStatus::BrokenPipe);
    }
}
