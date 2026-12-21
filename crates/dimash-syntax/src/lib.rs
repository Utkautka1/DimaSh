//! Синтаксический крейт командного интерпретатора `dimash`.
//!
//! Отвечает за полный путь от исходного текста команды или скрипта до
//! строго типизированного AST и человекочитаемой диагностики с позициями `line:col`.
//!
//! Гарантии безопасности и качества:
//! - `#![forbid(unsafe_code)]`: ни одной небезопасной операции;
//! - отсутствие `unwrap()` / `expect()` / `panic!()` в продакшн-коде;
//! - явный лимит глубины вложенности парсера (`MAX_PARSE_DEPTH`);
//! - сохранение различия между кавыченным и некавыченным текстом (никакого
//!   неявного word splitting и неожиданного globbing);
//! - переопределяемые через Lua подсказки (`HintProvider`) для диагностики.

#![forbid(unsafe_code)]

pub mod ast;
pub mod diagnostics;
pub mod lexer;
pub mod parser;
pub mod span;
pub mod token;

pub use ast::{
    Assignment, Block, Command, Expr, FnDef, ForStmt, IfStmt, ListOp, ListStmt, MatchArm,
    MatchStmt, Pattern, Pipeline, Program, Redirect, RedirectKind, RedirectTarget, Stmt,
    TryCatchStmt, WhileStmt, WordExpr, WordPart,
};
pub use diagnostics::{Diagnostic, DiagnosticCode, HintProvider, Severity, format_diagnostic};
pub use lexer::{Lexer, LexerMode, tokenize, tokenize_lossy};
pub use parser::{MAX_PARSE_DEPTH, ParseResult, ParseStatus, Parser, parse_source};
pub use span::{LineCol, SourceFile, SourceId, SourceMap, Span};
pub use token::{Token, TokenKind};
