//! Разбор операторов (statements) языка Lua.
//!
//! Обрабатывает управляющие конструкции, объявления локальных переменных
//! и функций, возврат значений, множественные присваивания и вызовы.

use crate::engine::lexer::TokenKind;
use crate::error::{LuaResult, SourcePos};

use super::parser::Parser;
use super::types::{AssignTarget, Expr, FuncName, Stmt};

/// Токены, которые могут завершать список возвращаемых выражений.
const BLOCK_ENDERS: &[TokenKind] = &[
    TokenKind::End,
    TokenKind::Else,
    TokenKind::ElseIf,
    TokenKind::Until,
    TokenKind::Eof,
];

impl Parser {
    /// Разбирает один оператор Lua начиная с текущего токена.
    pub(crate) fn parse_stmt(&mut self) -> LuaResult<Stmt> {
        let pos = self.peek_pos();
        match self.peek_kind() {
            TokenKind::Semi => {
                self.advance();
                Ok(Stmt::Empty)
            }
            TokenKind::Local => self.parse_local(pos),
            TokenKind::Function => self.parse_func_decl(pos),
            TokenKind::Do => self.parse_do(pos),
            TokenKind::If => self.parse_if(pos),
            TokenKind::While => self.parse_while(pos),
            TokenKind::Repeat => self.parse_repeat(pos),
            TokenKind::For => self.parse_for(pos),
            TokenKind::Return => self.parse_return(pos),
            TokenKind::Break => {
                self.advance();
                Ok(Stmt::Break { pos })
            }
            _ => self.parse_expr_or_assign(pos),
        }
    }

    /// Разбирает `local function ...` или `local a, b [= ...]`.
    fn parse_local(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        self.advance();
        if self.eat(&TokenKind::Function) {
            let name = self.expect_ident("имя локальной функции")?;
            let func = self.parse_func_body(pos)?;
            return Ok(Stmt::LocalFunc { name, func, pos });
        }
        let names = self.parse_ident_list("имя локальной переменной")?;
        let values = if self.eat(&TokenKind::Eq) {
            self.parse_expr_list()?
        } else {
            Vec::new()
        };
        Ok(Stmt::Local { names, values, pos })
    }

    /// Разбирает именованное объявление `function a.b:c(...) ... end`.
    fn parse_func_decl(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        self.advance();
        let name = self.parse_func_name()?;
        let func = self.parse_func_body(pos)?;
        Ok(Stmt::FuncDecl { name, func, pos })
    }

    /// Разбирает квалифицированное имя функции `base(.field)*(:method)?`.
    fn parse_func_name(&mut self) -> LuaResult<FuncName> {
        let base = self.expect_ident("имя функции")?;
        let mut fields = Vec::new();
        while self.eat(&TokenKind::Dot) {
            fields.push(self.expect_ident("поле имени функции")?);
        }
        let method = if self.eat(&TokenKind::Colon) {
            Some(self.expect_ident("имя метода")?)
        } else {
            None
        };
        Ok(FuncName {
            base,
            fields,
            method,
        })
    }

    /// Разбирает блок `do ... end`.
    fn parse_do(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        self.advance();
        let body = self.parse_block_until(&[TokenKind::End])?;
        self.expect(TokenKind::End, "'end' для блока 'do'")?;
        Ok(Stmt::Do { body, pos })
    }

    /// Разбирает конструкцию `if ... then ... (elseif ...)* (else ...)? end`.
    fn parse_if(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        self.advance();
        let mut branches = Vec::new();
        loop {
            let cond = self.parse_expr()?;
            self.expect(TokenKind::Then, "'then'")?;
            let body =
                self.parse_block_until(&[TokenKind::ElseIf, TokenKind::Else, TokenKind::End])?;
            branches.push((cond, body));
            if !self.eat(&TokenKind::ElseIf) {
                break;
            }
        }
        let else_body = self.parse_optional_else()?;
        self.expect(TokenKind::End, "'end' для 'if'")?;
        Ok(Stmt::If {
            branches,
            else_body,
            pos,
        })
    }

    /// Разбирает необязательную ветку `else ...`.
    fn parse_optional_else(&mut self) -> LuaResult<Option<Vec<Stmt>>> {
        if !self.eat(&TokenKind::Else) {
            return Ok(None);
        }
        let body = self.parse_block_until(&[TokenKind::End])?;
        Ok(Some(body))
    }

    /// Разбирает цикл `while cond do ... end`.
    fn parse_while(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        self.advance();
        let cond = self.parse_expr()?;
        self.expect(TokenKind::Do, "'do' для 'while'")?;
        let body = self.parse_block_until(&[TokenKind::End])?;
        self.expect(TokenKind::End, "'end' для 'while'")?;
        Ok(Stmt::While { cond, body, pos })
    }

    /// Разбирает цикл `repeat ... until cond`.
    fn parse_repeat(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        self.advance();
        let body = self.parse_block_until(&[TokenKind::Until])?;
        self.expect(TokenKind::Until, "'until' для 'repeat'")?;
        let cond = self.parse_expr()?;
        Ok(Stmt::Repeat { body, cond, pos })
    }

    /// Выбирает между числовым и универсальным циклом `for`.
    fn parse_for(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        self.advance();
        let first = self.expect_ident("переменная цикла 'for'")?;
        if self.eat(&TokenKind::Eq) {
            self.parse_numeric_for(first, pos)
        } else {
            self.parse_generic_for(first, pos)
        }
    }

    /// Разбирает числовой цикл `for var = start, stop [, step] do ... end`.
    fn parse_numeric_for(&mut self, var: String, pos: SourcePos) -> LuaResult<Stmt> {
        let start = self.parse_expr()?;
        self.expect(TokenKind::Comma, "',' после начального значения 'for'")?;
        let stop = self.parse_expr()?;
        let step = if self.eat(&TokenKind::Comma) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.expect(TokenKind::Do, "'do' для 'for'")?;
        let body = self.parse_block_until(&[TokenKind::End])?;
        self.expect(TokenKind::End, "'end' для 'for'")?;
        Ok(Stmt::NumericFor {
            var,
            start,
            stop,
            step,
            body,
            pos,
        })
    }

    /// Разбирает универсальный цикл `for vars in iterators do ... end`.
    fn parse_generic_for(&mut self, first: String, pos: SourcePos) -> LuaResult<Stmt> {
        let mut vars = vec![first];
        while self.eat(&TokenKind::Comma) {
            vars.push(self.expect_ident("переменная цикла 'for'")?);
        }
        self.expect(TokenKind::In, "'in' для 'for'")?;
        let iterators = self.parse_expr_list()?;
        self.expect(TokenKind::Do, "'do' для 'for'")?;
        let body = self.parse_block_until(&[TokenKind::End])?;
        self.expect(TokenKind::End, "'end' для 'for'")?;
        Ok(Stmt::GenericFor {
            vars,
            iterators,
            body,
            pos,
        })
    }

    /// Разбирает `return [expr, ...]`.
    fn parse_return(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        self.advance();
        let kind = self.peek_kind();
        let values = if BLOCK_ENDERS.contains(kind) || kind == &TokenKind::Semi {
            Vec::new()
        } else {
            self.parse_expr_list()?
        };
        Ok(Stmt::Return { values, pos })
    }

    /// Разбирает либо оператор вызова, либо присваивание `a, b = c, d`.
    fn parse_expr_or_assign(&mut self, pos: SourcePos) -> LuaResult<Stmt> {
        let first = self.parse_suffixed()?;
        if matches!(self.peek_kind(), TokenKind::Comma | TokenKind::Eq) {
            let mut targets = vec![self.expr_to_target(first)?];
            while self.eat(&TokenKind::Comma) {
                let expr = self.parse_suffixed()?;
                targets.push(self.expr_to_target(expr)?);
            }
            self.expect(TokenKind::Eq, "'=' в присваивании")?;
            let values = self.parse_expr_list()?;
            return Ok(Stmt::Assign {
                targets,
                values,
                pos,
            });
        }
        if matches!(first, Expr::Call { .. } | Expr::MethodCall { .. }) {
            return Ok(Stmt::ExprCall { expr: first, pos });
        }
        Err(self.error_here("ожидалось присваивание или вызов функции"))
    }

    /// Преобразует выражение левой части в допустимую цель присваивания.
    fn expr_to_target(&self, expr: Expr) -> LuaResult<AssignTarget> {
        match expr {
            Expr::Var(name) => Ok(AssignTarget::Name(name)),
            Expr::Index { table, key, .. } => Ok(AssignTarget::Index {
                table: *table,
                key: *key,
            }),
            Expr::Field { table, name, .. } => Ok(AssignTarget::Field {
                table: *table,
                field: name,
            }),
            _ => Err(self.error_here("недопустимая цель присваивания")),
        }
    }

    /// Разбирает непустой список идентификаторов через запятую.
    pub(crate) fn parse_ident_list(&mut self, what: &str) -> LuaResult<Vec<String>> {
        let mut names = vec![self.expect_ident(what)?];
        while self.eat(&TokenKind::Comma) {
            names.push(self.expect_ident(what)?);
        }
        Ok(names)
    }

    /// Разбирает непустой список выражений через запятую.
    pub(crate) fn parse_expr_list(&mut self) -> LuaResult<Vec<Expr>> {
        let mut exprs = vec![self.parse_expr()?];
        while self.eat(&TokenKind::Comma) {
            exprs.push(self.parse_expr()?);
        }
        Ok(exprs)
    }
}
