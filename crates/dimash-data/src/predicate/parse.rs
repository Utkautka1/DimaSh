//! Токенизатор и рекурсивный парсер предикатов фильтрации.
//!
//! Поддерживает приоритеты `or` < `and` < `not`, группировку скобками `(...)`,
//! сравнения `==`, `!=`, `<=`, `>=`, `<`, `>`, `contains`, `starts-with`,
//! `ends-with`, унарные проверки `exists`, `is-null`, `not-null` и литералы
//! `null`, `true`, `false`, целые, вещественные, строки в кавычках и голые слова.

use crate::error::{DataError, DataResult};
use crate::value::DataValue;

use super::{CompareOp, Predicate};

#[derive(Debug, Clone, PartialEq)]
enum Token {
    LParen,
    RParen,
    Op(CompareOp),
    And,
    Or,
    Not,
    Exists,
    IsNull,
    NotNull,
    Word(String),
    Quoted(String),
}

/// Разбирает текстовое выражение предиката в AST [`Predicate`].
///
/// Возвращает ошибку `DataError::invalid_predicate` для пустой строки,
/// незакрытых кавычек/скобок или лишних токенов в конце ввода.
pub fn parse_predicate(input: &str) -> DataResult<Predicate> {
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return Err(DataError::invalid_predicate("predicate cannot be empty"));
    }
    let mut parser = Parser { tokens, pos: 0 };
    let predicate = parser.parse_or()?;
    if let Some(extra) = parser.peek() {
        return Err(DataError::invalid_predicate(format!(
            "unexpected trailing token: {extra:?}"
        )));
    }
    Ok(predicate)
}

fn tokenize(input: &str) -> DataResult<Vec<Token>> {
    let mut chars = input.chars().peekable();
    let mut tokens = Vec::new();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        let token = read_next_token(&mut chars)?;
        tokens.push(token);
    }
    Ok(tokens)
}

fn read_next_token(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> DataResult<Token> {
    let ch = match chars.peek().copied() {
        Some(c) => c,
        None => return Err(DataError::invalid_predicate("unexpected end of input")),
    };
    match ch {
        '(' => consume_single(chars, Token::LParen),
        ')' => consume_single(chars, Token::RParen),
        '"' | '\'' => read_quoted(chars, ch).map(Token::Quoted),
        '=' | '!' | '<' | '>' => read_symbol_op(chars),
        _ => Ok(classify_word(read_word(chars))),
    }
}

fn consume_single(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    token: Token,
) -> DataResult<Token> {
    chars.next();
    Ok(token)
}

fn read_quoted(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    quote: char,
) -> DataResult<String> {
    chars.next();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let escaped = chars
                .next()
                .ok_or_else(|| DataError::invalid_predicate("unterminated escape sequence"))?;
            out.push(escaped);
        } else if ch == quote {
            return Ok(out);
        } else {
            out.push(ch);
        }
    }
    Err(DataError::invalid_predicate("unterminated string literal"))
}

fn read_symbol_op(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> DataResult<Token> {
    let first = chars.next().unwrap_or_default();
    let second = chars.peek().copied();
    let op = match (first, second) {
        ('=', Some('=')) => consume_eq(chars, CompareOp::Eq),
        ('!', Some('=')) => consume_eq(chars, CompareOp::Ne),
        ('<', Some('=')) => consume_eq(chars, CompareOp::Le),
        ('>', Some('=')) => consume_eq(chars, CompareOp::Ge),
        ('<', _) => CompareOp::Lt,
        ('>', _) => CompareOp::Gt,
        _ => {
            return Err(DataError::invalid_predicate(format!(
                "invalid operator starting with '{first}'"
            )));
        }
    };
    Ok(Token::Op(op))
}

fn consume_eq(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, op: CompareOp) -> CompareOp {
    chars.next();
    op
}

fn read_word(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut word = String::new();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() || matches!(ch, '(' | ')' | '=' | '!' | '<' | '>' | '"' | '\'') {
            break;
        }
        word.push(ch);
        chars.next();
    }
    word
}

fn classify_word(word: String) -> Token {
    match word.as_str() {
        "and" => Token::And,
        "or" => Token::Or,
        "not" => Token::Not,
        "exists" => Token::Exists,
        "is-null" => Token::IsNull,
        "not-null" => Token::NotNull,
        "contains" => Token::Op(CompareOp::Contains),
        "starts-with" => Token::Op(CompareOp::StartsWith),
        "ends-with" => Token::Op(CompareOp::EndsWith),
        _ => Token::Word(word),
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next_token(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        if token.is_some() {
            self.pos += 1;
        }
        token
    }

    fn parse_or(&mut self) -> DataResult<Predicate> {
        let mut left = self.parse_and()?;
        while matches!(self.peek(), Some(Token::Or)) {
            self.pos += 1;
            let right = self.parse_and()?;
            left = Predicate::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> DataResult<Predicate> {
        let mut left = self.parse_not()?;
        while matches!(self.peek(), Some(Token::And)) {
            self.pos += 1;
            let right = self.parse_not()?;
            left = Predicate::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_not(&mut self) -> DataResult<Predicate> {
        if matches!(self.peek(), Some(Token::Not)) {
            self.pos += 1;
            let inner = self.parse_not()?;
            return Ok(Predicate::Not(Box::new(inner)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> DataResult<Predicate> {
        match self.peek().cloned() {
            Some(Token::LParen) => self.parse_grouped(),
            Some(Token::Exists) => self.parse_unary(|field| Predicate::Exists { field }),
            Some(Token::IsNull) => self.parse_unary(|field| Predicate::IsNull { field }),
            Some(Token::NotNull) => self.parse_unary(|field| Predicate::NotNull { field }),
            Some(Token::Word(_) | Token::Quoted(_)) => self.parse_compare(),
            Some(other) => Err(DataError::invalid_predicate(format!(
                "unexpected token: {other:?}"
            ))),
            None => Err(DataError::invalid_predicate("unexpected end of predicate")),
        }
    }

    fn parse_grouped(&mut self) -> DataResult<Predicate> {
        self.pos += 1;
        let inner = self.parse_or()?;
        match self.next_token() {
            Some(Token::RParen) => Ok(inner),
            _ => Err(DataError::invalid_predicate("missing closing ')'")),
        }
    }

    fn parse_unary<F>(&mut self, build: F) -> DataResult<Predicate>
    where
        F: FnOnce(String) -> Predicate,
    {
        self.pos += 1;
        let field = self.expect_field()?;
        Ok(build(field))
    }

    fn parse_compare(&mut self) -> DataResult<Predicate> {
        let field = self.expect_field()?;
        let op = match self.next_token() {
            Some(Token::Op(op)) => op,
            other => {
                return Err(DataError::invalid_predicate(format!(
                    "expected comparison operator after '{field}', got {other:?}"
                )));
            }
        };
        let value = self.expect_literal()?;
        Ok(Predicate::Compare { field, op, value })
    }

    fn expect_field(&mut self) -> DataResult<String> {
        match self.next_token() {
            Some(Token::Word(s) | Token::Quoted(s)) if !s.is_empty() => Ok(s),
            other => Err(DataError::invalid_predicate(format!(
                "expected field name, got {other:?}"
            ))),
        }
    }

    fn expect_literal(&mut self) -> DataResult<DataValue> {
        match self.next_token() {
            Some(Token::Quoted(s)) => Ok(DataValue::String(s)),
            Some(Token::Word(w)) => Ok(parse_bare_literal(&w)),
            other => Err(DataError::invalid_predicate(format!(
                "expected literal value, got {other:?}"
            ))),
        }
    }
}

fn parse_bare_literal(word: &str) -> DataValue {
    match word {
        "null" => DataValue::Null,
        "true" => DataValue::Bool(true),
        "false" => DataValue::Bool(false),
        _ => parse_number_or_string(word),
    }
}

fn parse_number_or_string(word: &str) -> DataValue {
    if let Ok(int_val) = word.parse::<i64>() {
        return DataValue::Int(int_val);
    }
    if let Ok(float_val) = word.parse::<f64>() {
        if float_val.is_finite() {
            return DataValue::Float(float_val);
        }
    }
    DataValue::String(word.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_precedence_and_parentheses() {
        let ast = parse_predicate("a == 1 or b == 2 and not exists c").unwrap();
        let expected = Predicate::Or(
            Box::new(Predicate::Compare {
                field: "a".into(),
                op: CompareOp::Eq,
                value: DataValue::Int(1),
            }),
            Box::new(Predicate::And(
                Box::new(Predicate::Compare {
                    field: "b".into(),
                    op: CompareOp::Eq,
                    value: DataValue::Int(2),
                }),
                Box::new(Predicate::Not(Box::new(Predicate::Exists {
                    field: "c".into(),
                }))),
            )),
        );
        assert_eq!(ast, expected);
    }

    #[test]
    fn parses_literals_and_escaped_quotes() {
        let ast =
            parse_predicate(r#"name == "a\"b\\c" and tag == 'hi\'!' and active == true"#).unwrap();
        assert!(matches!(ast, Predicate::And(_, _)));

        let float_ast = parse_predicate("score >= 3.5").unwrap();
        assert_eq!(
            float_ast,
            Predicate::Compare {
                field: "score".into(),
                op: CompareOp::Ge,
                value: DataValue::Float(3.5),
            }
        );

        let quoted_num = parse_predicate(r#"code == "42""#).unwrap();
        assert_eq!(
            quoted_num,
            Predicate::Compare {
                field: "code".into(),
                op: CompareOp::Eq,
                value: DataValue::String("42".into()),
            }
        );
    }

    #[test]
    fn rejects_empty_and_trailing_tokens() {
        assert!(parse_predicate("").is_err());
        assert!(parse_predicate("   ").is_err());
        assert!(parse_predicate("a == 1 extra").is_err());
        assert!(parse_predicate("(a == 1").is_err());
        assert!(parse_predicate("a = 1").is_err());
    }

    #[test]
    fn parses_unary_and_string_ops() {
        assert_eq!(
            parse_predicate("is-null meta.x").unwrap(),
            Predicate::IsNull {
                field: "meta.x".into()
            }
        );
        assert_eq!(
            parse_predicate("not-null id").unwrap(),
            Predicate::NotNull { field: "id".into() }
        );
        assert_eq!(
            parse_predicate("name starts-with pre").unwrap(),
            Predicate::Compare {
                field: "name".into(),
                op: CompareOp::StartsWith,
                value: DataValue::String("pre".into()),
            }
        );
    }
}
