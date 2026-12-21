//! Встроенные команды навигации по файловой системе: `cd` и `pwd`.

use std::path::{Path, PathBuf};

use crate::builtin::{BuiltinContext, BuiltinOutcome};
use crate::error::RuntimeError;

/// Реализация встроенной команды `cd [каталог | - | ~]`.
///
/// Обновляет `OLDPWD` и `PWD` в окружении и уведомляет хук
/// [`crate::hooks::RuntimeHooks::on_cd`] после успешного перехода.
pub(crate) fn cmd_cd(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    if args.len() > 1 {
        writeln!(ctx.stderr, "cd: слишком много аргументов")?;
        return Ok(BuiltinOutcome::Continue(1));
    }
    let Some((target, echo_path)) = resolve_cd_target(args, ctx)? else {
        return Ok(BuiltinOutcome::Continue(1));
    };
    apply_directory_change(&target, echo_path, ctx)
}

/// Реализация встроенной команды `pwd`.
pub(crate) fn cmd_pwd(
    _args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let cwd = std::env::current_dir()?;
    writeln!(ctx.stdout, "{}", cwd.display())?;
    Ok(BuiltinOutcome::Continue(0))
}

/// Разрешает аргумент `cd` в целевой путь и признак печати пути (для `cd -`).
fn resolve_cd_target(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<Option<(PathBuf, bool)>, RuntimeError> {
    let raw = match args.first().map(String::as_str) {
        None => return resolve_home_var(ctx, "cd: переменная HOME не задана"),
        Some("-") => return resolve_oldpwd_var(ctx),
        Some(path) => path,
    };
    if let Some(expanded) = expand_tilde(raw, ctx.env.get_var("HOME")) {
        return Ok(Some((expanded, false)));
    }
    if raw == "~" || raw.starts_with("~/") {
        writeln!(ctx.stderr, "cd: переменная HOME не задана")?;
        return Ok(None);
    }
    Ok(Some((PathBuf::from(raw), false)))
}

/// Возвращает путь из `HOME` или пишет ошибку в `stderr`.
fn resolve_home_var(
    ctx: &mut BuiltinContext<'_>,
    err_msg: &str,
) -> Result<Option<(PathBuf, bool)>, RuntimeError> {
    match ctx.env.get_var("HOME") {
        Some(home) => Ok(Some((PathBuf::from(home), false))),
        None => {
            writeln!(ctx.stderr, "{err_msg}")?;
            Ok(None)
        }
    }
}

/// Возвращает путь из `OLDPWD` для `cd -` и включает вывод целевого пути.
fn resolve_oldpwd_var(
    ctx: &mut BuiltinContext<'_>,
) -> Result<Option<(PathBuf, bool)>, RuntimeError> {
    match ctx.env.get_var("OLDPWD") {
        Some(old) => Ok(Some((PathBuf::from(old), true))),
        None => {
            writeln!(ctx.stderr, "cd: переменная OLDPWD не задана")?;
            Ok(None)
        }
    }
}

/// Раскрывает ведущую `~` или `~/...` относительно `HOME`.
fn expand_tilde(raw: &str, home: Option<&str>) -> Option<PathBuf> {
    let home_dir = home?;
    if raw == "~" {
        return Some(PathBuf::from(home_dir));
    }
    let rest = raw.strip_prefix("~/")?;
    Some(PathBuf::from(home_dir).join(rest))
}

/// Выполняет смену рабочего каталога, обновляет `OLDPWD`/`PWD` и зовёт хук.
fn apply_directory_change(
    target: &Path,
    echo_path: bool,
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    if !target.is_dir() {
        writeln!(ctx.stderr, "cd: каталог не найден: {}", target.display())?;
        return Ok(BuiltinOutcome::Continue(1));
    }
    let old_cwd = current_cwd_string(ctx);
    if let Err(err) = std::env::set_current_dir(target) {
        writeln!(ctx.stderr, "cd: {}: {err}", target.display())?;
        return Ok(BuiltinOutcome::Continue(1));
    }
    let new_cwd = current_cwd_string(ctx);
    if echo_path {
        writeln!(ctx.stdout, "{new_cwd}")?;
    }
    ctx.env.set_exported("OLDPWD".to_string(), old_cwd.clone());
    ctx.env.set_exported("PWD".to_string(), new_cwd.clone());
    ctx.hooks.on_cd(&old_cwd, &new_cwd);
    Ok(BuiltinOutcome::Continue(0))
}

/// Возвращает текущий каталог ОС либо значение `PWD` как запасной вариант.
fn current_cwd_string(ctx: &BuiltinContext<'_>) -> String {
    std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| ctx.env.get_var("PWD").unwrap_or_default().to_string())
}
