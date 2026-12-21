//! Безопасный UTF-8 курсор поверх исходного среза `&str`.
//!
//! Инкапсулирует байтовое смещение, чтобы ни один модуль лексера не делал
//! небезопасную индексацию строк и не терял границы Unicode-символов.

/// Курсор посимвольного чтения исходного текста с отслеживанием байтовой позиции.
pub(crate) struct Cursor<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Cursor<'a> {
    /// Создаёт новый курсор в начале входной строки.
    pub(crate) const fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    /// Возвращает текущее байтовое смещение от начала входа.
    pub(crate) const fn pos(&self) -> usize {
        self.pos
    }

    /// Проверяет, достигнут ли конец входной строки.
    pub(crate) const fn is_eof(&self) -> bool {
        self.pos >= self.input.len()
    }

    /// Возвращает текущий символ без сдвига курсора.
    pub(crate) fn peek(&self) -> Option<char> {
        self.input.get(self.pos..)?.chars().next()
    }

    /// Возвращает следующий символ после текущего без сдвига курсора.
    pub(crate) fn peek_next(&self) -> Option<char> {
        let mut chars = self.input.get(self.pos..)?.chars();
        chars.next()?;
        chars.next()
    }

    /// Потребляет и возвращает текущий символ, сдвигая байтовую позицию.
    pub(crate) fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos = self.pos.saturating_add(ch.len_utf8());
        Some(ch)
    }

    /// Проверяет, начинается ли непрочитанный остаток с заданного префикса.
    pub(crate) fn starts_with(&self, prefix: &str) -> bool {
        self.input
            .get(self.pos..)
            .is_some_and(|rest| rest.starts_with(prefix))
    }

    /// Потребляет заданный префикс, если он совпадает с началом остатка.
    pub(crate) fn eat_str(&mut self, prefix: &str) -> bool {
        if self.starts_with(prefix) {
            self.pos = self.pos.saturating_add(prefix.len());
            true
        } else {
            false
        }
    }

    /// Потребляет символы, пока предикат возвращает `true`, и возвращает срез.
    pub(crate) fn eat_while(&mut self, mut predicate: impl FnMut(char) -> bool) -> &'a str {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if !predicate(ch) {
                break;
            }
            self.bump();
        }
        self.slice_from(start)
    }

    /// Безопасно возвращает срез от `start` до текущей позиции.
    pub(crate) fn slice_from(&self, start: usize) -> &'a str {
        self.input.get(start..self.pos).unwrap_or("")
    }

    /// Пропускает горизонтальные пробельные символы (пробел и табуляцию).
    pub(crate) fn skip_horizontal_ws(&mut self) {
        self.eat_while(|ch| matches!(ch, ' ' | '\t'));
    }
}
