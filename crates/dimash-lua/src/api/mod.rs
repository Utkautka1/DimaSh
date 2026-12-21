//! Публичные биндинги и хранение пользовательских хуков `dimash.*`.
//!
//! Реализация отделяет регистрацию Lua-функций от адаптеров отдельных
//! подсистем, поэтому конфиг может менять хуки без повторной компиляции.

mod eval_runtime;
mod registry;

pub use eval_runtime::LuaHookAdapter;
pub use registry::{HookRegistry, table_field};

pub mod data_history;
pub use data_history::{LuaDataHooks, LuaHistoryHooks};

mod context_line;
pub use context_line::{LuaContextHooks, LuaLineHooks};

mod syntax;
pub use syntax::LuaHintProvider;
