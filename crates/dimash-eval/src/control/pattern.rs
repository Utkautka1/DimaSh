//! Сопоставление с образцом `match` с поддержкой guard-условий и деструктуризации.
//!
//! Привязки переменных из шаблона действуют исключительно в кадре совпавшей
//! ветки, чтобы не загрязнять окружающую область видимости при неудачном guard.

use dimash_syntax::{MatchArm, MatchStmt, Pattern};

use crate::error::EvalError;
use crate::executor::CommandExecutor;
use crate::hooks::EvalHooks;
use crate::value::{EvalValue, ops};

use super::{ControlFlow, Evaluator};

impl<E: CommandExecutor, H: EvalHooks> Evaluator<E, H> {
    /// Выполняет инструкцию `match`, выбирая первую совпавшую ветку.
    pub(crate) fn eval_match(&mut self, match_stmt: &MatchStmt) -> Result<ControlFlow, EvalError> {
        let subject = self.eval_expr_in(&match_stmt.subject)?;
        for arm in &match_stmt.arms {
            if let Some(result) = self.try_match_arm(arm, &subject)? {
                return Ok(result);
            }
        }
        Ok(ControlFlow::Normal(EvalValue::Null))
    }

    /// Проверяет одну ветку `match` и исполняет её тело при совпадении и истинном guard.
    fn try_match_arm(
        &mut self,
        arm: &MatchArm,
        subject: &EvalValue,
    ) -> Result<Option<ControlFlow>, EvalError> {
        let mut bindings = Vec::new();
        if !self.match_pattern(&arm.pattern, subject, &mut bindings)? {
            return Ok(None);
        }
        self.scope.push_frame();
        for (name, val) in bindings {
            self.scope.define_local(name, val);
        }
        let result = self.run_arm_if_guard_passes(arm);
        self.scope.pop_frame();
        result
    }

    /// Проверяет необязательный guard и при успехе выполняет тело ветки.
    fn run_arm_if_guard_passes(
        &mut self,
        arm: &MatchArm,
    ) -> Result<Option<ControlFlow>, EvalError> {
        if let Some(guard) = &arm.guard {
            if !self.eval_expr_in(guard)?.is_truthy() {
                return Ok(None);
            }
        }
        self.eval_block_body(&arm.body.stmts).map(Some)
    }

    /// Рекурсивно проверяет совпадение шаблона со значением и собирает привязки.
    fn match_pattern(
        &mut self,
        pattern: &Pattern,
        value: &EvalValue,
        bindings: &mut Vec<(String, EvalValue)>,
    ) -> Result<bool, EvalError> {
        match pattern {
            Pattern::Wildcard { .. } => Ok(true),
            Pattern::Binding { name, .. } => {
                bindings.push((name.clone(), value.clone()));
                Ok(true)
            }
            Pattern::Literal { value: expr, .. } => {
                let expected = self.eval_expr_in(expr)?;
                Ok(ops::eval_eq(value, &expected))
            }
            Pattern::List { items, .. } => self.match_list_pattern(items, value, bindings),
        }
    }

    /// Деструктурирует список с проверкой точного совпадения длины.
    fn match_list_pattern(
        &mut self,
        patterns: &[Pattern],
        value: &EvalValue,
        bindings: &mut Vec<(String, EvalValue)>,
    ) -> Result<bool, EvalError> {
        let EvalValue::List(values) = value else {
            return Ok(false);
        };
        if patterns.len() != values.len() {
            return Ok(false);
        }
        for (pat, val) in patterns.iter().zip(values.iter()) {
            if !self.match_pattern(pat, val, bindings)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
