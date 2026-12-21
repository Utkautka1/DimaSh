//! Кольцевой буфер хвоста `stdout`/`stderr` с безопасной границей UTF-8.
//!
//! Ограничивает объём сохраняемого вывода по байтам (`max_bytes`), чтобы
//! снимки сбоев никогда не раздували память и диск. При усечении старых
//! байтов сдвигается до ближайшей валидной границы символа UTF-8 — никогда
//! не паникует и не разрезает многобайтовые символы (кириллица, emoji).

use std::collections::VecDeque;

/// Ограниченный по байтам буфер для хранения последних байтов вывода команды.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailRingBuffer {
    max_bytes: usize,
    buf: VecDeque<u8>,
}

impl TailRingBuffer {
    /// Создаёт буфер с максимальной ёмкостью `max_bytes` байт.
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            buf: VecDeque::new(),
        }
    }

    /// Возвращает максимальный допустимый размер буфера в байтах.
    pub const fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Возвращает текущее число сохранённых байтов.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// Возвращает `true`, если буфер пуст.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Добавляет срез байтов в конец буфера, вытесняя самые старые при
    /// превышении `max_bytes`.
    pub fn push_bytes(&mut self, bytes: &[u8]) {
        if self.max_bytes == 0 || bytes.is_empty() {
            return;
        }
        let slice = if bytes.len() >= self.max_bytes {
            self.buf.clear();
            &bytes[bytes.len() - self.max_bytes..]
        } else {
            bytes
        };
        self.evict_for(slice.len());
        self.buf.extend(slice);
    }

    /// Добавляет UTF-8 строку в конец буфера.
    pub fn push_str(&mut self, text: &str) {
        self.push_bytes(text.as_bytes());
    }

    /// Возвращает копию сырых байтов в хронологическом порядке.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.buf.iter().copied().collect()
    }

    /// Возвращает корректную UTF-8 строку, безопасно отбрасывая возможный
    /// незавершённый лидирующий символ после усечения по границе байтов.
    pub fn to_utf8_string(&self) -> String {
        let bytes = self.to_bytes();
        let start = find_valid_utf8_start(&bytes);
        String::from_utf8_lossy(&bytes[start..]).into_owned()
    }

    fn evict_for(&mut self, incoming: usize) {
        let total = self.buf.len().saturating_add(incoming);
        if total <= self.max_bytes {
            return;
        }
        let drop_count = total - self.max_bytes;
        self.buf.drain(..drop_count);
    }
}

/// Пропускает байты-продолжения UTF-8 (`10xxxxxx`) в начале среза, если
/// усечение буфера разрезало первый многобайтовый символ.
fn find_valid_utf8_start(bytes: &[u8]) -> usize {
    let mut start = 0;
    while start < bytes.len() && is_utf8_continuation(bytes[start]) {
        start += 1;
    }
    start
}

const fn is_utf8_continuation(byte: u8) -> bool {
    (byte & 0b1100_0000) == 0b1000_0000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_cyrillic_and_emoji_without_splitting_chars() {
        let mut ring = TailRingBuffer::new(9);
        ring.push_str("Привет🚀");
        assert!(ring.len() <= 9);
        let text = ring.to_utf8_string();
        assert!(!text.contains('\u{FFFD}'));
        assert!(text.ends_with('🚀'));
    }

    #[test]
    fn handles_zero_capacity_and_oversized_push() {
        let mut zero = TailRingBuffer::new(0);
        zero.push_str("ignored");
        assert!(zero.is_empty());

        let mut ring = TailRingBuffer::new(4);
        ring.push_str("abcdefgh");
        assert_eq!(ring.to_utf8_string(), "efgh");
    }
}
