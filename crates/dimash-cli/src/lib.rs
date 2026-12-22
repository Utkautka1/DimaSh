//! Сборка библиотек `dimash` в CLI, REPL и интерпретатор скриптов.

pub mod args;
pub mod ecosystem;
pub mod editor;
pub mod exit;
pub mod runner;
pub mod wiring;

pub use args::{CliArgs, CliError, RunMode, parse_args};
pub use runner::run;
