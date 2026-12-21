//! Разбор инструкций, списков команд, блоков и управляющих конструкций.
//!
//! Обрабатывает все формы верхнего уровня: списки (`;`, `&&`, `||`),
//! фоновый запуск (`&`), ветвления `if`, циклы `for`/`while`, `match`,
//! объявления `fn`/`let`/`export`, `try/catch` и операторы передачи управления.

use crate::ast::{
    Block, ExportStmt, FnDef, ForStmt, IfStmt, LetStmt, ListOp, ListStmt, MatchArm, MatchStmt,
    Pattern, Stmt, TryCatchStmt, WhileStmt,
};
use crate::diagnostics::DiagnosticCode;
use crate::span::Span;
use crate::token::TokenKind;

use super::Parser;

/// Псевдоним для набора веток `else if` и необязательного `else`.
type ElseBranches = (Vec<(crate::ast::Expr, Block)>, Option<Block>);

impl Parser {
    /// Разбирает список инструкций, соединённых `;`, `&&` или `||` (и возможный `&`).
    pub(crate) fn parse_list_stmt(&mut self) -> Option<Stmt> {
        self.skip_comments();
        let first = self.parse_pipeline_stmt()?;
        let mut rest = Vec::new();
        while let Some(op) = self.eat_list_op() {
            self.skip_newlines();
            if self.is_list_boundary() {
                break;
            }
            let next = self.parse_pipeline_stmt()?;
            rest.push((op, next));
        }
        let stmt = build_list_stmt(first, rest);
        Some(self.maybe_wrap_background(stmt))
    }

    /// Пытается потребить оператор соединения списка (`&&`, `||` или `;`).
    fn eat_list_op(&mut self) -> Option<ListOp> {
        self.skip_comments();
        if self.eat(&TokenKind::AndAnd).is_some() {
            Some(ListOp::And)
        } else if self.eat(&TokenKind::OrOr).is_some() {
            Some(ListOp::Or)
        } else if self.eat(&TokenKind::Semicolon).is_some() {
            Some(ListOp::Seq)
        } else {
            None
        }
    }

    /// Проверяет, завершился ли список (после `;` допустимо завершение блока или строки).
    fn is_list_boundary(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Eof | TokenKind::Newline | TokenKind::RBrace
        )
    }

    /// Оборачивает инструкцию в [`Stmt::Background`], если следом стоит `&`.
    fn maybe_wrap_background(&mut self, stmt: Stmt) -> Stmt {
        self.skip_comments();
        if let Some(amp) = self.eat(&TokenKind::Amp) {
            let span = stmt.span().merge(amp.span);
            Stmt::Background(Box::new(stmt), span)
        } else {
            stmt
        }
    }

    /// Разбирает одну инструкцию без операторов конвейера и списка.
    pub(crate) fn parse_single_stmt(&mut self) -> Option<Stmt> {
        self.skip_comments();
        match self.peek().kind.clone() {
            TokenKind::If => self.parse_if_stmt(),
            TokenKind::For => self.parse_for_stmt(),
            TokenKind::While => self.parse_while_stmt(),
            TokenKind::Match => self.parse_match_stmt(),
            TokenKind::Fn => self.parse_fn_def(),
            TokenKind::Let => self.parse_let_stmt(),
            TokenKind::Export => self.parse_export_stmt(),
            TokenKind::Try => self.parse_try_catch_stmt(),
            TokenKind::Return => self.parse_return_stmt(),
            TokenKind::Break => Some(Stmt::Break(self.advance().span)),
            TokenKind::Continue => Some(Stmt::Continue(self.advance().span)),
            TokenKind::Error(msg) => self.consume_lex_error_stmt(&msg),
            _ => self.parse_simple_command(),
        }
    }

    /// Потребляет ошибочный токен лексера в позиции инструкции и возвращает `None`.
    fn consume_lex_error_stmt(&mut self, msg: &str) -> Option<Stmt> {
        let span = self.advance().span;
        self.report_lex_error(msg, span);
        None
    }

    /// Разбирает блок `{ stmt* }` с проверкой глубины вложенности и неполноты.
    pub(crate) fn parse_block(&mut self) -> Option<Block> {
        let lbrace = self.expect_token(&TokenKind::LBrace, "{")?;
        if !self.enter_depth(lbrace.span) {
            return None;
        }
        let stmts = self.parse_block_body();
        let end = self.finish_block_close(lbrace.span);
        self.leave_depth();
        Some(Block {
            stmts,
            span: Span::new(lbrace.span.start, end),
        })
    }

    /// Читает инструкции внутри `{ ... }` до закрывающей скобки или конца ввода.
    fn parse_block_body(&mut self) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        self.skip_separators();
        while !self.check(&TokenKind::RBrace) && !self.is_at_end() {
            match self.parse_list_stmt() {
                Some(stmt) => stmts.push(stmt),
                None => self.synchronize(),
            }
            self.skip_separators();
        }
        stmts
    }

    /// Завершает блок проверкой `}` и отмечает `Incomplete`, если достигнут `Eof`.
    fn finish_block_close(&mut self, open_span: Span) -> usize {
        if let Some(rbrace) = self.eat(&TokenKind::RBrace) {
            rbrace.span.end
        } else {
            self.emit_incomplete(
                DiagnosticCode::UnexpectedEof,
                "незакрытый блок '{'",
                open_span,
            );
            self.last_end_pos(open_span.end)
        }
    }

    /// Разбирает ветвление `if cond { ... } else if cond { ... } else { ... }`.
    fn parse_if_stmt(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        if !self.enter_depth(kw.span) {
            return None;
        }
        let res = self.parse_if_inner(kw.span);
        self.leave_depth();
        res
    }

    /// Внутренняя часть разбора `if`, выделенная ради гарантированного `leave_depth`.
    fn parse_if_inner(&mut self, start_span: Span) -> Option<Stmt> {
        let condition = self.parse_expr()?;
        let then_block = self.parse_block()?;
        let (else_ifs, else_block) = self.parse_else_branches()?;
        let end = else_block
            .as_ref()
            .map(Block::span)
            .or_else(|| else_ifs.last().map(|(_, b)| b.span()))
            .unwrap_or(then_block.span())
            .end;
        Some(Stmt::If(IfStmt {
            condition,
            then_block,
            else_ifs,
            else_block,
            span: Span::new(start_span.start, end),
        }))
    }

    /// Разбирает цепочку `else if ...` и завершающий `else { ... }`.
    fn parse_else_branches(&mut self) -> Option<ElseBranches> {
        let mut else_ifs = Vec::new();
        let mut else_block = None;
        while self.skip_newlines_then_check(&TokenKind::Else) {
            self.advance();
            self.skip_comments();
            if self.eat(&TokenKind::If).is_some() {
                let cond = self.parse_expr()?;
                let block = self.parse_block()?;
                else_ifs.push((cond, block));
            } else {
                else_block = Some(self.parse_block()?);
                break;
            }
        }
        Some((else_ifs, else_block))
    }

    /// Проверяет наличие `kind` после возможных переводов строки без сдвига при неудаче.
    fn skip_newlines_then_check(&mut self, kind: &TokenKind) -> bool {
        let saved = self.pos;
        self.skip_newlines();
        let matched = self.check(kind);
        if !matched {
            self.pos = saved;
        }
        matched
    }

    /// Разбирает цикл `for var in iter { ... }`.
    fn parse_for_stmt(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        if !self.enter_depth(kw.span) {
            return None;
        }
        let res = self.parse_for_inner(kw.span);
        self.leave_depth();
        res
    }

    /// Внутренний разбор тела заголовка и блока `for`.
    fn parse_for_inner(&mut self, start_span: Span) -> Option<Stmt> {
        let (var, _) = self.eat_ident("переменной цикла 'for'")?;
        self.expect_token(&TokenKind::In, "in")?;
        let iter = self.parse_expr()?;
        let body = self.parse_block()?;
        let span = start_span.merge(body.span());
        Some(Stmt::For(ForStmt {
            var,
            iter,
            body,
            span,
        }))
    }

    /// Разбирает цикл с предусловием `while condition { ... }`.
    fn parse_while_stmt(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        if !self.enter_depth(kw.span) {
            return None;
        }
        let res = self.parse_while_inner(kw.span);
        self.leave_depth();
        res
    }

    /// Внутренний разбор условия и тела цикла `while`.
    fn parse_while_inner(&mut self, start_span: Span) -> Option<Stmt> {
        let condition = self.parse_expr()?;
        let body = self.parse_block()?;
        let span = start_span.merge(body.span());
        Some(Stmt::While(WhileStmt {
            condition,
            body,
            span,
        }))
    }

    /// Разбирает конструкцию сопоставления `match expr { pat [if guard] => { ... } }`.
    fn parse_match_stmt(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        if !self.enter_depth(kw.span) {
            return None;
        }
        let res = self.parse_match_inner(kw.span);
        self.leave_depth();
        res
    }

    /// Внутренний разбор объекта `match` и списка его веток.
    fn parse_match_inner(&mut self, start_span: Span) -> Option<Stmt> {
        let subject = self.parse_expr()?;
        let lbrace = self.expect_token(&TokenKind::LBrace, "{")?;
        let arms = self.parse_match_arms();
        let end = self.finish_block_close(lbrace.span);
        Some(Stmt::Match(MatchStmt {
            subject,
            arms,
            span: Span::new(start_span.start, end),
        }))
    }

    /// Собирает все ветки внутри `{ ... }` конструкции `match`.
    fn parse_match_arms(&mut self) -> Vec<MatchArm> {
        let mut arms = Vec::new();
        self.skip_separators();
        while !self.check(&TokenKind::RBrace) && !self.is_at_end() {
            match self.parse_match_arm() {
                Some(arm) => arms.push(arm),
                None => self.synchronize(),
            }
            self.eat(&TokenKind::Comma);
            self.skip_separators();
        }
        arms
    }

    /// Разбирает одну ветку `pattern [if guard] => { ... }`.
    fn parse_match_arm(&mut self) -> Option<MatchArm> {
        let pattern = self.parse_pattern()?;
        let guard = if self.eat(&TokenKind::If).is_some() {
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect_token(&TokenKind::FatArrow, "=>")?;
        let body = self.parse_block()?;
        let span = pattern.span().merge(body.span());
        Some(MatchArm {
            pattern,
            guard,
            body,
            span,
        })
    }

    /// Разбирает шаблон ветки `match`: `_`, связывание, список или литерал.
    fn parse_pattern(&mut self) -> Option<Pattern> {
        self.skip_comments();
        match self.peek().kind.clone() {
            TokenKind::Word(w) if w == "_" => Some(Pattern::Wildcard {
                span: self.advance().span,
            }),
            TokenKind::LBracket => self.parse_list_pattern(),
            TokenKind::Word(w) if is_binding_pattern(&w) => {
                let tok = self.advance();
                Some(Pattern::Binding {
                    name: w,
                    span: tok.span,
                })
            }
            _ => {
                let value = self.parse_expr()?;
                let span = value.span();
                Some(Pattern::Literal { value, span })
            }
        }
    }

    /// Разбирает шаблон-список `[p1, p2, ...]`.
    fn parse_list_pattern(&mut self) -> Option<Pattern> {
        let open = self.advance();
        let mut items = Vec::new();
        self.skip_newlines();
        while !self.check(&TokenKind::RBracket) && !self.is_at_end() {
            items.push(self.parse_pattern()?);
            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
            self.skip_newlines();
        }
        let close = self.expect_token(&TokenKind::RBracket, "]")?;
        Some(Pattern::List {
            items,
            span: open.span.merge(close.span),
        })
    }

    /// Разбирает объявление функции `fn name(a, b) { ... }`.
    fn parse_fn_def(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let (name, _) = self.eat_ident("имени функции")?;
        let params = self.parse_fn_params()?;
        let body = self.parse_block()?;
        let span = kw.span.merge(body.span());
        Some(Stmt::FnDef(FnDef {
            name,
            params,
            body,
            span,
        }))
    }

    /// Разбирает список формальных параметров `(a, b, ...)`.
    fn parse_fn_params(&mut self) -> Option<Vec<String>> {
        self.expect_token(&TokenKind::LParen, "(")?;
        let mut params = Vec::new();
        self.skip_newlines();
        while !self.check(&TokenKind::RParen) && !self.is_at_end() {
            let (name, _) = self.eat_ident("параметра функции")?;
            params.push(name);
            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
            self.skip_newlines();
        }
        self.expect_token(&TokenKind::RParen, ")")?;
        Some(params)
    }

    /// Разбирает объявление локальной переменной `let name = expr`.
    fn parse_let_stmt(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let (name, _) = self.eat_ident("имени переменной")?;
        self.expect_token(&TokenKind::Eq, "=")?;
        let value = self.parse_expr()?;
        let span = kw.span.merge(value.span());
        Some(Stmt::Let(LetStmt { name, value, span }))
    }

    /// Разбирает экспорт переменной окружения `export name [= word]`.
    fn parse_export_stmt(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let (name, name_span) = self.eat_ident("имени экспортируемой переменной")?;
        let value = if self.eat(&TokenKind::Eq).is_some() {
            self.parse_word()
        } else {
            None
        };
        let end = value.as_ref().map_or(name_span.end, |v| v.span().end);
        Some(Stmt::Export(ExportStmt {
            name,
            value,
            span: Span::new(kw.span.start, end),
        }))
    }

    /// Разбирает конструкцию обработки ошибок `try { ... } catch [e] { ... }`.
    fn parse_try_catch_stmt(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        let try_block = self.parse_block()?;
        self.skip_newlines();
        self.expect_token(&TokenKind::Catch, "catch")?;
        let catch_var = self.maybe_parse_catch_var();
        let catch_block = self.parse_block()?;
        let span = kw.span.merge(catch_block.span());
        Some(Stmt::TryCatch(TryCatchStmt {
            try_block,
            catch_var,
            catch_block,
            span,
        }))
    }

    /// Читает опциональное имя переменной ошибки перед `{` в `catch`.
    fn maybe_parse_catch_var(&mut self) -> Option<String> {
        self.skip_comments();
        if let TokenKind::Word(name) = self.peek().kind.clone() {
            self.advance();
            Some(name)
        } else {
            None
        }
    }

    /// Разбирает `return [expr]`, завершаясь пустым возвратом перед разделителем.
    fn parse_return_stmt(&mut self) -> Option<Stmt> {
        let kw = self.advance();
        self.skip_comments();
        if self.peek().kind.is_command_terminator() {
            return Some(Stmt::Return(None, kw.span));
        }
        let expr = self.parse_expr()?;
        let span = kw.span.merge(expr.span());
        Some(Stmt::Return(Some(expr), span))
    }
}

/// Собирает одиночную инструкцию или [`Stmt::List`], если есть хвост.
fn build_list_stmt(first: Stmt, rest: Vec<(ListOp, Stmt)>) -> Stmt {
    if rest.is_empty() {
        return first;
    }
    let end = rest.last().map_or(first.span().end, |(_, s)| s.span().end);
    let span = Span::new(first.span().start, end);
    Stmt::List(ListStmt {
        first: Box::new(first),
        rest,
        span,
    })
}

/// Проверяет, следует ли трактовать слово в шаблоне `match` как связывание.
fn is_binding_pattern(word: &str) -> bool {
    if word == "null" {
        return false;
    }
    word.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_')
}
