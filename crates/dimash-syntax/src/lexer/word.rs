//! Разбор слов, ключевых слов, переменных, комментариев и glob-паттернов.
//!
//! Вынесен из основного цикла лексера, чтобы логика границ слов и распознавания
//! явных glob-паттернов (`*`, `?`, `[` вне кавычек) читалась изолированно.

use crate::lexer::LexerError;
use crate::lexer::cursor::Cursor;
use crate::span::Span;
use crate::token::{Token, TokenKind};

/// Проверяет, может ли символ начинать имя переменной.
pub(crate) const fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

/// Проверяет, может ли символ продолжать имя переменной.
pub(crate) const fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// Проверяет, завершает ли символ некавыченное слово.
pub(crate) const fn is_word_stop(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\t'
            | '\r'
            | '\n'
            | '\''
            | '"'
            | '$'
            | '#'
            | '('
            | ')'
            | ']'
            | '{'
            | '}'
            | '|'
            | ';'
            | '&'
            | '>'
            | '<'
            | '='
            | ','
            | ':'
            | '+'
            | '-'
            | '/'
            | '%'
    )
}

/// Разбирает комментарий `# ...` до перевода строки (не включая его) или конца ввода.
pub(crate) fn scan_comment(cursor: &mut Cursor<'_>, start: usize) -> Token {
    cursor.bump();
    let text = cursor.eat_while(|ch| ch != '\n' && ch != '\r').to_owned();
    Token::new(TokenKind::Comment(text), Span::new(start, cursor.pos()))
}

/// Разбирает `$name`, `${name}`, `$(` или одиночный `$`.
pub(crate) fn scan_dollar(cursor: &mut Cursor<'_>, start: usize) -> Result<Token, LexerError> {
    match cursor.peek_next() {
        Some('(') => {
            cursor.bump();
            cursor.bump();
            Ok(Token::new(
                TokenKind::DollarLParen,
                Span::new(start, cursor.pos()),
            ))
        }
        Some('{') => scan_braced_var(cursor, start),
        Some(ch) if is_ident_start(ch) || ch.is_ascii_digit() => {
            cursor.bump();
            let name = cursor.eat_while(is_ident_continue).to_owned();
            Ok(Token::new(
                TokenKind::Var(name),
                Span::new(start, cursor.pos()),
            ))
        }
        _ => {
            cursor.bump();
            Ok(Token::new(
                TokenKind::Dollar,
                Span::new(start, cursor.pos()),
            ))
        }
    }
}

/// Разбирает переменную в фигурных скобках `${name}` вне кавычек.
fn scan_braced_var(cursor: &mut Cursor<'_>, start: usize) -> Result<Token, LexerError> {
    cursor.bump();
    cursor.bump();
    let name = cursor.eat_while(is_ident_continue).to_owned();
    if name.is_empty() || cursor.peek() != Some('}') {
        return Err(LexerError::new(
            "некорректная или незакрытая подстановка ${...}",
            Span::new(start, cursor.pos()),
        ));
    }
    cursor.bump();
    Ok(Token::new(
        TokenKind::Var(name),
        Span::new(start, cursor.pos()),
    ))
}

/// Разбирает некавыченное слово, ключевое слово или явный glob-паттерн.
pub(crate) fn scan_word_or_glob(cursor: &mut Cursor<'_>, start: usize) -> Token {
    let mut has_glob = false;
    while let Some(ch) = cursor.peek() {
        if ch == '!' && cursor.peek_next() == Some('=') {
            break;
        }
        if ch == '[' {
            has_glob = true;
            consume_glob_class(cursor);
            continue;
        }
        if is_word_stop(ch) {
            break;
        }
        if matches!(ch, '*' | '?') {
            has_glob = true;
        }
        cursor.bump();
    }
    let text = cursor.slice_from(start).to_owned();
    let span = Span::new(start, cursor.pos());
    classify_word(text, has_glob, span)
}

/// Потребляет символьный класс `[...]` внутри glob-паттерна.
fn consume_glob_class(cursor: &mut Cursor<'_>) {
    cursor.bump();
    while let Some(ch) = cursor.bump() {
        if ch == ']' {
            break;
        }
    }
}

/// Определяет вид токена для прочитанного слова: glob, ключевое слово или обычное слово.
fn classify_word(text: String, has_glob: bool, span: Span) -> Token {
    if has_glob {
        return Token::new(TokenKind::Glob(text), span);
    }
    if let Some(kw) = TokenKind::keyword_from_str(&text) {
        return Token::new(kw, span);
    }
    Token::new(TokenKind::Word(text), span)
}

/// Проверяет, начинается ли на текущей позиции glob-паттерн с `*`, `?` или `[...]`.
pub(crate) fn starts_with_glob(cursor: &Cursor<'_>) -> bool {
    match cursor.peek() {
        Some('*') => cursor.peek_next().is_some_and(|ch| !is_word_stop(ch)),
        Some('?') => true,
        Some('[') => has_closing_glob_bracket(cursor),
        _ => false,
    }
}

/// Проверяет, есть ли закрывающая `]` для символьного класса glob-паттерна в текущем слове.
fn has_closing_glob_bracket(cursor: &Cursor<'_>) -> bool {
    let rest = cursor.slice_from(cursor.pos());
    let Some(after_open) = rest.strip_prefix('[') else {
        return false;
    };
    let mut found_body = false;
    for ch in after_open.chars() {
        if ch == ']' {
            return found_body;
        }
        if matches!(ch, ' ' | '\t' | '\r' | '\n' | ',') {
            return false;
        }
        found_body = true;
    }
    false
}
