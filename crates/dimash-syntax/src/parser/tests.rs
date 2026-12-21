//! Модульные тесты парсера `dimash-syntax`.

use super::{MAX_PARSE_DEPTH, ParseStatus, parse_source};
use crate::ast::{BinaryOp, Expr, RedirectKind, Stmt, WordPart};
use crate::diagnostics::DiagnosticCode;

#[test]
fn parses_simple_command_and_flags() {
    let res = parse_source("ls -la /tmp");
    assert_eq!(res.status, ParseStatus::Ok);
    assert!(res.diagnostics.is_empty());
    assert!(matches!(
        res.program.stmts.first(),
        Some(Stmt::Command(cmd))
            if cmd.args.len() == 2
                && cmd.args[0].parts == vec![WordPart::Literal("-la".into())]
                && cmd.args[1].parts == vec![WordPart::Literal("/tmp".into())]
    ));
}

#[test]
fn parses_expression_precedence() {
    let res = parse_source("let x = 1 + 2 * 3");
    assert_eq!(res.status, ParseStatus::Ok);
    assert!(matches!(
        res.program.stmts.first(),
        Some(Stmt::Let(let_stmt))
            if matches!(
                &let_stmt.value,
                Expr::Binary {
                    op: BinaryOp::Add,
                    left,
                    right,
                    ..
                } if matches!(**left, Expr::Int { value: 1, .. })
                    && matches!(**right, Expr::Binary { op: BinaryOp::Mul, .. })
            )
    ));
}

#[test]
fn detects_empty_pipeline() {
    let leading = parse_source("| ls");
    assert_eq!(leading.status, ParseStatus::Error);
    assert_eq!(leading.diagnostics[0].code, DiagnosticCode::EmptyPipeline);

    let trailing = parse_source("ls |");
    assert_eq!(trailing.status, ParseStatus::Error);
    assert_eq!(trailing.diagnostics[0].code, DiagnosticCode::EmptyPipeline);
}

#[test]
fn detects_invalid_redirect_and_keeps_valid_ones() {
    let bad = parse_source("echo hi >");
    assert_eq!(bad.status, ParseStatus::Error);
    assert_eq!(bad.diagnostics[0].code, DiagnosticCode::InvalidRedirect);

    let good = parse_source("cmd 2>&1");
    assert_eq!(good.status, ParseStatus::Ok);
    assert!(matches!(
        good.program.stmts.first(),
        Some(Stmt::Command(cmd)) if cmd.redirects[0].kind == RedirectKind::ErrToOut
    ));
}

#[test]
fn enforces_max_parse_depth() {
    let open = "if true { ".repeat(MAX_PARSE_DEPTH + 2);
    let close = " }".repeat(MAX_PARSE_DEPTH + 2);
    let input = format!("{open}echo x{close}");
    let res = parse_source(&input);
    assert_eq!(res.status, ParseStatus::Error);
    assert!(
        res.diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::MaxDepthExceeded)
    );
}
