//! Типы узлов абстрактного синтаксического дерева (AST) Lua.
//!
//! Все операторы и составные выражения хранят [`SourcePos`] для привязки
//! диагностики компилятора и VM к исходным строкам.

use crate::error::SourcePos;

/// Разобранный Lua-файл или фрагмент кода (chunk).
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    /// Имя источника (путь к файлу или `<eval>`).
    pub source: String,
    /// Список операторов верхнего уровня.
    pub body: Vec<Stmt>,
}

/// Оператор (statement) языка Lua.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// Множественное присваивание `a, b = expr1, expr2`.
    Assign {
        /// Цели присваивания слева от `=`.
        targets: Vec<AssignTarget>,
        /// Выражения справа от `=`.
        values: Vec<Expr>,
        /// Позиция оператора в исходнике.
        pos: SourcePos,
    },
    /// Объявление локальных переменных `local a, b = ...`.
    Local {
        /// Имена объявляемых локальных переменных.
        names: Vec<String>,
        /// Инициализирующие выражения (могут быть пустыми).
        values: Vec<Expr>,
        /// Позиция ключевого слова `local`.
        pos: SourcePos,
    },
    /// Локальная функция `local function f(...) ... end`.
    LocalFunc {
        /// Имя локальной функции.
        name: String,
        /// Тело и параметры функции.
        func: FuncExpr,
        /// Позиция ключевого слова `local`.
        pos: SourcePos,
    },
    /// Объявление именованной функции `function a.b:c(...) ... end`.
    FuncDecl {
        /// Квалифицированное имя функции.
        name: FuncName,
        /// Тело и параметры функции.
        func: FuncExpr,
        /// Позиция ключевого слова `function`.
        pos: SourcePos,
    },
    /// Вызов функции или метода как самостоятельный оператор.
    ExprCall {
        /// Выражение вызова (`Call` или `MethodCall`).
        expr: Expr,
        /// Позиция начала выражения.
        pos: SourcePos,
    },
    /// Блок `do ... end`.
    Do {
        /// Операторы внутри блока.
        body: Vec<Stmt>,
        /// Позиция ключевого слова `do`.
        pos: SourcePos,
    },
    /// Условный оператор `if ... then ... elseif ... else ... end`.
    If {
        /// Ветки `(условие, тело)` для `if` и всех `elseif`.
        branches: Vec<(Expr, Vec<Stmt>)>,
        /// Необязательное тело ветки `else`.
        else_body: Option<Vec<Stmt>>,
        /// Позиция ключевого слова `if`.
        pos: SourcePos,
    },
    /// Цикл с предусловием `while cond do ... end`.
    While {
        /// Условие продолжения цикла.
        cond: Expr,
        /// Тело цикла.
        body: Vec<Stmt>,
        /// Позиция ключевого слова `while`.
        pos: SourcePos,
    },
    /// Цикл с постусловием `repeat ... until cond`.
    Repeat {
        /// Тело цикла.
        body: Vec<Stmt>,
        /// Условие завершения цикла.
        cond: Expr,
        /// Позиция ключевого слова `repeat`.
        pos: SourcePos,
    },
    /// Числовой цикл `for i = start, stop [, step] do ... end`.
    NumericFor {
        /// Имя переменной-счётчика.
        var: String,
        /// Начальное значение.
        start: Expr,
        /// Конечное значение.
        stop: Expr,
        /// Необязательный шаг (по умолчанию `1`).
        step: Option<Expr>,
        /// Тело цикла.
        body: Vec<Stmt>,
        /// Позиция ключевого слова `for`.
        pos: SourcePos,
    },
    /// Универсальный цикл `for k, v in iter do ... end`.
    GenericFor {
        /// Имена переменных цикла.
        vars: Vec<String>,
        /// Выражения-итераторы.
        iterators: Vec<Expr>,
        /// Тело цикла.
        body: Vec<Stmt>,
        /// Позиция ключевого слова `for`.
        pos: SourcePos,
    },
    /// Возврат значений `return [expr, ...]`.
    Return {
        /// Возвращаемые выражения.
        values: Vec<Expr>,
        /// Позиция ключевого слова `return`.
        pos: SourcePos,
    },
    /// Прерывание ближайшего цикла `break`.
    Break {
        /// Позиция ключевого слова `break`.
        pos: SourcePos,
    },
    /// Пустой оператор (`;`).
    Empty,
}

/// Квалифицированное имя в объявлении `function base.f1.f2:method(...)`.
#[derive(Debug, Clone, PartialEq)]
pub struct FuncName {
    /// Корневой идентификатор.
    pub base: String,
    /// Цепочка полей через точку.
    pub fields: Vec<String>,
    /// Необязательное имя метода после двоеточия `:`.
    pub method: Option<String>,
}

/// Левая часть оператора присваивания (lvalue).
#[derive(Debug, Clone, PartialEq)]
pub enum AssignTarget {
    /// Присваивание в переменную `x = ...`.
    Name(String),
    /// Присваивание по ключу `t[k] = ...`.
    Index {
        /// Выражение таблицы.
        table: Expr,
        /// Выражение ключа.
        key: Expr,
    },
    /// Присваивание в поле `t.field = ...`.
    Field {
        /// Выражение таблицы.
        table: Expr,
        /// Имя поля.
        field: String,
    },
}

/// Литерал функции `function(params [, ...]) body end`.
#[derive(Debug, Clone, PartialEq)]
pub struct FuncExpr {
    /// Имена формальных параметров.
    pub params: Vec<String>,
    /// Признак наличия вариативного параметра `...`.
    pub vararg: bool,
    /// Операторы тела функции.
    pub body: Vec<Stmt>,
    /// Позиция начала объявления функции.
    pub pos: SourcePos,
}

/// Бинарный оператор Lua.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// Сложение `+`.
    Add,
    /// Вычитание `-`.
    Sub,
    /// Умножение `*`.
    Mul,
    /// Деление `/`.
    Div,
    /// Целочисленное деление `//`.
    IDiv,
    /// Остаток от деления `%`.
    Mod,
    /// Возведение в степень `^`.
    Pow,
    /// Конкатенация строк `..`.
    Concat,
    /// Равенство `==`.
    Eq,
    /// Неравенство `~=`.
    Ne,
    /// Меньше `<`.
    Lt,
    /// Меньше или равно `<=`.
    Le,
    /// Больше `>`.
    Gt,
    /// Больше или равно `>=`.
    Ge,
    /// Логическое И `and`.
    And,
    /// Логическое ИЛИ `or`.
    Or,
}

/// Унарный оператор Lua.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    /// Унарный минус `-`.
    Neg,
    /// Логическое отрицание `not`.
    Not,
    /// Длина `#`.
    Len,
}

/// Элемент конструктора таблицы `{ ... }`.
#[derive(Debug, Clone, PartialEq)]
pub enum TableField {
    /// Позиционный элемент массива `expr`.
    Array(Expr),
    /// Именованное поле `key = value`.
    Named {
        /// Имя ключа-строки.
        key: String,
        /// Значение поля.
        value: Expr,
    },
    /// Произвольное поле `[key] = value`.
    Keyed {
        /// Выражение ключа.
        key: Expr,
        /// Выражение значения.
        value: Expr,
    },
}

/// Выражение (expression) языка Lua.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Литерал `nil`.
    Nil,
    /// Булев литерал `true` / `false`.
    Bool(bool),
    /// Целочисленный литерал.
    Int(i64),
    /// Вещественный литерал.
    Float(f64),
    /// Строковый литерал.
    Str(String),
    /// Вариативное выражение `...`.
    Vararg,
    /// Чтение переменной по имени.
    Var(String),
    /// Анонимная функция `function(...) ... end`.
    Function(FuncExpr),
    /// Конструктор таблицы `{ ... }`.
    Table(Vec<TableField>),
    /// Унарная операция.
    Unary {
        /// Тип унарного оператора.
        op: UnOp,
        /// Операнд.
        expr: Box<Expr>,
        /// Позиция оператора.
        pos: SourcePos,
    },
    /// Бинарная операция.
    Binary {
        /// Тип бинарного оператора.
        op: BinOp,
        /// Левый операнд.
        left: Box<Expr>,
        /// Правый операнд.
        right: Box<Expr>,
        /// Позиция оператора.
        pos: SourcePos,
    },
    /// Индексация `table[key]`.
    Index {
        /// Таблица.
        table: Box<Expr>,
        /// Ключ.
        key: Box<Expr>,
        /// Позиция `[`.
        pos: SourcePos,
    },
    /// Обращение к полю `table.name`.
    Field {
        /// Таблица.
        table: Box<Expr>,
        /// Имя поля.
        name: String,
        /// Позиция `.`.
        pos: SourcePos,
    },
    /// Вызов функции `callee(args...)`.
    Call {
        /// Вызываемое выражение.
        callee: Box<Expr>,
        /// Аргументы вызова.
        args: Vec<Expr>,
        /// Позиция начала вызова.
        pos: SourcePos,
    },
    /// Вызов метода `object:method(args...)`.
    MethodCall {
        /// Объект-получатель (`self`).
        object: Box<Expr>,
        /// Имя метода.
        method: String,
        /// Аргументы вызова (без неявного `self`).
        args: Vec<Expr>,
        /// Позиция `:`.
        pos: SourcePos,
    },
}
