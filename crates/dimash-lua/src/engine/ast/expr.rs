//! Разбор выражений Lua с корректным приоритетом и ассоциативностью.
//!
//! Приоритет снизу вверх: `or` < `and` < сравнения < `..` (правоассоц.) <
//! `+-` < `*/%//` < унарные (`not`, `#`, `-`) < `^` (правоассоц.).

use crate::engine::lexer::TokenKind;
use crate::error::{LuaResult, SourcePos};

use super::parser::Parser;
use super::types::{BinOp, Expr, FuncExpr, TableField, UnOp};

impl Parser {
    /// Разбирает произвольное выражение Lua с учётом приоритетов операторов.
    pub(crate) fn parse_expr(&mut self) -> LuaResult<Expr> {
        self.with_depth(|p| p.parse_binary(1))
    }

    /// Разбирает бинарные выражения с приоритетом не ниже `min_prec`.
    fn parse_binary(&mut self, min_prec: u8) -> LuaResult<Expr> {
        let mut left = self.parse_unary()?;
        while let Some((op, l_prec, r_prec)) = binop_info(self.peek_kind()) {
            if l_prec < min_prec {
                break;
            }
            let pos = self.peek_pos();
            self.advance();
            let right = self.parse_binary(r_prec)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
                pos,
            };
        }
        Ok(left)
    }

    /// Разбирает унарные операторы `not`, `#`, `-` либо степень `^`.
    fn parse_unary(&mut self) -> LuaResult<Expr> {
        let pos = self.peek_pos();
        let op = match self.peek_kind() {
            TokenKind::Not => Some(UnOp::Not),
            TokenKind::Hash => Some(UnOp::Len),
            TokenKind::Minus => Some(UnOp::Neg),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            // В Lua унарные операторы слабее `^` (т.е. `-2^2` == `-(2^2)`).
            let expr = self.parse_binary(8)?;
            return Ok(Expr::Unary {
                op,
                expr: Box::new(expr),
                pos,
            });
        }
        self.parse_suffixed()
    }

    /// Разбирает первичное выражение и цепочку суффиксов (`.`, `[`, `:`, вызовы).
    pub(crate) fn parse_suffixed(&mut self) -> LuaResult<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            let pos = self.peek_pos();
            expr = match self.peek_kind() {
                TokenKind::Dot => self.parse_field_suffix(expr, pos)?,
                TokenKind::LBracket => self.parse_index_suffix(expr, pos)?,
                TokenKind::Colon => self.parse_method_suffix(expr, pos)?,
                TokenKind::LParen | TokenKind::LBrace | TokenKind::Str(_) => {
                    let args = self.parse_call_args()?;
                    Expr::Call {
                        callee: Box::new(expr),
                        args,
                        pos,
                    }
                }
                _ => return Ok(expr),
            };
        }
    }

    /// Разбирает обращение к полю `.name`.
    fn parse_field_suffix(&mut self, table: Expr, pos: SourcePos) -> LuaResult<Expr> {
        self.advance();
        let name = self.expect_ident("имя поля")?;
        Ok(Expr::Field {
            table: Box::new(table),
            name,
            pos,
        })
    }

    /// Разбирает индексацию `[key]`.
    fn parse_index_suffix(&mut self, table: Expr, pos: SourcePos) -> LuaResult<Expr> {
        self.advance();
        let key = self.parse_expr()?;
        self.expect(TokenKind::RBracket, "']'")?;
        Ok(Expr::Index {
            table: Box::new(table),
            key: Box::new(key),
            pos,
        })
    }

    /// Разбирает вызов метода `:method(args...)`.
    fn parse_method_suffix(&mut self, object: Expr, pos: SourcePos) -> LuaResult<Expr> {
        self.advance();
        let method = self.expect_ident("имя метода")?;
        let args = self.parse_call_args()?;
        Ok(Expr::MethodCall {
            object: Box::new(object),
            method,
            args,
            pos,
        })
    }

    /// Разбирает аргументы вызова: `(...)`, `'str'` или `{...}`.
    fn parse_call_args(&mut self) -> LuaResult<Vec<Expr>> {
        match self.peek_kind().clone() {
            TokenKind::LParen => {
                self.advance();
                let args = if self.peek_kind() == &TokenKind::RParen {
                    Vec::new()
                } else {
                    self.parse_expr_list()?
                };
                self.expect(TokenKind::RParen, "')'")?;
                Ok(args)
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(vec![Expr::Str(s)])
            }
            TokenKind::LBrace => Ok(vec![self.parse_table()?]),
            _ => Err(self.error_here("ожидались аргументы вызова функции")),
        }
    }

    /// Разбирает первичное (атомарное) выражение или группу в скобках.
    fn parse_primary(&mut self) -> LuaResult<Expr> {
        let pos = self.peek_pos();
        match self.peek_kind().clone() {
            TokenKind::Nil => self.bump_expr(Expr::Nil),
            TokenKind::True => self.bump_expr(Expr::Bool(true)),
            TokenKind::False => self.bump_expr(Expr::Bool(false)),
            TokenKind::Int(n) => self.bump_expr(Expr::Int(n)),
            TokenKind::Float(f) => self.bump_expr(Expr::Float(f)),
            TokenKind::Str(s) => self.bump_expr(Expr::Str(s)),
            TokenKind::DotDotDot => self.bump_expr(Expr::Vararg),
            TokenKind::Ident(name) => self.bump_expr(Expr::Var(name)),
            TokenKind::Function => {
                self.advance();
                Ok(Expr::Function(self.parse_func_body(pos)?))
            }
            TokenKind::LBrace => self.parse_table(),
            TokenKind::LParen => self.parse_paren(),
            _ => Err(self.error_here("ожидалось выражение")),
        }
    }

    /// Потребляет один токен и возвращает готовое выражение.
    fn bump_expr(&mut self, expr: Expr) -> LuaResult<Expr> {
        self.advance();
        Ok(expr)
    }

    /// Разбирает выражение в круглых скобках `(expr)`.
    fn parse_paren(&mut self) -> LuaResult<Expr> {
        self.advance();
        let expr = self.parse_expr()?;
        self.expect(TokenKind::RParen, "')'")?;
        Ok(expr)
    }

    /// Разбирает список параметров и тело функции `(params) body end`.
    pub(crate) fn parse_func_body(&mut self, pos: SourcePos) -> LuaResult<FuncExpr> {
        self.expect(TokenKind::LParen, "'(' для списка параметров")?;
        let (params, vararg) = self.parse_params()?;
        self.expect(TokenKind::RParen, "')' после параметров")?;
        let body = self.parse_block_until(&[TokenKind::End])?;
        self.expect(TokenKind::End, "'end' для функции")?;
        Ok(FuncExpr {
            params,
            vararg,
            body,
            pos,
        })
    }

    /// Разбирает формальные параметры и опциональное `...`.
    fn parse_params(&mut self) -> LuaResult<(Vec<String>, bool)> {
        let mut params = Vec::new();
        let mut vararg = false;
        if self.peek_kind() == &TokenKind::RParen {
            return Ok((params, vararg));
        }
        loop {
            if self.eat(&TokenKind::DotDotDot) {
                vararg = true;
                break;
            }
            params.push(self.expect_ident("имя параметра")?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        Ok((params, vararg))
    }

    /// Разбирает конструктор таблицы `{ field, ... }`.
    fn parse_table(&mut self) -> LuaResult<Expr> {
        self.advance();
        let mut fields = Vec::new();
        while self.peek_kind() != &TokenKind::RBrace {
            fields.push(self.parse_table_field()?);
            if !matches!(self.peek_kind(), TokenKind::Comma | TokenKind::Semi) {
                break;
            }
            self.advance();
        }
        self.expect(TokenKind::RBrace, "'}'")?;
        Ok(Expr::Table(fields))
    }

    /// Разбирает одно поле конструктора таблицы.
    fn parse_table_field(&mut self) -> LuaResult<TableField> {
        if self.eat(&TokenKind::LBracket) {
            let key = self.parse_expr()?;
            self.expect(TokenKind::RBracket, "']'")?;
            self.expect(TokenKind::Eq, "'='")?;
            let value = self.parse_expr()?;
            return Ok(TableField::Keyed { key, value });
        }
        if let TokenKind::Ident(key) = self.peek_kind().clone() {
            if self.peek_ahead(1) == &TokenKind::Eq {
                self.advance();
                self.advance();
                let value = self.parse_expr()?;
                return Ok(TableField::Named { key, value });
            }
        }
        Ok(TableField::Array(self.parse_expr()?))
    }
}

/// Возвращает `(оператор, левый приоритет, правый приоритет)` для бинарного токена.
///
/// Для правоассоциативных операторов (`..` и `^`) правый приоритет на 1 меньше левого.
const fn binop_info(kind: &TokenKind) -> Option<(BinOp, u8, u8)> {
    match kind {
        TokenKind::Or => Some((BinOp::Or, 1, 2)),
        TokenKind::And => Some((BinOp::And, 2, 3)),
        TokenKind::Lt => Some((BinOp::Lt, 3, 4)),
        TokenKind::Le => Some((BinOp::Le, 3, 4)),
        TokenKind::Gt => Some((BinOp::Gt, 3, 4)),
        TokenKind::Ge => Some((BinOp::Ge, 3, 4)),
        TokenKind::TildeEq => Some((BinOp::Ne, 3, 4)),
        TokenKind::EqEq => Some((BinOp::Eq, 3, 4)),
        TokenKind::DotDot => Some((BinOp::Concat, 5, 4)),
        TokenKind::Plus => Some((BinOp::Add, 6, 7)),
        TokenKind::Minus => Some((BinOp::Sub, 6, 7)),
        TokenKind::Star => Some((BinOp::Mul, 7, 8)),
        TokenKind::Slash => Some((BinOp::Div, 7, 8)),
        TokenKind::SlashSlash => Some((BinOp::IDiv, 7, 8)),
        TokenKind::Percent => Some((BinOp::Mod, 7, 8)),
        TokenKind::Caret => Some((BinOp::Pow, 10, 9)),
        _ => None,
    }
}
