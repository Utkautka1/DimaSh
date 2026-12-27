//! Изолированный POSIX/Linux runtime командного интерпретатора `dimash`.
//!
//! Отвечает за низкоуровневое исполнение процессов, управление файловыми
//! дескрипторами, конвейеры, job control, сигналы, кэш `PATH` и встроенные
//! команды (`builtins`):
//! - **0 внешних зависимостей**: только `std` и минимальные прямые `extern "C"`
//!   привязки к системному `libc` внутри модуля [`sys`];
//! - каждый `unsafe`-блок локализован и снабжён `// SAFETY:` комментарием;
//! - **0** `unwrap()` / `expect()` / `panic!()` в продакшн-коде;
//! - все функции и методы декомпозированы (≤ 25 строк, SRP);
//! - отсутствие утечек `fd`: `O_CLOEXEC` по умолчанию, RAII [`fd::OwnedFd`] и
//!   [`fd::FdRestoreGuard`];
//! - полная Lua-кастомизация через trait-хуки [`hooks::RuntimeHooks`] без
//!   циклической зависимости от `dimash-lua`.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod builtin;
pub mod error;
pub mod fd;
pub mod hooks;
pub mod job;
pub mod path_cache;
pub mod pipeline;
pub mod process;
pub mod signal;
pub mod sys;

pub use builtin::{
    BuiltinContext, BuiltinEnv, BuiltinOutcome, BuiltinRegistry, InMemoryEnv,
    MAX_INLINE_PIPE_BYTES, MetaPorts, NoopMetaPorts, format_printf,
};
pub use error::{RuntimeError, RuntimeErrorKind};
pub use fd::{FdRestoreGuard, OwnedFd, Redirect, RedirectKind, RedirectTarget, count_open_fds};
pub use hooks::{ExecContext, NoopRuntimeHooks, PostExecContext, RuntimeHooks};
pub use job::{Job, JobId, JobState, JobTable, TtyGuard};
pub use path_cache::PathCache;
pub use pipeline::{PipelineResult, PipelineSpec, PipelineStage, StageStatus, run_pipeline};
pub use process::{
    ExitStatus, ProcessLaunch, ProcessOutput, ProcessSpec, run_process, spawn_background,
};
pub use signal::{SignalController, SignalFlags};
