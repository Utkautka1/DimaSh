//! Нативная Lua-VM и адаптеры, дающие пользователю полный контроль над `dimash`.
//!
//! Пользовательский конфиг загружается лениво; проектные конфиги проходят
//! проверку доверия до исполнения. VM не использует сторонние библиотеки.

#![forbid(unsafe_code)]

pub mod api;
pub mod bridge;
pub mod engine;
pub mod error;
pub mod loader;
pub mod timeout;

pub use engine::vm::LuaVm;
pub use error::{LuaError, LuaErrorCode, LuaResult};
