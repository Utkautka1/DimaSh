//! Библиотеки `os` и `io` стандартной библиотеки Lua.
//!
//! Ограничений-песочниц нет: `os.getenv` читает реальное окружение процесса,
//! `io.write` пишет в настроенный приёмник вывода (или `stdout`).

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::engine::value::{LuaTable, LuaValue};
use crate::error::LuaResult;

use super::{OutputSinkCell, write_output};

/// Точка отсчёта для монотонных часов `os.clock`.
fn process_start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Собирает таблицу `os` с функциями `getenv`, `clock`, `time`, `date`.
pub fn build_os_table() -> Arc<Mutex<LuaTable>> {
    let mut t = LuaTable::new();
    t.set_str("getenv", LuaValue::from_native("os.getenv", fn_getenv));
    t.set_str("clock", LuaValue::from_native("os.clock", fn_clock));
    t.set_str("time", LuaValue::from_native("os.time", fn_time));
    t.set_str("date", LuaValue::from_native("os.date", fn_date));
    Arc::new(Mutex::new(t))
}

/// Собирает таблицу `io` с функцией `write`.
pub fn build_io_table(sink: OutputSinkCell) -> Arc<Mutex<LuaTable>> {
    let mut t = LuaTable::new();
    t.set_str(
        "write",
        LuaValue::from_native("io.write", move |args| fn_io_write(&sink, args)),
    );
    Arc::new(Mutex::new(t))
}

/// Возвращает значение переменной окружения или `nil` (`os.getenv`).
fn fn_getenv(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let Some(name) = args.first().and_then(LuaValue::as_str) else {
        return Ok(vec![LuaValue::Nil]);
    };
    let val = std::env::var(name)
        .map(LuaValue::Str)
        .unwrap_or(LuaValue::Nil);
    Ok(vec![val])
}

/// Возвращает прошедшие секунды с первого вызова `os.clock`.
fn fn_clock(_args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let secs = process_start().elapsed().as_secs_f64();
    Ok(vec![LuaValue::Float(secs)])
}

/// Возвращает текущее время Unix в секундах (`os.time`).
fn fn_time(_args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Ok(vec![LuaValue::Int(secs)])
}

/// Возвращает базовую строку даты/времени в формате ISO-подобной метки UTC.
fn fn_date(args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let epoch = args
        .get(1)
        .and_then(LuaValue::as_i64)
        .unwrap_or_else(current_epoch_secs);
    Ok(vec![LuaValue::Str(format_utc_iso(epoch))])
}

/// Возвращает текущее Unix-время в секундах.
fn current_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Преобразует Unix-секунды в строку `YYYY-MM-DDTHH:MM:SSZ` без внешних крейтов.
fn format_utc_iso(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m, s) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    let (y, mo, d) = civil_from_days(days);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// Переводит число дней от эпохи 1970-01-01 в календарную дату `(год, месяц, день)`.
///
/// Используется алгоритм Говарда Хиннанта (civil_from_days) для точного расчёта
/// високосных лет без зависимостей.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m, d)
}

/// Пишет строковые представления всех аргументов без разделителей (`io.write`).
fn fn_io_write(sink: &OutputSinkCell, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    for arg in args {
        let text = arg.to_lua_string();
        write_output(sink, text.as_bytes());
    }
    Ok(Vec::new())
}
