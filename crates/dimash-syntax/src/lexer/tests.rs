//! Модульные тесты лексера `dimash-syntax`.

use super::{tokenize, tokenize_lossy};
use crate::span::Span;
use crate::token::{DoubleQuotePart, TokenKind};

fn kinds(input: &str) -> Vec<TokenKind> {
    tokenize(input)
        .unwrap_or_default()
        .into_iter()
        .map(|t| t.kind)
        .collect()
}

#[test]
fn lexes_multi_char_operators() {
    let input = "&& || >> 2> 2>&1 &> == != <= >= =>";
    assert_eq!(
        kinds(input),
        vec![
            TokenKind::AndAnd,
            TokenKind::OrOr,
            TokenKind::GtGt,
            TokenKind::TwoGt,
            TokenKind::TwoGtAmpOne,
            TokenKind::AmpGt,
            TokenKind::EqEq,
            TokenKind::BangEq,
            TokenKind::LtEq,
            TokenKind::GtEq,
            TokenKind::FatArrow,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_single_operators_and_brackets() {
    let input = "| ; & > < = , : + - * / % ( ) [ ] { } $ $(";
    assert_eq!(
        kinds(input),
        vec![
            TokenKind::Pipe,
            TokenKind::Semicolon,
            TokenKind::Amp,
            TokenKind::Gt,
            TokenKind::Lt,
            TokenKind::Eq,
            TokenKind::Comma,
            TokenKind::Colon,
            TokenKind::Plus,
            TokenKind::Minus,
            TokenKind::Star,
            TokenKind::Slash,
            TokenKind::Percent,
            TokenKind::LParen,
            TokenKind::RParen,
            TokenKind::LBracket,
            TokenKind::RBracket,
            TokenKind::LBrace,
            TokenKind::RBrace,
            TokenKind::Dollar,
            TokenKind::DollarLParen,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_keywords_and_words() {
    let input = "if else for in while match fn let export try catch or and not return break continue true false echo";
    assert_eq!(
        kinds(input),
        vec![
            TokenKind::If,
            TokenKind::Else,
            TokenKind::For,
            TokenKind::In,
            TokenKind::While,
            TokenKind::Match,
            TokenKind::Fn,
            TokenKind::Let,
            TokenKind::Export,
            TokenKind::Try,
            TokenKind::Catch,
            TokenKind::Or,
            TokenKind::And,
            TokenKind::Not,
            TokenKind::Return,
            TokenKind::Break,
            TokenKind::Continue,
            TokenKind::True,
            TokenKind::False,
            TokenKind::Word("echo".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_single_and_raw_strings() {
    let input = r##"'hello $x' r'a\nb' r#"line "1""#"##;
    assert_eq!(
        kinds(input),
        vec![
            TokenKind::SingleQuoted("hello $x".into()),
            TokenKind::RawString(r"a\nb".into()),
            TokenKind::RawString(r#"line "1""#.into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_double_quoted_with_escapes_and_interpolation() {
    let input = r##""hi \"world\" \\ \n \t \$ $user ${home} $(echo ")")""##;
    let tokens = tokenize(input).unwrap_or_default();
    assert_eq!(tokens.len(), 2);
    assert!(matches!(
        &tokens[0].kind,
        TokenKind::DoubleQuoted(parts)
            if parts[0] == DoubleQuotePart::Text("hi \"world\" \\ \n \t $ ".into())
                && matches!(parts[1], DoubleQuotePart::Var { ref name, .. } if name == "user")
                && parts[2] == DoubleQuotePart::Text(" ".into())
                && matches!(parts[3], DoubleQuotePart::Var { ref name, .. } if name == "home")
                && parts[4] == DoubleQuotePart::Text(" ".into())
                && matches!(parts[5], DoubleQuotePart::CmdSubst { ref raw, .. } if raw == r#"echo ")""#)
    ));
}

#[test]
fn lexes_vars_comments_and_newlines() {
    let input = "$foo ${bar_1} # привет\r\nnext\n";
    assert_eq!(
        kinds(input),
        vec![
            TokenKind::Var("foo".into()),
            TokenKind::Var("bar_1".into()),
            TokenKind::Comment(" привет".into()),
            TokenKind::Newline,
            TokenKind::Word("next".into()),
            TokenKind::Newline,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_globs_without_breaking_operators() {
    let input = "ls *.rs file?.txt a[0-9]b [1, 2] 2 * 3";
    assert_eq!(
        kinds(input),
        vec![
            TokenKind::Word("ls".into()),
            TokenKind::Glob("*.rs".into()),
            TokenKind::Glob("file?.txt".into()),
            TokenKind::Glob("a[0-9]b".into()),
            TokenKind::LBracket,
            TokenKind::Word("1".into()),
            TokenKind::Comma,
            TokenKind::Word("2".into()),
            TokenKind::RBracket,
            TokenKind::Word("2".into()),
            TokenKind::Star,
            TokenKind::Word("3".into()),
            TokenKind::Eof,
        ]
    );
}

#[test]
fn strict_reports_unclosed_quotes_and_spans() {
    let input = "echo 'unclosed";
    let errs = tokenize(input).err().unwrap_or_default();
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].span, Span::new(5, input.len()));
}

#[test]
fn lossy_emits_error_and_reaches_eof() {
    let input = "echo \"unclosed\n";
    let tokens = tokenize_lossy(input);
    assert_eq!(tokens[0].kind, TokenKind::Word("echo".into()));
    assert!(matches!(tokens[1].kind, TokenKind::Error(_)));
    assert_eq!(tokens.last().map(|t| &t.kind), Some(&TokenKind::Eof));
}

#[test]
fn utf8_spans_match_source_slices() {
    let input = "echo привет 🚀";
    let tokens = tokenize(input).unwrap_or_default();
    assert_eq!(&input[tokens[0].span.start..tokens[0].span.end], "echo");
    assert_eq!(&input[tokens[1].span.start..tokens[1].span.end], "привет");
    assert_eq!(&input[tokens[2].span.start..tokens[2].span.end], "🚀");
}
