//! Синтаксический парсер командного языка `dimash`.
//!
//! Преобразует поток [`Token`] в типизированное дерево [`Program`], сохраняя
//! точные позиции [`Span`] для всех узлов и диагностики. Парсер устойчив к
//! ошибкам: после синтаксической проблемы он синхронизируется по границам
//! `;`, `\n` или `}`, чтобы за один проход собрать несколько сообщений.
//! Глубина рекурсии ограничена [`MAX_PARSE_DEPTH`] для защиты от переполнения стека.

mod command;
mod expr;
mod pipeline;
mod stmt;
mod word;

#[cfg(test)]
mod tests;

use crate::ast::{Program, Stmt};
use crate::diagnostics::{Diagnostic, DiagnosticCode};
use crate::lexer::{Lexer, LexerMode};
use crate::span::Span;
use crate::token::{Token, TokenKind};

/// Максимальная допустимая глубина вложенности при рекурсивном разборе.
///
/// Ограничивает вложенность блоков, скобок, вызовов и выражений, чтобы
/// патологический или вредоносный ввод не вызвал переполнение стека.
pub const MAX_PARSE_DEPTH: usize = 64;

/// Итоговое состояние разбора, нужное интерактивному вводу (`dimash-line`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseStatus {
    /// Ввод корректен и готов к исполнению.
    Ok,
    /// Обнаружены незакрытые блоки, скобки или кавычки — ожидается продолжение.
    Incomplete,
    /// Найдены синтаксические или лексические ошибки, требующие исправления.
    Error,
}

/// Результат разбора программы: построенное AST, диагностика и статус.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseResult {
    /// Разобранная программа (частичная при наличии ошибок восстановления).
    pub program: Program,
    /// Все лексические и синтаксические сообщения, собранные за проход.
    pub diagnostics: Vec<Diagnostic>,
    /// Классификация результата: готово, неполно или содержит ошибки.
    pub status: ParseStatus,
}

/// Рекурсивный спуск с Pratt-выражениями и ограничением глубины вложенности.
pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
    diagnostics: Vec<Diagnostic>,
    incomplete: bool,
    has_hard_error: bool,
    eof_token: Token,
}

impl Parser {
    /// Создаёт новый парсер поверх готового списка токенов (предпочтительно с `Eof`).
    pub fn new(tokens: Vec<Token>) -> Self {
        let eof_pos = tokens.last().map_or(0, |t| t.span.end);
        Self {
            tokens,
            pos: 0,
            depth: 0,
            diagnostics: Vec::new(),
            incomplete: false,
            has_hard_error: false,
            eof_token: Token::new(TokenKind::Eof, Span::empty(eof_pos)),
        }
    }

    /// Разбирает вход целиком в [`ParseResult`], не прерываясь на первой ошибке.
    pub fn parse_program(mut self) -> ParseResult {
        let start = self.peek().span.start;
        let stmts = self.parse_top_level_stmts();
        let end = self.last_end_pos(start);
        let status = self.compute_status();
        ParseResult {
            program: Program {
                stmts,
                span: Span::new(start, end),
            },
            diagnostics: self.diagnostics,
            status,
        }
    }

    /// Собирает все инструкции верхнего уровня до `Eof` с восстановлением после ошибок.
    fn parse_top_level_stmts(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        self.skip_separators();
        while !self.is_at_end() {
            if self.check(&TokenKind::RBrace) {
                self.error_unexpected_rbrace();
                self.advance();
                self.skip_separators();
                continue;
            }
            match self.parse_list_stmt() {
                Some(stmt) => stmts.push(stmt),
                None => self.synchronize(),
            }
            self.skip_separators();
        }
        stmts
    }

    /// Вычисляет итоговый [`ParseStatus`] с приоритетом жёсткой ошибки над неполным вводом.
    fn compute_status(&self) -> ParseStatus {
        if self.has_hard_error {
            ParseStatus::Error
        } else if self.incomplete {
            ParseStatus::Incomplete
        } else if self.diagnostics.is_empty() {
            ParseStatus::Ok
        } else {
            ParseStatus::Error
        }
    }

    /// Возвращает ссылку на текущий значимый токен (или `Eof`).
    pub(crate) fn peek(&self) -> &Token {
        self.peek_at(0)
    }

    /// Возвращает ссылку на токен со смещением `offset` от курсора.
    pub(crate) fn peek_at(&self, offset: usize) -> &Token {
        self.tokens
            .get(self.pos.saturating_add(offset))
            .unwrap_or(&self.eof_token)
    }

    /// Продвигает курсор на один токен вперёд и возвращает потреблённый токен.
    pub(crate) fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    /// Проверяет, достигнут ли конец потока токенов.
    pub(crate) fn is_at_end(&self) -> bool {
        matches!(self.peek().kind, TokenKind::Eof)
    }

    /// Проверяет совпадение вида текущего токена с переданным образцом.
    pub(crate) fn check(&self, kind: &TokenKind) -> bool {
        &self.peek().kind == kind
    }

    /// Потребляет текущий токен, если он совпадает с `kind`.
    pub(crate) fn eat(&mut self, kind: &TokenKind) -> Option<Token> {
        if self.check(kind) {
            Some(self.advance())
        } else {
            None
        }
    }

    /// Пропускает все подряд идущие комментарии, не трогая остальные токены.
    pub(crate) fn skip_comments(&mut self) {
        while matches!(self.peek().kind, TokenKind::Comment(_)) {
            self.advance();
        }
    }

    /// Пропускает переводы строк, `;` и комментарии между инструкциями.
    pub(crate) fn skip_separators(&mut self) {
        while matches!(
            self.peek().kind,
            TokenKind::Newline | TokenKind::Semicolon | TokenKind::Comment(_)
        ) {
            self.advance();
        }
    }

    /// Пропускает только переводы строк и комментарии (внутри скобок и блоков).
    pub(crate) fn skip_newlines(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline | TokenKind::Comment(_)) {
            self.advance();
        }
    }

    /// Увеличивает счётчик вложенности и сообщает о превышении [`MAX_PARSE_DEPTH`].
    pub(crate) fn enter_depth(&mut self, span: Span) -> bool {
        if self.depth >= MAX_PARSE_DEPTH {
            self.emit_error(
                DiagnosticCode::MaxDepthExceeded,
                format!("превышена максимальная глубина вложенности ({MAX_PARSE_DEPTH})"),
                span,
            );
            return false;
        }
        self.depth += 1;
        true
    }

    /// Уменьшает счётчик глубины вложенности при выходе из рекурсивного правила.
    pub(crate) fn leave_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Регистрирует синтаксическую ошибку, помечая результат как жёсткую ошибку.
    pub(crate) fn emit_error(
        &mut self,
        code: DiagnosticCode,
        message: impl Into<String>,
        span: Span,
    ) {
        self.has_hard_error = true;
        self.diagnostics
            .push(Diagnostic::error(code, message, span));
    }

    /// Регистрирует неполный ввод (незакрытая скобка, блок или кавычка).
    pub(crate) fn emit_incomplete(
        &mut self,
        code: DiagnosticCode,
        message: impl Into<String>,
        span: Span,
    ) {
        self.incomplete = true;
        self.diagnostics
            .push(Diagnostic::error(code, message, span));
    }

    /// Сообщает о лишней закрывающей скобке `}` на верхнем уровне.
    pub(crate) fn error_unexpected_rbrace(&mut self) {
        let span = self.peek().span;
        self.emit_error(
            DiagnosticCode::UnexpectedToken,
            "неожиданная закрывающая скобка '}'",
            span,
        );
    }

    /// Преобразует лексический токен ошибки в структурированную диагностику.
    pub(crate) fn report_lex_error(&mut self, msg: &str, span: Span) {
        if msg.contains("незакрытая") || msg.contains("незавершённая") {
            let code = if msg.contains("${") {
                DiagnosticCode::InvalidSubstitution
            } else {
                DiagnosticCode::UnterminatedString
            };
            self.emit_incomplete(code, msg.to_owned(), span);
        } else if msg.contains("${") || msg.contains("$(") || msg.contains("подстанов") {
            self.emit_error(DiagnosticCode::InvalidSubstitution, msg.to_owned(), span);
        } else {
            self.emit_error(DiagnosticCode::InvalidSyntax, msg.to_owned(), span);
        }
    }

    /// Перематывает курсор до ближайшей границы оператора (`;`, `\n`, `}` или `Eof`).
    pub(crate) fn synchronize(&mut self) {
        while !self.is_at_end() {
            if matches!(
                self.peek().kind,
                TokenKind::Semicolon | TokenKind::Newline | TokenKind::RBrace
            ) {
                return;
            }
            self.advance();
        }
    }

    /// Возвращает конечный байт последнего потреблённого токена или `fallback`.
    pub(crate) fn last_end_pos(&self, fallback: usize) -> usize {
        if self.pos == 0 {
            return fallback;
        }
        self.tokens
            .get(self.pos.saturating_sub(1))
            .map_or(fallback, |t| t.span.end)
    }

    /// Проверяет, что текущий токен — `Word`, и возвращает его значение со спаном.
    pub(crate) fn eat_ident(&mut self, context: &str) -> Option<(String, Span)> {
        self.skip_comments();
        match self.peek().kind.clone() {
            TokenKind::Word(name) => {
                let tok = self.advance();
                Some((name, tok.span))
            }
            _ => {
                let span = self.peek().span;
                self.emit_error(
                    DiagnosticCode::UnexpectedToken,
                    format!("ожидался идентификатор {context}"),
                    span,
                );
                None
            }
        }
    }

    /// Требует токен `kind`, иначе регистрирует ошибку (или неполноту при `Eof`).
    pub(crate) fn expect_token(&mut self, kind: &TokenKind, label: &str) -> Option<Token> {
        self.skip_comments();
        if self.check(kind) {
            return Some(self.advance());
        }
        let span = self.peek().span;
        if self.is_at_end() {
            self.emit_incomplete(
                DiagnosticCode::UnexpectedEof,
                format!("неожиданный конец ввода: ожидался '{label}'"),
                span,
            );
        } else {
            self.emit_error(
                DiagnosticCode::UnexpectedToken,
                format!("ожидался '{label}'"),
                span,
            );
        }
        None
    }
}

/// Удобная точка входа: токенизирует строку в lossy-режиме и разбирает её в [`ParseResult`].
///
/// Использование lossy-лексера сохраняет токены до и после лексических ошибок,
/// чтобы парсер мог вернуть и точную диагностику (`E0101` и др.), и статус
/// [`ParseStatus::Incomplete`] для интерактивного многострочного ввода.
pub fn parse_source(input: &str) -> ParseResult {
    let tokens = Lexer::new(input, LexerMode::Lossy).tokenize_lossy_all();
    Parser::new(tokens).parse_program()
}
