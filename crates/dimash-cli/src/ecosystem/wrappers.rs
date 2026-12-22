//! Обёртки интерактивных команд поверх `dimaster` с автоматическим fallback.
//!
//! Переписывает только интерактивные вызовы (`capture_stdout == false`), чтобы
//! скрипты, пайпы и `$(...)` сохраняли стандартное поведение системных утилит.

use super::caps::{EcosystemCaps, EcosystemModule};

/// Результат разрешения команды через слой экосистемы.
pub type ResolvedCommand = (String, Vec<String>, Vec<(String, String)>);

/// Подбирает нативную подкоманду `dimaster` для интерактивного запуска.
///
/// Возвращает `None`, если команда не относится к экосистеме или нужный модуль
/// отключён / `dimaster` не найден (тогда вызывается `pretty.rs` или система).
pub fn resolve_ecosystem_command(
    name: &str,
    args: &[String],
    capture_stdout: bool,
    caps: &EcosystemCaps,
) -> Option<ResolvedCommand> {
    if capture_stdout {
        return None;
    }
    let bin = caps.dimaster_bin()?.to_string_lossy().into_owned();
    if let Some(sub) = pretty_subcommand(name, args, caps) {
        return Some(wrap_subcommand(bin, sub, args));
    }
    if let Some(sub) = tui_subcommand(name, args, caps) {
        return Some(wrap_subcommand(bin, sub, args));
    }
    None
}

fn pretty_subcommand(name: &str, args: &[String], caps: &EcosystemCaps) -> Option<&'static str> {
    if !caps.has(EcosystemModule::Pretty) {
        return None;
    }
    let has_flags = args.iter().any(|arg| arg.starts_with('-') && arg != "-");
    match name {
        "find" | "search" if !has_flags && !args.is_empty() => Some(static_sub(name)),
        "tree" if !has_flags => Some("tree"),
        "list" if !has_flags => Some("list"),
        "show" if !has_flags && !args.is_empty() => Some("show"),
        "changes" if !has_flags => Some("changes"),
        "pack" | "unpack" if !args.is_empty() => Some(static_sub(name)),
        _ => None,
    }
}

fn tui_subcommand(name: &str, args: &[String], caps: &EcosystemCaps) -> Option<&'static str> {
    if !caps.has(EcosystemModule::Tui) {
        return None;
    }
    match name {
        "docker" if args.is_empty() => Some("docker"),
        "top" | "mon" if args.is_empty() => Some("top"),
        "icat" if caps.is_inside_dimaster() && !args.is_empty() => Some("icat"),
        _ => None,
    }
}

fn static_sub(name: &str) -> &'static str {
    match name {
        "find" => "find",
        "search" => "search",
        "pack" => "pack",
        "unpack" => "unpack",
        _ => name_fallback(),
    }
}

const fn name_fallback() -> &'static str {
    ""
}

fn wrap_subcommand(bin: String, subcommand: &str, args: &[String]) -> ResolvedCommand {
    let mut out = Vec::with_capacity(args.len() + 1);
    out.push(subcommand.to_owned());
    out.extend_from_slice(args);
    (bin, out, Vec::new())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::ecosystem::EcosystemConfig;

    #[test]
    fn maps_pretty_and_tui_commands_when_enabled() {
        let caps = EcosystemCaps::with_bin(
            Some(PathBuf::from("/usr/bin/dimaster")),
            EcosystemConfig::default(),
            true,
        );
        let tree = resolve_ecosystem_command("tree", &["src".into()], false, &caps);
        assert_eq!(
            tree.map(|(cmd, args, _)| (cmd, args)),
            Some((
                "/usr/bin/dimaster".to_owned(),
                vec!["tree".to_owned(), "src".to_owned()]
            ))
        );

        let docker = resolve_ecosystem_command("docker", &[], false, &caps);
        assert_eq!(
            docker.map(|(_, args, _)| args),
            Some(vec!["docker".to_owned()])
        );

        let icat = resolve_ecosystem_command("icat", &["a.png".into()], false, &caps);
        assert_eq!(
            icat.map(|(_, args, _)| args),
            Some(vec!["icat".to_owned(), "a.png".to_owned()])
        );
    }

    #[test]
    fn skips_wrap_when_capturing_or_flags_or_outside_dimaster() {
        let caps = EcosystemCaps::with_bin(
            Some(PathBuf::from("/usr/bin/dimaster")),
            EcosystemConfig::default(),
            false,
        );
        assert!(resolve_ecosystem_command("tree", &[], true, &caps).is_none());
        assert!(resolve_ecosystem_command("find", &["-name".into()], false, &caps).is_none());
        assert!(resolve_ecosystem_command("docker", &["ps".into()], false, &caps).is_none());
        assert!(resolve_ecosystem_command("icat", &["a.png".into()], false, &caps).is_none());
    }
}
