//! Сериализатор [`DataValue`] в JSON (RFC 8259) без внешних зависимостей.
//!
//! Гарантирует сохранение порядка ключей в `DataValue::Record`, проверку
//! конечности чисел с плавающей точкой (`NaN`/`Infinity` -> `E0404`),
//! экранирование управляющих символов по RFC 8259 и преобразование `Table`
//! в массив объектов.

use std::fmt::Write;

use crate::error::{DataError, DataResult};
use crate::value::DataValue;

/// Кодирует [`DataValue`] в компактную однострочную строку JSON.
pub fn encode_json_compact(value: &DataValue) -> DataResult<String> {
    let mut encoder = JsonEncoder::new(false);
    encoder.write_value(value)?;
    Ok(encoder.out)
}

/// Кодирует [`DataValue`] в отформатированный JSON с отступами в 2 пробела.
pub fn encode_json_pretty(value: &DataValue) -> DataResult<String> {
    let mut encoder = JsonEncoder::new(true);
    encoder.write_value(value)?;
    Ok(encoder.out)
}

struct JsonEncoder {
    out: String,
    pretty: bool,
    indent: usize,
}

impl JsonEncoder {
    fn new(pretty: bool) -> Self {
        Self {
            out: String::new(),
            pretty,
            indent: 0,
        }
    }

    fn write_value(&mut self, value: &DataValue) -> DataResult<()> {
        match value {
            DataValue::Null => self.out.push_str("null"),
            DataValue::Bool(b) => self.out.push_str(if *b { "true" } else { "false" }),
            DataValue::Int(n) => self.write_int(*n),
            DataValue::Float(f) => self.write_float(*f)?,
            DataValue::String(s) => write_escaped_string(&mut self.out, s),
            DataValue::Bytes(b) => self.write_bytes_lossy(b),
            DataValue::List(items) => self.write_array(items)?,
            DataValue::Record(entries) => self.write_object(entries)?,
            DataValue::Table(table) => self.write_array(&table.to_records())?,
        }
        Ok(())
    }

    fn write_int(&mut self, value: i64) {
        let _ = write!(self.out, "{value}");
    }

    fn write_float(&mut self, value: f64) -> DataResult<()> {
        if !value.is_finite() {
            return Err(DataError::non_finite_float(value));
        }
        let _ = write!(self.out, "{value}");
        Ok(())
    }

    fn write_bytes_lossy(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        write_escaped_string(&mut self.out, &text);
    }

    fn write_array(&mut self, items: &[DataValue]) -> DataResult<()> {
        if items.is_empty() {
            self.out.push_str("[]");
            return Ok(());
        }
        self.out.push('[');
        self.indent += 1;
        for (idx, item) in items.iter().enumerate() {
            self.write_item_sep(idx == 0);
            self.write_value(item)?;
        }
        self.indent -= 1;
        self.write_closing_indent(']');
        Ok(())
    }

    fn write_object(&mut self, entries: &[(String, DataValue)]) -> DataResult<()> {
        if entries.is_empty() {
            self.out.push_str("{}");
            return Ok(());
        }
        self.out.push('{');
        self.indent += 1;
        for (idx, (key, val)) in entries.iter().enumerate() {
            self.write_item_sep(idx == 0);
            write_escaped_string(&mut self.out, key);
            self.out.push_str(if self.pretty { ": " } else { ":" });
            self.write_value(val)?;
        }
        self.indent -= 1;
        self.write_closing_indent('}');
        Ok(())
    }

    fn write_item_sep(&mut self, first: bool) {
        if !first {
            self.out.push(',');
        }
        if self.pretty {
            self.out.push('\n');
            self.push_indent();
        }
    }

    fn write_closing_indent(&mut self, ch: char) {
        if self.pretty {
            self.out.push('\n');
            self.push_indent();
        }
        self.out.push(ch);
    }

    fn push_indent(&mut self) {
        for _ in 0..self.indent {
            self.out.push_str("  ");
        }
    }
}

fn write_escaped_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DataErrorCode;
    use crate::value::TableData;

    #[test]
    fn encodes_scalars_and_escapes_strings() {
        assert_eq!(encode_json_compact(&DataValue::Null).unwrap(), "null");
        assert_eq!(encode_json_compact(&DataValue::Bool(true)).unwrap(), "true");
        assert_eq!(encode_json_compact(&DataValue::Int(-7)).unwrap(), "-7");
        assert_eq!(
            encode_json_compact(&DataValue::String("a\"b\\c\n\x01".into())).unwrap(),
            "\"a\\\"b\\\\c\\n\\u0001\""
        );
    }

    #[test]
    fn rejects_non_finite_floats() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let err = encode_json_compact(&DataValue::Float(bad)).unwrap_err();
            assert_eq!(err.code, DataErrorCode::NonFiniteFloat);
        }
    }

    #[test]
    fn encodes_record_preserving_order_and_table() {
        let rec = DataValue::Record(vec![
            ("z".into(), DataValue::Int(1)),
            ("a".into(), DataValue::Bytes(b"ok\xff".to_vec())),
        ]);
        assert_eq!(
            encode_json_compact(&rec).unwrap(),
            "{\"z\":1,\"a\":\"ok\u{FFFD}\"}"
        );
        let table = DataValue::Table(TableData::new(
            vec!["k".into()],
            vec![vec![DataValue::Int(42)]],
        ));
        assert_eq!(encode_json_compact(&table).unwrap(), "[{\"k\":42}]");
    }

    #[test]
    fn encodes_pretty_json() {
        let val = DataValue::Record(vec![("a".into(), DataValue::List(vec![DataValue::Int(1)]))]);
        assert_eq!(
            encode_json_pretty(&val).unwrap(),
            "{\n  \"a\": [\n    1\n  ]\n}"
        );
    }
}
