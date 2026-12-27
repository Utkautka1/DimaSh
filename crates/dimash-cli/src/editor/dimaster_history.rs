//! Интеграция с нативным TUI истории DimaSter (`dimaster history`, аналог Atuin).
//!
//! При нажатии `Up` или `Ctrl-R` в интерактивном REPL временно возвращает
//! терминал в cooked mode и открывает `dimaster history search` (он рисует TUI
//! в `stderr` и возвращает выбор в `stdout` префиксом `__DIMASTER_RUN__:` или
//! `__DIMASTER_EDIT__:`). Если бинарник `dimaster` не установлен или завершился
//! с ошибкой, редактор автоматически возвращается к встроенной истории.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use dimash_line::{
    BRACKETED_PASTE_DISABLE, BRACKETED_PASTE_ENABLE, RawModeGuard, UnixTerminalBackend,
};

/// Результат выбора пользователя в нативном TUI истории DimaSter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryChoice {
    /// Немедленно выполнить выбранную команду.
    Run(String),
    /// Поместить выбранную команду в строку редактирования.
    Edit(String),
    /// Закрыть TUI без изменений.
    Cancel,
}

/// Разбирает ответ `stdout` от `dimaster history search`.
pub fn parse_history_selection(stdout: &str) -> HistoryChoice {
    let trimmed = stdout.trim_end_matches(['\r', '\n']);
    if let Some(cmd) = trimmed.strip_prefix("__DIMASTER_RUN__:") {
        return HistoryChoice::Run(cmd.to_owned());
    }
    if let Some(cmd) = trimmed.strip_prefix("__DIMASTER_EDIT__:") {
        return HistoryChoice::Edit(cmd.to_owned());
    }
    HistoryChoice::Cancel
}

/// Открывает нативный `dimaster history search`, если `dimaster` доступен.
///
/// Возвращает `None`, если запуск не удался (в этом случае нужно использовать
/// встроенный поиск/навигацию `dimash`).
pub fn open_dimaster_history(
    raw: &mut RawModeGuard<'_, UnixTerminalBackend>,
    bin: &Path,
    query: &str,
    session_id: &str,
) -> Option<HistoryChoice> {
    let _ = io::Write::write_all(&mut io::stdout(), BRACKETED_PASTE_DISABLE.as_bytes());
    let _ = io::Write::flush(&mut io::stdout());
    let _ = raw.restore();

    let output = Command::new(bin)
        .args([
            "history",
            "search",
            "--query",
            query,
            "--session",
            session_id,
        ])
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .stdout(Stdio::piped())
        .output();

    let _ = raw.reenter();
    let _ = io::Write::write_all(&mut io::stdout(), BRACKETED_PASTE_ENABLE.as_bytes());
    let _ = io::Write::flush(&mut io::stdout());

    let output = output.ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(parse_history_selection(&text))
}

/// Асинхронно (best-effort) записывает выполненную команду в историю DimaSter.
pub fn record_dimaster_history(
    bin: &Path,
    command: &str,
    exit_code: u8,
    duration_ms: u64,
    session_id: &str,
) {
    if command.trim().is_empty() {
        return;
    }
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let _ = Command::new(bin)
        .args([
            "history",
            "record",
            "--cmd",
            command,
            "--cwd",
            &cwd,
            "--exit",
            &exit_code.to_string(),
            "--duration",
            &duration_ms.to_string(),
            "--session",
            session_id,
            "--shell",
            "dimash",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_run_edit_and_cancel_selections() {
        assert_eq!(
            parse_history_selection("__DIMASTER_RUN__:ls -la\n"),
            HistoryChoice::Run("ls -la".to_owned())
        );
        assert_eq!(
            parse_history_selection("__DIMASTER_EDIT__:echo привет\r\n"),
            HistoryChoice::Edit("echo привет".to_owned())
        );
        assert_eq!(parse_history_selection(""), HistoryChoice::Cancel);
        assert_eq!(parse_history_selection("other"), HistoryChoice::Cancel);
    }

    #[test]
    fn preserves_multiline_command_payload() {
        let raw = "__DIMASTER_EDIT__:echo 1\necho 2\n";
        assert_eq!(
            parse_history_selection(raw),
            HistoryChoice::Edit("echo 1\necho 2".to_owned())
        );
    }
}
