//! Составные слова, подстановки и перенаправления потоков ввода-вывода.
//!
//! Хранение частей слова отдельными вариантами [`WordPart`] не даёт
//! вычислителю перепутать буквальный текст в кавычках с glob-шаблоном
//! или подстановкой переменной, предотвращая неявный word splitting.

use crate::span::Span;

/// Атомарный фрагмент составного слова командной строки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordPart {
    /// Некавыченный литеральный текст.
    Literal(String),
    /// Текст в одинарных кавычках без какой-либо интерполяции.
    SingleQuoted(String),
    /// Сырая строка без экранирования и подстановок.
    RawString(String),
    /// Подстановка переменной (например, `$HOME` или `${PATH}`).
    Var {
        /// Имя переменной без символа `$`.
        name: String,
        /// Байтовый диапазон подстановки в исходнике.
        span: Span,
    },
    /// Подстановка результата выполнения команды (`$(...)`).
    CmdSubst {
        /// Сырой текст команды внутри подстановки.
        raw: String,
        /// Байтовый диапазон подстановки в исходнике.
        span: Span,
    },
    /// Явный некавыченный glob-шаблон (например, `*.rs`).
    GlobPattern(String),
}

/// Составное слово команды или аргумента, собранное из одного или более [`WordPart`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordExpr {
    /// Упорядоченные части слова, конкатенируемые при вычислении.
    pub parts: Vec<WordPart>,
    /// Полный байтовый диапазон слова в исходном тексте.
    pub span: Span,
}

impl WordExpr {
    /// Создаёт слово из единственного литерального фрагмента.
    pub fn literal(value: impl Into<String>, span: Span) -> Self {
        Self {
            parts: vec![WordPart::Literal(value.into())],
            span,
        }
    }

    /// Возвращает байтовый диапазон всего слова.
    pub fn span(&self) -> Span {
        self.span
    }

    /// Проверяет, что слово не содержит подстановок и glob-шаблонов.
    pub fn is_literal(&self) -> bool {
        self.parts.iter().all(|part| {
            matches!(
                part,
                WordPart::Literal(_) | WordPart::SingleQuoted(_) | WordPart::RawString(_)
            )
        })
    }
}

/// Вид оператора перенаправления стандартных потоков.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedirectKind {
    /// Перенаправление ввода из файла (`<`).
    Read,
    /// Перенаправление вывода с перезаписью файла (`>`).
    Write,
    /// Дозапись вывода в конец файла (`>>`).
    Append,
    /// Перенаправление потока ошибок в файл (`2>`).
    WriteErr,
    /// Перенаправление потока ошибок в поток вывода (`2>&1`).
    ErrToOut,
    /// Перенаправление обоих потоков (stdout и stderr) в файл (`&>`).
    WriteAll,
}

/// Цель перенаправления: путь к файлу или числовой дескриптор.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirectTarget {
    /// Путь к файлу, вычисляемый из составного слова.
    Path(WordExpr),
    /// Номер файлового дескриптора (например, `1` для stdout).
    Fd(u32),
}

/// Операция перенаправления ввода-вывода у внешней или встроенной команды.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    /// Тип оператора перенаправления.
    pub kind: RedirectKind,
    /// Назначение потока: файл или дескриптор.
    pub target: RedirectTarget,
    /// Байтовый диапазон всего перенаправления.
    pub span: Span,
}

impl Redirect {
    /// Возвращает байтовый диапазон перенаправления.
    pub fn span(&self) -> Span {
        self.span
    }
}
