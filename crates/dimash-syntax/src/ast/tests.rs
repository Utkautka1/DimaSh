//! Unit-тесты для проверки создания, структуры и `span()` узлов AST.

use super::*;
use crate::span::Span;

fn sample_command(name: &str, span: Span) -> Command {
    Command {
        name: WordExpr::literal(name, span),
        args: vec![WordExpr::literal("--flag", span)],
        redirects: vec![Redirect {
            kind: RedirectKind::Write,
            target: RedirectTarget::Path(WordExpr::literal("out.txt", span)),
            span,
        }],
        env_overrides: vec![Assignment {
            name: "RUST_LOG".to_owned(),
            value: WordExpr::literal("info", span),
            span,
        }],
        span,
    }
}

#[test]
fn word_expr_distinguishes_literal_and_dynamic_parts() {
    let sp = Span::new(0, 5);
    let plain = WordExpr {
        parts: vec![
            WordPart::Literal("a".to_owned()),
            WordPart::SingleQuoted("b".to_owned()),
            WordPart::RawString("c".to_owned()),
        ],
        span: sp,
    };
    assert!(plain.is_literal());
    assert_eq!(plain.span(), sp);

    let with_glob = WordExpr {
        parts: vec![WordPart::GlobPattern("*.rs".to_owned())],
        span: sp,
    };
    assert!(!with_glob.is_literal());

    let with_var = WordExpr {
        parts: vec![WordPart::Var {
            name: "HOME".to_owned(),
            span: sp,
        }],
        span: sp,
    };
    assert!(!with_var.is_literal());
}

#[test]
fn expr_span_matches_every_variant() {
    let sp = Span::new(2, 9);
    let variants = vec![
        Expr::Int {
            value: 42,
            span: sp,
        },
        Expr::Float {
            value: 3.5,
            span: sp,
        },
        Expr::Bool {
            value: true,
            span: sp,
        },
        Expr::Str {
            value: "hi".to_owned(),
            span: sp,
        },
        Expr::Null { span: sp },
        Expr::Var {
            name: "x".to_owned(),
            span: sp,
        },
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: Box::new(Expr::Int { value: 1, span: sp }),
            span: sp,
        },
        Expr::Binary {
            op: BinaryOp::Add,
            left: Box::new(Expr::Int { value: 1, span: sp }),
            right: Box::new(Expr::Int { value: 2, span: sp }),
            span: sp,
        },
        Expr::List {
            items: vec![],
            span: sp,
        },
        Expr::Record {
            fields: vec![],
            span: sp,
        },
        Expr::Index {
            target: Box::new(Expr::Var {
                name: "a".to_owned(),
                span: sp,
            }),
            index: Box::new(Expr::Int { value: 0, span: sp }),
            span: sp,
        },
        Expr::Call {
            callee: Box::new(Expr::Var {
                name: "f".to_owned(),
                span: sp,
            }),
            args: vec![],
            span: sp,
        },
        Expr::CmdSubst {
            raw: "pwd".to_owned(),
            span: sp,
        },
    ];
    for expr in variants {
        assert_eq!(expr.span(), sp);
    }
}

#[test]
fn stmt_and_program_preserve_spans_and_structure() {
    let sp = Span::new(0, 20);
    let cmd = sample_command("echo", sp);
    let block = Block {
        stmts: vec![],
        span: sp,
    };
    let stmts = vec![
        Stmt::Command(cmd.clone()),
        Stmt::Pipeline(Pipeline {
            stages: vec![Stmt::Command(cmd.clone())],
            span: sp,
        }),
        Stmt::List(ListStmt {
            first: Box::new(Stmt::Command(cmd.clone())),
            rest: vec![(ListOp::And, Stmt::Break(sp))],
            span: sp,
        }),
        Stmt::If(IfStmt {
            condition: Expr::Bool {
                value: true,
                span: sp,
            },
            then_block: block.clone(),
            else_ifs: vec![],
            else_block: None,
            span: sp,
        }),
        Stmt::For(ForStmt {
            var: "x".to_owned(),
            iter: Expr::List {
                items: vec![],
                span: sp,
            },
            body: block.clone(),
            span: sp,
        }),
        Stmt::While(WhileStmt {
            condition: Expr::Bool {
                value: false,
                span: sp,
            },
            body: block.clone(),
            span: sp,
        }),
        Stmt::Match(MatchStmt {
            subject: Expr::Int { value: 1, span: sp },
            arms: vec![MatchArm {
                pattern: Pattern::Wildcard { span: sp },
                guard: None,
                body: block.clone(),
                span: sp,
            }],
            span: sp,
        }),
        Stmt::FnDef(FnDef {
            name: "greet".to_owned(),
            params: vec!["who".to_owned()],
            body: block.clone(),
            span: sp,
        }),
        Stmt::Let(LetStmt {
            name: "x".to_owned(),
            value: Expr::Int { value: 1, span: sp },
            span: sp,
        }),
        Stmt::Export(ExportStmt {
            name: "PATH".to_owned(),
            value: None,
            span: sp,
        }),
        Stmt::TryCatch(TryCatchStmt {
            try_block: block.clone(),
            catch_var: Some("e".to_owned()),
            catch_block: block,
            span: sp,
        }),
        Stmt::Return(None, sp),
        Stmt::Break(sp),
        Stmt::Continue(sp),
        Stmt::Background(Box::new(Stmt::Command(cmd)), sp),
        Stmt::Expr(Expr::Null { span: sp }),
    ];
    for stmt in &stmts {
        assert_eq!(stmt.span(), sp);
    }
    let program = Program { stmts, span: sp };
    assert_eq!(program.span(), sp);
    assert_eq!(program.stmts.len(), 16);
}

#[test]
fn pattern_span_covers_all_variants() {
    let sp = Span::new(4, 12);
    let patterns = vec![
        Pattern::Wildcard { span: sp },
        Pattern::Literal {
            value: Expr::Int { value: 0, span: sp },
            span: sp,
        },
        Pattern::Binding {
            name: "v".to_owned(),
            span: sp,
        },
        Pattern::List {
            items: vec![],
            span: sp,
        },
    ];
    for pat in patterns {
        assert_eq!(pat.span(), sp);
    }
}
