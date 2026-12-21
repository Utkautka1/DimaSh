//! Выполнение циклов `for` и `while` с изоляцией `break` / `continue` / `return`.
//!
//! Каждая итерация выполняется в собственном лексическом кадре, чтобы
//! локальные переменные тела цикла не утекали между итерациями и наружу.

use dimash_syntax::{ForStmt, Span, WhileStmt};

use crate::error::{EvalError, EvalErrorCode, EvalErrorKind};
use crate::executor::CommandExecutor;
use crate::hooks::EvalHooks;
use crate::value::EvalValue;

use super::{ControlFlow, Evaluator};

impl<E: CommandExecutor, H: EvalHooks> Evaluator<E, H> {
    /// Выполняет цикл `for var in iter { ... }` по списку или символам строки.
    pub(crate) fn eval_for(&mut self, for_stmt: &ForStmt) -> Result<ControlFlow, EvalError> {
        let iter_val = self.eval_expr_in(&for_stmt.iter)?;
        let items = collect_for_items(iter_val, for_stmt.iter.span())?;
        let mut last = EvalValue::Null;
        for item in items {
            match self.run_for_iteration(&for_stmt.var, item, &for_stmt.body.stmts)? {
                LoopStep::Continue(val) => last = val,
                LoopStep::Break => break,
                LoopStep::Return(val) => return Ok(ControlFlow::Return(val)),
            }
        }
        Ok(ControlFlow::Normal(last))
    }

    /// Выполняет одну итерацию `for`, связывая переменную цикла в новом кадре.
    fn run_for_iteration(
        &mut self,
        var: &str,
        item: EvalValue,
        stmts: &[dimash_syntax::Stmt],
    ) -> Result<LoopStep, EvalError> {
        self.scope.push_frame();
        self.scope.define_local(var.to_owned(), item);
        let cf = self.eval_block_body(stmts);
        self.scope.pop_frame();
        Ok(classify_loop_flow(cf?))
    }

    /// Выполняет цикл с предусловием `while condition { ... }`.
    pub(crate) fn eval_while(&mut self, while_stmt: &WhileStmt) -> Result<ControlFlow, EvalError> {
        let mut last = EvalValue::Null;
        while self.eval_expr_in(&while_stmt.condition)?.is_truthy() {
            let cf = self.eval_block(&while_stmt.body)?;
            match classify_loop_flow(cf) {
                LoopStep::Continue(val) => last = val,
                LoopStep::Break => break,
                LoopStep::Return(val) => return Ok(ControlFlow::Return(val)),
            }
        }
        Ok(ControlFlow::Normal(last))
    }
}

/// Внутренний исход одной итерации цикла для упрощения ветвлений.
enum LoopStep {
    /// Перейти к следующей итерации, сохранив последнее значение.
    Continue(EvalValue),
    /// Немедленно завершить цикл.
    Break,
    /// Пробросить `return` из окружающей функции.
    Return(EvalValue),
}

/// Преобразует результат тела цикла в решение для следующего шага.
fn classify_loop_flow(cf: ControlFlow) -> LoopStep {
    match cf {
        ControlFlow::Normal(val) => LoopStep::Continue(val),
        ControlFlow::Continue => LoopStep::Continue(EvalValue::Null),
        ControlFlow::Break => LoopStep::Break,
        ControlFlow::Return(val) => LoopStep::Return(val),
    }
}

/// Извлекает последовательность элементов для `for` из списка или строки.
fn collect_for_items(value: EvalValue, span: Span) -> Result<Vec<EvalValue>, EvalError> {
    match value {
        EvalValue::List(items) => Ok(items),
        EvalValue::Str(text) => Ok(text
            .chars()
            .map(|c| EvalValue::Str(c.to_string()))
            .collect()),
        other => Err(EvalError::new(
            EvalErrorCode::TypeMismatch,
            EvalErrorKind::Type,
            format!(
                "нельзя итерироваться по значению типа {}",
                other.type_name()
            ),
            span,
        )),
    }
}
