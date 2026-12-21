//! UTF-8-безопасный буфер редактируемой командной строки.
//!
//! [`LineBuffer`] гарантирует, что позиция курсора всегда находится на валидной
//! границе символа UTF-8 (включая кириллицу и эмодзи). Проверка многострочного
//! ввода опирается напрямую на [`dimash_syntax::parse_source`] и статус
//! [`ParseStatus::Incomplete`]. Безопасная вставка [`LineBuffer::insert_paste`]
//! удаляет управляющие escape-последовательности и нормализует переводы строк,
//! не вызывая автоматического исполнения команды.

use dimash_syntax::{ParseStatus, parse_source};

/// Буфер редактирования строки с курсором в байтах на границе UTF-8 символа.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineBuffer {
    text: String,
    cursor: usize,
}

impl LineBuffer {
    /// Создаёт пустой буфер с курсором в начале.
    pub fn new() -> Self {
        Self::default()
    }

    /// Создаёт буфер с заданным текстом и курсором в конце строки.
    pub fn from_text(text: impl Into<String>) -> Self {
        let text = text.into();
        let cursor = text.len();
        Self { text, cursor }
    }

    /// Возвращает текущее содержимое буфера.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Возвращает текущую байтовую позицию курсора (всегда на границе символа).
    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    /// Возвращает позицию курсора в символах Unicode (`chars`).
    pub fn cursor_chars(&self) -> usize {
        self.text[..self.cursor].chars().count()
    }

    /// Полностью очищает буфер и сбрасывает курсор.
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Заменяет содержимое буфера строкой `text`, ставя курсор в конец.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.len();
    }

    /// Вставляет один символ в позицию курсора.
    pub fn insert_char(&mut self, ch: char) {
        self.text.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
    }

    /// Вставляет строку в позицию курсора (используется для обычного текста).
    pub fn insert_str(&mut self, s: &str) {
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
    }

    /// Безопасно вставляет текст из bracketed paste без автозапуска.
    ///
    /// Нормализует `\r\n` и `\r` в `\n`, а также удаляет опасные управляющие
    /// символы (`NUL`, `ESC` и прочие ASCII-control кроме `\n` и `\t`).
    pub fn insert_paste(&mut self, raw: &str) {
        let sanitized = sanitize_paste(raw);
        self.insert_str(&sanitized);
    }

    /// Удаляет символ слева от курсора (`Backspace`).
    pub fn backspace(&mut self) -> bool {
        let Some(prev) = self.prev_char_boundary() else {
            return false;
        };
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
        true
    }

    /// Удаляет символ под курсором (`Delete`).
    pub fn delete_char(&mut self) -> bool {
        let Some(next) = self.next_char_boundary() else {
            return false;
        };
        self.text.drain(self.cursor..next);
        true
    }

    /// Удаляет слово слева от курсора (`Ctrl-W`).
    pub fn delete_word_left(&mut self) -> bool {
        let target = self.prev_word_boundary();
        if target == self.cursor {
            return false;
        }
        self.text.drain(target..self.cursor);
        self.cursor = target;
        true
    }

    /// Удаляет текст от начала строки до курсора (`Ctrl-U`).
    pub fn kill_to_start(&mut self) -> String {
        let killed = self.text.drain(..self.cursor).collect();
        self.cursor = 0;
        killed
    }

    /// Удаляет текст от курсора до конца строки (`Ctrl-K`).
    pub fn kill_to_end(&mut self) -> String {
        self.text.drain(self.cursor..).collect()
    }

    /// Сдвигает курсор на один символ влево.
    pub fn move_left(&mut self) -> bool {
        let Some(prev) = self.prev_char_boundary() else {
            return false;
        };
        self.cursor = prev;
        true
    }

    /// Сдвигает курсор на один символ вправо.
    pub fn move_right(&mut self) -> bool {
        let Some(next) = self.next_char_boundary() else {
            return false;
        };
        self.cursor = next;
        true
    }

    /// Сдвигает курсор на одно слово влево (`Alt-B` / `b`).
    pub fn move_word_left(&mut self) -> bool {
        let target = self.prev_word_boundary();
        if target == self.cursor {
            return false;
        }
        self.cursor = target;
        true
    }

    /// Сдвигает курсор на одно слово вправо (`Alt-F` / `w`).
    pub fn move_word_right(&mut self) -> bool {
        let target = self.next_word_boundary();
        if target == self.cursor {
            return false;
        }
        self.cursor = target;
        true
    }

    /// Перемещает курсор в начало текущей строки (`Home` / `Ctrl-A`).
    pub fn move_home(&mut self) {
        let start = self.text[..self.cursor]
            .rfind('\n')
            .map_or(0, |pos| pos + 1);
        self.cursor = start;
    }

    /// Перемещает курсор в конец текущей строки (`End` / `Ctrl-E`).
    pub fn move_end(&mut self) {
        let end = self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |rel| self.cursor + rel);
        self.cursor = end;
    }

    /// Перемещает курсор на одну логическую строку вверх.
    pub fn move_line_up(&mut self) -> bool {
        let line_start = self.text[..self.cursor]
            .rfind('\n')
            .map_or(0, |pos| pos + 1);
        if line_start == 0 {
            return false;
        }
        let col = self.text[line_start..self.cursor].chars().count();
        let prev_end = line_start - 1;
        let prev_start = self.text[..prev_end].rfind('\n').map_or(0, |pos| pos + 1);
        self.cursor = char_offset_to_byte(&self.text, prev_start, prev_end, col);
        true
    }

    /// Перемещает курсор на одну логическую строку вниз.
    pub fn move_line_down(&mut self) -> bool {
        let Some(nl_rel) = self.text[self.cursor..].find('\n') else {
            return false;
        };
        let line_start = self.text[..self.cursor]
            .rfind('\n')
            .map_or(0, |pos| pos + 1);
        let col = self.text[line_start..self.cursor].chars().count();
        let next_start = self.cursor + nl_rel + 1;
        let next_end = self.text[next_start..]
            .find('\n')
            .map_or(self.text.len(), |rel| next_start + rel);
        self.cursor = char_offset_to_byte(&self.text, next_start, next_end, col);
        true
    }

    /// Проверяет через `dimash_syntax::parse_source`, требует ли ввод продолжения.
    pub fn is_incomplete(&self) -> bool {
        if self.text.trim().is_empty() {
            return false;
        }
        parse_source(&self.text).status == ParseStatus::Incomplete
    }

    fn prev_char_boundary(&self) -> Option<usize> {
        if self.cursor == 0 {
            return None;
        }
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
    }

    fn next_char_boundary(&self) -> Option<usize> {
        let ch = self.text[self.cursor..].chars().next()?;
        Some(self.cursor + ch.len_utf8())
    }

    fn prev_word_boundary(&self) -> usize {
        let mut iter = self.text[..self.cursor].char_indices().rev();
        let mut idx = self.cursor;
        let mut skipped_ws = false;
        for (i, ch) in &mut iter {
            if ch.is_whitespace() {
                if skipped_ws {
                    break;
                }
                idx = i;
            } else {
                skipped_ws = true;
                idx = i;
            }
        }
        idx
    }

    fn next_word_boundary(&self) -> usize {
        let mut iter = self.text[self.cursor..].char_indices();
        let mut saw_ws = false;
        for (rel, ch) in &mut iter {
            if ch.is_whitespace() {
                saw_ws = true;
            } else if saw_ws {
                return self.cursor + rel;
            }
        }
        self.text.len()
    }
}

fn char_offset_to_byte(text: &str, start: usize, end: usize, col: usize) -> usize {
    text[start..end]
        .char_indices()
        .nth(col)
        .map_or(end, |(rel, _)| start + rel)
}

fn sanitize_paste(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    normalized
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_and_deletes_utf8_cyrillic_and_emoji() {
        let mut buf = LineBuffer::from_text("привет 🚀 мир");
        assert!(buf.move_word_left());
        assert!(buf.delete_word_left());
        assert_eq!(buf.as_str(), "привет мир");
        assert!(buf.move_left());
        buf.insert_char('!');
        assert_eq!(buf.as_str(), "привет! мир");
        assert!(buf.text.is_char_boundary(buf.cursor()));
    }

    #[test]
    fn detects_incomplete_syntax_and_sanitizes_paste() {
        let mut buf = LineBuffer::from_text("if true {");
        assert!(buf.is_incomplete());
        buf.set_text("echo \"незакрытая");
        assert!(buf.is_incomplete());
        buf.set_text("echo ok");
        assert!(!buf.is_incomplete());

        buf.clear();
        buf.insert_paste("echo 1\r\n\x1b[201~echo 2\x00");
        assert_eq!(buf.as_str(), "echo 1\n[201~echo 2");
    }
}
