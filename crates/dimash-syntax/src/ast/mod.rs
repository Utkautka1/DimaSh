//! Типизированное абстрактное синтаксическое дерево (AST) для `dimash`.
//!
//! Модуль отделяет синтаксическое представление от лексинга и вычисления,
//! сохраняя явное различие между литеральными строками, кавыченным текстом,
//! подстановками и glob-шаблонами, чтобы избежать неявного word splitting.

pub mod expr;
pub mod stmt;
pub mod word;

#[cfg(test)]
mod tests;

pub use expr::{BinaryOp, Expr, UnaryOp};
pub use stmt::{
    Command, ExportStmt, FnDef, ForStmt, IfStmt, LetStmt, ListOp, ListStmt, MatchArm, MatchStmt,
    Pattern, Pipeline, Stmt, TryCatchStmt, WhileStmt,
};
pub use word::{Redirect, RedirectKind, RedirectTarget, WordExpr, WordPart};

use crate::span::Span;

/// Корневой узел разобранного скрипта или интерактивной команды.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// Последовательность инструкций верхнего уровня в порядке выполнения.
    pub stmts: Vec<Stmt>,
    /// Полный байтовый диапазон исходного текста, покрываемый программой.
    pub span: Span,
}

impl Program {
    /// Возвращает байтовый диапазон всей программы.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Блок инструкций, ограниченный фигурными скобками или телом конструкции.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Инструкции внутри блока в порядке следования.
    pub stmts: Vec<Stmt>,
    /// Байтовый диапазон всего блока.
    pub span: Span,
}

impl Block {
    /// Возвращает байтовый диапазон блока.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Присваивание переменной окружения (например, `FOO=bar cmd`).
#[derive(Debug, Clone, PartialEq)]
pub struct Assignment {
    /// Имя присваиваемой переменной.
    pub name: String,
    /// Значение переменной в виде составного слова.
    pub value: WordExpr,
    /// Байтовый диапазон всего присваивания.
    pub span: Span,
}

impl Assignment {
    /// Возвращает байтовый диапазон присваивания.
    pub fn span(&self) -> Span {
        self.span
    }
}
