//! Встроенная команда `printf` без лишнего `fork` + `execve`.
//!
//! Поддерживает основные спецификаторы POSIX (`%s`, `%d`, `%i`, `%x`, `%X`, `%c`,
//! `%%`) и escape-последовательности (`\n`, `\r`, `\t`, `\0`, `\\`, `\xHH`).
//! Для редких форматов (ширина/точность/float) возвращает `None`, позволяя
//! вызывающему коду откатиться на системный `/usr/bin/printf`.

use std::iter::Peekable;
use std::str::Chars;

use crate::builtin::{BuiltinContext, BuiltinOutcome};
use crate::error::RuntimeError;

/// Максимальный размер байтов для in-process записи в pipe без блокировки.
pub const MAX_INLINE_PIPE_BYTES: usize = 65_536;

/// Реализация встроенной команды `printf FORMAT [ARGS...]`.
pub(crate) fn cmd_printf(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let Some(bytes) = format_printf(args) else {
        writeln!(ctx.stderr, "printf: неподдерживаемый формат")?;
        return Ok(BuiltinOutcome::Continue(1));
    };
    ctx.stdout.write_all(&bytes)?;
    Ok(BuiltinOutcome::Continue(0))
}

/// Форматирует аргументы `printf` в байты; возвращает `None` для неподдерживаемых форматов.
pub fn format_printf(args: &[String]) -> Option<Vec<u8>> {
    let (fmt, rest) = args.split_first()?;
    let mut out = Vec::with_capacity(fmt.len());
    let mut idx = 0usize;
    loop {
        let consumed = format_once(fmt, &rest[idx..], &mut out)?;
        idx += consumed;
        if consumed == 0 || idx >= rest.len() {
            break;
        }
    }
    Some(out)
}

fn format_once(fmt: &str, args: &[String], out: &mut Vec<u8>) -> Option<usize> {
    let mut chars = fmt.chars().peekable();
    let mut used = 0usize;
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => push_escape(&mut chars, out)?,
            '%' => used += push_spec(&mut chars, args.get(used), out)?,
            other => push_char(other, out),
        }
    }
    Some(used)
}

fn push_escape(chars: &mut Peekable<Chars<'_>>, out: &mut Vec<u8>) -> Option<()> {
    let next = chars.next()?;
    match next {
        'n' => out.push(b'\n'),
        'r' => out.push(b'\r'),
        't' => out.push(b'\t'),
        '0' => out.push(0),
        '\\' => out.push(b'\\'),
        'x' => out.push(parse_hex_byte(chars)?),
        other => {
            out.push(b'\\');
            push_char(other, out);
        }
    }
    Some(())
}

fn parse_hex_byte(chars: &mut Peekable<Chars<'_>>) -> Option<u8> {
    let hi = chars.next()?.to_digit(16)?;
    let lo = chars.next()?.to_digit(16)?;
    u8::try_from((hi << 4) | lo).ok()
}

fn push_spec(
    chars: &mut Peekable<Chars<'_>>,
    arg: Option<&String>,
    out: &mut Vec<u8>,
) -> Option<usize> {
    let spec = chars.next()?;
    let val = arg.map(String::as_str).unwrap_or("");
    match spec {
        '%' => {
            out.push(b'%');
            Some(0)
        }
        's' => {
            out.extend_from_slice(val.as_bytes());
            Some(1)
        }
        'd' | 'i' => {
            let n = parse_i64(val);
            out.extend_from_slice(n.to_string().as_bytes());
            Some(1)
        }
        'x' => {
            let n = parse_i64(val);
            out.extend_from_slice(format!("{n:x}").as_bytes());
            Some(1)
        }
        'X' => {
            let n = parse_i64(val);
            out.extend_from_slice(format!("{n:X}").as_bytes());
            Some(1)
        }
        'c' => {
            if let Some(ch) = val.chars().next() {
                push_char(ch, out);
            }
            Some(1)
        }
        _ => None,
    }
}

fn parse_i64(raw: &str) -> i64 {
    raw.trim().parse::<i64>().unwrap_or(0)
}

fn push_char(ch: char, out: &mut Vec<u8>) {
    let mut buf = [0u8; 4];
    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_basic_escapes_and_strings() {
        let args = vec!["hello %s\\n".to_owned(), "world".to_owned()];
        assert_eq!(format_printf(&args), Some(b"hello world\n".to_vec()));
    }

    #[test]
    fn formats_integers_hex_percent_and_repeats_format() {
        let args = vec![
            "%d:%x:%X:%%\\n".to_owned(),
            "26".to_owned(),
            "26".to_owned(),
            "26".to_owned(),
        ];
        assert_eq!(format_printf(&args), Some(b"26:1a:1A:%\n".to_vec()));
        let repeat = vec!["%s,".to_owned(), "a".to_owned(), "b".to_owned()];
        assert_eq!(format_printf(&repeat), Some(b"a,b,".to_vec()));
    }

    #[test]
    fn returns_none_for_unsupported_width_specifier() {
        let args = vec!["%5d".to_owned(), "7".to_owned()];
        assert_eq!(format_printf(&args), None);
    }
}
