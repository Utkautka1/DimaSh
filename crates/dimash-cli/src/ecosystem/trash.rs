//! Политика `trash`-подсказок для опасных команд `rm`.
//!
//! Не подменяет `rm` молча: формирует явную подсказку с эквивалентной командой
//! `dimaster trash -- <цели>`, если модуль `trash` включён и политика не `Off`.

use super::caps::{EcosystemCaps, EcosystemModule, TrashPolicy};

/// Возвращает текст подсказки `dimaster trash` для опасного `rm`, если применимо.
pub fn trash_hint_for_command(line: &str, caps: &EcosystemCaps) -> Option<String> {
    if !caps.has(EcosystemModule::Trash) || caps.trash_policy() == TrashPolicy::Off {
        return None;
    }
    let targets = dangerous_rm_targets(line)?;
    if targets.is_empty() {
        return None;
    }
    let joined = targets.join(" ");
    Some(format!(
        "подсказка: для безопасного удаления в корзину используйте `dimaster trash -- {joined}`"
    ))
}

/// Проверяет, содержит ли строка потенциально опасный вызов `rm`.
pub fn is_dangerous_rm(line: &str) -> bool {
    dangerous_rm_targets(line).is_some()
}

fn dangerous_rm_targets(line: &str) -> Option<Vec<String>> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let (&cmd, args) = tokens.split_first()?;
    if cmd != "rm" && !cmd.ends_with("/rm") {
        return None;
    }
    let (recursive, force, targets) = scan_rm_args(args);
    let has_critical = targets.iter().any(|t| is_critical_target(t));
    if (recursive && force) || has_critical {
        return Some(targets);
    }
    None
}

fn scan_rm_args(args: &[&str]) -> (bool, bool, Vec<String>) {
    let mut recursive = false;
    let mut force = false;
    let mut after_sep = false;
    let mut targets = Vec::new();
    for &arg in args {
        if !after_sep && arg == "--" {
            after_sep = true;
            continue;
        }
        if !after_sep && arg.starts_with('-') && arg.len() > 1 {
            recursive |= has_flag(arg, 'r', "--recursive");
            force |= has_flag(arg, 'f', "--force");
            continue;
        }
        targets.push(arg.to_owned());
    }
    (recursive, force, targets)
}

fn has_flag(arg: &str, short: char, long: &str) -> bool {
    if arg == long {
        return true;
    }
    if arg.starts_with("--") {
        return false;
    }
    let lower = arg.to_ascii_lowercase();
    lower.chars().skip(1).any(|ch| ch == short)
}

fn is_critical_target(target: &str) -> bool {
    matches!(target, "/" | "/*" | "~" | "$HOME" | "." | "..")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::ecosystem::EcosystemConfig;

    #[test]
    fn suggests_trash_for_rm_rf_and_critical_paths() {
        let caps = EcosystemCaps::with_bin(
            Some(PathBuf::from("/bin/true")),
            EcosystemConfig::default(),
            true,
        );
        let hint = trash_hint_for_command("rm -rf build dist", &caps).unwrap_or_default();
        assert!(hint.contains("dimaster trash -- build dist"));
        assert!(is_dangerous_rm("rm /"));
        assert!(!is_dangerous_rm("rm temp.txt"));
        assert!(!is_dangerous_rm("ls -la"));
    }

    #[test]
    fn respects_trash_policy_off() {
        let cfg = EcosystemConfig {
            trash_policy: TrashPolicy::Off,
            ..EcosystemConfig::default()
        };
        let caps = EcosystemCaps::with_bin(Some(PathBuf::from("/bin/true")), cfg, true);
        assert!(trash_hint_for_command("rm -rf build", &caps).is_none());
    }
}
