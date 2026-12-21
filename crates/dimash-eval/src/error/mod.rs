//! Типы ошибок времени выполнения вычислителя `dimash`.
//!
//! Ошибки содержат стабильный [`EvalErrorCode`], позицию в исходном тексте
//! [`Span`], код завершения и стек вызовов для точной диагностики и
//! передачи в конструкцию `catch err`.

pub mod codes;
pub mod format;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use dimash_syntax::Span;

use crate::value::EvalValue;

pub use codes::EvalErrorCode;
pub use format::format_eval_error;

/// Укрупнённая категория ошибки выполнения для фильтрации в хуках и политиках.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EvalErrorKind {
    /// Общая ошибка времени выполнения.
    Runtime,
    /// Сбой при запуске или завершении внешней команды.
    Command,
    /// Ошибка доступа или области видимости переменной.
    Variable,
    /// Несоответствие типов в выражении.
    Type,
    /// Арифметическая ошибка (деление на ноль, переполнение).
    Arithmetic,
    /// Превышение лимита глубины рекурсии вызовов.
    Recursion,
    /// Ошибка раскрытия или цикла алиасов.
    Alias,
    /// Некорректный оператор управления потоком.
    ControlFlow,
    /// Прерывание, инициированное хуком.
    Hook,
    /// Ошибка ввода-вывода.
    Io,
}

/// Один кадр стека вызовов пользовательских функций для отчёта об ошибке.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackFrame {
    /// Имя вызванной функции.
    pub function_name: String,
    /// Позиция места вызова в исходном тексте.
    pub span: Span,
}

/// Структурированная ошибка вычисления с кодом, позицией и стеком вызовов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalError {
    /// Стабильный код ошибки (`E0201`–`E0214`).
    pub code: EvalErrorCode,
    /// Категория ошибки.
    pub kind: EvalErrorKind,
    /// Человекочитаемое описание проблемы.
    pub message: String,
    /// Диапазон исходного кода, вызвавший ошибку.
    pub span: Span,
    /// POSIX-совместимый код завершения (по умолчанию `1`).
    pub exit_code: i32,
    /// Кадры стека от места возникновения к внешним вызовам.
    pub stack_trace: Vec<StackFrame>,
}

impl EvalError {
    /// Создаёт новую ошибку со стандартным кодом завершения `1` и пустым стеком.
    pub fn new(
        code: EvalErrorCode,
        kind: EvalErrorKind,
        message: impl Into<String>,
        span: Span,
    ) -> Self {
        Self {
            code,
            kind,
            message: message.into(),
            span,
            exit_code: 1,
            stack_trace: Vec::new(),
        }
    }

    /// Переопределяет код завершения ошибки (удобно для проброса статуса процесса).
    pub fn with_exit_code(mut self, code: i32) -> Self {
        self.exit_code = code;
        self
    }

    /// Добавляет кадр вызова в конец стека трассировки при раскрутке.
    pub fn with_frame(mut self, name: impl Into<String>, span: Span) -> Self {
        self.stack_trace.push(StackFrame {
            function_name: name.into(),
            span,
        });
        self
    }

    /// Конструктор ошибки неуспешного завершения внешней команды.
    pub fn command_failed(message: impl Into<String>, span: Span, exit_code: i32) -> Self {
        Self::new(
            EvalErrorCode::CommandFailed,
            EvalErrorKind::Command,
            message,
            span,
        )
        .with_exit_code(exit_code)
    }

    /// Преобразует ошибку в словарь [`EvalValue::Map`] для связывания в `catch err`.
    pub fn to_value(&self) -> EvalValue {
        let mut map = BTreeMap::new();
        map.insert("code".into(), EvalValue::Str(self.code.as_str().into()));
        map.insert("message".into(), EvalValue::Str(self.message.clone()));
        map.insert(
            "exit_code".into(),
            EvalValue::Int(i64::from(self.exit_code)),
        );
        map.insert("span_start".into(), EvalValue::Int(self.span.start as i64));
        map.insert("span_end".into(), EvalValue::Int(self.span.end as i64));
        EvalValue::Map(map)
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl Error for EvalError {}
