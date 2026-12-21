//! Позиции исходного кода, номера строк/колонок и хранилище исходников.
//!
//! Используется всеми фазами (`lexer`, `parser`, `diagnostics`, а также
//! будущими `dimash-eval` и `dimash-context`) для точной привязки ошибок
//! и предупреждений к исходному тексту. Все смещения в [`Span`] байтовые,
//! чтобы срезы `&source[span.start..span.end]` работали за O(1).

use std::fmt;

/// Уникальный идентификатор исходного файла или интерактивной строки в [`SourceMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceId(pub u32);

/// Полуоткрытый байтовый диапазон `[start, end)` внутри исходного текста.
///
/// Хранение байтовых смещений позволяет не копировать подстроки в токенах и AST
/// и гарантирует O(1) объединение соседних узлов через [`Span::merge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    /// Начальный байтовый индекс (включительно).
    pub start: usize,
    /// Конечный байтовый индекс (исключительно).
    pub end: usize,
}

impl Span {
    /// Создаёт новый диапазон, гарантируя инвариант `start <= end`.
    pub const fn new(start: usize, end: usize) -> Self {
        if start <= end {
            Self { start, end }
        } else {
            Self {
                start: end,
                end: start,
            }
        }
    }

    /// Возвращает пустой диапазон в заданной байтовой позиции.
    pub const fn empty(pos: usize) -> Self {
        Self {
            start: pos,
            end: pos,
        }
    }

    /// Объединяет два диапазона в минимальный покрывающий оба.
    pub fn merge(self, other: Self) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    /// Возвращает длину диапазона в байтах.
    pub const fn len(self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Проверяет, что диапазон не содержит ни одного байта.
    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

/// Человекочитаемая позиция в файле (1-indexed строка и UTF-8 колонка).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineCol {
    /// Номер строки, начиная с 1.
    pub line: u32,
    /// Номер символьной колонки (Unicode scalar values), начиная с 1.
    pub col: u32,
}

impl fmt::Display for LineCol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.col)
    }
}

/// Представление одного исходного текста с предвычисленным индексом начала строк.
///
/// Индекс `line_starts` позволяет переводить байтовое смещение в [`LineCol`]
/// за O(log N) без повторного сканирования всего файла.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    id: SourceId,
    name: String,
    text: String,
    line_starts: Vec<usize>,
}

impl SourceFile {
    /// Создаёт новый объект исходника и строит индекс начал строк для LF и CRLF.
    pub fn new(id: SourceId, name: impl Into<String>, text: impl Into<String>) -> Self {
        let text = text.into();
        let line_starts = compute_line_starts(&text);
        Self {
            id,
            name: name.into(),
            text,
            line_starts,
        }
    }

    /// Возвращает идентификатор исходника.
    pub const fn id(&self) -> SourceId {
        self.id
    }

    /// Возвращает отображаемое имя файла или источника (например, `<stdin>`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Возвращает полный исходный текст.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Безопасно вырезает подстроку по [`Span`], возвращая `None` при невалидных границах.
    pub fn slice(&self, span: Span) -> Option<&str> {
        self.text.get(span.start..span.end)
    }

    /// Возвращает количество строк в исходнике (минимум 1).
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Возвращает текст строки с номером `line_no` (1-indexed) без завершающих `\r`/`\n`.
    pub fn line_text(&self, line_no: u32) -> Option<&str> {
        let idx = line_no.checked_sub(1)? as usize;
        let start = *self.line_starts.get(idx)?;
        let end = self
            .line_starts
            .get(idx + 1)
            .copied()
            .unwrap_or(self.text.len());
        let raw = self.text.get(start..end)?;
        Some(raw.trim_end_matches(['\n', '\r']))
    }

    /// Переводит байтовое смещение в 1-indexed позицию [`LineCol`] по UTF-8 символам.
    pub fn line_col(&self, offset: usize) -> LineCol {
        let clamped = clamp_to_char_boundary(&self.text, offset);
        let idx = self
            .line_starts
            .partition_point(|&start| start <= clamped)
            .saturating_sub(1);
        let line_start = self.line_starts.get(idx).copied().unwrap_or(0);
        let prefix = self.text.get(line_start..clamped).unwrap_or("");
        let col = prefix.chars().count().saturating_add(1) as u32;
        LineCol {
            line: (idx + 1) as u32,
            col,
        }
    }
}

/// Коллекция исходных файлов для совместного использования между модулями.
#[derive(Debug, Default, Clone)]
pub struct SourceMap {
    files: Vec<SourceFile>,
}

impl SourceMap {
    /// Создаёт пустую карту исходников.
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавляет новый исходник и возвращает его уникальный [`SourceId`].
    pub fn add(&mut self, name: impl Into<String>, text: impl Into<String>) -> SourceId {
        let id = SourceId(self.files.len() as u32);
        self.files.push(SourceFile::new(id, name, text));
        id
    }

    /// Возвращает ссылку на исходник по идентификатору, если он зарегистрирован.
    pub fn get(&self, id: SourceId) -> Option<&SourceFile> {
        self.files.get(id.0 as usize)
    }
}

/// Строит вектор байтовых смещений начала каждой строки (поддерживает LF и CRLF).
fn compute_line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (idx, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

/// Сдвигает смещение влево до ближайшей корректной границы UTF-8 символа.
fn clamp_to_char_boundary(text: &str, offset: usize) -> usize {
    let mut pos = offset.min(text.len());
    while pos > 0 && !text.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_normalizes_and_merges() {
        let a = Span::new(10, 4);
        assert_eq!(a, Span { start: 4, end: 10 });
        assert_eq!(a.len(), 6);
        assert_eq!(a.merge(Span::new(1, 3)), Span::new(1, 10));
        assert!(Span::empty(5).is_empty());
    }

    #[test]
    fn source_file_handles_lf_and_crlf() {
        let src = SourceFile::new(SourceId(0), "test.dsh", "alpha\r\nbeta\ngamma");
        assert_eq!(src.line_count(), 3);
        assert_eq!(src.line_text(1), Some("alpha"));
        assert_eq!(src.line_text(2), Some("beta"));
        assert_eq!(src.line_text(3), Some("gamma"));
        assert_eq!(src.line_text(0), None);
        assert_eq!(src.line_text(4), None);
        assert_eq!(src.line_col(7), LineCol { line: 2, col: 1 });
        assert_eq!(src.line_col(12), LineCol { line: 3, col: 1 });
    }

    #[test]
    fn source_file_handles_utf8_cyrillic_and_emoji() {
        let src = SourceFile::new(SourceId(0), "utf8.dsh", "привет 🚀\nмир");
        let rocket = src.text().find('🚀').unwrap_or(0);
        assert_eq!(src.line_col(rocket), LineCol { line: 1, col: 8 });
        let mir = src.text().find('м').unwrap_or(0);
        assert_eq!(src.line_col(mir), LineCol { line: 2, col: 1 });
        assert_eq!(src.line_col(rocket + 1), LineCol { line: 1, col: 8 });
    }

    #[test]
    fn source_file_empty_and_map_lookup() {
        let mut map = SourceMap::new();
        let id = map.add("<empty>", "");
        assert!(matches!(
            map.get(id),
            Some(src)
                if src.line_count() == 1
                    && src.line_text(1) == Some("")
                    && src.line_col(0) == (LineCol { line: 1, col: 1 })
                    && src.line_col(99) == (LineCol { line: 1, col: 1 })
        ));
    }
}
