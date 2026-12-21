//! Экспорт снимков сбоев [`IncidentSnapshot`] в pretty JSON и Markdown.
//!
//! JSON формируется нативным кодировщиком [`dimash_data::encode_json_pretty`].
//! Markdown-отчёт строится по стандартному шаблону bug-report либо по
//! пользовательскому шаблону, возвращённому из [`SnapshotPolicy::markdown_template`].

use dimash_data::encode_json_pretty;

use crate::error::{HistoryError, HistoryResult};
use crate::hooks::SnapshotPolicy;
use crate::snapshot::{EnvDiff, IncidentSnapshot};

/// Шаблон Markdown-отчёта по умолчанию с плейсхолдерами `{field}`.
pub const DEFAULT_MARKDOWN_TEMPLATE: &str = "\
# Инцидент #{id}

- **Команда:** `{command} {args}`
- **Каталог:** `{cwd}`
- **Код возврата:** `{exit_code}`
- **Длительность:** `{duration_ms} мс`
- **Контекст:** `{context}`
- **Хост:** `{host}`
- **Время (Unix):** `{ts}`

## Изменения окружения

{env_diff}

## stdout (хвост)

```text
{stdout_tail}
```

## stderr (хвост)

```text
{stderr_tail}
```
";

/// Экспортирует снимок сбоя в отформатированный pretty JSON (отступ 2 пробела).
pub fn export_snapshot_json(snapshot: &IncidentSnapshot) -> HistoryResult<String> {
    encode_json_pretty(&snapshot.try_to_data_value()?).map_err(|err| HistoryError::codec(&err))
}

/// Экспортирует снимок сбоя в Markdown с учётом необязательного шаблона из `policy`.
pub fn export_snapshot_markdown<P: SnapshotPolicy>(
    snapshot: &IncidentSnapshot,
    policy: &P,
) -> String {
    let template = policy
        .markdown_template()
        .unwrap_or(DEFAULT_MARKDOWN_TEMPLATE);
    render_markdown_template(snapshot, template)
}

/// Подставляет поля снимка в строковый шаблон Markdown за один проход,
/// исключая повторную подстановку плейсхолдеров внутри значений полей.
pub fn render_markdown_template(snapshot: &IncidentSnapshot, template: &str) -> String {
    let args = snapshot.args.join(" ");
    let env_section = format_env_diff_markdown(&snapshot.env_diff);
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        if let Some(val) = resolve_token(&after_open[..close], snapshot, &args, &env_section) {
            out.push_str(&val);
            rest = &after_open[close + 1..];
        } else {
            out.push('{');
            rest = after_open;
        }
    }
    out.push_str(rest);
    out
}

fn resolve_token(
    key: &str,
    snapshot: &IncidentSnapshot,
    args: &str,
    env_section: &str,
) -> Option<String> {
    let value = match key {
        "id" => snapshot.id.to_string(),
        "ts" => snapshot.ts.to_string(),
        "command" => snapshot.command.clone(),
        "args" => args.to_string(),
        "cwd" => snapshot.cwd.clone(),
        "exit_code" => snapshot.exit_code.to_string(),
        "duration_ms" => snapshot.duration_ms.to_string(),
        "context" => snapshot.context.clone(),
        "host" => snapshot.host.clone(),
        "env_diff" => env_section.to_string(),
        "stdout_tail" => snapshot.stdout_tail.clone(),
        "stderr_tail" => snapshot.stderr_tail.clone(),
        _ => return None,
    };
    Some(value)
}

fn format_env_diff_markdown(diff: &EnvDiff) -> String {
    if diff.is_empty() {
        return "_Изменений окружения не зафиксировано._".to_string();
    }
    let mut lines = Vec::new();
    for (k, v) in &diff.added {
        lines.push(format!("- `+ {k}={v}`"));
    }
    for change in &diff.changed {
        lines.push(format!(
            "- `~ {}: {} -> {}`",
            change.name, change.before, change.after
        ));
    }
    for (k, v) in &diff.removed {
        lines.push(format!("- `- {k}={v}`"));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::NoopHistoryHooks;
    use crate::snapshot::EnvChange;

    fn sample_snapshot() -> IncidentSnapshot {
        IncidentSnapshot {
            id: 7,
            ts: 1_700_000_007,
            command: "cargo".to_string(),
            args: vec!["test".to_string()],
            cwd: "/work/dimash".to_string(),
            exit_code: 101,
            duration_ms: 420,
            context: "ci".to_string(),
            host: "runner-1".to_string(),
            env_diff: EnvDiff {
                added: vec![("API_KEY".into(), "***MASKED***".into())],
                changed: vec![EnvChange {
                    name: "RUST_LOG".into(),
                    before: "info".into(),
                    after: "debug".into(),
                }],
                removed: Vec::new(),
            },
            stdout_tail: "running 1 test".to_string(),
            stderr_tail: "error[E0001]: boom".to_string(),
        }
    }

    #[test]
    fn exports_pretty_json_and_default_markdown() {
        let snap = sample_snapshot();
        let json = export_snapshot_json(&snap).unwrap();
        assert!(json.contains("\"command\": \"cargo\""));
        assert!(json.contains('\n'));
        assert_eq!(IncidentSnapshot::from_json(&json).unwrap(), snap);

        let md = export_snapshot_markdown(&snap, &NoopHistoryHooks);
        assert!(md.contains("# Инцидент #7"));
        assert!(md.contains("`cargo test`"));
        assert!(md.contains("`+ API_KEY=***MASKED***`"));
        assert!(md.contains("error[E0001]: boom"));
    }

    #[test]
    fn renders_custom_markdown_template() {
        let snap = sample_snapshot();
        let out = render_markdown_template(&snap, "FAIL {command} ({exit_code})");
        assert_eq!(out, "FAIL cargo (101)");
    }

    #[test]
    fn does_not_double_substitute_tokens_in_values() {
        let mut snap = sample_snapshot();
        snap.stdout_tail = "literal {stderr_tail} and {env_diff}".to_string();
        let out = render_markdown_template(&snap, "{stdout_tail} | {stderr_tail}");
        assert_eq!(
            out,
            "literal {stderr_tail} and {env_diff} | error[E0001]: boom"
        );
    }
}
