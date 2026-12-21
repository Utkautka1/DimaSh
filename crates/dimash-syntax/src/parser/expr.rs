//! Разбор типизированных выражений методом precedence climbing (Pratt).
//!
//! Поддерживает приоритеты `or` < `and` < `==`/`!=` < `<`/`<=`/`>`/`>=` <
//! `+`/`-` < `*`/`/`/`%` < унарные `not`/`-` < постфиксные `(...)` и `[...]`,
//! а также литералы, списки `[...]` и записи `{ k: v }`.

use crate::ast::{BinaryOp, Expr, UnaryOp};
use crate::diagnostics::DiagnosticCode;
use crate::span::Span;
use crate::token::{DoubleQuotePart, TokenKind};

use super::Parser;

impl Parser {
    /// Точка входа для разбора выражения с минимальным приоритетом.
    pub(crate) fn parse_expr(&mut self) -> Option<Expr> {
        self.skip_comments();
        self.parse_binary_expr(0)
    }

    /// Поднимается по уровням приоритета бинарных операторов (левая ассоциативность).
    fn parse_binary_expr(&mut self, min_prec: u8) -> Option<Expr> {
        let mut left = self.parse_unary_expr()?;
        while let Some((op, prec)) = peek_binary_op(&self.peek().kind) {
            if prec < min_prec {
                break;
            }
            self.advance();
            self.skip_comments();
            let right = self.parse_binary_expr(prec + 1)?;
            let span = left.span().merge(right.span());
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                span,
            };
        }
        Some(left)
    }

    /// Разбирает унарные операторы `not` и `-` либо переходит к постфиксным.
    fn parse_unary_expr(&mut self) -> Option<Expr> {
        self.skip_comments();
        let op = match self.peek().kind {
            TokenKind::Not => Some(UnaryOp::Not),
            TokenKind::Minus => Some(UnaryOp::Neg),
            _ => None,
        };
        let Some(op) = op else {
            return self.parse_postfix_expr();
        };
        let tok = self.advance();
        if !self.enter_depth(tok.span) {
            return None;
        }
        let inner = self.parse_unary_expr();
        self.leave_depth();
        let expr = inner?;
        let span = tok.span.merge(expr.span());
        Some(Expr::Unary {
            op,
            expr: Box::new(expr),
            span,
        })
    }

    /// Разбирает первичное выражение и цепочку постфиксов `(...)` и `[...]`.
    fn parse_postfix_expr(&mut self) -> Option<Expr> {
        let mut expr = self.parse_primary_expr()?;
        loop {
            match self.peek().kind {
                TokenKind::LParen => expr = self.parse_call_postfix(expr)?,
                TokenKind::LBracket => expr = self.parse_index_postfix(expr)?,
                _ => break,
            }
        }
        Some(expr)
    }

    /// Разбирает вызов функции `callee(arg1, arg2, ...)`.
    fn parse_call_postfix(&mut self, callee: Expr) -> Option<Expr> {
        let open = self.advance();
        if !self.enter_depth(open.span) {
            return None;
        }
        let mut args = Vec::new();
        self.skip_newlines();
        while !self.check(&TokenKind::RParen) && !self.is_at_end() {
            args.push(self.parse_expr()?);
            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
            self.skip_newlines();
        }
        let close = self.expect_token(&TokenKind::RParen, ")")?;
        self.leave_depth();
        let span = callee.span().merge(close.span);
        Some(Expr::Call {
            callee: Box::new(callee),
            args,
            span,
        })
    }

    /// Разбирает индексацию коллекции `target[index]`.
    fn parse_index_postfix(&mut self, target: Expr) -> Option<Expr> {
        let open = self.advance();
        if !self.enter_depth(open.span) {
            return None;
        }
        let index = self.parse_expr()?;
        let close = self.expect_token(&TokenKind::RBracket, "]")?;
        self.leave_depth();
        let span = target.span().merge(close.span);
        Some(Expr::Index {
            target: Box::new(target),
            index: Box::new(index),
            span,
        })
    }

    /// Разбирает атомарное выражение: литерал, переменную, группировку или коллекцию.
    fn parse_primary_expr(&mut self) -> Option<Expr> {
        self.skip_comments();
        match self.peek().kind.clone() {
            TokenKind::True => Some(Expr::Bool {
                value: true,
                span: self.advance().span,
            }),
            TokenKind::False => Some(Expr::Bool {
                value: false,
                span: self.advance().span,
            }),
            TokenKind::SingleQuoted(s) | TokenKind::RawString(s) => Some(Expr::Str {
                value: s,
                span: self.advance().span,
            }),
            TokenKind::DoubleQuoted(parts) => {
                let span = self.advance().span;
                Some(Expr::Str {
                    value: flatten_dq_parts(&parts),
                    span,
                })
            }
            TokenKind::Var(name) => Some(Expr::Var {
                name,
                span: self.advance().span,
            }),
            TokenKind::Word(w) => Some(parse_word_expr(w, self.advance().span)),
            TokenKind::LParen => self.parse_grouped_expr(),
            TokenKind::LBracket => self.parse_list_expr(),
            TokenKind::LBrace => self.parse_record_expr(),
            TokenKind::DollarLParen => self.parse_expr_cmd_subst(),
            TokenKind::Error(msg) => self.consume_lex_error_expr(&msg),
            _ => {
                let span = self.peek().span;
                self.emit_error(DiagnosticCode::UnexpectedToken, "ожидалось выражение", span);
                None
            }
        }
    }

    /// Потребляет ошибочный токен лексера в позиции выражения.
    fn consume_lex_error_expr(&mut self, msg: &str) -> Option<Expr> {
        let span = self.advance().span;
        self.report_lex_error(msg, span);
        None
    }

    /// Разбирает выражение в круглых скобках `(expr)` с проверкой глубины.
    fn parse_grouped_expr(&mut self) -> Option<Expr> {
        let open = self.advance();
        if !self.enter_depth(open.span) {
            return None;
        }
        let expr = self.parse_expr()?;
        self.expect_token(&TokenKind::RParen, ")")?;
        self.leave_depth();
        Some(expr)
    }

    /// Разбирает литерал списка `[a, b, c]`.
    fn parse_list_expr(&mut self) -> Option<Expr> {
        let open = self.advance();
        if !self.enter_depth(open.span) {
            return None;
        }
        let mut items = Vec::new();
        self.skip_newlines();
        while !self.check(&TokenKind::RBracket) && !self.is_at_end() {
            items.push(self.parse_expr()?);
            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
            self.skip_newlines();
        }
        let close = self.expect_token(&TokenKind::RBracket, "]")?;
        self.leave_depth();
        Some(Expr::List {
            items,
            span: open.span.merge(close.span),
        })
    }

    /// Разбирает литерал записи `{ k: v, ... }`.
    fn parse_record_expr(&mut self) -> Option<Expr> {
        let open = self.advance();
        if !self.enter_depth(open.span) {
            return None;
        }
        let mut fields = Vec::new();
        self.skip_newlines();
        while !self.check(&TokenKind::RBrace) && !self.is_at_end() {
            let (key, _) = self.eat_ident("ключа записи")?;
            self.expect_token(&TokenKind::Colon, ":")?;
            let val = self.parse_expr()?;
            fields.push((key, val));
            if self.eat(&TokenKind::Comma).is_none() {
                break;
            }
            self.skip_newlines();
        }
        let close = self.expect_token(&TokenKind::RBrace, "}")?;
        self.leave_depth();
        Some(Expr::Record {
            fields,
            span: open.span.merge(close.span),
        })
    }

    /// Разбирает подстановку команды `$(...)` внутри выражения.
    fn parse_expr_cmd_subst(&mut self) -> Option<Expr> {
        let open = self.advance().span;
        let (raw, span) = self.collect_cmd_subst(open)?;
        Some(Expr::CmdSubst { raw, span })
    }
}

/// Возвращает пару `(BinaryOp, приоритет)` для бинарных операторов выражений.
const fn peek_binary_op(kind: &TokenKind) -> Option<(BinaryOp, u8)> {
    let pair = match kind {
        TokenKind::Or => (BinaryOp::Or, 1),
        TokenKind::And => (BinaryOp::And, 2),
        TokenKind::EqEq => (BinaryOp::Eq, 3),
        TokenKind::BangEq => (BinaryOp::Ne, 3),
        TokenKind::Lt => (BinaryOp::Lt, 4),
        TokenKind::LtEq => (BinaryOp::Le, 4),
        TokenKind::Gt => (BinaryOp::Gt, 4),
        TokenKind::GtEq => (BinaryOp::Ge, 4),
        TokenKind::Plus => (BinaryOp::Add, 5),
        TokenKind::Minus => (BinaryOp::Sub, 5),
        TokenKind::Star => (BinaryOp::Mul, 6),
        TokenKind::Slash => (BinaryOp::Div, 6),
        TokenKind::Percent => (BinaryOp::Mod, 6),
        _ => return None,
    };
    Some(pair)
}

/// Преобразует слово в `Null`, `Int`, `Float` или ссылку на переменную `Var`.
fn parse_word_expr(word: String, span: Span) -> Expr {
    if word == "null" {
        return Expr::Null { span };
    }
    if let Ok(value) = word.parse::<i64>() {
        return Expr::Int { value, span };
    }
    if word.contains('.')
        && let Ok(value) = word.parse::<f64>()
    {
        return Expr::Float { value, span };
    }
    Expr::Var { name: word, span }
}

/// Склеивает части строки в двойных кавычках в единое значение [`Expr::Str`].
fn flatten_dq_parts(parts: &[DoubleQuotePart]) -> String {
    let mut out = String::new();
    for part in parts {
        match part {
            DoubleQuotePart::Text(s) => out.push_str(s),
            DoubleQuotePart::Var { name, .. } => {
                out.push('$');
                out.push_str(name);
            }
            DoubleQuotePart::CmdSubst { raw, .. } => {
                out.push_str("$(");
                out.push_str(raw);
                out.push(')');
            }
        }
    }
    out
}
