//! Разбор конвейеров команд (`|`) с диагностикой пустых ступеней.
//!
//! Ошибки вида `| ls` или `ls |` не теряются и явно помечаются кодом
//! [`DiagnosticCode::EmptyPipeline`], чтобы пользователь сразу видел,
//! с какой стороны от оператора не хватает команды.

use crate::ast::{Pipeline, Stmt};
use crate::diagnostics::DiagnosticCode;
use crate::span::Span;
use crate::token::TokenKind;

use super::Parser;

impl Parser {
    /// Разбирает одну инструкцию или цепочку конвейера `stage1 | stage2 | ...`.
    pub(crate) fn parse_pipeline_stmt(&mut self) -> Option<Stmt> {
        self.skip_comments();
        if self.check(&TokenKind::Pipe) {
            let pipe = self.advance();
            self.emit_error(
                DiagnosticCode::EmptyPipeline,
                "пустая левая часть конвейера перед '|'",
                pipe.span,
            );
            return None;
        }
        let first = self.parse_single_stmt()?;
        self.parse_pipeline_tail(first)
    }

    /// Добирает последующие ступени конвейера после первой инструкции.
    fn parse_pipeline_tail(&mut self, first: Stmt) -> Option<Stmt> {
        let mut stages = vec![first];
        while self.eat(&TokenKind::Pipe).is_some() {
            let pipe_span = self.last_pipe_span();
            self.skip_newlines();
            if self.peek().kind.is_command_terminator() {
                self.emit_error(
                    DiagnosticCode::EmptyPipeline,
                    "пустая правая часть конвейера после '|'",
                    pipe_span,
                );
                return None;
            }
            stages.push(self.parse_single_stmt()?);
        }
        Some(wrap_pipeline_stages(stages))
    }

    /// Возвращает позицию только что потреблённого токена `|`.
    fn last_pipe_span(&self) -> Span {
        let end = self.last_end_pos(0);
        Span::new(end.saturating_sub(1), end)
    }
}

/// Возвращает единственную ступень без обёртки или [`Stmt::Pipeline`] для нескольких.
fn wrap_pipeline_stages(mut stages: Vec<Stmt>) -> Stmt {
    if stages.len() == 1
        && let Some(only) = stages.pop()
    {
        return only;
    }
    let start = stages.first().map_or(0, Stmt::span_start);
    let end = stages.last().map_or(start, Stmt::span_end);
    Stmt::Pipeline(Pipeline {
        stages,
        span: Span::new(start, end),
    })
}

/// Вспомогательный трейт-метод для получения начала/конца `Stmt` через `Span`.
trait StmtSpanExt {
    /// Возвращает начальный байт инструкции.
    fn span_start(&self) -> usize;
    /// Возвращает конечный байт инструкции.
    fn span_end(&self) -> usize;
}

impl StmtSpanExt for Stmt {
    fn span_start(&self) -> usize {
        self.span().start
    }

    fn span_end(&self) -> usize {
        self.span().end
    }
}
