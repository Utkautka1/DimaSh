//! Построчный кодек JSONL (JSON Lines) с безопасной обработкой `BrokenPipe`.
//!
//! Списки и таблицы кодируются по одному элементу/строке на строку вывода,
//! чтобы потоковые конвейеры (`| jq`, `| head`) могли читать записи
//! инкрементально. Ошибка `ErrorKind::BrokenPipe` трактуется как штатное
//! закрытие читателя и возвращает `Ok(false)`.

use std::io::{ErrorKind, Write};

use crate::codec::json_decode::decode_json;
use crate::codec::json_encode::encode_json_compact;
use crate::codec::utf8::decode_bytes;
use crate::error::{DataError, DataResult};
use crate::value::DataValue;

/// Кодирует [`DataValue`] в формат JSONL (строки разделены `\n`).
///
/// Для `List` и `Table` каждый элемент/строка записывается отдельной строкой
/// компактного JSON; для остальных значений формируется одна строка.
pub fn encode_jsonl(value: &DataValue) -> DataResult<String> {
    let lines = encode_jsonl_lines(value)?;
    Ok(lines.join("\n"))
}

/// Разбирает текст JSONL в вектор значений, пропуская пустые строки.
pub fn decode_jsonl(input: &str) -> DataResult<Vec<DataValue>> {
    let mut items = Vec::new();
    for (idx, line) in input.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let val = decode_json(line).map_err(|err| err.with_offset(idx + 1))?;
        items.push(val);
    }
    Ok(items)
}

/// Декодирует байты в UTF-8 и разбирает JSONL-поток в вектор значений.
pub fn decode_jsonl_bytes(input: &[u8], strict_utf8: bool) -> DataResult<Vec<DataValue>> {
    let text = decode_bytes(input, strict_utf8)?;
    decode_jsonl(&text)
}

/// Записывает [`DataValue`] как строки JSONL (с `\n` после каждой) в `writer`.
///
/// Возвращает `Ok(true)` при успешной записи и `Ok(false)`, если поток
/// вернул `ErrorKind::BrokenPipe` (например, получатель завершился раньше).
pub fn encode_jsonl_to_writer<W: Write>(value: &DataValue, writer: &mut W) -> DataResult<bool> {
    let lines = encode_jsonl_lines(value)?;
    for line in lines {
        if !write_line(writer, &line)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn encode_jsonl_lines(value: &DataValue) -> DataResult<Vec<String>> {
    match value {
        DataValue::List(items) => items.iter().map(encode_json_compact).collect(),
        DataValue::Table(table) => table.to_records().iter().map(encode_json_compact).collect(),
        other => Ok(vec![encode_json_compact(other)?]),
    }
}

fn write_line<W: Write>(writer: &mut W, line: &str) -> DataResult<bool> {
    if let Err(err) = writer.write_all(line.as_bytes()) {
        return handle_io_error(err);
    }
    if let Err(err) = writer.write_all(b"\n") {
        return handle_io_error(err);
    }
    Ok(true)
}

fn handle_io_error(err: std::io::Error) -> DataResult<bool> {
    if err.kind() == ErrorKind::BrokenPipe {
        return Ok(false);
    }
    Err(DataError::io(&err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::TableData;

    struct BrokenPipeWriter;

    impl Write for BrokenPipeWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(ErrorKind::BrokenPipe, "pipe closed"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn encodes_and_decodes_list_table_and_scalar() {
        let table = DataValue::Table(TableData::new(
            vec!["id".into()],
            vec![vec![DataValue::Int(1)], vec![DataValue::Int(2)]],
        ));
        let encoded = encode_jsonl(&table).unwrap();
        assert_eq!(encoded, "{\"id\":1}\n{\"id\":2}");
        let decoded = decode_jsonl(&format!("\n{encoded}\n  \n")).unwrap();
        assert_eq!(decoded.len(), 2);
        assert_eq!(encode_jsonl(&DataValue::Int(9)).unwrap(), "9");
    }

    #[test]
    fn returns_false_on_broken_pipe() {
        let mut writer = BrokenPipeWriter;
        let result = encode_jsonl_to_writer(&DataValue::Int(1), &mut writer).unwrap();
        assert!(!result);
    }

    #[test]
    fn writes_lines_to_buffer_and_decodes_bytes() {
        let mut buf = Vec::new();
        let val = DataValue::List(vec![DataValue::Bool(true), DataValue::Null]);
        assert!(encode_jsonl_to_writer(&val, &mut buf).unwrap());
        assert_eq!(buf, b"true\nnull\n");
        let parsed = decode_jsonl_bytes(&buf, true).unwrap();
        assert_eq!(parsed, vec![DataValue::Bool(true), DataValue::Null]);
    }
}
