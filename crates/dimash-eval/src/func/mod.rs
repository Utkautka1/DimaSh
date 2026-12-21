//! Хранилище пользовательских функций и ограничитель глубины вызовов.
//!
//! Отделение [`FunctionTable`] и [`CallDepthGuard`] от основного вычислителя
//! позволяет переиспользовать правила разрешения имён и защиту от бесконечной
//! рекурсии в разных режимах исполнения и тестировать их изолированно.

use std::collections::BTreeMap;

use dimash_syntax::{Block, Span};

use crate::error::{EvalError, EvalErrorCode, EvalErrorKind};

#[cfg(test)]
mod tests;

/// Максимальная глубина стека вызовов пользовательских функций по умолчанию.
pub const MAX_CALL_DEPTH: usize = 64;

/// Скомпилированное в AST определение пользовательской функции `fn`.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDef {
    /// Уникальное имя функции в таблице.
    pub name: String,
    /// Формальные параметры в порядке объявления.
    pub params: Vec<String>,
    /// Тело функции, исполняемое в новом лексическом кадре.
    pub body: Block,
    /// Байтовый диапазон объявления функции для сообщений об ошибках.
    pub span: Span,
}

/// Таблица зарегистрированных пользовательских функций.
///
/// [`BTreeMap`] гарантирует стабильный лексикографический порядок имён.
#[derive(Debug, Clone, Default)]
pub struct FunctionTable {
    /// Определения функций, проиндексированные по имени.
    defs: BTreeMap<String, FunctionDef>,
}

impl FunctionTable {
    /// Создаёт пустую таблицу функций.
    pub fn new() -> Self {
        Self::default()
    }

    /// Регистрирует функцию, заменяя прежнее определение с тем же именем.
    pub fn register(&mut self, def: FunctionDef) {
        self.defs.insert(def.name.clone(), def);
    }

    /// Возвращает определение функции по имени, если оно зарегистрировано.
    pub fn get(&self, name: &str) -> Option<&FunctionDef> {
        self.defs.get(name)
    }

    /// Удаляет функцию по имени и возвращает `true`, если она существовала.
    pub fn remove(&mut self, name: &str) -> bool {
        self.defs.remove(name).is_some()
    }

    /// Возвращает отсортированный список имён всех зарегистрированных функций.
    pub fn names(&self) -> Vec<&str> {
        self.defs.keys().map(String::as_str).collect()
    }
}

/// Счётчик активных вызовов функций, защищающий процесс от переполнения стека.
///
/// Использует явный лимит `max`, чтобы рекурсия завершилась контролируемой
/// ошибкой [`EvalErrorCode::MaxCallDepthExceeded`] вместо аварийного падения.
#[derive(Debug, Clone)]
pub struct CallDepthGuard {
    /// Текущее число незавершённых кадров вызова.
    current: usize,
    /// Максимально разрешённая глубина вложенных вызовов.
    max: usize,
}

impl CallDepthGuard {
    /// Создаёт новый ограничитель с заданной предельной глубиной.
    pub fn new(max: usize) -> Self {
        Self { current: 0, max }
    }

    /// Возвращает текущую глубину вложенности вызовов.
    pub fn current(&self) -> usize {
        self.current
    }

    /// Возвращает максимально допустимую глубину вызовов.
    pub fn max(&self) -> usize {
        self.max
    }

    /// Регистрирует вход в функцию, отклоняя вызов при достижении лимита.
    pub fn enter(&mut self, name: &str, span: Span) -> Result<(), EvalError> {
        if self.current >= self.max {
            return Err(EvalError::new(
                EvalErrorCode::MaxCallDepthExceeded,
                EvalErrorKind::Recursion,
                format!(
                    "превышена максимальная глубина вызовов в функции `{name}` ({})",
                    self.max
                ),
                span,
            ));
        }
        self.current += 1;
        Ok(())
    }

    /// Фиксирует выход из функции с насыщающим вычитанием, исключая underflow.
    pub fn exit(&mut self) {
        self.current = self.current.saturating_sub(1);
    }
}
