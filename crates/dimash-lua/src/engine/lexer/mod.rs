//! Лексер исходного текста Lua с точным отслеживанием `line:col`.
//!
//! Разбивает входной UTF-8 текст на поток [`Token`] для последующего
//! синтаксического анализа в `engine::ast`. Поддерживаются строковые
//! литералы с escape-последовательностями, длинные строки `[[...]]` /
//! `[=[...]=]`, однострочные и длинные комментарии, целые, вещественные,
//! экспоненциальные и шестнадцатеричные числа.

mod scan;
mod string;
mod token;

pub use scan::tokenize;
pub use token::{Token, TokenKind};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::LuaErrorCode;

    fn kinds(input: &str) -> Vec<TokenKind> {
        tokenize("test.lua", input)
            .map(|toks| toks.into_iter().map(|t| t.kind).collect())
            .unwrap_or_default()
    }

    #[test]
    fn tokenizes_keywords_and_operators() {
        let src = "local x = 1 + 2 // 3 .. 'a' ~= nil ...";
        assert_eq!(
            kinds(src),
            vec![
                TokenKind::Local,
                TokenKind::Ident("x".into()),
                TokenKind::Eq,
                TokenKind::Int(1),
                TokenKind::Plus,
                TokenKind::Int(2),
                TokenKind::SlashSlash,
                TokenKind::Int(3),
                TokenKind::DotDot,
                TokenKind::Str("a".into()),
                TokenKind::TildeEq,
                TokenKind::Nil,
                TokenKind::DotDotDot,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn tokenizes_numbers_and_hex() {
        assert_eq!(
            kinds("42 3.14 1e5 1.5e-2 0xFF 0x10"),
            vec![
                TokenKind::Int(42),
                TokenKind::Float(314.0 / 100.0),
                TokenKind::Float(1e5),
                TokenKind::Float(1.5e-2),
                TokenKind::Int(255),
                TokenKind::Int(16),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn tokenizes_escaped_and_long_strings() {
        let src = "\"a\\nb\\t\\x41\\065\" 'it\\'s' [[\nhello]] [=[a]=b]=]";
        assert_eq!(
            kinds(src),
            vec![
                TokenKind::Str("a\nb\tAA".into()),
                TokenKind::Str("it's".into()),
                TokenKind::Str("hello".into()),
                TokenKind::Str("a]=b".into()),
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn skips_short_and_long_comments_and_tracks_pos() {
        let src = "-- comment\nlocal x = --[[block\ncomment]] 7\n";
        let toks = tokenize("init.lua", src);
        assert!(toks.is_ok());
        if let Ok(toks) = toks {
            assert_eq!(toks[0].kind, TokenKind::Local);
            assert_eq!(toks[0].pos.line, 2);
            assert_eq!(toks[0].pos.col, 1);
            assert_eq!(toks[3].kind, TokenKind::Int(7));
            assert_eq!(toks[3].pos.line, 3);
        }
    }

    #[test]
    fn reports_unterminated_string_error() {
        let err = tokenize("bad.lua", "local s = \"oops");
        assert!(err.is_err());
        if let Err(err) = err {
            assert_eq!(err.code, LuaErrorCode::LexError);
            assert_eq!(err.pos.line, 1);
        }
    }

    #[test]
    fn tracks_utf8_columns() {
        let toks = tokenize("u.lua", "local a = 'привет' + 1");
        assert!(toks.is_ok());
        if let Ok(toks) = toks {
            assert_eq!(toks[4].kind, TokenKind::Plus);
            assert_eq!(toks[4].pos.col, 20);
        }
    }
}
