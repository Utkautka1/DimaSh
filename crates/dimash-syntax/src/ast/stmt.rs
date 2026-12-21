//! Инструкции (statements) и управляющие конструкции `dimash`.
//!
//! Описывает все формы выполнения — от одиночных команд и конвейеров
//! до ветвлений, циклов, сопоставления с образцом и обработки ошибок.

use super::{Assignment, Block, Expr, Redirect, WordExpr};
use crate::span::Span;

/// Простая команда с аргументами, перенаправлениями и временными env-переопределениями.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    /// Имя вызываемой команды или путь к исполняемому файлу.
    pub name: WordExpr,
    /// Аргументы команды без неявного word splitting.
    pub args: Vec<WordExpr>,
    /// Перенаправления ввода-вывода, относящиеся к этой команде.
    pub redirects: Vec<Redirect>,
    /// Временные переопределения переменных окружения перед вызовом.
    pub env_overrides: Vec<Assignment>,
    /// Полный байтовый диапазон команды.
    pub span: Span,
}

impl Command {
    /// Возвращает байтовый диапазон команды.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Конвейер команд или инструкций, соединённых оператором `|`.
#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    /// Последовательные ступени конвейера (минимум две в корректном AST).
    pub stages: Vec<Stmt>,
    /// Полный байтовый диапазон конвейера.
    pub span: Span,
}

impl Pipeline {
    /// Возвращает байтовый диапазон конвейера.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Оператор соединения инструкций в списке команд.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListOp {
    /// Безусловное последовательное выполнение (`;` или перевод строки).
    Seq,
    /// Выполнение правой части только при успешном завершении левой (`&&`).
    And,
    /// Выполнение правой части только при ошибке левой (`||`).
    Or,
}

/// Список инструкций, объединённых операторами `;`, `&&` или `||`.
#[derive(Debug, Clone, PartialEq)]
pub struct ListStmt {
    /// Первая инструкция цепочки.
    pub first: Box<Stmt>,
    /// Последующие инструкции с соединяющими их операторами.
    pub rest: Vec<(ListOp, Stmt)>,
    /// Полный байтовый диапазон всего списка.
    pub span: Span,
}

impl ListStmt {
    /// Возвращает байтовый диапазон списка инструкций.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Условное ветвление `if / else if / else`.
#[derive(Debug, Clone, PartialEq)]
pub struct IfStmt {
    /// Условие основной ветки `if`.
    pub condition: Expr,
    /// Тело ветки `if`, выполняемое при истинном условии.
    pub then_block: Block,
    /// Дополнительные ветки `else if` с собственными условиями.
    pub else_ifs: Vec<(Expr, Block)>,
    /// Необязательная ветка `else`.
    pub else_block: Option<Block>,
    /// Полный байтовый диапазон всей конструкции.
    pub span: Span,
}

impl IfStmt {
    /// Возвращает байтовый диапазон конструкции `if`.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Цикл по коллекции `for var in iter { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub struct ForStmt {
    /// Имя переменной цикла.
    pub var: String,
    /// Выражение, порождающее итерируемую последовательность.
    pub iter: Expr,
    /// Тело цикла.
    pub body: Block,
    /// Полный байтовый диапазон цикла.
    pub span: Span,
}

impl ForStmt {
    /// Возвращает байтовый диапазон цикла `for`.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Цикл с предусловием `while condition { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub struct WhileStmt {
    /// Условие продолжения цикла.
    pub condition: Expr,
    /// Тело цикла.
    pub body: Block,
    /// Полный байтовый диапазон цикла.
    pub span: Span,
}

impl WhileStmt {
    /// Возвращает байтовый диапазон цикла `while`.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Шаблон ветки в выражении/инструкции `match`.
#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    /// Подстановочный шаблон `_`, совпадающий с любым значением.
    Wildcard {
        /// Байтовый диапазон шаблона.
        span: Span,
    },
    /// Сопоставление с конкретным значением-литералом.
    Literal {
        /// Выражение литерала для сравнения.
        value: Expr,
        /// Байтовый диапазон шаблона.
        span: Span,
    },
    /// Связывание совпавшего значения с новой переменной.
    Binding {
        /// Имя связываемой переменной.
        name: String,
        /// Байтовый диапазон шаблона.
        span: Span,
    },
    /// Деструктурирующее сопоставление со списком шаблонов.
    List {
        /// Вложенные шаблоны элементов списка.
        items: Vec<Pattern>,
        /// Байтовый диапазон шаблона.
        span: Span,
    },
}

impl Pattern {
    /// Возвращает байтовый диапазон шаблона.
    pub fn span(&self) -> Span {
        match self {
            Self::Wildcard { span }
            | Self::Literal { span, .. }
            | Self::Binding { span, .. }
            | Self::List { span, .. } => *span,
        }
    }
}

/// Отдельная ветка сопоставления внутри `match`.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    /// Шаблон, проверяемый для этой ветки.
    pub pattern: Pattern,
    /// Необязательное дополнительное условие (guard).
    pub guard: Option<Expr>,
    /// Тело ветки при успешном совпадении.
    pub body: Block,
    /// Полный байтовый диапазон ветки.
    pub span: Span,
}

impl MatchArm {
    /// Возвращает байтовый диапазон ветки `match`.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Конструкция сопоставления с образцом `match subject { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchStmt {
    /// Проверяемое значение.
    pub subject: Expr,
    /// Ветки сопоставления в порядке проверки.
    pub arms: Vec<MatchArm>,
    /// Полный байтовый диапазон конструкции.
    pub span: Span,
}

impl MatchStmt {
    /// Возвращает байтовый диапазон конструкции `match`.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Объявление пользовательской функции `fn name(params...) { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub struct FnDef {
    /// Имя объявляемой функции.
    pub name: String,
    /// Имена формальных параметров функции.
    pub params: Vec<String>,
    /// Тело функции.
    pub body: Block,
    /// Полный байтовый диапазон объявления.
    pub span: Span,
}

impl FnDef {
    /// Возвращает байтовый диапазон объявления функции.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Объявление локальной переменной `let name = expr`.
#[derive(Debug, Clone, PartialEq)]
pub struct LetStmt {
    /// Имя создаваемой переменной.
    pub name: String,
    /// Инициализирующее выражение.
    pub value: Expr,
    /// Полный байтовый диапазон объявления.
    pub span: Span,
}

impl LetStmt {
    /// Возвращает байтовый диапазон объявления `let`.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Экспорт переменной в окружение дочерних процессов.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportStmt {
    /// Имя экспортируемой переменной.
    pub name: String,
    /// Необязательное новое значение; при `None` экспортируется текущее.
    pub value: Option<WordExpr>,
    /// Полный байтовый диапазон инструкции `export`.
    pub span: Span,
}

impl ExportStmt {
    /// Возвращает байтовый диапазон инструкции `export`.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Обработка ошибок `try { ... } catch err { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub struct TryCatchStmt {
    /// Защищаемый блок инструкций.
    pub try_block: Block,
    /// Необязательное имя переменной для перехваченной ошибки.
    pub catch_var: Option<String>,
    /// Блок обработки ошибки.
    pub catch_block: Block,
    /// Полный байтовый диапазон конструкции.
    pub span: Span,
}

impl TryCatchStmt {
    /// Возвращает байтовый диапазон конструкции `try/catch`.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// Обобщённая инструкция языка и оболочки `dimash`.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// Простая команда с аргументами и перенаправлениями.
    Command(Command),
    /// Конвейер команд или инструкций (`|`).
    Pipeline(Pipeline),
    /// Список инструкций (`;`, `&&`, `||`).
    List(ListStmt),
    /// Условное ветвление `if`.
    If(IfStmt),
    /// Цикл по коллекции `for`.
    For(ForStmt),
    /// Цикл с предусловием `while`.
    While(WhileStmt),
    /// Сопоставление с образцом `match`.
    Match(MatchStmt),
    /// Объявление функции `fn`.
    FnDef(FnDef),
    /// Объявление локальной переменной `let`.
    Let(LetStmt),
    /// Экспорт переменной в окружение `export`.
    Export(ExportStmt),
    /// Обработка ошибок `try/catch`.
    TryCatch(TryCatchStmt),
    /// Возврат из функции с необязательным значением.
    Return(Option<Expr>, Span),
    /// Досрочный выход из цикла.
    Break(Span),
    /// Переход к следующей итерации цикла.
    Continue(Span),
    /// Запуск вложенной инструкции в фоновом режиме (`&`).
    Background(Box<Stmt>, Span),
    /// Самостоятельное выражение в позиции инструкции.
    Expr(Expr),
}

impl Stmt {
    /// Возвращает байтовый диапазон инструкции в исходном тексте.
    pub fn span(&self) -> Span {
        match self {
            Self::Command(node) => node.span(),
            Self::Pipeline(node) => node.span(),
            Self::List(node) => node.span(),
            Self::If(node) => node.span(),
            Self::For(node) => node.span(),
            Self::While(node) => node.span(),
            Self::Match(node) => node.span(),
            Self::FnDef(node) => node.span(),
            Self::Let(node) => node.span(),
            Self::Export(node) => node.span(),
            Self::TryCatch(node) => node.span(),
            Self::Return(_, span)
            | Self::Break(span)
            | Self::Continue(span)
            | Self::Background(_, span) => *span,
            Self::Expr(expr) => expr.span(),
        }
    }
}
