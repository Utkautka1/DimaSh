//! Базовое состояние рекурсивного парсера Lua и точка входа [`parse`].
//!
//! Ограничивает вложенность выражений и блоков через [`MAX_PARSE_DEPTH`],
//! чтобы вредоносный или ошибочный Lua-скрипт не привёл к переполнению стека.

use crate::engine::lexer::{Token, TokenKind, tokenize};
use crate::error::{LuaError, LuaErrorCode, LuaResult, SourcePos};

use super::types::{Chunk, Stmt};

/// Максимально допустимая глубина вложенности при синтаксическом разборе.
pub const MAX_PARSE_DEPTH: usize = 64;

/// Состояние рекурсивного спуска по потоку токенов.
pub(crate) struct Parser {
    /// Имя источника для сообщений об ошибках.
    pub(crate) source: String,
    /// Поток токенов, оканчивающийся `TokenKind::Eof`.
    pub(crate) tokens: Vec<Token>,
    /// Индекс текущего токена.
    pub(crate) cursor: usize,
    /// Текущая глубина вложенности разбора.
    pub(crate) depth: usize,
}

/// Разбирает исходный текст Lua в синтаксическое дерево [`Chunk`].
///
/// При лексической ошибке пробрасывает [`LuaErrorCode::LexError`],
/// при синтаксической — возвращает [`LuaErrorCode::ParseError`].
pub fn parse(source_name: &str, input: &str) -> LuaResult<Chunk> {
    let tokens = tokenize(source_name, input)?;
    let mut parser = Parser::new(source_name, tokens);
    let body = parser.parse_block_until(&[TokenKind::Eof])?;
    parser.expect(TokenKind::Eof, "конец файла")?;
    Ok(Chunk {
        source: source_name.to_string(),
        body,
    })
}

impl Parser {
    /// Создаёт новый парсер поверх уже просканированного потока токенов.
    pub(crate) fn new(source: &str, tokens: Vec<Token>) -> Self {
        Self {
            source: source.to_string(),
            tokens,
            cursor: 0,
            depth: 0,
        }
    }

    /// Возвращает текущий токен (или последний `Eof`, если курсор на конце).
    pub(crate) fn peek(&self) -> &Token {
        self.tokens
            .get(self.cursor)
            .or_else(|| self.tokens.last())
            .unwrap_or(&EOF_TOKEN)
    }

    /// Возвращает тип текущего токена.
    pub(crate) fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    /// Возвращает позицию текущего токена.
    pub(crate) fn peek_pos(&self) -> SourcePos {
        self.peek().pos
    }

    /// Возвращает тип токена на смещении `offset` от курсора.
    pub(crate) fn peek_ahead(&self, offset: usize) -> &TokenKind {
        self.tokens
            .get(self.cursor + offset)
            .map(|t| &t.kind)
            .unwrap_or(&TokenKind::Eof)
    }

    /// Потребляет текущий токен и возвращает его клон.
    pub(crate) fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.cursor + 1 < self.tokens.len() {
            self.cursor += 1;
        }
        tok
    }

    /// Потребляет токен, если его тип совпадает с `expected`.
    pub(crate) fn eat(&mut self, expected: &TokenKind) -> bool {
        if self.peek_kind() == expected {
            self.advance();
            true
        } else {
            false
        }
    }

    /// Требует токен указанного типа или возвращает синтаксическую ошибку.
    pub(crate) fn expect(&mut self, expected: TokenKind, what: &str) -> LuaResult<Token> {
        if self.peek_kind() == &expected {
            Ok(self.advance())
        } else {
            Err(self.error_here(format!("ожидалось {what}")))
        }
    }

    /// Извлекает имя идентификатора или возвращает ошибку.
    pub(crate) fn expect_ident(&mut self, what: &str) -> LuaResult<String> {
        if let TokenKind::Ident(name) = self.peek_kind().clone() {
            self.advance();
            Ok(name)
        } else {
            Err(self.error_here(format!("ожидался идентификатор ({what})")))
        }
    }

    /// Создаёт [`LuaErrorCode::ParseError`] в позиции текущего токена.
    pub(crate) fn error_here(&self, message: impl Into<String>) -> LuaError {
        LuaError::at(
            LuaErrorCode::ParseError,
            &self.source,
            self.peek_pos(),
            message,
        )
    }

    /// Выполняет вложенный шаг разбора с проверкой лимита [`MAX_PARSE_DEPTH`].
    pub(crate) fn with_depth<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> LuaResult<T>,
    ) -> LuaResult<T> {
        if self.depth >= MAX_PARSE_DEPTH {
            return Err(self.error_here("превышена максимальная глубина вложенности Lua"));
        }
        self.depth += 1;
        let res = f(self);
        self.depth -= 1;
        res
    }

    /// Разбирает последовательность операторов до одного из завершающих токенов.
    pub(crate) fn parse_block_until(&mut self, stop: &[TokenKind]) -> LuaResult<Vec<Stmt>> {
        self.with_depth(|p| {
            let mut stmts = Vec::new();
            while !stop.contains(p.peek_kind()) {
                while p.eat(&TokenKind::Semi) {}
                if stop.contains(p.peek_kind()) {
                    break;
                }
                let stmt = p.parse_stmt()?;
                let is_last = matches!(stmt, Stmt::Return { .. } | Stmt::Break { .. });
                stmts.push(stmt);
                if is_last {
                    while p.eat(&TokenKind::Semi) {}
                    break;
                }
            }
            Ok(stmts)
        })
    }
}

/// Запасной статический токен конца файла, чтобы избежать `unwrap()` в `peek()`.
static EOF_TOKEN: Token = Token {
    kind: TokenKind::Eof,
    pos: SourcePos::new(0, 0),
};
