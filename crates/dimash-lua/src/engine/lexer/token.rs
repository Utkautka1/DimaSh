//! Определение типов токенов Lua и таблицы ключевых слов.
//!
//! Отделение словаря лексем от сканера упрощает повторное использование
//! в парсере и держит каждый модуль компактным.

use crate::error::SourcePos;

/// Разновидность токена Lua.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    /// Идентификатор пользователя (не ключевое слово).
    Ident(String),
    /// Целочисленный литерал.
    Int(i64),
    /// Вещественный литерал.
    Float(f64),
    /// Строковый литерал (уже декодированный из escape/длинной формы).
    Str(String),
    /// Ключевое слово `and`.
    And,
    /// Ключевое слово `break`.
    Break,
    /// Ключевое слово `do`.
    Do,
    /// Ключевое слово `else`.
    Else,
    /// Ключевое слово `elseif`.
    ElseIf,
    /// Ключевое слово `end`.
    End,
    /// Ключевое слово `false`.
    False,
    /// Ключевое слово `for`.
    For,
    /// Ключевое слово `function`.
    Function,
    /// Ключевое слово `if`.
    If,
    /// Ключевое слово `in`.
    In,
    /// Ключевое слово `local`.
    Local,
    /// Ключевое слово `nil`.
    Nil,
    /// Ключевое слово `not`.
    Not,
    /// Ключевое слово `or`.
    Or,
    /// Ключевое слово `repeat`.
    Repeat,
    /// Ключевое слово `return`.
    Return,
    /// Ключевое слово `then`.
    Then,
    /// Ключевое слово `true`.
    True,
    /// Ключевое слово `until`.
    Until,
    /// Ключевое слово `while`.
    While,
    /// Оператор `+`.
    Plus,
    /// Оператор `-`.
    Minus,
    /// Оператор `*`.
    Star,
    /// Оператор `/`.
    Slash,
    /// Оператор целочисленного деления `//`.
    SlashSlash,
    /// Оператор `%`.
    Percent,
    /// Оператор возведения в степень `^`.
    Caret,
    /// Оператор длины `#`.
    Hash,
    /// Оператор сравнения `==`.
    EqEq,
    /// Оператор неравенства `~=`.
    TildeEq,
    /// Оператор `<`.
    Lt,
    /// Оператор `<=`.
    Le,
    /// Оператор `>`.
    Gt,
    /// Оператор `>=`.
    Ge,
    /// Оператор присваивания `=`.
    Eq,
    /// Открывающая круглая скобка `(`.
    LParen,
    /// Закрывающая круглая скобка `)`.
    RParen,
    /// Открывающая фигурная скобка `{`.
    LBrace,
    /// Закрывающая фигурная скобка `}`.
    RBrace,
    /// Открывающая квадратная скобка `[`.
    LBracket,
    /// Закрывающая квадратная скобка `]`.
    RBracket,
    /// Точка с запятой `;`.
    Semi,
    /// Двоеточие `:`.
    Colon,
    /// Запятая `,`.
    Comma,
    /// Точка `.`.
    Dot,
    /// Оператор конкатенации `..`.
    DotDot,
    /// Вариативное многоточие `...`.
    DotDotDot,
    /// Конец входного потока.
    Eof,
}

/// Токен Lua с позицией первого символа в исходном тексте.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// Тип и полезная нагрузка токена.
    pub kind: TokenKind,
    /// Позиция начала токена (`1`-indexed `line:col`).
    pub pos: SourcePos,
}

impl Token {
    /// Создаёт новый токен с указанной позицией.
    pub const fn new(kind: TokenKind, pos: SourcePos) -> Self {
        Self { kind, pos }
    }
}

/// Сопоставляет идентификатор с ключевым словом Lua.
///
/// Возвращает `None`, если строка является обычным идентификатором.
pub(crate) fn keyword_kind(ident: &str) -> Option<TokenKind> {
    let kind = match ident {
        "and" => TokenKind::And,
        "break" => TokenKind::Break,
        "do" => TokenKind::Do,
        "else" => TokenKind::Else,
        "elseif" => TokenKind::ElseIf,
        "end" => TokenKind::End,
        "false" => TokenKind::False,
        "for" => TokenKind::For,
        "function" => TokenKind::Function,
        "if" => TokenKind::If,
        "in" => TokenKind::In,
        "local" => TokenKind::Local,
        "nil" => TokenKind::Nil,
        "not" => TokenKind::Not,
        "or" => TokenKind::Or,
        "repeat" => TokenKind::Repeat,
        "return" => TokenKind::Return,
        "then" => TokenKind::Then,
        "true" => TokenKind::True,
        "until" => TokenKind::Until,
        "while" => TokenKind::While,
        _ => return None,
    };
    Some(kind)
}
