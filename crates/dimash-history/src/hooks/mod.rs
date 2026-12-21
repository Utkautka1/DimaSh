//! Контракты расширения (хуки) для интеграции `dimash-history` с Lua.
//!
//! Вынесены в отдельные трейты, чтобы `dimash-history` не зависел от
//! `dimash-lua`: верхний слой (`dimash-cli` / `dimash-lua`) может подменять
//! фильтрацию записи, политику снимков сбоев, шаблоны Markdown и маски
//! секретов без правки ядра хранилища.

use crate::model::HistoryEntry;
use crate::snapshot::DEFAULT_MAX_TAIL_BYTES;
use crate::snapshot::IncidentSnapshot;

/// Фильтр записи команд в журнал истории (например, пропуск команд с пробела).
pub trait HistoryFilter {
    /// Возвращает `true`, если запись должна быть сохранена в `HistoryStore`.
    fn should_record(&self, entry: &HistoryEntry) -> bool;
}

/// Политика формирования и экспорта снимков сбоев ([`IncidentSnapshot`]).
pub trait SnapshotPolicy {
    /// Возвращает `true`, если нужно сохранить снимок для завершённой команды.
    fn should_snapshot(&self, exit_code: i32, command: &str, manual_report: bool) -> bool {
        let _ = command;
        manual_report || exit_code != 0
    }

    /// Возвращает максимальный размер хвоста `stdout`/`stderr` в байтах.
    fn max_tail_bytes(&self) -> usize {
        DEFAULT_MAX_TAIL_BYTES
    }

    /// Возвращает дополнительные glob-паттерны имён секретных переменных.
    fn secret_patterns(&self) -> &[String] {
        &[]
    }

    /// Возвращает пользовательский шаблон Markdown для экспорта снимка.
    fn markdown_template(&self) -> Option<&str> {
        None
    }

    /// Позволяет перехватить и модифицировать снимок перед сохранением.
    fn transform_snapshot(&self, snapshot: IncidentSnapshot) -> IncidentSnapshot {
        snapshot
    }
}

/// Объединённый интерфейс хуков истории и снимков для передачи в хранилища.
pub trait HistoryHooks: HistoryFilter + SnapshotPolicy {}

impl<T: HistoryFilter + SnapshotPolicy> HistoryHooks for T {}

/// Реализация хуков по умолчанию: записывает все непустые команды и снимает
/// сбои при ненулевом коде возврата или ручном вызове `report`.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopHistoryHooks;

impl HistoryFilter for NoopHistoryHooks {
    fn should_record(&self, entry: &HistoryEntry) -> bool {
        !entry.cmd.is_empty() && !entry.cmd.starts_with(' ')
    }
}

impl SnapshotPolicy for NoopHistoryHooks {}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(cmd: &str) -> HistoryEntry {
        HistoryEntry {
            id: 1,
            ts: 100,
            cmd: cmd.to_string(),
            cwd: "/tmp".to_string(),
            exit_code: 0,
            duration_ms: 5,
            context: "default".to_string(),
            host: "localhost".to_string(),
        }
    }

    #[test]
    fn noop_hooks_skip_empty_and_leading_space_commands() {
        let hooks = NoopHistoryHooks;
        assert!(hooks.should_record(&sample_entry("ls -la")));
        assert!(!hooks.should_record(&sample_entry("")));
        assert!(!hooks.should_record(&sample_entry(" secret cmd")));
    }

    #[test]
    fn noop_policy_snapshots_on_nonzero_or_manual() {
        let hooks = NoopHistoryHooks;
        assert!(!hooks.should_snapshot(0, "ls", false));
        assert!(hooks.should_snapshot(1, "ls", false));
        assert!(hooks.should_snapshot(0, "ls", true));
        assert_eq!(hooks.max_tail_bytes(), DEFAULT_MAX_TAIL_BYTES);
        assert!(hooks.secret_patterns().is_empty());
        assert!(hooks.markdown_template().is_none());
    }
}
