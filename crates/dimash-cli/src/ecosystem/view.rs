//! Интерактивный просмотр структурированных данных через `dimaster view`.
//!
//! Передаёт JSON/CSV/TSV-поток в `dimaster view -f <format>` только при прямом
//! интерактивном запуске; в скриптах и пайпах всегда возвращает `false`, чтобы
//! вызывающий код напечатал стандартный текст.

use std::io::Write;
use std::process::{Command, Stdio};

use super::caps::{EcosystemCaps, EcosystemModule};

/// Пробует открыть переданные байты в `dimaster view`, если это уместно.
///
/// Возвращает `true`, если просмотрщик успешно отработал, и `false`, если
/// нужен fallback на обычный вывод в `stdout`.
pub fn maybe_view_data(
    payload: &str,
    format: &str,
    interactive: bool,
    caps: &EcosystemCaps,
) -> bool {
    if !interactive || payload.trim().is_empty() || !caps.has(EcosystemModule::View) {
        return false;
    }
    let Some(bin) = caps.dimaster_bin() else {
        return false;
    };
    let mut child = match Command::new(bin)
        .args(view_args(format))
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(payload.as_bytes());
    }
    child.wait().is_ok_and(|status| status.success())
}

/// Формирует стабильный список аргументов для `dimaster view`.
pub fn view_args(format: &str) -> Vec<String> {
    let normalized = normalize_format(format);
    vec!["view".to_owned(), "-f".to_owned(), normalized.to_owned()]
}

fn normalize_format(format: &str) -> &str {
    match format.trim().to_ascii_lowercase().as_str() {
        "json" | "jsonl" | "ndjson" => "json",
        "tsv" => "tsv",
        _ => "csv",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_view_args_with_normalized_format() {
        assert_eq!(view_args("json"), vec!["view", "-f", "json"]);
        assert_eq!(view_args("JSONL"), vec!["view", "-f", "json"]);
        assert_eq!(view_args("tsv"), vec!["view", "-f", "tsv"]);
        assert_eq!(view_args("unknown"), vec!["view", "-f", "csv"]);
    }

    #[test]
    fn skips_viewer_when_non_interactive_or_disabled() {
        let caps = EcosystemCaps::disabled();
        assert!(!maybe_view_data("[1]", "json", true, &caps));
        assert!(!maybe_view_data("[1]", "json", false, &caps));
        assert!(!maybe_view_data("  ", "json", true, &caps));
    }
}
