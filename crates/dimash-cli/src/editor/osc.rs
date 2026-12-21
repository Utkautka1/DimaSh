//! Нативная shell-интеграция OSC 133 / OSC 633 для DimaSter, Ghostty и Kitty.
//!
//! Сообщает терминалу границы промпта, запуска и завершения команд вместе с
//! кодом возврата, чтобы работали переходы между командами и статус в UI.

use std::io::{self, Write};

/// Возвращает escape-последовательность начала промпта (`OSC 133;A`).
pub const fn prompt_start_seq() -> &'static str {
    "\x1b]133;A\x07"
}

/// Формирует `OSC 633;E;<cmd>` + `OSC 133;C` перед выполнением команды.
pub fn preexec_seq(command: &str) -> String {
    let clean = sanitize_osc_text(command);
    format!("\x1b]633;E;{clean}\x07\x1b]133;C\x07")
}

/// Формирует `OSC 133;D;<status>` после завершения команды.
pub fn postexec_seq(exit_status: u8) -> String {
    format!("\x1b]133;D;{exit_status}\x07")
}

/// Удаляет управляющие символы, чтобы пользовательская строка не подменила OSC.
pub fn sanitize_osc_text(raw: &str) -> String {
    raw.chars()
        .map(|ch| {
            if ch.is_control() || ch == ';' {
                ' '
            } else {
                ch
            }
        })
        .collect()
}

/// Пишет OSC-последовательность в `stdout` без паники при ошибках.
pub fn emit(seq: &str) {
    let _ = io::stdout().write_all(seq.as_bytes());
    let _ = io::stdout().flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_osc_133_and_633_sequences() {
        assert_eq!(prompt_start_seq(), "\x1b]133;A\x07");
        assert_eq!(
            preexec_seq("echo hi"),
            "\x1b]633;E;echo hi\x07\x1b]133;C\x07"
        );
        assert_eq!(postexec_seq(130), "\x1b]133;D;130\x07");
    }

    #[test]
    fn sanitizes_control_and_semicolon_bytes_in_preexec() {
        let dirty = "echo\x07\x1b;id\n";
        assert_eq!(sanitize_osc_text(dirty), "echo   id ");
    }
}
