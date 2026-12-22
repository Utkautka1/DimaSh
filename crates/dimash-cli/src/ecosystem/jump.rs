//! Интеграция команды `z` с нативным `dimaster jump`.
//!
//! При наличии `dimaster` и включённом модуле `jump` пробует `dimaster jump`,
//! а при любом сбое или отсутствии результата автоматически откатывается к
//! встроенному frecency-алгоритму `resolve_z_target`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use dimash_history::HistoryEntry;

use super::caps::{EcosystemCaps, EcosystemModule};
use crate::editor::resolve_z_target;

/// Выбирает целевую директорию для `z [query]` с fallback на историю `dimash`.
pub fn resolve_z_with_ecosystem(
    args: &str,
    history: &[HistoryEntry],
    caps: &EcosystemCaps,
) -> Option<PathBuf> {
    let query = args.trim();
    if query.is_empty() {
        return std::env::var_os("HOME").map(PathBuf::from);
    }
    if caps.has(EcosystemModule::Jump)
        && let Some(bin) = caps.dimaster_bin()
        && let Some(dir) = query_dimaster_jump(bin, query)
    {
        return Some(dir);
    }
    resolve_z_target(query, history)
}

fn query_dimaster_jump(bin: &Path, query: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = query.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }
    let output = Command::new(bin)
        .arg("jump")
        .args(&parts)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .output()
        .ok()?;
    parse_jump_output(output.status.success(), &output.stdout)
}

fn parse_jump_output(success: bool, stdout: &[u8]) -> Option<PathBuf> {
    if !success {
        return None;
    }
    let text = std::str::from_utf8(stdout).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    path.is_dir().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_existing_directory_from_jump_output() {
        let tmp = std::env::temp_dir();
        let line = format!("{}\n", tmp.display());
        assert_eq!(parse_jump_output(true, line.as_bytes()), Some(tmp));
        assert_eq!(parse_jump_output(false, line.as_bytes()), None);
        assert_eq!(parse_jump_output(true, b""), None);
        assert_eq!(
            parse_jump_output(true, b"/nonexistent/dimash-jump-test"),
            None
        );
    }

    #[test]
    fn falls_back_to_builtin_history_when_dimaster_missing() {
        let tmp = std::env::temp_dir();
        let dir = tmp.join(format!("dimash-eco-z-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let dir_s = dir.display().to_string();
        let entries = vec![HistoryEntry {
            id: 1,
            ts: 1,
            cmd: "pwd".to_owned(),
            cwd: dir_s,
            exit_code: 0,
            duration_ms: 1,
            context: "default".to_owned(),
            host: "local".to_owned(),
        }];
        let caps = EcosystemCaps::with_bin(None, super::super::EcosystemConfig::default(), false);
        assert_eq!(
            resolve_z_with_ecosystem("eco-z", &entries, &caps),
            Some(dir.clone())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
