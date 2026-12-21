//! Модель токенов командного языка `dimash`.
//!
//! Токены намеренно сохраняют исходную форму кавычек и подстановок, чтобы
//! парсер и `dimash-line` (подсветка в реальном времени) не теряли разницу
//! между буквальной строкой `'a b'`, интерполируемой строкой `"a $b"`,
//! raw-строкой `r'...'` и обычным словом.

use crate::span::Span;

/// Один лексический токен вместе с его байтовым диапазоном в исходнике.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Семантический вид токена.
    pub kind: TokenKind,
    /// Диапазон токена в исходном тексте.
    pub span: Span,
}

impl Token {
    /// Создаёт токен с заданным видом и позицией.
    pub const fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }

    /// Проверяет, является ли токен концом файла.
    pub const fn is_eof(&self) -> bool {
        matches!(self.kind, TokenKind::Eof)
    }
}

/// Сегмент внутри двойных кавычек `"..."`, сохраняющий структуру интерполяции.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoubleQuotePart {
    /// Буквальный фрагмент текста после обработки escape-последовательностей.
    Text(String),
    /// Подстановка переменной `$name` или `${name}`.
    Var {
        /// Имя переменной без ведущего `$`.
        name: String,
        /// Позиция подстановки в исходнике.
        span: Span,
    },
    /// Подстановка вывода команды `$(...)` с исходным текстом внутри скобок.
    CmdSubst {
        /// Исходный фрагмент команды внутри `$(...)`.
        raw: String,
        /// Позиция всей подстановки в исходнике.
        span: Span,
    },
}

/// Вид токена, производимого лексером `dimash-syntax`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // --- Слова и строки ---
    /// Некавыченное слово (идентификатор, команда, аргумент, путь или число).
    Word(String),
    /// Явный glob-паттерн (содержит `*`, `?` или `[` вне кавычек).
    Glob(String),
    /// Буквальная строка в одинарных кавычках `'...'`.
    SingleQuoted(String),
    /// Интерполируемая строка в двойных кавычках `"..."`.
    DoubleQuoted(Vec<DoubleQuotePart>),
    /// Raw-строка `r'...'` или `r#"..."#` без обработки escape и подстановок.
    RawString(String),

    // --- Подстановки и группировка ---
    /// Переменная `$name` или `${name}` вне двойных кавычек.
    Var(String),
    /// Начало подстановки команды `$(`.
    DollarLParen,
    /// Знак `$`, не образующий валидной подстановки.
    Dollar,
    /// Левая круглая скобка `(`.
    LParen,
    /// Правая круглая скобка `)`.
    RParen,
    /// Левая квадратная скобка `[`.
    LBracket,
    /// Правая квадратная скобка `]`.
    RBracket,
    /// Левая фигурная скобка `{`.
    LBrace,
    /// Правая фигурная скобка `}`.
    RBrace,

    // --- Композиция команд и редиректы ---
    /// Пайп `|`.
    Pipe,
    /// Разделитель операторов `;`.
    Semicolon,
    /// Логическое «И» для команд `&&`.
    AndAnd,
    /// Логическое «ИЛИ» для команд `||`.
    OrOr,
    /// Фоновый запуск `&`.
    Amp,
    /// Перенаправление вывода `>`.
    Gt,
    /// Дозапись вывода `>>`.
    GtGt,
    /// Перенаправление ввода `<`.
    Lt,
    /// Перенаправление stderr `2>`.
    TwoGt,
    /// Объединение stderr в stdout `2>&1`.
    TwoGtAmpOne,
    /// Перенаправление stdout и stderr `&>`.
    AmpGt,

    // --- Знаки пунктуации и операторы выражений ---
    /// Присваивание `=`.
    Eq,
    /// Стрелка ветки `=>`.
    FatArrow,
    /// Запятая `,`.
    Comma,
    /// Двоеточие `:`.
    Colon,
    /// Сложение `+`.
    Plus,
    /// Вычитание `-`.
    Minus,
    /// Умножение `*`.
    Star,
    /// Деление `/`.
    Slash,
    /// Остаток `%`.
    Percent,
    /// Равенство `==`.
    EqEq,
    /// Неравенство `!=`.
    BangEq,
    /// Меньше или равно `<=`.
    LtEq,
    /// Больше или равно `>=`.
    GtEq,

    // --- Ключевые слова ---
    /// Ключевое слово `if`.
    If,
    /// Ключевое слово `else`.
    Else,
    /// Ключевое слово `for`.
    For,
    /// Ключевое слово `in`.
    In,
    /// Ключевое слово `while`.
    While,
    /// Ключевое слово `match`.
    Match,
    /// Ключевое слово `fn`.
    Fn,
    /// Ключевое слово `let`.
    Let,
    /// Ключевое слово `export`.
    Export,
    /// Ключевое слово `try`.
    Try,
    /// Ключевое слово `catch`.
    Catch,
    /// Ключевое слово `or`.
    Or,
    /// Ключевое слово `and`.
    And,
    /// Ключевое слово `not`.
    Not,
    /// Ключевое слово `return`.
    Return,
    /// Ключевое слово `break`.
    Break,
    /// Ключевое слово `continue`.
    Continue,
    /// Булев литерал `true`.
    True,
    /// Булев литерал `false`.
    False,

    // --- Служебные ---
    /// Перевод строки `\n` (значим как разделитель команд).
    Newline,
    /// Комментарий `# ...` (сохраняется для подсветки и форматирования).
    Comment(String),
    /// Конец входного текста.
    Eof,
    /// Лексическая ошибка (используется в lossy-режиме для подсветки).
    Error(String),
}

impl TokenKind {
    /// Преобразует слово в ключевое слово, если оно входит в зарезервированный список.
    pub fn keyword_from_str(word: &str) -> Option<Self> {
        let kind = match word {
            "if" => Self::If,
            "else" => Self::Else,
            "for" => Self::For,
            "in" => Self::In,
            "while" => Self::While,
            "match" => Self::Match,
            "fn" => Self::Fn,
            "let" => Self::Let,
            "export" => Self::Export,
            "try" => Self::Try,
            "catch" => Self::Catch,
            "or" => Self::Or,
            "and" => Self::And,
            "not" => Self::Not,
            "return" => Self::Return,
            "break" => Self::Break,
            "continue" => Self::Continue,
            "true" => Self::True,
            "false" => Self::False,
            _ => return None,
        };
        Some(kind)
    }

    /// Проверяет, завершает ли токен простую команду (разделитель или конец блока).
    pub const fn is_command_terminator(&self) -> bool {
        matches!(
            self,
            Self::Newline
                | Self::Semicolon
                | Self::Pipe
                | Self::AndAnd
                | Self::OrOr
                | Self::Amp
                | Self::RBrace
                | Self::RParen
                | Self::Eof
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_lookup_matches_reserved_words() {
        assert_eq!(TokenKind::keyword_from_str("if"), Some(TokenKind::If));
        assert_eq!(
            TokenKind::keyword_from_str("export"),
            Some(TokenKind::Export)
        );
        assert_eq!(TokenKind::keyword_from_str("false"), Some(TokenKind::False));
        assert_eq!(TokenKind::keyword_from_str("echo"), None);
    }

    #[test]
    fn command_terminator_flags_expected_tokens() {
        assert!(TokenKind::Pipe.is_command_terminator());
        assert!(TokenKind::Newline.is_command_terminator());
        assert!(TokenKind::Eof.is_command_terminator());
        assert!(!TokenKind::Word("ls".into()).is_command_terminator());
    }
}
