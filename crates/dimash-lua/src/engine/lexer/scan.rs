//! Посимвольный сканер исходного текста Lua.
//!
//! Управляет позицией `line:col` с учётом UTF-8 и переводов строк `\r\n`,
//! пропускает комментарии и делегирует разбор строковых литералов в
//! модуль `string`.

use crate::error::{LuaError, LuaErrorCode, LuaResult, SourcePos};

use super::string::{read_long_bracket, read_quoted_string, skip_long_comment};
use super::token::{Token, TokenKind, keyword_kind};

/// Внутреннее состояние лексера Lua.
pub(crate) struct Lexer<'a> {
    /// Имя источника для сообщений об ошибках.
    pub(crate) source: &'a str,
    /// Исходный текст Lua.
    pub(crate) input: &'a str,
    /// Текущее байтовое смещение в `input`.
    pub(crate) byte_pos: usize,
    /// Текущая 1-indexed строка.
    pub(crate) line: u32,
    /// Текущая 1-indexed колонка в символах UTF-8.
    pub(crate) col: u32,
}

/// Разбивает исходный код Lua на вектор токенов, завершающийся [`TokenKind::Eof`].
///
/// При любой лексической ошибке возвращает [`LuaErrorCode::LexError`] с позицией.
pub fn tokenize(source_name: &str, input: &str) -> LuaResult<Vec<Token>> {
    let mut lexer = Lexer::new(source_name, input);
    let mut tokens = Vec::new();
    loop {
        lexer.skip_ws_and_comments()?;
        let pos = lexer.pos();
        let Some(ch) = lexer.peek() else {
            tokens.push(Token::new(TokenKind::Eof, pos));
            return Ok(tokens);
        };
        let kind = lexer.scan_next(ch, pos)?;
        tokens.push(Token::new(kind, pos));
    }
}

impl<'a> Lexer<'a> {
    /// Создаёт новый сканер, начинающий с позиции `1:1`.
    pub(crate) const fn new(source: &'a str, input: &'a str) -> Self {
        Self {
            source,
            input,
            byte_pos: 0,
            line: 1,
            col: 1,
        }
    }

    /// Возвращает текущую позицию `line:col`.
    pub(crate) const fn pos(&self) -> SourcePos {
        SourcePos::new(self.line, self.col)
    }

    /// Возвращает оставшийся несканированный срез.
    pub(crate) fn rest(&self) -> &'a str {
        self.input.get(self.byte_pos..).unwrap_or("")
    }

    /// Возвращает следующий символ без сдвига курсора.
    pub(crate) fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Возвращает символ на смещении `n` (в символах UTF-8) от курсора.
    pub(crate) fn peek_nth(&self, n: usize) -> Option<char> {
        self.rest().chars().nth(n)
    }

    /// Продвигает курсор на один символ, обновляя `line` и `col`.
    pub(crate) fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.byte_pos += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    /// Создаёт лексическую ошибку в заданной позиции.
    pub(crate) fn err(&self, pos: SourcePos, msg: impl Into<String>) -> LuaError {
        LuaError::at(LuaErrorCode::LexError, self.source, pos, msg)
    }

    /// Пропускает пробелы и комментарии Lua (`--` и `--[[...]]`).
    fn skip_ws_and_comments(&mut self) -> LuaResult<()> {
        loop {
            match self.peek() {
                Some(ch) if ch.is_ascii_whitespace() => {
                    self.bump();
                }
                Some('-') if self.peek_nth(1) == Some('-') => {
                    let pos = self.pos();
                    self.skip_comment(pos)?;
                }
                _ => return Ok(()),
            }
        }
    }

    /// Пропускает один комментарий Lua после обнаружения `--`.
    fn skip_comment(&mut self, pos: SourcePos) -> LuaResult<()> {
        self.bump();
        self.bump();
        if skip_long_comment(self, pos)? {
            return Ok(());
        }
        while let Some(ch) = self.peek() {
            self.bump();
            if ch == '\n' {
                break;
            }
        }
        Ok(())
    }

    /// Разбирает один токен начиная с известного первого символа.
    fn scan_next(&mut self, ch: char, pos: SourcePos) -> LuaResult<TokenKind> {
        if ch == '\'' || ch == '"' {
            return Ok(TokenKind::Str(read_quoted_string(self, ch, pos)?));
        }
        if ch == '[' && matches!(self.peek_nth(1), Some('[') | Some('=')) {
            if let Some(s) = read_long_bracket(self, pos)? {
                return Ok(TokenKind::Str(s));
            }
        }
        if ch.is_ascii_digit() || (ch == '.' && matches!(self.peek_nth(1), Some('0'..='9'))) {
            return self.scan_number(pos);
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            return Ok(self.scan_ident());
        }
        self.scan_punct(ch, pos)
    }

    /// Разбирает идентификатор или ключевое слово Lua.
    fn scan_ident(&mut self) -> TokenKind {
        let start = self.byte_pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                self.bump();
            } else {
                break;
            }
        }
        let word = self.input.get(start..self.byte_pos).unwrap_or("");
        keyword_kind(word).unwrap_or_else(|| TokenKind::Ident(word.to_string()))
    }

    /// Разбирает числовой литерал (десятичный, вещественный, научный, hex).
    fn scan_number(&mut self, pos: SourcePos) -> LuaResult<TokenKind> {
        if self.peek() == Some('0') && matches!(self.peek_nth(1), Some('x') | Some('X')) {
            return self.scan_hex(pos);
        }
        let start = self.byte_pos;
        let is_float = self.consume_decimal_parts();
        let raw = self.input.get(start..self.byte_pos).unwrap_or("");
        if is_float {
            let val = raw
                .parse::<f64>()
                .map_err(|e| self.err(pos, format!("некорректное число '{raw}': {e}")))?;
            Ok(TokenKind::Float(val))
        } else {
            let val = raw
                .parse::<i64>()
                .map_err(|e| self.err(pos, format!("некорректное целое '{raw}': {e}")))?;
            Ok(TokenKind::Int(val))
        }
    }

    /// Потребляет целую, дробную и экспоненциальную части десятичного числа.
    fn consume_decimal_parts(&mut self) -> bool {
        let mut is_float = false;
        while matches!(self.peek(), Some('0'..='9')) {
            self.bump();
        }
        if self.peek() == Some('.') && self.peek_nth(1) != Some('.') {
            is_float = true;
            self.bump();
            while matches!(self.peek(), Some('0'..='9')) {
                self.bump();
            }
        }
        if matches!(self.peek(), Some('e') | Some('E')) {
            is_float = true;
            self.bump();
            if matches!(self.peek(), Some('+') | Some('-')) {
                self.bump();
            }
            while matches!(self.peek(), Some('0'..='9')) {
                self.bump();
            }
        }
        is_float
    }

    /// Разбирает шестнадцатеричное целое вида `0xFF`.
    fn scan_hex(&mut self, pos: SourcePos) -> LuaResult<TokenKind> {
        self.bump();
        self.bump();
        let start = self.byte_pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_hexdigit()) {
            self.bump();
        }
        let digits = self.input.get(start..self.byte_pos).unwrap_or("");
        if digits.is_empty() {
            return Err(self.err(pos, "ожидались hex-цифры после '0x'"));
        }
        let val = i64::from_str_radix(digits, 16)
            .map_err(|e| self.err(pos, format!("некорректное hex-число '0x{digits}': {e}")))?;
        Ok(TokenKind::Int(val))
    }

    /// Разбирает одно-, двух- или трёхсимвольный оператор или разделитель.
    fn scan_punct(&mut self, ch: char, pos: SourcePos) -> LuaResult<TokenKind> {
        self.bump();
        let kind = match ch {
            '+' => TokenKind::Plus,
            '-' => TokenKind::Minus,
            '*' => TokenKind::Star,
            '/' => self.match_char('/', TokenKind::SlashSlash, TokenKind::Slash),
            '%' => TokenKind::Percent,
            '^' => TokenKind::Caret,
            '#' => TokenKind::Hash,
            '=' => self.match_char('=', TokenKind::EqEq, TokenKind::Eq),
            '~' => return self.expect_eq(pos, TokenKind::TildeEq, "~="),
            '<' => self.match_char('=', TokenKind::Le, TokenKind::Lt),
            '>' => self.match_char('=', TokenKind::Ge, TokenKind::Gt),
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            '[' => TokenKind::LBracket,
            ']' => TokenKind::RBracket,
            ';' => TokenKind::Semi,
            ':' => TokenKind::Colon,
            ',' => TokenKind::Comma,
            '.' => self.scan_dots(),
            other => return Err(self.err(pos, format!("неожиданный символ '{other}'"))),
        };
        Ok(kind)
    }

    /// Выбирает двухсимвольный токен при совпадении следующего символа.
    fn match_char(&mut self, expected: char, two: TokenKind, one: TokenKind) -> TokenKind {
        if self.peek() == Some(expected) {
            self.bump();
            two
        } else {
            one
        }
    }

    /// Требует `=` после `~` для формирования `~=`.
    fn expect_eq(&mut self, pos: SourcePos, kind: TokenKind, label: &str) -> LuaResult<TokenKind> {
        if self.peek() == Some('=') {
            self.bump();
            Ok(kind)
        } else {
            Err(self.err(pos, format!("ожидался оператор '{label}'")))
        }
    }

    /// Разбирает `.`, `..` или `...` после уже считанной первой точки.
    fn scan_dots(&mut self) -> TokenKind {
        if self.peek() == Some('.') {
            self.bump();
            if self.peek() == Some('.') {
                self.bump();
                TokenKind::DotDotDot
            } else {
                TokenKind::DotDot
            }
        } else {
            TokenKind::Dot
        }
    }
}
