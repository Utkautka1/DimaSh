//! Интеграционные тесты полного конвейера `dimash-syntax`.
//!
//! Проверяют связку лексера, парсера, AST и форматирования диагностики
//! на позитивных сценариях, всех управляющих конструкциях, вложенных
//! подстановках, восстановлении после ошибок и пользовательских подсказках.

use dimash_syntax::diagnostics::DefaultHintProvider;
use dimash_syntax::{
    DiagnosticCode, HintProvider, ListOp, MAX_PARSE_DEPTH, ParseStatus, RedirectKind, SourceFile,
    SourceId, Stmt, WordPart, format_diagnostic, parse_source,
};

struct CustomHints;

impl HintProvider for CustomHints {
    fn hint_for(&self, code: DiagnosticCode) -> Option<String> {
        if code == DiagnosticCode::EmptyPipeline {
            Some("укажите команду слева и справа от '|'".to_owned())
        } else {
            None
        }
    }
}

#[test]
fn parses_commands_pipes_redirects_lists_and_env_overrides() {
    let input = "FOO=bar ls -la | grep foo > out.txt 2>&1 && echo ok || echo fail";
    let res = parse_source(input);
    assert_eq!(res.status, ParseStatus::Ok);
    assert!(res.diagnostics.is_empty());
    assert!(matches!(
        res.program.stmts.first(),
        Some(Stmt::List(list))
            if list.rest.len() == 2
                && list.rest[0].0 == ListOp::And
                && list.rest[1].0 == ListOp::Or
                && matches!(
                    list.first.as_ref(),
                    Stmt::Pipeline(pipe)
                        if pipe.stages.len() == 2
                            && matches!(
                                &pipe.stages[0],
                                Stmt::Command(c)
                                    if c.env_overrides.len() == 1
                                        && c.env_overrides[0].name == "FOO"
                                        && c.env_overrides[0].value.parts
                                            == vec![WordPart::Literal("bar".to_owned())]
                            )
                            && matches!(
                                &pipe.stages[1],
                                Stmt::Command(c)
                                    if c.redirects.len() == 2
                                        && c.redirects[0].kind == RedirectKind::Write
                                        && c.redirects[1].kind == RedirectKind::ErrToOut
                            )
                )
    ));
}

#[test]
fn prevents_implicit_word_splitting_for_quoted_args() {
    let res = parse_source(r#"echo "a b""#);
    assert_eq!(res.status, ParseStatus::Ok);
    assert!(matches!(
        res.program.stmts.first(),
        Some(Stmt::Command(cmd))
            if cmd.args.len() == 1
                && cmd.args[0].parts == vec![WordPart::Literal("a b".to_owned())]
    ));
}

#[test]
fn parses_all_control_flow_constructs() {
    let script = r#"
let x = 10
export PATH = /usr/bin
fn greet(name) {
    return name
}
if x > 5 {
    echo big
} else if x == 5 {
    echo mid
} else {
    echo small
}
for item in [1, 2, 3] {
    continue
}
while x > 0 {
    break
}
match x {
    0 => { echo zero }
    n if n > 0 => { echo pos }
    _ => { echo other }
}
try {
    echo risky
} catch err {
    echo failed
}
"#;
    let res = parse_source(script);
    assert_eq!(
        res.status,
        ParseStatus::Ok,
        "diagnostics: {:?}",
        res.diagnostics
    );
    assert!(res.diagnostics.is_empty());
    assert!(matches!(res.program.stmts.first(), Some(Stmt::Let(_))));
    assert!(matches!(res.program.stmts.get(1), Some(Stmt::Export(_))));
    assert!(matches!(res.program.stmts.get(2), Some(Stmt::FnDef(_))));
    assert!(matches!(res.program.stmts.get(3), Some(Stmt::If(_))));
    assert!(matches!(res.program.stmts.get(4), Some(Stmt::For(_))));
    assert!(matches!(res.program.stmts.get(5), Some(Stmt::While(_))));
    assert!(matches!(res.program.stmts.get(6), Some(Stmt::Match(_))));
    assert!(matches!(res.program.stmts.get(7), Some(Stmt::TryCatch(_))));
}

#[test]
fn parses_nested_command_subst_and_double_quoted_var() {
    let res = parse_source(r#"echo $(echo $(pwd)) "hello $user""#);
    assert_eq!(res.status, ParseStatus::Ok);
    assert!(matches!(
        res.program.stmts.first(),
        Some(Stmt::Command(cmd))
            if cmd.args.len() == 2
                && matches!(
                    cmd.args[0].parts.first(),
                    Some(WordPart::CmdSubst { raw, .. }) if raw.contains("$(pwd)")
                )
                && cmd.args[1].parts.len() == 2
                && cmd.args[1].parts[0] == WordPart::Literal("hello ".to_owned())
                && matches!(
                    &cmd.args[1].parts[1],
                    WordPart::Var { name, .. } if name == "user"
                )
    ));
}

#[test]
fn reports_negative_syntax_and_lexer_errors() {
    let unclosed = parse_source(r#"echo "hi"#);
    assert_eq!(unclosed.status, ParseStatus::Incomplete);
    assert!(
        unclosed
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnterminatedString)
    );

    let empty_pipe = parse_source("| ls");
    assert_eq!(empty_pipe.status, ParseStatus::Error);
    assert!(
        empty_pipe
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::EmptyPipeline)
    );

    let bad_redir = parse_source("cat <");
    assert_eq!(bad_redir.status, ParseStatus::Error);
    assert!(
        bad_redir
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::InvalidRedirect)
    );

    let stray_brace = parse_source("}");
    assert_eq!(stray_brace.status, ParseStatus::Error);
    assert!(
        stray_brace
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnexpectedToken)
    );

    let deep = format!(
        "let a = {}1{}",
        "(".repeat(MAX_PARSE_DEPTH + 5),
        ")".repeat(MAX_PARSE_DEPTH + 5)
    );
    let deep_res = parse_source(&deep);
    assert_eq!(deep_res.status, ParseStatus::Error);
    assert!(
        deep_res
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::MaxDepthExceeded)
    );
}

#[test]
fn detects_incomplete_multiline_input() {
    let open_block = parse_source("if true {");
    assert_eq!(open_block.status, ParseStatus::Incomplete);
    assert!(
        open_block
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnexpectedEof)
    );

    let open_quote = parse_source(r#"echo "hi"#);
    assert_eq!(open_quote.status, ParseStatus::Incomplete);
    assert!(
        open_quote
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnterminatedString)
    );
}

#[test]
fn recovers_and_collects_multiple_errors() {
    let input = "| ls\necho hi >\n}";
    let res = parse_source(input);
    assert_eq!(res.status, ParseStatus::Error);
    assert!(res.diagnostics.len() >= 3);
    assert_eq!(res.diagnostics[0].code, DiagnosticCode::EmptyPipeline);
    assert_eq!(res.diagnostics[1].code, DiagnosticCode::InvalidRedirect);
    assert_eq!(res.diagnostics[2].code, DiagnosticCode::UnexpectedToken);
}

#[test]
fn formats_diagnostic_with_default_and_custom_hints() {
    let src = SourceFile::new(SourceId(0), "test.dsh", "| ls");
    let res = parse_source(src.text());
    let diag = &res.diagnostics[0];

    let default_out = format_diagnostic(&src, diag, Some(&DefaultHintProvider));
    assert!(default_out.contains("error[E0104]"));
    assert!(default_out.contains("test.dsh:1:1"));
    assert!(default_out.contains("hint: provide a command on both sides of '|'"));

    let custom_out = format_diagnostic(&src, diag, Some(&CustomHints));
    assert!(custom_out.contains("hint: укажите команду слева и справа от '|'"));
}
