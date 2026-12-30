//! Сборка и разделение многострочного приглашения командной строки.
//!
//! Приоритет источников промпта: пользовательский Lua-провайдер -> нативный
//! `dimaster prompt` (через `EcosystemCaps`) -> встроенный цветной fallback.

mod git;

use std::path::{Path, PathBuf};
use std::process::Command;

use dimash_line::{PromptContext, PromptEngine};

use self::git::read_git_branch;
use crate::ecosystem::EcosystemModule;
use crate::runner::ShellSession;

/// Разделяет многострочный промпт на заголовок (пишется 1 раз) и активную строку ввода.
pub(super) fn resolve_prompt_parts(
    context: &PromptContext,
    duration_ms: u64,
    session: &ShellSession,
) -> (String, String) {
    let full = render_prompt(context, duration_ms, session);
    split_multiline_prompt(&full)
}

fn split_multiline_prompt(full: &str) -> (String, String) {
    let normalized = full.replace("\r\n", "\n");
    let Some((head, tail)) = normalized.rsplit_once('\n') else {
        return (String::new(), normalized);
    };
    let mut header = head.replace('\n', "\r\n");
    header.push_str("\r\n");
    (header, tail.to_owned())
}

fn render_prompt(context: &PromptContext, duration_ms: u64, session: &ShellSession) -> String {
    if let Some(provider) = session.prompt_provider() {
        let rendered = PromptEngine::default().render(context, Some(provider));
        if !rendered.used_fallback && !rendered.text.is_empty() {
            return rendered.text;
        }
    }
    if session.ecosystem().has(EcosystemModule::Prompt)
        && let Some(bin) = session.ecosystem().dimaster_bin()
        && let Some(native) = run_dimaster_prompt(bin, context.last_exit_code, duration_ms)
    {
        return native;
    }
    format_colored_default_prompt(context, session.ecosystem().has(EcosystemModule::Theme))
}

/// Вызывает нативный `dimaster prompt` (замена starship из DimaSter), если установлен.
fn run_dimaster_prompt(bin: &Path, exit_code: i32, duration_ms: u64) -> Option<String> {
    let mut cmd = Command::new(bin);
    cmd.args(["prompt", "--shell", "fish", "--status"])
        .arg(exit_code.to_string());
    if duration_ms > 0 {
        cmd.args(["--duration", &duration_ms.to_string()]);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    (!text.is_empty()).then_some(text)
}

/// Красивый промпт по умолчанию с Nerd Font иконками и git-веткой (без spawn `git`).
fn format_colored_default_prompt(ctx: &PromptContext, use_theme: bool) -> String {
    let mut cache = crate::ecosystem::ThemeCache::default();
    let theme = use_theme.then(|| cache.get_or_reload()).flatten();
    let muted = theme_fg(theme, |t| &t.muted, "\x1b[90m");
    let warning = theme_fg(theme, |t| &t.warning, "\x1b[33m");
    let success = theme_fg(theme, |t| &t.success, "\x1b[1;32m");
    let error = theme_fg(theme, |t| &t.error, "\x1b[1;31m");
    let accent = theme_fg(theme, |t| &t.accent, "\x1b[1;34m");
    if ctx.multiline {
        return format!("{muted}...❯\x1b[0m ");
    }
    let cwd = format_short_cwd(&ctx.cwd);
    let git_part = read_git_branch(&ctx.cwd)
        .map(|branch| format!(" {warning}\u{e0a0} {branch}\x1b[0m"))
        .unwrap_or_default();
    let badge = format_prompt_badge(ctx, &accent, &error);
    let arrow = if ctx.last_exit_code == 0 {
        format!("{success}\u{276f}\x1b[0m")
    } else {
        format!("{error}\u{2717} \u{276f}\x1b[0m")
    };
    format!("{badge} {accent}\u{f07b} {cwd}\x1b[0m{git_part} {arrow} ")
}

fn theme_fg(
    theme: Option<&crate::ecosystem::EcosystemTheme>,
    pick: impl FnOnce(&crate::ecosystem::EcosystemTheme) -> &str,
    fallback: &str,
) -> String {
    theme
        .and_then(|t| crate::ecosystem::EcosystemTheme::ansi_fg(pick(t)))
        .unwrap_or_else(|| fallback.to_owned())
}

fn format_prompt_badge(ctx: &PromptContext, accent: &str, error: &str) -> String {
    if ctx.is_prod {
        return format!("{error}[\u{f071} {}!]\x1b[0m", ctx.context_name);
    }
    let user = std::env::var("USER").unwrap_or_else(|_| ctx.context_name.clone());
    format!("{accent}\u{f007} {user}\x1b[0m")
}

fn format_short_cwd(cwd: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && let Ok(rel) = cwd.strip_prefix(&home)
    {
        return if rel.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rel.display())
        };
    }
    cwd.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_multiline_dimaster_prompt_into_header_and_tail() {
        let (head, tail) = split_multiline_prompt("\npill1 pill2\n➜ ");
        assert_eq!(head, "\r\npill1 pill2\r\n");
        assert_eq!(tail, "➜ ");
    }
}
