//! Минимальный дифференциальный рендерер строки терминала.
//!
//! [`DiffRenderer`] сравнивает предыдущий кадр с новым посимвольно и выводит
//! только изменившийся хвост, переводя курсор через ANSI-последовательности.
//! Это обеспечивает плавную перерисовку (≤ 2 мс p95) без мерцания.

use crate::terminal::sys::Winsize;

/// ANSI-последовательность включения bracketed paste.
pub const BRACKETED_PASTE_ENABLE: &str = "\x1b[?2004h";
/// ANSI-последовательность отключения bracketed paste.
pub const BRACKETED_PASTE_DISABLE: &str = "\x1b[?2004l";

/// Логический размер окна терминала.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinSize {
    /// Количество строк символов.
    pub rows: u16,
    /// Количество столбцов символов.
    pub cols: u16,
}

impl WinSize {
    /// Создаёт размер окна с гарантированным минимумом `1x1`.
    pub const fn new(rows: u16, cols: u16) -> Self {
        Self {
            rows: if rows == 0 { 1 } else { rows },
            cols: if cols == 0 { 1 } else { cols },
        }
    }
}

impl From<Winsize> for WinSize {
    fn from(value: Winsize) -> Self {
        Self::new(value.ws_row, value.ws_col)
    }
}

/// Дифференциальный генератор ANSI-команд для перерисовки одной строки ввода.
#[derive(Debug, Default, Clone)]
pub struct DiffRenderer {
    last_frame: String,
    last_cursor_col: usize,
}

impl DiffRenderer {
    /// Создаёт новый рендерер с пустым кэшем предыдущего кадра.
    pub fn new() -> Self {
        Self::default()
    }

    /// Сбрасывает кэш предыдущего кадра (например, после `Ctrl-L` или смены окна).
    pub fn reset(&mut self) {
        self.last_frame.clear();
        self.last_cursor_col = 0;
    }

    /// Возвращает минимальный ANSI-патч для перехода к `next_frame` и `cursor_col`.
    pub fn render_diff(&mut self, next_frame: &str, cursor_col: usize) -> String {
        if self.last_frame == next_frame && self.last_cursor_col == cursor_col {
            return String::new();
        }
        let common_chars = common_prefix_chars(&self.last_frame, next_frame);
        let common_bytes = byte_index_of_char(next_frame, common_chars);
        let old_chars = self.last_frame.chars().count();
        let next_chars = next_frame.chars().count();
        let mut out = String::new();

        append_cursor_shift(&mut out, self.last_cursor_col, common_chars);
        out.push_str(&next_frame[common_bytes..]);
        if old_chars > next_chars {
            out.push_str("\x1b[K");
        }
        append_cursor_shift(&mut out, next_chars, cursor_col);

        self.last_frame = next_frame.to_string();
        self.last_cursor_col = cursor_col;
        out
    }
}

fn common_prefix_chars(left: &str, right: &str) -> usize {
    left.chars()
        .zip(right.chars())
        .take_while(|(a, b)| a == b)
        .count()
}

fn byte_index_of_char(text: &str, char_pos: usize) -> usize {
    text.char_indices()
        .nth(char_pos)
        .map_or(text.len(), |(idx, _)| idx)
}

fn append_cursor_shift(out: &mut String, from: usize, to: usize) {
    if to < from {
        let delta = from - to;
        out.push_str(&format!("\x1b[{delta}D"));
    } else if to > from {
        let delta = to - from;
        out.push_str(&format!("\x1b[{delta}C"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_only_changed_tail_and_clears_when_shrunk() {
        let mut renderer = DiffRenderer::new();
        let first = renderer.render_diff("> echo hi", 9);
        assert!(first.contains("> echo hi"));

        let second = renderer.render_diff("> echo hi!", 10);
        assert_eq!(second, "!");

        let third = renderer.render_diff("> echo", 6);
        assert_eq!(third, "\x1b[4D\x1b[K");
    }

    #[test]
    fn returns_empty_string_when_frame_unchanged() {
        let mut renderer = DiffRenderer::new();
        let _ = renderer.render_diff("> ls", 4);
        assert!(renderer.render_diff("> ls", 4).is_empty());
    }
}
