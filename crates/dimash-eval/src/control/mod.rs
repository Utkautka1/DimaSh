//! Основной цикл исполнения AST и управление потоком в `dimash`.
//!
//! [`Evaluator`] связывает таблицы областей видимости, алиасов, функций,
//! исполнитель команд [`CommandExecutor`] и хуки [`EvalHooks`]. Все блоки
//! открывают отдельный лексический кадр, который гарантированно закрывается
//! при любом выходе, включая ошибки.

mod loops;
mod pattern;
mod stmt;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use dimash_syntax::ast::{BinaryOp, UnaryOp};
use dimash_syntax::{Block, Expr, Program, Span, Stmt};

use crate::alias::{AliasTable, MAX_ALIAS_DEPTH};
use crate::error::{EvalError, EvalErrorCode, EvalErrorKind};
use crate::executor::CommandExecutor;
use crate::expand::MAX_SUBST_BYTES;
use crate::expr::{self, ExprContext};
use crate::func::{CallDepthGuard, FunctionTable, MAX_CALL_DEPTH};
use crate::hooks::EvalHooks;
use crate::scope::ScopeStack;
use crate::value::{EvalValue, ops};

/// Результат выполнения инструкции или блока с учётом переходов управления.
#[derive(Debug, Clone, PartialEq)]
pub enum ControlFlow {
    /// Обычное завершение со значением.
    Normal(EvalValue),
    /// Явный возврат значения из функции или программы (`return`).
    Return(EvalValue),
    /// Досрочный выход из ближайшего цикла (`break`).
    Break,
    /// Переход к следующей итерации ближайшего цикла (`continue`).
    Continue,
}

/// Конфигурация политик и защитных лимитов вычислителя.
#[derive(Debug, Clone)]
pub struct EvalConfig {
    /// Если `true`, ненулевой код завершения команды прерывает текущий блок.
    pub strict_errors: bool,
    /// Максимальная глубина вложенных вызовов пользовательских функций.
    pub max_call_depth: usize,
    /// Максимальная глубина цепочки раскрытия алиасов.
    pub max_alias_depth: usize,
    /// Максимальный объём stdout при подстановке `$(...)` в байтах.
    pub max_subst_bytes: usize,
    /// Если `true`, обращение к необъявленной переменной вызывает ошибку.
    pub unset_var_is_error: bool,
}

impl Default for EvalConfig {
    fn default() -> Self {
        Self {
            strict_errors: true,
            max_call_depth: MAX_CALL_DEPTH,
            max_alias_depth: MAX_ALIAS_DEPTH,
            max_subst_bytes: MAX_SUBST_BYTES,
            unset_var_is_error: true,
        }
    }
}

/// Состояние интерпретатора, исполняющего AST с хуками и защитными лимитами.
pub struct Evaluator<E, H> {
    /// Стек лексических областей видимости и экспортируемых переменных.
    pub scope: ScopeStack,
    /// Таблица командных алиасов.
    pub aliases: AliasTable,
    /// Таблица пользовательских функций `fn`.
    pub functions: FunctionTable,
    /// Абстрактный исполнитель внешних команд и конвейеров.
    pub executor: E,
    /// Хуки расширения (например, мост к Lua).
    pub hooks: H,
    /// Параметры строгих ошибок и лимитов.
    pub config: EvalConfig,
    /// Счётчик глубины рекурсии вызовов.
    call_depth: CallDepthGuard,
    /// Код завершения последней выполненной команды.
    pub last_exit_code: i32,
}

impl<E: CommandExecutor, H: EvalHooks> Evaluator<E, H> {
    /// Создаёт новый вычислитель с пустой областью видимости и таблицами.
    pub fn new(executor: E, hooks: H, config: EvalConfig) -> Self {
        let max_call_depth = config.max_call_depth;
        Self {
            scope: ScopeStack::new(),
            aliases: AliasTable::new(),
            functions: FunctionTable::new(),
            executor,
            hooks,
            config,
            call_depth: CallDepthGuard::new(max_call_depth),
            last_exit_code: 0,
        }
    }

    /// Заменяет начальный стек областей видимости (например, из окружения ОС).
    pub fn with_scope(mut self, scope: ScopeStack) -> Self {
        self.scope = scope;
        self
    }

    /// Выполняет программу верхнего уровня и возвращает итоговое значение.
    pub fn eval_program(&mut self, program: &Program) -> Result<EvalValue, EvalError> {
        let mut last = EvalValue::Null;
        for st in &program.stmts {
            match self.eval_stmt(st)? {
                ControlFlow::Normal(val) => last = val,
                ControlFlow::Return(val) => return Ok(val),
                ControlFlow::Break | ControlFlow::Continue => {
                    return Err(self.invalid_cf_err("break/continue вне цикла", st.span()));
                }
            }
        }
        Ok(last)
    }

    /// Выполняет блок в новом лексическом кадре, гарантированно закрывая его.
    pub fn eval_block(&mut self, block: &Block) -> Result<ControlFlow, EvalError> {
        self.scope.push_frame();
        let result = self.eval_block_body(&block.stmts);
        self.scope.pop_frame();
        result
    }

    /// Выполняет одну инструкцию AST, вызывая хуки старта и ошибки.
    pub fn eval_stmt(&mut self, stmt: &Stmt) -> Result<ControlFlow, EvalError> {
        let kind = stmt::stmt_kind_name(stmt);
        let span = stmt.span();
        if let Err(msg) = self.hooks.on_eval_start(kind, span) {
            let err = EvalError::new(EvalErrorCode::HookAborted, EvalErrorKind::Hook, msg, span);
            self.hooks.on_eval_error(&err);
            return Err(err);
        }
        let result = self.dispatch_stmt(stmt);
        if let Err(ref err) = result {
            self.hooks.on_eval_error(err);
        }
        result
    }

    /// Вызывает пользовательскую функцию с проверкой арности и глубины рекурсии.
    pub fn call_function(
        &mut self,
        name: &str,
        args: &[EvalValue],
        span: Span,
    ) -> Result<EvalValue, EvalError> {
        let Some(def) = self.functions.get(name).cloned() else {
            return Err(EvalError::new(
                EvalErrorCode::UndefinedFunction,
                EvalErrorKind::Runtime,
                format!("неопределённая функция '{name}'"),
                span,
            ));
        };
        if args.len() != def.params.len() {
            return Err(arity_err(name, def.params.len(), args.len(), span));
        }
        self.call_depth.enter(name, span)?;
        let result = self.run_function_frame(&def.params, args, &def.body);
        self.call_depth.exit();
        result.map_err(|err| err.with_frame(name, span))
    }

    /// Вычисляет выражение с доступом к пользовательским функциям и стеку вызовов.
    pub fn eval_expr_in(&mut self, expr: &Expr) -> Result<EvalValue, EvalError> {
        match expr {
            Expr::Call { callee, args, span } => self.eval_call_expr(callee, args, *span),
            Expr::Binary {
                op,
                left,
                right,
                span,
            } => self.eval_binary_in(*op, left, right, *span),
            Expr::Unary { op, expr, span } => self.eval_unary_in(*op, expr, *span),
            Expr::List { items, .. } => self.eval_list_in(items),
            Expr::Record { fields, .. } => self.eval_record_in(fields),
            Expr::Index {
                target,
                index,
                span,
            } => self.eval_index_in(target, index, *span),
            other => self.eval_leaf_expr(other),
        }
    }

    /// Выполняет инструкции внутри уже открытого кадра блока.
    fn eval_block_body(&mut self, stmts: &[Stmt]) -> Result<ControlFlow, EvalError> {
        let mut last = EvalValue::Null;
        for st in stmts {
            match self.eval_stmt(st)? {
                ControlFlow::Normal(val) => last = val,
                cf @ (ControlFlow::Return(_) | ControlFlow::Break | ControlFlow::Continue) => {
                    return Ok(cf);
                }
            }
        }
        Ok(ControlFlow::Normal(last))
    }

    /// Связывает формальные параметры функции в новом кадре и исполняет тело.
    fn run_function_frame(
        &mut self,
        params: &[String],
        args: &[EvalValue],
        body: &Block,
    ) -> Result<EvalValue, EvalError> {
        self.scope.push_frame();
        for (param, value) in params.iter().zip(args.iter()) {
            self.scope.define_local(param.clone(), value.clone());
        }
        let result = self.eval_block_body(&body.stmts);
        self.scope.pop_frame();
        match result? {
            ControlFlow::Normal(val) | ControlFlow::Return(val) => Ok(val),
            ControlFlow::Break | ControlFlow::Continue => {
                Err(self.invalid_cf_err("break/continue внутри функции вне цикла", body.span))
            }
        }
    }

    /// Вычисляет вызов функции: сначала пользовательские, затем внешние хуки.
    fn eval_call_expr(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
    ) -> Result<EvalValue, EvalError> {
        let Expr::Var { name, .. } = callee else {
            return Err(EvalError::new(
                EvalErrorCode::TypeMismatch,
                EvalErrorKind::Type,
                "вызываемое выражение должно быть именем функции",
                span,
            ));
        };
        let arg_vals = self.eval_list_items(args)?;
        if self.functions.get(name).is_some() {
            return self.call_function(name, &arg_vals, span);
        }
        match self.hooks.call_external_fn(name, &arg_vals, span) {
            Some(result) => result,
            None => Err(EvalError::new(
                EvalErrorCode::UndefinedFunction,
                EvalErrorKind::Runtime,
                format!("неопределённая функция '{name}'"),
                span,
            )),
        }
    }

    /// Вычисляет бинарную операцию с коротким замыканием и поддержкой user-функций.
    fn eval_binary_in(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<EvalValue, EvalError> {
        let lhs = self.eval_expr_in(left)?;
        match op {
            BinaryOp::And if !lhs.is_truthy() => Ok(EvalValue::Bool(false)),
            BinaryOp::And => Ok(EvalValue::Bool(self.eval_expr_in(right)?.is_truthy())),
            BinaryOp::Or if lhs.is_truthy() => Ok(EvalValue::Bool(true)),
            BinaryOp::Or => Ok(EvalValue::Bool(self.eval_expr_in(right)?.is_truthy())),
            other => {
                let rhs = self.eval_expr_in(right)?;
                expr::eval_binary_eager(other, &lhs, &rhs, span)
            }
        }
    }

    /// Вычисляет унарный оператор с поддержкой user-функций внутри операнда.
    fn eval_unary_in(
        &mut self,
        op: UnaryOp,
        inner: &Expr,
        span: Span,
    ) -> Result<EvalValue, EvalError> {
        let val = self.eval_expr_in(inner)?;
        match op {
            UnaryOp::Not => Ok(ops::eval_not(&val)),
            UnaryOp::Neg => ops::eval_neg(&val, span),
        }
    }

    /// Вычисляет список выражений слева направо.
    fn eval_list_items(&mut self, items: &[Expr]) -> Result<Vec<EvalValue>, EvalError> {
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            values.push(self.eval_expr_in(item)?);
        }
        Ok(values)
    }

    /// Оборачивает вычисленный список элементов в [`EvalValue::List`].
    fn eval_list_in(&mut self, items: &[Expr]) -> Result<EvalValue, EvalError> {
        self.eval_list_items(items).map(EvalValue::List)
    }

    /// Вычисляет поля записи в детерминированный [`BTreeMap`].
    fn eval_record_in(&mut self, fields: &[(String, Expr)]) -> Result<EvalValue, EvalError> {
        let mut map = BTreeMap::new();
        for (key, value_expr) in fields {
            map.insert(key.clone(), self.eval_expr_in(value_expr)?);
        }
        Ok(EvalValue::Map(map))
    }

    /// Вычисляет операцию индексации коллекции или словаря.
    fn eval_index_in(
        &mut self,
        target: &Expr,
        index: &Expr,
        span: Span,
    ) -> Result<EvalValue, EvalError> {
        let target_val = self.eval_expr_in(target)?;
        let index_val = self.eval_expr_in(index)?;
        expr::index_value(&target_val, &index_val, span)
    }

    /// Делегирует листовые выражения (литералы, переменные, `$(...)`) в [`expr::eval_expr`].
    fn eval_leaf_expr(&mut self, expr: &Expr) -> Result<EvalValue, EvalError> {
        let mut ctx = ExprContext {
            scope: &self.scope,
            executor: &mut self.executor,
            hooks: &mut self.hooks,
            unset_var_is_error: self.config.unset_var_is_error,
            max_subst_bytes: self.config.max_subst_bytes,
        };
        expr::eval_expr(expr, &mut ctx)
    }

    /// Создаёт ошибку недопустимого перехода управления (`break`/`continue`/`return`).
    pub(crate) fn invalid_cf_err(&self, message: &str, span: Span) -> EvalError {
        EvalError::new(
            EvalErrorCode::InvalidControlFlow,
            EvalErrorKind::ControlFlow,
            message,
            span,
        )
    }
}

/// Удобная точка входа для одноразового исполнения программы AST.
pub fn evaluate_program<E: CommandExecutor, H: EvalHooks>(
    program: &Program,
    executor: E,
    hooks: H,
    config: EvalConfig,
) -> Result<EvalValue, EvalError> {
    let mut evaluator = Evaluator::new(executor, hooks, config);
    evaluator.eval_program(program)
}

/// Формирует ошибку несовпадения количества аргументов при вызове функции.
fn arity_err(name: &str, expected: usize, actual: usize, span: Span) -> EvalError {
    EvalError::new(
        EvalErrorCode::ArityMismatch,
        EvalErrorKind::Runtime,
        format!("функция '{name}' ожидает {expected} аргументов, получено {actual}"),
        span,
    )
}
