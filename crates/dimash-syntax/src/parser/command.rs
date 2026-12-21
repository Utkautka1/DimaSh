//! Разбор простых команд, префиксных `KEY=VAL` присваиваний и редиректов.
//!
//! Следит за тем, чтобы временные переменные окружения (`FOO=bar cmd`)
//! попадали в `env_overrides`, а перенаправления (`<`, `>`, `>>`, `2>`,
//! `2>&1`, `&>`) всегда имели корректную цель или порождали `E0105`.

use crate::ast::{Assignment, Command, Redirect, RedirectKind, RedirectTarget, Stmt, WordExpr};
use crate::diagnostics::DiagnosticCode;
use crate::span::Span;
use crate::token::TokenKind;

use super::Parser;

impl Parser {
    /// Разбирает простую команду с `env_overrides`, аргументами и редиректами.
    pub(crate) fn parse_simple_command(&mut self) -> Option<Stmt> {
        let env_overrides = self.parse_env_overrides();
        let name = self.parse_command_name(&env_overrides)?;
        let (args, redirects) = self.parse_args_and_redirects();
        let span = compute_command_span(&env_overrides, &name, &args, &redirects);
        Some(Stmt::Command(Command {
            name,
            args,
            redirects,
            env_overrides,
            span,
        }))
    }

    /// Собирает ведущие пары `KEY=VAL` перед именем команды.
    fn parse_env_overrides(&mut self) -> Vec<Assignment> {
        let mut overrides = Vec::new();
        while self.is_env_assignment_start() {
            if let Some(assign) = self.parse_single_env_override() {
                overrides.push(assign);
            } else {
                break;
            }
        }
        overrides
    }

    /// Проверяет, начинается ли текущая позиция с валидного `NAME=...`.
    fn is_env_assignment_start(&self) -> bool {
        let TokenKind::Word(name) = &self.peek().kind else {
            return false;
        };
        is_env_name(name) && matches!(self.peek_at(1).kind, TokenKind::Eq)
    }

    /// Разбирает одно префиксное присваивание `KEY=VAL` (значение может быть пустым).
    fn parse_single_env_override(&mut self) -> Option<Assignment> {
        let TokenKind::Word(name) = self.peek().kind.clone() else {
            return None;
        };
        let key_tok = self.advance();
        let eq_tok = self.advance();
        let value = if self.peek().span.start == eq_tok.span.end && self.is_word_start() {
            self.parse_word()?
        } else {
            WordExpr::literal("", eq_tok.span)
        };
        let span = key_tok.span.merge(value.span());
        Some(Assignment { name, value, span })
    }

    /// Извлекает имя команды или завершает команду только из `env_overrides`.
    fn parse_command_name(&mut self, env_overrides: &[Assignment]) -> Option<WordExpr> {
        if let Some(word) = self.parse_word() {
            return Some(word);
        }
        if let Some(last) = env_overrides.last() {
            return Some(WordExpr::literal("", Span::empty(last.span.end)));
        }
        None
    }

    /// Собирает аргументы и редиректы до ближайшего разделителя команд.
    fn parse_args_and_redirects(&mut self) -> (Vec<WordExpr>, Vec<Redirect>) {
        let mut args = Vec::new();
        let mut redirects = Vec::new();
        while !self.is_at_end() {
            self.skip_comments();
            if self.peek().kind.is_command_terminator() {
                break;
            }
            if let Some(kind) = redirect_kind_of(&self.peek().kind) {
                if let Some(redir) = self.parse_redirect(kind) {
                    redirects.push(redir);
                }
                continue;
            }
            if let TokenKind::Error(msg) = self.peek().kind.clone() {
                let span = self.advance().span;
                self.report_lex_error(&msg, span);
                continue;
            }
            match self.parse_arg_word() {
                Some(word) => args.push(word),
                None => break,
            }
        }
        (args, redirects)
    }

    /// Разбирает одно перенаправление и проверяет наличие цели (`E0105`).
    fn parse_redirect(&mut self, kind: RedirectKind) -> Option<Redirect> {
        let op = self.advance();
        if kind == RedirectKind::ErrToOut {
            return Some(Redirect {
                kind,
                target: RedirectTarget::Fd(1),
                span: op.span,
            });
        }
        self.skip_comments();
        let Some(target_word) = self.parse_word() else {
            self.emit_error(
                DiagnosticCode::InvalidRedirect,
                "отсутствует цель перенаправления",
                op.span,
            );
            return None;
        };
        let span = op.span.merge(target_word.span());
        Some(Redirect {
            kind,
            target: RedirectTarget::Path(target_word),
            span,
        })
    }
}

/// Определяет вид перенаправления по виду токена, если это оператор редиректа.
const fn redirect_kind_of(kind: &TokenKind) -> Option<RedirectKind> {
    let redir = match kind {
        TokenKind::Lt => RedirectKind::Read,
        TokenKind::Gt => RedirectKind::Write,
        TokenKind::GtGt => RedirectKind::Append,
        TokenKind::TwoGt => RedirectKind::WriteErr,
        TokenKind::TwoGtAmpOne => RedirectKind::ErrToOut,
        TokenKind::AmpGt => RedirectKind::WriteAll,
        _ => return None,
    };
    Some(redir)
}

/// Проверяет, допустимо ли имя переменной для префиксного присваивания `KEY=VAL`.
fn is_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// Вычисляет полный диапазон команды от первого `env_override` или имени до конца.
fn compute_command_span(
    env_overrides: &[Assignment],
    name: &WordExpr,
    args: &[WordExpr],
    redirects: &[Redirect],
) -> Span {
    let start = env_overrides
        .first()
        .map_or(name.span().start, |a| a.span().start);
    let end = name
        .span()
        .end
        .max(args.last().map_or(0, |a| a.span().end))
        .max(redirects.last().map_or(0, |r| r.span().end));
    Span::new(start, end)
}
