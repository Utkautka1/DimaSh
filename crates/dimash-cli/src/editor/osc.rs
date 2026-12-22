//! Нативная shell-интеграция OSC 133 / OSC 633 для DimaSter, Ghostty и Kitty.
//!
//! Сообщает терминалу границы промпта, запуска и завершения команд вместе с
//! кодом возврата, чтобы работали переходы между командами и статус в UI.

use std::io::{self, Write};

/// Возвращает escape-последовательность начала промпта (`OSC 133;A`).
pub const fn prompt_start_seq() -> &'static str {
    "\x1b]133;A\x07"
}

/// Формирует `OSC 7` с текущим каталогом для вкладок, сплитов и `Ctrl+клик` в DimaSter.
pub fn cwd_seq(cwd: &std::path::Path) -> String {
    let encoded = percent_encode_path(&cwd.to_string_lossy());
    format!("\x1b]7;file://localhost{encoded}\x07")
}

fn percent_encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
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

/// Формирует кликабельную гиперссылку `OSC 8` для DimaSter и совместимых терминалов.
pub fn hyperlink_seq(url: &str, label: &str) -> String {
    let clean_url = sanitize_osc_text(url);
    format!("\x1b]8;;{clean_url}\x1b\\{label}\x1b]8;;\x1b\\")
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

    #[test]
    fn formats_osc_7_with_percent_encoding() {
        let seq = cwd_seq(std::path::Path::new("/home/u/Рабочий стол"));
        assert!(seq.starts_with("\x1b]7;file://localhost/home/u/"));
        assert!(seq.contains("%20"));
        assert!(seq.ends_with('\x07'));
    }

    #[test]
    fn formats_osc_8_hyperlink_with_sanitized_url() {
        let seq = hyperlink_seq("https://example.com/\x07path", "open");
        assert_eq!(
            seq,
            "\x1b]8;;https://example.com/ path\x1b\\open\x1b]8;;\x1b\\"
        );
    }

    #[test]
    fn formats_osc_8_hyperlink_with_sanitized_url() {
        let seq = hyperlink_seq("https://example.com/\x07path", "open");
        assert_eq!(seq, "\x1b]8;;https://example.com/ path\x1b\\open\x1b]8;;\x1b\\");
    }
}
