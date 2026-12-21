//! Вычислитель AST и строгая модель выполнения командного интерпретатора `dimash`.
//!
//! Отвечает за исполнение синтаксического дерева [`dimash_syntax::Program`]
//! с предсказуемой семантикой:
//! - `#![forbid(unsafe_code)]`: ни одной небезопасной операции;
//! - отсутствие `unwrap()` / `expect()` / `panic!()` в продакшн-коде;
//! - никаких прямых системных вызовов процессов: все внешние команды проходят
//!   через trait [`CommandExecutor`], поэтому крейт полностью тестируется на моках;
//! - строгая модель ошибок (ненулевой статус по умолчанию прерывает блок);
//! - лексическая изоляция областей видимости (`let` не утекает, `export` явный);
//! - жёсткие лимиты глубины рекурсии (`MAX_CALL_DEPTH`), алиасов (`MAX_ALIAS_DEPTH`)
//!   и размера подстановки вывода (`MAX_SUBST_BYTES`);
//! - полная расширяемость через trait-хуки [`EvalHooks`] с no-op реализацией.

#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod alias;
pub mod control;
pub mod error;
pub mod executor;
pub mod expand;
pub mod expr;
pub mod func;
pub mod hooks;
pub mod legacy;
pub mod scope;
pub mod value;

pub use alias::{AliasTable, MAX_ALIAS_DEPTH};
pub use control::{ControlFlow, EvalConfig, Evaluator, evaluate_program};
pub use error::{EvalError, EvalErrorCode, EvalErrorKind, StackFrame, format_eval_error};
pub use executor::{
    CommandExecutor, CommandOutput, CommandRequest, CommandStateUpdate, RedirectSpec,
    RedirectSpecKind, RedirectSpecTarget,
};
pub use expand::{MAX_SUBST_BYTES, expand_word, expand_word_to_args};
pub use expr::eval_expr;
pub use func::{CallDepthGuard, FunctionDef, FunctionTable, MAX_CALL_DEPTH};
pub use hooks::{EvalHooks, NoopEvalHooks};
pub use legacy::{LEGACY_SHELL_PATH, run_legacy_sh};
pub use scope::{EnvDiff, ScopeFrame, ScopeStack};
pub use value::EvalValue;
