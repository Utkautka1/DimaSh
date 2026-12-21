//! Встроенные команды работы с переменными окружения и алиасами.

use crate::builtin::{BuiltinContext, BuiltinOutcome};
use crate::error::RuntimeError;

/// Реализация встроенной команды `export [KEY[=VAL] ...]`.
///
/// Без аргументов выводит отсортированный список экспортируемых переменных.
/// При изменении `PATH` сбрасывает кэш исполняемых файлов.
pub(crate) fn cmd_export(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    if args.is_empty() {
        return write_sorted_exports(ctx);
    }
    let mut exit_code = 0;
    for arg in args {
        if !export_one_arg(arg, ctx)? {
            exit_code = 1;
        }
    }
    Ok(BuiltinOutcome::Continue(exit_code))
}

/// Реализация встроенной команды `unset KEY ...`.
pub(crate) fn cmd_unset(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let mut exit_code = 0;
    for name in args {
        if !is_valid_ident(name) {
            writeln!(ctx.stderr, "unset: недопустимое имя переменной: {name}")?;
            exit_code = 1;
            continue;
        }
        ctx.env.unset_var(name);
        if name == "PATH" {
            ctx.path_cache.clear();
        }
    }
    Ok(BuiltinOutcome::Continue(exit_code))
}

/// Реализация встроенной команды `alias [NAME[=VAL] ...]`.
pub(crate) fn cmd_alias(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    if args.is_empty() {
        return write_sorted_aliases(ctx);
    }
    let mut exit_code = 0;
    for arg in args {
        if !process_alias_arg(arg, ctx)? {
            exit_code = 1;
        }
    }
    Ok(BuiltinOutcome::Continue(exit_code))
}

/// Реализация встроенной команды `unalias NAME ...`.
pub(crate) fn cmd_unalias(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    if args.is_empty() {
        writeln!(ctx.stderr, "unalias: не указано имя алиаса")?;
        return Ok(BuiltinOutcome::Continue(1));
    }
    let mut exit_code = 0;
    for name in args {
        if !ctx.env.remove_alias(name) {
            writeln!(ctx.stderr, "unalias: алиас не найден: {name}")?;
            exit_code = 1;
        }
    }
    Ok(BuiltinOutcome::Continue(exit_code))
}

/// Выводит все экспортированные переменные в отсортированном порядке.
fn write_sorted_exports(ctx: &mut BuiltinContext<'_>) -> Result<BuiltinOutcome, RuntimeError> {
    let mut pairs = ctx.env.list_exported();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    for (key, value) in pairs {
        writeln!(ctx.stdout, "{key}={value}")?;
    }
    Ok(BuiltinOutcome::Continue(0))
}

/// Обрабатывает один аргумент `export` (`KEY=VAL` или `KEY`).
fn export_one_arg(arg: &str, ctx: &mut BuiltinContext<'_>) -> Result<bool, RuntimeError> {
    let (key, value_opt) = match arg.split_once('=') {
        Some((k, v)) => (k, Some(v)),
        None => (arg, None),
    };
    if !is_valid_ident(key) {
        writeln!(ctx.stderr, "export: недопустимое имя переменной: {key}")?;
        return Ok(false);
    }
    if let Some(val) = value_opt {
        ctx.env.set_exported(key.to_string(), val.to_string());
    } else if let Some(existing) = ctx.env.get_var(key).map(str::to_string) {
        ctx.env.set_exported(key.to_string(), existing);
    }
    if key == "PATH" {
        ctx.path_cache.clear();
    }
    Ok(true)
}

/// Выводит все алиасы в отсортированном порядке.
fn write_sorted_aliases(ctx: &mut BuiltinContext<'_>) -> Result<BuiltinOutcome, RuntimeError> {
    let mut pairs = ctx.env.list_aliases();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, value) in pairs {
        writeln!(ctx.stdout, "{name}='{value}'")?;
    }
    Ok(BuiltinOutcome::Continue(0))
}

/// Обрабатывает один аргумент `alias` (`NAME=VAL` или просмотр `NAME`).
fn process_alias_arg(arg: &str, ctx: &mut BuiltinContext<'_>) -> Result<bool, RuntimeError> {
    if let Some((name, value)) = arg.split_once('=') {
        if name.is_empty() {
            writeln!(ctx.stderr, "alias: пустое имя алиаса")?;
            return Ok(false);
        }
        ctx.env.set_alias(name.to_string(), value.to_string());
        return Ok(true);
    }
    let found = ctx.env.list_aliases().into_iter().find(|(k, _)| k == arg);
    match found {
        Some((name, value)) => {
            writeln!(ctx.stdout, "{name}='{value}'")?;
            Ok(true)
        }
        None => {
            writeln!(ctx.stderr, "alias: алиас не найден: {arg}")?;
            Ok(false)
        }
    }
}

/// Проверяет POSIX-совместимость имени переменной окружения.
fn is_valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}
