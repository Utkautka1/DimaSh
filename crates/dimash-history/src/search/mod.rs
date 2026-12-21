//! Unicode-безопасный поиск и фильтрация записей истории команд.
//!
//! Поддерживает комбинированные фильтры для встроенной команды `history` и
//! интерактивного поиска `dimash-line`: префикс, подстрока (регистронезависимо
//! через `chars`), статус завершения, точный код возврата, контекст, каталог
//! и ограничение числа результатов. Никогда не режет строки по байтовым
//! индексам внутри многобайтовых символов UTF-8.

use crate::model::HistoryEntry;

/// Фильтр по результату выполнения команды.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    /// Только успешные команды (`exit_code == 0`).
    Success,
    /// Только неуспешные команды (`exit_code != 0`).
    Failure,
}

/// Набор комбинируемых критериев поиска по журналу [`HistoryEntry`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Ожидаемый префикс команды (Unicode-безопасный).
    pub prefix: Option<String>,
    /// Подстрока команды (регистронезависимый поиск).
    pub substring: Option<String>,
    /// Точный код возврата процесса.
    pub exit_code: Option<i32>,
    /// Фильтр по статусу успеха или ошибки.
    pub status_filter: Option<StatusFilter>,
    /// Точное имя контекста/профиля оболочки.
    pub context: Option<String>,
    /// Префикс рабочего каталога (`cwd`).
    pub cwd: Option<String>,
    /// Максимальное число возвращаемых записей (`None` — без ограничения).
    pub limit: Option<usize>,
}

impl SearchQuery {
    /// Создаёт пустой запрос, совпадающий со всеми записями.
    pub fn new() -> Self {
        Self::default()
    }

    /// Задаёт фильтр по префиксу команды.
    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    /// Задаёт фильтр по подстроке команды.
    pub fn with_substring(mut self, substring: impl Into<String>) -> Self {
        self.substring = Some(substring.into());
        self
    }

    /// Задаёт фильтр по точному коду возврата.
    pub fn with_exit_code(mut self, exit_code: i32) -> Self {
        self.exit_code = Some(exit_code);
        self
    }

    /// Задаёт фильтр по статусу выполнения (`Success` / `Failure`).
    pub fn with_status(mut self, status: StatusFilter) -> Self {
        self.status_filter = Some(status);
        self
    }

    /// Задаёт фильтр по имени контекста.
    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// Задаёт фильтр по префиксу рабочего каталога.
    pub fn with_cwd(mut self, cwd: impl Into<String>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    /// Ограничивает максимальное количество результатов.
    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Возвращает ссылки на записи, удовлетворяющие запросу `query`, в порядке
/// от самых новых к более старым (удобно для `history` и `dimash-line`).
pub fn search_entries<'a>(
    entries: &'a [HistoryEntry],
    query: &SearchQuery,
) -> Vec<&'a HistoryEntry> {
    let mut matched = Vec::new();
    for entry in entries.iter().rev() {
        if query.limit.is_some_and(|limit| matched.len() >= limit) {
            break;
        }
        if matches_query(entry, query) {
            matched.push(entry);
        }
    }
    matched
}

/// Проверяет, соответствует ли одна запись всем указанным критериям запроса.
pub fn matches_query(entry: &HistoryEntry, query: &SearchQuery) -> bool {
    matches_prefix(&entry.cmd, query.prefix.as_deref())
        && matches_substring(&entry.cmd, query.substring.as_deref())
        && matches_exit_code(entry.exit_code, query.exit_code)
        && matches_status(entry.exit_code, query.status_filter)
        && matches_exact(&entry.context, query.context.as_deref())
        && matches_cwd(&entry.cwd, query.cwd.as_deref())
}

fn matches_prefix(cmd: &str, prefix: Option<&str>) -> bool {
    let Some(prefix) = prefix else {
        return true;
    };
    cmd.starts_with(prefix)
}

fn matches_substring(cmd: &str, needle: Option<&str>) -> bool {
    let Some(needle) = needle else {
        return true;
    };
    if needle.is_empty() {
        return true;
    }
    let hay_lower: String = cmd.chars().flat_map(char::to_lowercase).collect();
    let needle_lower: String = needle.chars().flat_map(char::to_lowercase).collect();
    hay_lower.contains(&needle_lower)
}

fn matches_exit_code(actual: i32, expected: Option<i32>) -> bool {
    expected.is_none_or(|code| actual == code)
}

fn matches_status(exit_code: i32, status: Option<StatusFilter>) -> bool {
    match status {
        None => true,
        Some(StatusFilter::Success) => exit_code == 0,
        Some(StatusFilter::Failure) => exit_code != 0,
    }
}

fn matches_exact(actual: &str, expected: Option<&str>) -> bool {
    expected.is_none_or(|val| actual == val)
}

fn matches_cwd(actual: &str, expected: Option<&str>) -> bool {
    expected.is_none_or(|prefix| actual.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: u64, cmd: &str, cwd: &str, code: i32, ctx: &str) -> HistoryEntry {
        HistoryEntry {
            id,
            ts: id,
            cmd: cmd.to_string(),
            cwd: cwd.to_string(),
            exit_code: code,
            duration_ms: 1,
            context: ctx.to_string(),
            host: "h".to_string(),
        }
    }

    #[test]
    fn filters_unicode_prefix_substring_and_metadata() {
        let entries = vec![
            sample(1, "вывод привет мир", "/home/проект", 0, "dev"),
            sample(2, "вывод ошибка 🚀", "/home/проект/sub", 2, "prod"),
            sample(3, "cargo test", "/home/other", 1, "prod"),
        ];
        let q = SearchQuery::new()
            .with_prefix("вывод")
            .with_substring("ОШИБКА")
            .with_status(StatusFilter::Failure)
            .with_exit_code(2)
            .with_context("prod")
            .with_cwd("/home/проект");
        let found = search_entries(&entries, &q);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, 2);
    }

    #[test]
    fn applies_limit_newest_first() {
        let entries = vec![
            sample(1, "cmd 1", "/", 0, "c"),
            sample(2, "cmd 2", "/", 0, "c"),
            sample(3, "cmd 3", "/", 0, "c"),
        ];
        let found = search_entries(&entries, &SearchQuery::new().with_limit(2));
        let ids: Vec<u64> = found.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![3, 2]);
    }
}
