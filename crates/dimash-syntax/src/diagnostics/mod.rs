//! Диагностические сообщения, коды ошибок и расширяемые подсказки `dimash`.
//!
//! Отделяет представление ошибки от её форматирования, чтобы ядро парсера
//! и лексера оставалось независимым от способа вывода, а пользовательские
//! Lua-плагины могли переопределять или локализовать подсказки через [`HintProvider`].

pub mod codes;
pub mod format;

#[cfg(test)]
mod tests;

pub use codes::DiagnosticCode;
pub use format::format_diagnostic;

use crate::span::Span;

/// Уровень серьёзности диагностического сообщения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    /// Фатальная синтаксическая или лексическая ошибка.
    Error,
    /// Нефатальное предупреждение, не останавливающее разбор.
    Warning,
    /// Дополнительное пояснение к основной диагностике.
    Note,
}

impl Severity {
    /// Возвращает канонический строковый префикс уровня для вывода.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

/// Дополнительная метка, подсвечивающая связанный фрагмент исходника.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticLabel {
    /// Байтовый диапазон связанного фрагмента.
    pub span: Span,
    /// Краткое пояснение к отмеченному фрагменту.
    pub message: String,
}

/// Структурированное сообщение об ошибке, предупреждении или пояснении.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Стабильный машиночитаемый код диагностики.
    pub code: DiagnosticCode,
    /// Уровень серьёзности сообщения.
    pub severity: Severity,
    /// Основной человекочитаемый текст диагностики.
    pub message: String,
    /// Основной байтовый диапазон ошибки в исходном тексте.
    pub span: Span,
    /// Дополнительные метки, поясняющие контекст проблемы.
    pub labels: Vec<DiagnosticLabel>,
    /// Явно заданная подсказка, имеющая приоритет над [`HintProvider`].
    pub hint: Option<String>,
}

impl Diagnostic {
    /// Создаёт ошибку с заданным кодом, сообщением и позицией.
    pub fn error(code: DiagnosticCode, message: impl Into<String>, span: Span) -> Self {
        Self {
            code,
            severity: Severity::Error,
            message: message.into(),
            span,
            labels: Vec::new(),
            hint: None,
        }
    }

    /// Создаёт предупреждение с заданным кодом, сообщением и позицией.
    pub fn warning(code: DiagnosticCode, message: impl Into<String>, span: Span) -> Self {
        Self {
            code,
            severity: Severity::Warning,
            message: message.into(),
            span,
            labels: Vec::new(),
            hint: None,
        }
    }

    /// Добавляет дополнительную поясняющую метку к диагностике.
    pub fn with_label(mut self, span: Span, message: impl Into<String>) -> Self {
        self.labels.push(DiagnosticLabel {
            span,
            message: message.into(),
        });
        self
    }

    /// Задаёт явную подсказку по исправлению проблемы.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// Источник подсказок для переопределения и локализации (например, из Lua).
pub trait HintProvider {
    /// Возвращает текст подсказки для указанного кода диагностики, если он переопределён.
    fn hint_for(&self, code: DiagnosticCode) -> Option<String>;
}

/// Стандартный провайдер подсказок, использующий встроенные значения по умолчанию.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultHintProvider;

impl HintProvider for DefaultHintProvider {
    fn hint_for(&self, code: DiagnosticCode) -> Option<String> {
        Some(code.default_hint().to_owned())
    }
}
