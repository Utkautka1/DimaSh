//! Лексер командного языка `dimash`.
//!
//! Переводит исходный текст в поток [`Token`] с точными байтовыми [`Span`].
//! Поддерживает два режима:
//! - [`LexerMode::Strict`] — для парсинга и исполнения (собирает все ошибки);
//! - [`LexerMode::Lossy`] — для подсветки в `dimash-line` (превращает ошибки в
//!   [`TokenKind::Error`] и продолжает разбор до конца ввода).

mod cursor;
mod strings;
mod word;

#[cfg(test)]
mod tests;

use std::fmt;

use cursor::Cursor;
use strings::{detect_raw_header, scan_double_quoted, scan_raw_string, scan_single_quoted};
use word::{scan_comment, scan_dollar, scan_word_or_glob, starts_with_glob};

use crate::span::Span;
use crate::token::{Token, TokenKind};

/// Режим обработки лексических ошибок.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexerMode {
    /// Строгий режим: ошибки накапливаются и возвращаются как `Err(Vec<LexerError>)`.
    Strict,
    /// Устойчивый режим: ошибки оборачиваются в [`TokenKind::Error`] без остановки.
    Lossy,
}

/// Описание одной лексической ошибки с позицией в исходном тексте.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexerError {
    /// Человекочитаемое сообщение о причине ошибки.
    pub message: String,
    /// Диапазон проблемного фрагмента в исходнике.
    pub span: Span,
}

impl LexerError {
    /// Создаёт новую лексическую ошибку с сообщением и диапазоном.
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }
}

impl fmt::Display for LexerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} (байты {}..{})",
            self.message, self.span.start, self.span.end
        )
    }
}

impl std::error::Error for LexerError {}

/// Лексер, преобразующий исходную строку в поток токенов [`Token`].
pub struct Lexer<'a> {
    input: &'a str,
    cursor: Cursor<'a>,
    mode: LexerMode,
    errors: Vec<LexerError>,
}

impl<'a> Lexer<'a> {
    /// Создаёт новый лексер для входной строки в выбранном режиме.
    pub const fn new(input: &'a str, mode: LexerMode) -> Self {
        Self {
            input,
            cursor: Cursor::new(input),
            mode,
            errors: Vec::new(),
        }
    }

    /// Возвращает накопленные в ходе разбора ошибки.
    pub fn errors(&self) -> &[LexerError] {
        &self.errors
    }

    /// Возвращает следующий токен, пропуская горизонтальные пробелы и табуляции.
    pub fn next_token(&mut self) -> Token {
        self.cursor.skip_horizontal_ws();
        let start = self.cursor.pos();
        let Some(ch) = self.cursor.peek() else {
            return Token::new(TokenKind::Eof, Span::empty(start));
        };
        if let Some(tok) = self.try_scan_newline(ch, start) {
            return tok;
        }
        if let Some(tok) = self.try_scan_special(ch, start) {
            return tok;
        }
        if let Some(tok) = self.try_scan_operator(start) {
            return tok;
        }
        scan_word_or_glob(&mut self.cursor, start)
    }

    /// Разбирает вход целиком в строгом режиме, возвращая либо токены (с `Eof`), либо ошибки.
    pub fn tokenize_all(mut self) -> Result<Vec<Token>, Vec<LexerError>> {
        let tokens = self.collect_until_eof();
        if self.errors.is_empty() {
            Ok(tokens)
        } else {
            Err(self.errors)
        }
    }

    /// Разбирает вход целиком в устойчивом режиме без потери токенов после ошибок.
    pub fn tokenize_lossy_all(mut self) -> Vec<Token> {
        self.collect_until_eof()
    }

    /// Собирает все токены до завершающего [`TokenKind::Eof`] включительно.
    fn collect_until_eof(&mut self) -> Vec<Token> {
        let mut tokens = Vec::new();
        loop {
            let token = self.next_token();
            let is_eof = token.is_eof();
            tokens.push(token);
            if is_eof {
                break;
            }
        }
        tokens
    }

    /// Разбирает `\r\n` и `\n` как единый токен [`TokenKind::Newline`].
    fn try_scan_newline(&mut self, ch: char, start: usize) -> Option<Token> {
        if ch == '\n' {
            self.cursor.bump();
            return Some(Token::new(
                TokenKind::Newline,
                Span::new(start, self.cursor.pos()),
            ));
        }
        if ch == '\r' {
            self.cursor.bump();
            if self.cursor.peek() == Some('\n') {
                self.cursor.bump();
            }
            return Some(Token::new(
                TokenKind::Newline,
                Span::new(start, self.cursor.pos()),
            ));
        }
        None
    }

    /// Разбирает комментарии, строки, переменные и явные glob-паттерны в начале токена.
    fn try_scan_special(&mut self, ch: char, start: usize) -> Option<Token> {
        match ch {
            '#' => Some(scan_comment(&mut self.cursor, start)),
            '\'' => {
                let res = scan_single_quoted(&mut self.cursor, start);
                Some(self.finish_result(res))
            }
            '"' => {
                let res = scan_double_quoted(&mut self.cursor, start);
                Some(self.finish_result(res))
            }
            '$' => {
                let res = scan_dollar(&mut self.cursor, start);
                Some(self.finish_result(res))
            }
            'r' => self.try_scan_raw(start),
            '*' | '?' | '[' if self.is_glob_start() => {
                Some(scan_word_or_glob(&mut self.cursor, start))
            }
            _ => None,
        }
    }

    /// Проверяет, начинается ли на текущей позиции glob-паттерн, а не одиночный оператор.
    fn is_glob_start(&self) -> bool {
        let rest = self.input.get(self.cursor.pos()..).unwrap_or("");
        let probe = Cursor::new(rest);
        starts_with_glob(&probe)
    }

    /// Пытается распознать raw-строку `r'...'` или `r#"..."#`.
    fn try_scan_raw(&mut self, start: usize) -> Option<Token> {
        let rest = self.input.get(start..)?;
        let (hashes, delim) = detect_raw_header(rest)?;
        let res = scan_raw_string(&mut self.cursor, start, hashes, delim);
        Some(self.finish_result(res))
    }

    /// Пробует распознать многосимвольный или одиночный оператор.
    fn try_scan_operator(&mut self, start: usize) -> Option<Token> {
        const MULTI: &[(&str, TokenKind)] = &[
            ("2>&1", TokenKind::TwoGtAmpOne),
            ("2>", TokenKind::TwoGt),
            ("&&", TokenKind::AndAnd),
            ("||", TokenKind::OrOr),
            (">>", TokenKind::GtGt),
            ("&>", TokenKind::AmpGt),
            ("==", TokenKind::EqEq),
            ("!=", TokenKind::BangEq),
            ("<=", TokenKind::LtEq),
            (">=", TokenKind::GtEq),
            ("=>", TokenKind::FatArrow),
        ];
        for (op, kind) in MULTI {
            if self.cursor.eat_str(op) {
                return Some(Token::new(
                    kind.clone(),
                    Span::new(start, self.cursor.pos()),
                ));
            }
        }
        self.try_scan_single_operator(start)
    }

    /// Пробует распознать одиночный оператор или скобку.
    fn try_scan_single_operator(&mut self, start: usize) -> Option<Token> {
        let kind = match_single_operator(self.cursor.peek()?)?;
        self.cursor.bump();
        Some(Token::new(kind, Span::new(start, self.cursor.pos())))
    }

    /// Преобразует результат разбора в токен, сохраняя ошибку в зависимости от [`LexerMode`].
    fn finish_result(&mut self, result: Result<Token, LexerError>) -> Token {
        match result {
            Ok(token) => token,
            Err(err) => {
                let token = Token::new(TokenKind::Error(err.message.clone()), err.span);
                if self.mode == LexerMode::Strict {
                    self.errors.push(err);
                }
                token
            }
        }
    }
}

/// Сопоставляет одиночный символ оператора или скобки с [`TokenKind`].
const fn match_single_operator(ch: char) -> Option<TokenKind> {
    let kind = match ch {
        '|' => TokenKind::Pipe,
        ';' => TokenKind::Semicolon,
        '&' => TokenKind::Amp,
        '>' => TokenKind::Gt,
        '<' => TokenKind::Lt,
        '=' => TokenKind::Eq,
        ',' => TokenKind::Comma,
        ':' => TokenKind::Colon,
        '+' => TokenKind::Plus,
        '-' => TokenKind::Minus,
        '*' => TokenKind::Star,
        '/' => TokenKind::Slash,
        '%' => TokenKind::Percent,
        '(' => TokenKind::LParen,
        ')' => TokenKind::RParen,
        '[' => TokenKind::LBracket,
        ']' => TokenKind::RBracket,
        '{' => TokenKind::LBrace,
        '}' => TokenKind::RBrace,
        _ => return None,
    };
    Some(kind)
}

/// Токенизирует исходный текст в строгом режиме (`Strict`).
pub fn tokenize(input: &str) -> Result<Vec<Token>, Vec<LexerError>> {
    Lexer::new(input, LexerMode::Strict).tokenize_all()
}

/// Токенизирует исходный текст в устойчивом режиме (`Lossy`) для подсветки.
pub fn tokenize_lossy(input: &str) -> Vec<Token> {
    Lexer::new(input, LexerMode::Lossy).tokenize_lossy_all()
}
