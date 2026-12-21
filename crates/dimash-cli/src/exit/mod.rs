//! Коды завершения CLI, согласованные с POSIX и типизированными ошибками.

/// Возвращает стабильный shell-status, ограниченный диапазоном `0..=255`.
pub fn normalize(status: i32) -> u8 {
    u8::try_from(status.rem_euclid(256)).unwrap_or(1)
}

/// Отображает ошибки CLI/синтаксиса и сохраняет код внешней команды.
pub fn from_eval(error: &dimash_eval::EvalError) -> u8 {
    normalize(error.exit_code)
}

/// Возвращает статус аргументной ошибки.
pub const fn usage_error() -> u8 {
    2
}
