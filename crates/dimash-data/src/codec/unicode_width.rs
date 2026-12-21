//! Расчёт терминальной ширины строк Unicode, усечение и выравнивание.
//!
//! Модуль заменяет внешнюю зависимость `unicode-width` для табличного рендера:
//! ASCII и кириллица занимают 1 колонку, комбинируемые диакритические знаки —
//! 0, а распространённые CJK-иероглифы, полноширинные символы и эмодзи — 2.

/// Возвращает приближённую ширину строки в колонках моноширинного терминала.
pub fn display_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

/// Усекает строку так, чтобы её ширина не превышала `max_width` колонок.
///
/// Если строка усекается и `max_width >= 1`, в конец добавляется символ `…`.
/// При `max_width == 0` возвращается пустая строка.
pub fn truncate_to_width(text: &str, max_width: usize) -> String {
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 0 {
        return String::new();
    }
    let budget = max_width - 1;
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let w = char_width(ch);
        if used + w > budget {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

/// Дополняет строку пробелами справа до целевой терминальной ширины `width`.
///
/// Если строка уже шире `width`, она возвращается без изменений.
pub fn pad_to_width(text: &str, width: usize) -> String {
    let current = display_width(text);
    if current >= width {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + (width - current));
    out.push_str(text);
    for _ in 0..(width - current) {
        out.push(' ');
    }
    out
}

fn char_width(ch: char) -> usize {
    if is_zero_width(ch) {
        0
    } else if is_wide_char(ch) {
        2
    } else {
        1
    }
}

fn is_zero_width(ch: char) -> bool {
    let cp = u32::from(ch);
    cp < 0x20
        || (0x7F..0xA0).contains(&cp)
        || (0x0300..=0x036F).contains(&cp)
        || (0x1AB0..=0x1AFF).contains(&cp)
        || (0x1DC0..=0x1DFF).contains(&cp)
        || (0x200B..=0x200F).contains(&cp)
        || (0x202A..=0x202E).contains(&cp)
        || (0x20D0..=0x20FF).contains(&cp)
        || (0xFE00..=0xFE0F).contains(&cp)
        || (0xFE20..=0xFE2F).contains(&cp)
        || cp == 0xFEFF
}

fn is_wide_char(ch: char) -> bool {
    let cp = u32::from(ch);
    (0x1100..=0x115F).contains(&cp)
        || (0x2600..=0x27BF).contains(&cp)
        || (0x2E80..=0xA4CF).contains(&cp)
        || (0xAC00..=0xD7A3).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFE10..=0xFE6F).contains(&cp)
        || (0xFF00..=0xFF60).contains(&cp)
        || (0xFFE0..=0xFFE6).contains(&cp)
        || (0x1F000..=0x1FAFF).contains(&cp)
        || (0x20000..=0x2FFFD).contains(&cp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_ascii_cyrillic_combining_and_wide_chars() {
        assert_eq!(display_width("abc"), 3);
        assert_eq!(display_width("привет"), 6);
        assert_eq!(display_width("e\u{0301}"), 1);
        assert_eq!(display_width("中文"), 4);
        assert_eq!(display_width("😀"), 2);
    }

    #[test]
    fn truncates_with_ellipsis_respecting_width() {
        assert_eq!(truncate_to_width("hello", 5), "hello");
        assert_eq!(truncate_to_width("hello", 4), "hel…");
        assert_eq!(truncate_to_width("привет", 4), "при…");
        assert_eq!(truncate_to_width("中文", 3), "中…");
        assert_eq!(truncate_to_width("hello", 1), "…");
        assert_eq!(truncate_to_width("hello", 0), "");
    }

    #[test]
    fn pads_cyrillic_and_wide_strings_to_column_width() {
        assert_eq!(pad_to_width("я", 4), "я   ");
        assert_eq!(pad_to_width("中", 4), "中  ");
        assert_eq!(pad_to_width("longtext", 3), "longtext");
    }
}
