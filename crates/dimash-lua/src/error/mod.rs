//! Ошибки Lua-движка с исходной позицией и кадрами вызова для диагностики скриптов.

use std::fmt;

/// Типы ошибок парсера, VM, преобразований и ограничений выполнения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LuaErrorCode {
    /// Некорректная последовательность символов.
    LexError,
    /// Некорректная грамматика скрипта.
    ParseError,
    /// Невозможно скомпилировать AST.
    CompileError,
    /// Ошибка выполнения Lua или нативной функции.
    RuntimeError,
    /// Скрипт превысил лимит вызовов.
    StackOverflow,
    /// Скрипт превысил лимит watchdog.
    Timeout,
    /// Невозможно преобразовать значение через bridge.
    ConversionError,
    /// Скрипту запрещено загружаться политикой доверия.
    TrustError,
}

/// Позиция в исходнике, нумерация строк и колонок начинается с единицы.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourcePos {
    /// Номер строки исходника.
    pub line: u32,
    /// Номер колонки исходника.
    pub col: u32,
}

impl LuaErrorCode {
    /// Возвращает стабильный диагностический идентификатор `E0801`–`E0808`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LexError => "E0801",
            Self::ParseError => "E0802",
            Self::CompileError => "E0803",
            Self::RuntimeError => "E0804",
            Self::StackOverflow => "E0805",
            Self::Timeout => "E0806",
            Self::ConversionError => "E0807",
            Self::TrustError => "E0808",
        }
    }
}

impl SourcePos {
    /// Создаёт позицию исходника.
    pub const fn new(line: u32, col: u32) -> Self {
        Self { line, col }
    }

    /// Проверяет, задана ли позиция (нулевые координаты зарезервированы как неизвестные).
    pub const fn is_known(self) -> bool {
        self.line > 0 && self.col > 0
    }
}

/// Кадр Lua-вызова для traceback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackFrame {
    /// Источник Lua-кода.
    pub source: String,
    /// Имя функции или чанка.
    pub name: String,
    /// Позиция текущей инструкции.
    pub pos: SourcePos,
}

impl StackFrame {
    /// Создаёт кадр вызова.
    pub fn new(source: String, name: String, pos: SourcePos) -> Self {
        Self { source, name, pos }
    }
}

/// Ошибка Lua с сообщением и необязательной позицией/стектрейсом.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuaError {
    /// Стабильная категория ошибки.
    pub code: LuaErrorCode,
    /// Человекочитаемое описание.
    pub message: String,
    /// Источник ошибки, если известен.
    pub source: String,
    /// Позиция ошибки, если известна.
    pub pos: SourcePos,
    /// Кадры вызова от глубины к точке входа.
    pub traceback: Vec<StackFrame>,
}

/// Результат операции Lua.
pub type LuaResult<T> = Result<T, LuaError>;

impl LuaError {
    /// Создаёт ошибку без позиции исходника.
    pub fn new(code: LuaErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            source: String::new(),
            pos: SourcePos::default(),
            traceback: Vec::new(),
        }
    }

    /// Создаёт ошибку с источником и позицией.
    pub fn at(
        code: LuaErrorCode,
        source: &str,
        pos: SourcePos,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            source: source.to_owned(),
            pos,
            traceback: Vec::new(),
        }
    }

    /// Добавляет готовый стек вызова, сохраняя исходную причину ошибки.
    pub fn with_traceback(mut self, traceback: Vec<StackFrame>) -> Self {
        self.traceback = traceback;
        self
    }
}

impl fmt::Display for LuaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.pos.is_known() {
            write!(
                f,
                "{}:{}:{}: {}",
                self.source, self.pos.line, self.pos.col, self.message
            )?;
        } else {
            f.write_str(&self.message)?;
        }
        for frame in &self.traceback {
            write!(
                f,
                "\n  at {} ({}:{}:{})",
                frame.name, frame.source, frame.pos.line, frame.pos.col
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for LuaError {}
