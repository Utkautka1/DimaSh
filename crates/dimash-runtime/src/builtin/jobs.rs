//! Встроенные команды управления задачами: `jobs`, `fg`, `bg`.

use crate::builtin::{BuiltinContext, BuiltinOutcome};
use crate::error::RuntimeError;
use crate::job::{JobId, JobTable};

/// Реализация встроенной команды `jobs`.
pub(crate) fn cmd_jobs(
    _args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    ctx.jobs.reap_background();
    for job in ctx.jobs.list() {
        writeln!(ctx.stdout, "{}", job.format_line())?;
    }
    Ok(BuiltinOutcome::Continue(0))
}

/// Реализация встроенной команды `fg [%id|id]`.
pub(crate) fn cmd_fg(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let Some(id) = resolve_job_id("fg", args, ctx)? else {
        return Ok(BuiltinOutcome::Continue(1));
    };
    let code = ctx.jobs.resume_fg(id)?;
    Ok(BuiltinOutcome::Continue(code))
}

/// Реализация встроенной команды `bg [%id|id]`.
pub(crate) fn cmd_bg(
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<BuiltinOutcome, RuntimeError> {
    let Some(id) = resolve_job_id("bg", args, ctx)? else {
        return Ok(BuiltinOutcome::Continue(1));
    };
    let code = ctx.jobs.resume_bg(id)?;
    Ok(BuiltinOutcome::Continue(code))
}

/// Разрешает идентификатор задачи из аргументов команды либо берёт последнюю.
fn resolve_job_id(
    cmd: &str,
    args: &[String],
    ctx: &mut BuiltinContext<'_>,
) -> Result<Option<JobId>, RuntimeError> {
    if args.len() > 1 {
        writeln!(ctx.stderr, "{cmd}: слишком много аргументов")?;
        return Ok(None);
    }
    let id = match args.first() {
        Some(spec) => JobTable::parse_job_spec(spec),
        None => ctx.jobs.latest_id(),
    };
    match id {
        Some(job_id) if ctx.jobs.get(job_id).is_some() => Ok(Some(job_id)),
        _ => {
            writeln!(ctx.stderr, "{cmd}: задача не найдена")?;
            Ok(None)
        }
    }
}
