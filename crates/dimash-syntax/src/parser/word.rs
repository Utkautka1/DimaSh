//! Сборка составных слов [`WordExpr`] из токенов командной строки.
//!
//! Объединяет примыкающие друг к другу без пробела фрагменты (например,
//! `-la`, `/tmp/file`, `foo$bar`, `a"b"c`) в одно слово, сохраняя
//! явную разницу между кавыченным текстом, переменными, glob-паттернами
//! и вложенными подстановками `$(...)`.

use crate::ast::{WordExpr, WordPart};
use crate::diagnostics::DiagnosticCode;
use crate::span::Span;
use crate::token::{DoubleQuotePart, TokenKind};

use super::Parser;

impl Parser {
    /// Проверяет, может ли текущий токен начинать или продолжать слово команды.
    pub(crate) fn is_word_start(&self) -> bool {
        word_fragment_kind(&self.peek().kind)
    }

    /// Собирает слово в позиции аргумента команды, допуская ключевые слова (например, `if=/dev/zero`).
    pub(crate) fn parse_arg_word(&mut self) -> Option<WordExpr> {
        if self.is_word_start() {
            return self.parse_word();
        }
        let kw_text = keyword_as_arg_text(&self.peek().kind)?;
        let first = self.advance();
        let mut parts = vec![WordPart::Literal(kw_text.to_owned())];
        let mut end = first.span.end;
        while self.is_word_start() && self.peek().span.start == end {
            let part_end = self.push_next_word_parts(&mut parts)?;
            end = end.max(part_end);
        }
        Some(WordExpr {
            parts,
            span: Span::new(first.span.start, end),
        })
    }

    /// Собирает одно составное слово [`WordExpr`], склеивая примыкающие токены.
    pub(crate) fn parse_word(&mut self) -> Option<WordExpr> {
        if !self.is_word_start() {
            return None;
        }
        let start = self.peek().span.start;
        let mut parts = Vec::new();
        let mut end = start;
        while self.is_word_start() {
            if !parts.is_empty() && self.peek().span.start != end {
                break;
            }
            let part_end = self.push_next_word_parts(&mut parts)?;
            end = end.max(part_end);
        }
        Some(WordExpr {
            parts,
            span: Span::new(start, end),
        })
    }

    /// Разбирает один токен слова и добавляет его части в `parts`.
    fn push_next_word_parts(&mut self, parts: &mut Vec<WordPart>) -> Option<usize> {
        let tok = self.advance();
        let end = tok.span.end;
        match tok.kind {
            TokenKind::Word(s) => push_literal(parts, s),
            TokenKind::Glob(g) => parts.push(WordPart::GlobPattern(g)),
            TokenKind::SingleQuoted(s) => parts.push(WordPart::SingleQuoted(s)),
            TokenKind::RawString(s) => parts.push(WordPart::RawString(s)),
            TokenKind::DoubleQuoted(dq) => push_double_quoted(parts, dq),
            TokenKind::Var(name) => parts.push(WordPart::Var {
                name,
                span: tok.span,
            }),
            TokenKind::DollarLParen => return self.push_cmd_subst_part(tok.span, parts),
            TokenKind::Dollar => push_literal(parts, "$".to_owned()),
            other => push_literal(parts, token_as_word_text(&other)),
        }
        Some(end)
    }

    /// Собирает подстановку команды `$(...)` с учётом произвольной вложенности скобок.
    fn push_cmd_subst_part(&mut self, open: Span, parts: &mut Vec<WordPart>) -> Option<usize> {
        let (raw, full_span) = self.collect_cmd_subst(open)?;
        parts.push(WordPart::CmdSubst {
            raw,
            span: full_span,
        });
        Some(full_span.end)
    }

    /// Считывает токены внутри `$(...)`, отслеживая глубину вложенных `(` / `$(`.
    pub(crate) fn collect_cmd_subst(&mut self, open: Span) -> Option<(String, Span)> {
        if !self.enter_depth(open) {
            return None;
        }
        let mut depth = 1usize;
        let mut prev_end = open.end;
        let mut raw = String::new();
        while !self.is_at_end() {
            let tok = self.advance();
            let span = tok.span;
            if let Some(done) = update_subst_depth(&tok.kind, &mut depth) {
                if done {
                    self.leave_depth();
                    return Some((raw.trim().to_owned(), Span::new(open.start, span.end)));
                }
            }
            append_token_text(&mut raw, &tok.kind, span.start > prev_end);
            prev_end = span.end;
        }
        self.leave_depth();
        self.emit_incomplete(
            DiagnosticCode::InvalidSubstitution,
            "незакрытая подстановка команды '$('",
            open,
        );
        None
    }
}

/// Добавляет литеральный фрагмент, объединяя соседние `WordPart::Literal`.
fn push_literal(parts: &mut Vec<WordPart>, text: String) {
    if let Some(WordPart::Literal(prev)) = parts.last_mut() {
        prev.push_str(&text);
    } else {
        parts.push(WordPart::Literal(text));
    }
}

/// Преобразует сегменты двойных кавычек в [`WordPart`] без word splitting.
fn push_double_quoted(parts: &mut Vec<WordPart>, dq: Vec<DoubleQuotePart>) {
    if dq.is_empty() {
        push_literal(parts, String::new());
        return;
    }
    for segment in dq {
        match segment {
            DoubleQuotePart::Text(s) => push_literal(parts, s),
            DoubleQuotePart::Var { name, span } => parts.push(WordPart::Var { name, span }),
            DoubleQuotePart::CmdSubst { raw, span } => {
                parts.push(WordPart::CmdSubst { raw, span });
            }
        }
    }
}

/// Проверяет, допустим ли токен как фрагмент некавыченного слова команды.
const fn word_fragment_kind(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Word(_)
            | TokenKind::Glob(_)
            | TokenKind::SingleQuoted(_)
            | TokenKind::DoubleQuoted(_)
            | TokenKind::RawString(_)
            | TokenKind::Var(_)
            | TokenKind::DollarLParen
            | TokenKind::Dollar
            | TokenKind::Minus
            | TokenKind::Plus
            | TokenKind::Slash
            | TokenKind::Percent
            | TokenKind::Colon
            | TokenKind::Comma
            | TokenKind::Eq
            | TokenKind::True
            | TokenKind::False
    )
}

/// Возвращает строковую форму ключевого слова, когда оно стоит в позиции аргумента команды.
const fn keyword_as_arg_text(kind: &TokenKind) -> Option<&'static str> {
    let text = match kind {
        TokenKind::If => "if",
        TokenKind::Else => "else",
        TokenKind::For => "for",
        TokenKind::In => "in",
        TokenKind::While => "while",
        TokenKind::Match => "match",
        TokenKind::Fn => "fn",
        TokenKind::Let => "let",
        TokenKind::Export => "export",
        TokenKind::Try => "try",
        TokenKind::Catch => "catch",
        TokenKind::Return => "return",
        TokenKind::Break => "break",
        TokenKind::Continue => "continue",
        TokenKind::And => "and",
        TokenKind::Or => "or",
        TokenKind::Not => "not",
        _ => return None,
    };
    Some(text)
}

/// Восстанавливает строковое представление пунктуации внутри склеенного слова.
fn token_as_word_text(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Minus => "-".to_owned(),
        TokenKind::Plus => "+".to_owned(),
        TokenKind::Slash => "/".to_owned(),
        TokenKind::Percent => "%".to_owned(),
        TokenKind::Colon => ":".to_owned(),
        TokenKind::Comma => ",".to_owned(),
        TokenKind::Eq => "=".to_owned(),
        TokenKind::True => "true".to_owned(),
        TokenKind::False => "false".to_owned(),
        _ => String::new(),
    }
}

/// Обновляет счётчик вложенности скобок внутри `$(...)`.
///
/// Возвращает `Some(true)`, когда закрывается внешняя скобка подстановки.
fn update_subst_depth(kind: &TokenKind, depth: &mut usize) -> Option<bool> {
    match kind {
        TokenKind::DollarLParen | TokenKind::LParen => {
            *depth += 1;
            Some(false)
        }
        TokenKind::RParen => {
            *depth -= 1;
            Some(*depth == 0)
        }
        _ => None,
    }
}

/// Добавляет текстовую форму токена в буфер содержимого `$(...)`.
///
/// Пробел вставляется только если в исходнике между токенами был зазор по байтам,
/// чтобы не склеивать `rm -rf` в `rm- rf` и сохранять пути вида `/etc/passwd`.
fn append_token_text(buf: &mut String, kind: &TokenKind, spaced: bool) {
    if !buf.is_empty() && spaced {
        buf.push(' ');
    }
    match kind {
        TokenKind::Word(s) | TokenKind::Glob(s) | TokenKind::RawString(s) => buf.push_str(s),
        TokenKind::SingleQuoted(s) => {
            buf.push('\'');
            buf.push_str(s);
            buf.push('\'');
        }
        TokenKind::DoubleQuoted(parts) => append_dq_text(buf, parts),
        TokenKind::Var(name) => {
            buf.push('$');
            buf.push_str(name);
        }
        TokenKind::DollarLParen => buf.push_str("$("),
        TokenKind::LParen => buf.push('('),
        TokenKind::RParen => buf.push(')'),
        TokenKind::Pipe => buf.push('|'),
        other => buf.push_str(&token_as_word_text(other)),
    }
}

/// Сериализует сегменты двойных кавычек обратно в текст внутри `$(...)`.
fn append_dq_text(buf: &mut String, parts: &[DoubleQuotePart]) {
    buf.push('"');
    for part in parts {
        match part {
            DoubleQuotePart::Text(s) => buf.push_str(s),
            DoubleQuotePart::Var { name, .. } => {
                buf.push('$');
                buf.push_str(name);
            }
            DoubleQuotePart::CmdSubst { raw, .. } => {
                buf.push_str("$(");
                buf.push_str(raw);
                buf.push(')');
            }
        }
    }
    buf.push('"');
}
