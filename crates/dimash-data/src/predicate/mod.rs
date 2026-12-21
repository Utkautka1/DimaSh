//! Разбор и вычисление предикатов фильтрации и ключей сортировки.
//!
//! Модуль предоставляет компактное AST [`Predicate`], рекурсивный парсер
//! [`parse_predicate`] и безопасный интерпретатор [`eval_predicate`], которые
//! не паникуют на `null`, отсутствующих полях и смешанных типах значений.

pub mod eval;
pub mod parse;

pub use eval::eval_predicate;
pub use parse::parse_predicate;

use crate::value::DataValue;

/// Оператор сравнения внутри простого предиката.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareOp {
    /// Равенство (`==`).
    Eq,
    /// Неравенство (`!=`).
    Ne,
    /// Строго меньше (`<`).
    Lt,
    /// Меньше или равно (`<=`).
    Le,
    /// Строго больше (`>`).
    Gt,
    /// Больше или равно (`>=`).
    Ge,
    /// Проверка вхождения подстроки (`contains`).
    Contains,
    /// Проверка префикса строки (`starts-with`).
    StartsWith,
    /// Проверка суффикса строки (`ends-with`).
    EndsWith,
}

/// Узел AST булева предиката для фильтрации значений `DataValue`.
#[derive(Debug, Clone, PartialEq)]
pub enum Predicate {
    /// Сравнение значения вложенного поля `field` с литералом `value`.
    Compare {
        /// Путь к полю формата `a.b.c`.
        field: String,
        /// Применяемый оператор сравнения.
        op: CompareOp,
        /// Целевой литерал сравнения.
        value: DataValue,
    },
    /// Истинно, если поле отсутствует или равно `null`.
    IsNull {
        /// Путь к полю формата `a.b.c`.
        field: String,
    },
    /// Истинно, если поле существует и не равно `null`.
    NotNull {
        /// Путь к полю формата `a.b.c`.
        field: String,
    },
    /// Истинно, если поле присутствует (даже если его значение `null`).
    Exists {
        /// Путь к полю формата `a.b.c`.
        field: String,
    },
    /// Логическое «И» двух подпредикатов.
    And(Box<Predicate>, Box<Predicate>),
    /// Логическое «ИЛИ» двух подпредикатов.
    Or(Box<Predicate>, Box<Predicate>),
    /// Логическое отрицание подпредиката.
    Not(Box<Predicate>),
}

/// Ключ сортировки для оператора `op_sort`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortKey {
    /// Путь к полю сортировки формата `a.b.c`.
    pub field: String,
    /// Признак сортировки по убыванию.
    pub desc: bool,
}

impl SortKey {
    /// Создаёт новый ключ сортировки по указанному полю и направлению.
    pub fn new(field: impl Into<String>, desc: bool) -> Self {
        Self {
            field: field.into(),
            desc,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructs_sort_key() {
        let key = SortKey::new("user.age", true);
        assert_eq!(key.field, "user.age");
        assert!(key.desc);
    }
}
