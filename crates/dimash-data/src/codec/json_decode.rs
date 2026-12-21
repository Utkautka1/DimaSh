//! Рекурсивно-нисходящий парсер JSON (RFC 8259) без внешних зависимостей.
//!
//! Ограничивает глубину вложенности константой [`MAX_JSON_DEPTH`] для защиты
//! от переполнения стека на враждебных входах, поддерживает суррогатные пары
//! UTF-16 (`\uD83D\uDE00`) и сохраняет порядок ключей в [`DataValue::Record`].

use crate::codec::utf8::decode_bytes;
use crate::error::{DataError, DataResult};
use crate::value::DataValue;

/// Максимальная допустимая глубина вложенности массивов и объектов JSON.
pub const MAX_JSON_DEPTH: usize = 64;

/// Разбирает строку UTF-8 с одним значением JSON в [`DataValue`].
pub fn decode_json(input: &str) -> DataResult<DataValue> {
    let mut parser = JsonParser::new(input);
    parser.parse_root()
}

/// Декодирует байты (строго или lossy UTF-8) и разбирает значение JSON.
pub fn decode_json_bytes(input: &[u8], strict_utf8: bool) -> DataResult<DataValue> {
    let text = decode_bytes(input, strict_utf8)?;
    decode_json(&text)
}

struct JsonParser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
            depth: 0,
        }
    }

    fn parse_root(&mut self) -> DataResult<DataValue> {
        self.skip_ws();
        let value = self.parse_value()?;
        self.skip_ws();
        if self.pos < self.bytes.len() {
            return Err(DataError::invalid_json("trailing characters", self.pos));
        }
        Ok(value)
    }

    fn parse_value(&mut self) -> DataResult<DataValue> {
        let Some(b) = self.peek() else {
            return Err(DataError::invalid_json("unexpected end of input", self.pos));
        };
        match b {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(DataValue::String),
            b't' => self.parse_literal(b"true", DataValue::Bool(true)),
            b'f' => self.parse_literal(b"false", DataValue::Bool(false)),
            b'n' => self.parse_literal(b"null", DataValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(DataError::invalid_json("unexpected token", self.pos)),
        }
    }

    fn parse_object(&mut self) -> DataResult<DataValue> {
        self.enter_container()?;
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.eat_byte(b'}') {
            self.depth -= 1;
            return Ok(DataValue::Record(entries));
        }
        loop {
            entries.push(self.parse_object_entry()?);
            self.skip_ws();
            if self.eat_byte(b',') {
                self.skip_ws();
                continue;
            }
            self.expect_byte(b'}')?;
            self.depth -= 1;
            return Ok(DataValue::Record(entries));
        }
    }

    fn parse_object_entry(&mut self) -> DataResult<(String, DataValue)> {
        if self.peek() != Some(b'"') {
            return Err(DataError::invalid_json(
                "expected object key string",
                self.pos,
            ));
        }
        let key = self.parse_string()?;
        self.skip_ws();
        self.expect_byte(b':')?;
        self.skip_ws();
        let val = self.parse_value()?;
        Ok((key, val))
    }

    fn parse_array(&mut self) -> DataResult<DataValue> {
        self.enter_container()?;
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.eat_byte(b']') {
            self.depth -= 1;
            return Ok(DataValue::List(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            if self.eat_byte(b',') {
                self.skip_ws();
                continue;
            }
            self.expect_byte(b']')?;
            self.depth -= 1;
            return Ok(DataValue::List(items));
        }
    }

    fn enter_container(&mut self) -> DataResult<()> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err(DataError::json_depth(MAX_JSON_DEPTH, self.pos));
        }
        self.depth += 1;
        Ok(())
    }

    fn parse_string(&mut self) -> DataResult<String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        let mut chunk_start = self.pos;
        while let Some(b) = self.peek() {
            if b == b'"' {
                self.push_slice(&mut out, chunk_start)?;
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.push_slice(&mut out, chunk_start)?;
                let ch = self.parse_escape()?;
                out.push(ch);
                chunk_start = self.pos;
                continue;
            }
            if b < 0x20 {
                return Err(DataError::invalid_json("unescaped control char", self.pos));
            }
            self.pos += 1;
        }
        Err(DataError::invalid_json("unterminated string", self.pos))
    }

    fn push_slice(&self, out: &mut String, start: usize) -> DataResult<()> {
        let slice = self
            .input
            .get(start..self.pos)
            .ok_or_else(|| DataError::invalid_json("invalid UTF-8 boundary", start))?;
        out.push_str(slice);
        Ok(())
    }

    fn parse_escape(&mut self) -> DataResult<char> {
        self.pos += 1;
        let esc_pos = self.pos;
        let Some(b) = self.bump() else {
            return Err(DataError::invalid_json("unterminated escape", esc_pos));
        };
        match b {
            b'"' => Ok('"'),
            b'\\' => Ok('\\'),
            b'/' => Ok('/'),
            b'b' => Ok('\u{08}'),
            b'f' => Ok('\u{0C}'),
            b'n' => Ok('\n'),
            b'r' => Ok('\r'),
            b't' => Ok('\t'),
            b'u' => self.parse_unicode_escape(),
            _ => Err(DataError::invalid_json("invalid escape sequence", esc_pos)),
        }
    }

    fn parse_unicode_escape(&mut self) -> DataResult<char> {
        let start = self.pos;
        let first = self.parse_hex4()?;
        if (0xDC00..=0xDFFF).contains(&first) {
            return Err(DataError::invalid_json("unexpected low surrogate", start));
        }
        if (0xD800..=0xDBFF).contains(&first) {
            return self.parse_surrogate_pair(first, start);
        }
        char::from_u32(u32::from(first))
            .ok_or_else(|| DataError::invalid_json("invalid unicode scalar", start))
    }

    fn parse_surrogate_pair(&mut self, high: u16, start: usize) -> DataResult<char> {
        if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
            return Err(DataError::invalid_json("missing low surrogate", start));
        }
        let low = self.parse_hex4()?;
        if !(0xDC00..=0xDFFF).contains(&low) {
            return Err(DataError::invalid_json("invalid low surrogate", start));
        }
        let code = 0x10000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
        char::from_u32(code).ok_or_else(|| DataError::invalid_json("invalid surrogate pair", start))
    }

    fn parse_hex4(&mut self) -> DataResult<u16> {
        let start = self.pos;
        let mut value = 0u16;
        for _ in 0..4 {
            let Some(b) = self.bump() else {
                return Err(DataError::invalid_json("short unicode escape", start));
            };
            let digit = hex_digit(b)
                .ok_or_else(|| DataError::invalid_json("invalid hex digit", self.pos - 1))?;
            value = (value << 4) | u16::from(digit);
        }
        Ok(value)
    }

    fn parse_number(&mut self) -> DataResult<DataValue> {
        let start = self.pos;
        self.eat_byte(b'-');
        self.consume_int_part()?;
        let has_frac = self.consume_frac_part()?;
        let has_exp = self.consume_exp_part()?;
        let raw = self
            .input
            .get(start..self.pos)
            .ok_or_else(|| DataError::invalid_json("invalid number slice", start))?;
        parse_number_token(raw, has_frac || has_exp, start)
    }

    fn consume_int_part(&mut self) -> DataResult<()> {
        match self.bump() {
            Some(b'0') => Ok(()),
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
                Ok(())
            }
            _ => Err(DataError::invalid_json("invalid number", self.pos)),
        }
    }

    fn consume_frac_part(&mut self) -> DataResult<bool> {
        if !self.eat_byte(b'.') {
            return Ok(false);
        }
        self.consume_digits()?;
        Ok(true)
    }

    fn consume_exp_part(&mut self) -> DataResult<bool> {
        if !matches!(self.peek(), Some(b'e' | b'E')) {
            return Ok(false);
        }
        self.pos += 1;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.pos += 1;
        }
        self.consume_digits()?;
        Ok(true)
    }

    fn consume_digits(&mut self) -> DataResult<()> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(DataError::invalid_json("expected digit", self.pos));
        }
        Ok(())
    }

    fn parse_literal(&mut self, expected: &[u8], value: DataValue) -> DataResult<DataValue> {
        let end = self.pos + expected.len();
        if self.bytes.get(self.pos..end) == Some(expected) {
            self.pos = end;
            return Ok(value);
        }
        Err(DataError::invalid_json("invalid literal", self.pos))
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn eat_byte(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_byte(&mut self, expected: u8) -> DataResult<()> {
        if self.eat_byte(expected) {
            return Ok(());
        }
        let msg = format!("expected '{}'", char::from(expected));
        Err(DataError::invalid_json(msg, self.pos))
    }
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_number_token(raw: &str, is_float: bool, offset: usize) -> DataResult<DataValue> {
    if !is_float {
        if let Ok(i) = raw.parse::<i64>() {
            return Ok(DataValue::Int(i));
        }
    }
    let f = raw
        .parse::<f64>()
        .map_err(|_| DataError::invalid_json("invalid float", offset))?;
    if !f.is_finite() {
        return Err(DataError::invalid_json("non-finite number", offset));
    }
    Ok(DataValue::Float(f))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DataErrorCode;

    #[test]
    fn parses_primitives_and_surrogate_pairs() {
        assert_eq!(decode_json("null").unwrap(), DataValue::Null);
        assert_eq!(decode_json("true").unwrap(), DataValue::Bool(true));
        assert_eq!(decode_json("-42").unwrap(), DataValue::Int(-42));
        assert_eq!(decode_json("1.5e2").unwrap(), DataValue::Float(150.0));
        assert_eq!(
            decode_json("\"\\uD83D\\uDE00 привет\"").unwrap(),
            DataValue::String("😀 привет".into())
        );
    }

    #[test]
    fn preserves_object_key_order() {
        let val = decode_json("{\"z\":1,\"a\":2,\"m\":3}").unwrap();
        let DataValue::Record(entries) = val else {
            panic!("expected record");
        };
        let keys: Vec<&str> = entries.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["z", "a", "m"]);
    }

    #[test]
    fn enforces_depth_limit_and_rejects_bad_syntax() {
        let deep = "[".repeat(MAX_JSON_DEPTH + 1) + &"]".repeat(MAX_JSON_DEPTH + 1);
        let err = decode_json(&deep).unwrap_err();
        assert_eq!(err.code, DataErrorCode::JsonDepthExceeded);
        assert!(decode_json("01").is_err());
        assert!(decode_json("\"\\uD800\"").is_err());
        assert!(decode_json("1 2").is_err());
        assert!(decode_json("\"\x01\"").is_err());
    }

    #[test]
    fn decodes_bytes_in_strict_and_lossy_modes() {
        let raw = b"\"ok\xff\"";
        assert_eq!(
            decode_json_bytes(raw, false).unwrap(),
            DataValue::String("ok\u{FFFD}".into())
        );
        let err = decode_json_bytes(raw, true).unwrap_err();
        assert_eq!(err.code, DataErrorCode::InvalidUtf8);
    }
}
