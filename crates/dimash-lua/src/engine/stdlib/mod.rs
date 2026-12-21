//! Стандартная библиотека Lua для `dimash-lua`.
//!
//! Модуль регистрирует базовые глобальные функции и таблицы `string`, `table`,
//! `math`, `os`, `io`. Функции `pcall` и `xpcall` подключаются отдельно внутри
//! `LuaVm`, чтобы не создавать циклическую зависимость между `stdlib` и `vm`.

pub mod core;
pub mod math;
pub mod os_io;
pub mod string;
pub mod table;

use std::sync::{Arc, Mutex};

use crate::engine::value::{LuaTable, LuaValue};

/// Общий потокобезопасный приёмник вывода для `print` и `io.write`.
pub type OutputSinkCell = Arc<Mutex<Option<Arc<Mutex<Vec<u8>>>>>>;

/// Устанавливает стандартную библиотеку Lua в переданную таблицу глобалов.
///
/// Вывод `print` и `io.write` по умолчанию направляется в `stdout`.
pub fn install_stdlib(globals: &mut LuaTable) {
    let sink: OutputSinkCell = Arc::new(Mutex::new(None));
    install_stdlib_with_sink(globals, sink);
}

/// Устанавливает стандартную библиотеку с разделяемым приёмником вывода.
///
/// Разделяемая ячейка позволяет `LuaVm::set_output_sink` перенаправлять вывод
/// без повторной регистрации `print` и `io.write`.
pub fn install_stdlib_with_sink(globals: &mut LuaTable, sink: OutputSinkCell) {
    core::install(globals, Arc::clone(&sink));
    globals.set_str("string", LuaValue::Table(string::build_table()));
    globals.set_str("table", LuaValue::Table(table::build_table()));
    globals.set_str("math", LuaValue::Table(math::build_table()));
    globals.set_str("os", LuaValue::Table(os_io::build_os_table()));
    globals.set_str("io", LuaValue::Table(os_io::build_io_table(sink)));
}

/// Записывает байты в настроенный приёмник или в стандартный вывод.
pub(crate) fn write_output(sink: &OutputSinkCell, data: &[u8]) {
    let target = sink
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if let Some(buf) = target {
        buf.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend_from_slice(data);
        return;
    }
    let _ = std::io::Write::write_all(&mut std::io::stdout(), data);
}
