//! Разбор клавиш, escape-последовательностей, UTF-8 и bracketed paste.
//!
//! [`KeyDecoder`] работает как потоковый автомат поверх произвольных чанков
//! байт: корректно склеивает многобайтовые символы UTF-8, CSI/SS3-последовательности
//! стрелок, `Home`/`End`/`Delete`, комбинации `Ctrl`/`Alt` и вставку
//! `\x1b[200~...\x1b[201~`, гарантируя, что вставленный текст никогда не
//! превращается в набор отдельных нажатий `Enter`.

use crate::error::{LineErrorCode, LineResult};

/// Начальный маркер режима bracketed paste.
pub const PASTE_START: &[u8] = b"\x1b[200~";
/// Завершающий маркер режима bracketed paste.
pub const PASTE_END: &[u8] = b"\x1b[201~";

/// Логическая клавиша терминала.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    /// Печатный символ Unicode.
    Char(char),
    /// Комбинация `Ctrl+<char>` (буква хранится в нижнем регистре).
    Ctrl(char),
    /// Комбинация `Alt+<char>`.
    Alt(char),
    /// Клавиша `Enter`.
    Enter,
    /// Клавиша `Tab`.
    Tab,
    /// Клавиша `Backspace`.
    Backspace,
    /// Клавиша `Delete`.
    Delete,
    /// Клавиша `Esc`.
    Esc,
    /// Стрелка вверх.
    Up,
    /// Стрелка вниз.
    Down,
    /// Стрелка влево.
    Left,
    /// Стрелка вправо.
    Right,
    /// Клавиша `Home`.
    Home,
    /// Клавиша `End`.
    End,
    /// Вставленный через bracketed paste фрагмент текста.
    Paste(String),
}

/// Событие ввода, произведённое [`KeyDecoder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    /// Декодированная клавиша или блок вставки.
    pub key: Key,
}

impl KeyEvent {
    /// Создаёт новое событие клавиши.
    pub const fn new(key: Key) -> Self {
        Self { key }
    }
}

/// Повторяет замыкание чтения при `EINTR` (удобно для обёрток над `io::Error`).
pub fn retry_on_eintr<T, F>(mut op: F) -> LineResult<T>
where
    F: FnMut() -> LineResult<T>,
{
    loop {
        match op() {
            Err(err)
                if err.code == LineErrorCode::ReadFailed
                    && err.os_errno == Some(super::sys::EINTR) =>
            {
                continue;
            }
            other => return other,
        }
    }
}

/// Потоковый декодер байтов терминала в события [`KeyEvent`].
#[derive(Debug, Default)]
pub struct KeyDecoder {
    pending: Vec<u8>,
    in_paste: bool,
    paste_buf: Vec<u8>,
}

impl KeyDecoder {
    /// Создаёт новый пустой декодер.
    pub fn new() -> Self {
        Self::default()
    }

    /// Подаёт очередную порцию байт и возвращает все полностью разобранные события.
    pub fn push_bytes(&mut self, bytes: &[u8]) -> Vec<KeyEvent> {
        self.pending.extend_from_slice(bytes);
        self.drain_events()
    }

    /// Завершает ожидание незавершённого `ESC` (например, после короткого таймаута).
    pub fn flush_escape(&mut self) -> Vec<KeyEvent> {
        if self.pending == [0x1b] {
            self.pending.clear();
            return vec![KeyEvent::new(Key::Esc)];
        }
        Vec::new()
    }

    fn drain_events(&mut self) -> Vec<KeyEvent> {
        let mut out = Vec::new();
        loop {
            if self.in_paste {
                if let Some(ev) = self.consume_paste() {
                    out.push(ev);
                    continue;
                }
                break;
            }
            let Some(ev) = self.consume_next() else {
                break;
            };
            out.push(ev);
        }
        out
    }

    fn consume_paste(&mut self) -> Option<KeyEvent> {
        if let Some(pos) = find_subslice(&self.pending, PASTE_END) {
            self.paste_buf.extend_from_slice(&self.pending[..pos]);
            self.pending.drain(..pos + PASTE_END.len());
            self.in_paste = false;
            let text = String::from_utf8_lossy(&self.paste_buf).into_owned();
            self.paste_buf.clear();
            return Some(KeyEvent::new(Key::Paste(text)));
        }
        let keep = PASTE_END.len().saturating_sub(1);
        if self.pending.len() > keep {
            let take = self.pending.len() - keep;
            self.paste_buf.extend_from_slice(&self.pending[..take]);
            self.pending.drain(..take);
        }
        None
    }

    fn consume_next(&mut self) -> Option<KeyEvent> {
        let first = *self.pending.first()?;
        if first == 0x1b {
            return self.consume_escape();
        }
        if first < 0x80 {
            self.pending.remove(0);
            return Some(KeyEvent::new(decode_ascii(first)));
        }
        self.consume_utf8(first)
    }

    fn consume_escape(&mut self) -> Option<KeyEvent> {
        if self.pending.len() < 2 {
            return None;
        }
        let second = self.pending[1];
        if second == b'[' {
            return self.consume_csi();
        }
        if second == b'O' {
            return self.consume_ss3();
        }
        self.pending.drain(..2);
        let ch = second as char;
        Some(KeyEvent::new(Key::Alt(ch.to_ascii_lowercase())))
    }

    fn consume_csi(&mut self) -> Option<KeyEvent> {
        if self.pending.starts_with(PASTE_START) {
            self.pending.drain(..PASTE_START.len());
            self.in_paste = true;
            return self.consume_paste();
        }
        if PASTE_START.starts_with(&self.pending) {
            return None;
        }
        let end = self
            .pending
            .iter()
            .skip(2)
            .position(|b| (0x40..=0x7e).contains(b))?;
        let seq_end = 2 + end + 1;
        let params: Vec<u8> = self.pending[2..seq_end - 1].to_vec();
        let final_byte = self.pending[seq_end - 1];
        self.pending.drain(..seq_end);
        map_csi(&params, final_byte).map(KeyEvent::new)
    }

    fn consume_ss3(&mut self) -> Option<KeyEvent> {
        if self.pending.len() < 3 {
            return None;
        }
        let code = self.pending[2];
        self.pending.drain(..3);
        let key = match code {
            b'H' => Key::Home,
            b'F' => Key::End,
            b'A' => Key::Up,
            b'B' => Key::Down,
            b'C' => Key::Right,
            b'D' => Key::Left,
            _ => Key::Esc,
        };
        Some(KeyEvent::new(key))
    }

    fn consume_utf8(&mut self, lead: u8) -> Option<KeyEvent> {
        let needed = utf8_char_len(lead);
        if self.pending.len() < needed {
            return None;
        }
        let slice = self.pending[..needed].to_vec();
        self.pending.drain(..needed);
        let text = String::from_utf8_lossy(&slice);
        text.chars().next().map(|ch| KeyEvent::new(Key::Char(ch)))
    }
}

fn decode_ascii(byte: u8) -> Key {
    match byte {
        b'\r' | b'\n' => Key::Enter,
        b'\t' => Key::Tab,
        0x7f | 0x08 => Key::Backspace,
        1..=26 => Key::Ctrl((b'a' + (byte - 1)) as char),
        _ => Key::Char(byte as char),
    }
}

fn map_csi(params: &[u8], final_byte: u8) -> Option<Key> {
    if params == b"1;3" {
        return match final_byte {
            b'C' => Some(Key::Alt('f')),
            b'D' => Some(Key::Alt('b')),
            _ => None,
        };
    }
    let key = match final_byte {
        b'A' => Key::Up,
        b'B' => Key::Down,
        b'C' => Key::Right,
        b'D' => Key::Left,
        b'H' => Key::Home,
        b'F' => Key::End,
        b'~' => match params {
            b"1" | b"7" => Key::Home,
            b"3" => Key::Delete,
            b"4" | b"8" => Key::End,
            _ => return None,
        },
        _ => return None,
    };
    Some(key)
}

const fn utf8_char_len(lead: u8) -> usize {
    if lead & 0xe0 == 0xc0 {
        2
    } else if lead & 0xf0 == 0xe0 {
        3
    } else if lead & 0xf8 == 0xf0 {
        4
    } else {
        1
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_arrows_ctrl_alt_and_utf8() {
        let mut dec = KeyDecoder::new();
        let events = dec.push_bytes(b"\x1b[A\x1b[B\x1b[3~\x01\x1bf");
        let keys: Vec<Key> = events.into_iter().map(|e| e.key).collect();
        assert_eq!(
            keys,
            vec![
                Key::Up,
                Key::Down,
                Key::Delete,
                Key::Ctrl('a'),
                Key::Alt('f')
            ]
        );
        let cyr = "п".as_bytes();
        assert!(dec.push_bytes(&cyr[..1]).is_empty());
        let done = dec.push_bytes(&cyr[1..]);
        assert_eq!(done, vec![KeyEvent::new(Key::Char('п'))]);
    }

    #[test]
    fn decodes_bracketed_paste_across_chunks() {
        let mut dec = KeyDecoder::new();
        assert!(dec.push_bytes(b"\x1b[200~echo 1\n").is_empty());
        let ev = dec.push_bytes(b"echo 2\x1b[201~");
        assert_eq!(
            ev,
            vec![KeyEvent::new(Key::Paste("echo 1\necho 2".to_string()))]
        );
    }
}
