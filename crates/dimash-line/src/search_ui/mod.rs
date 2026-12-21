//! Интерактивная навигация и обратный поиск (`Ctrl-R`) по истории команд.
//!
//! Обе структуры опираются напрямую на [`dimash_history::search_entries`] и
//! [`dimash_history::SearchQuery`], гарантируя Unicode-безопасный поиск и
//! единую фильтрацию по контексту и статусу завершения.

use dimash_history::{HistoryEntry, SearchQuery, StatusFilter, search_entries};

/// Навигатор по истории для стрелок `Up`/`Down` с фильтрацией по префиксу.
#[derive(Debug, Clone, Default)]
pub struct HistoryNavigator {
    prefix: Option<String>,
    cursor: Option<usize>,
    stash: String,
}

impl HistoryNavigator {
    /// Создаёт новый навигатор.
    pub fn new() -> Self {
        Self::default()
    }

    /// Сбрасывает состояние текущей навигации.
    pub fn reset(&mut self) {
        self.prefix = None;
        self.cursor = None;
        self.stash.clear();
    }

    /// Переходит к более старой команде, начинающейся с `current_line`.
    pub fn prev<'a>(&mut self, entries: &'a [HistoryEntry], current_line: &str) -> Option<&'a str> {
        if self.cursor.is_none() {
            self.prefix = Some(current_line.to_string());
            self.stash = current_line.to_string();
        }
        let matches = self.collect_prefix_matches(entries);
        if matches.is_empty() {
            return None;
        }
        let next = self
            .cursor
            .map_or(0, |idx| (idx + 1).min(matches.len() - 1));
        self.cursor = Some(next);
        Some(matches[next].cmd.as_str())
    }

    /// Возвращается к более новой команде или к исходной строке (`stash`).
    pub fn next<'a>(&'a mut self, entries: &'a [HistoryEntry]) -> Option<&'a str> {
        let current = self.cursor?;
        if current == 0 {
            self.cursor = None;
            return Some(self.stash.as_str());
        }
        let matches = self.collect_prefix_matches(entries);
        let next = current - 1;
        self.cursor = Some(next);
        matches.get(next).map(|entry| entry.cmd.as_str())
    }

    fn collect_prefix_matches<'a>(&self, entries: &'a [HistoryEntry]) -> Vec<&'a HistoryEntry> {
        let mut query = SearchQuery::new();
        if let Some(prefix) = self.prefix.as_deref() {
            if !prefix.is_empty() {
                query = query.with_prefix(prefix);
            }
        }
        search_entries(entries, &query)
    }
}

/// Состояние интерактивного поиска по подстроке (`Ctrl-R`).
#[derive(Debug, Clone, Default)]
pub struct IncrementalSearch {
    query: String,
    context: Option<String>,
    status: Option<StatusFilter>,
    selected: usize,
}

impl IncrementalSearch {
    /// Создаёт пустую сессию поиска `Ctrl-R`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Устанавливает подстроку поиска и сбрасывает индекс выбранного результата.
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.selected = 0;
    }

    /// Возвращает текущую подстроку поиска.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Задаёт дополнительный фильтр по имени контекста.
    pub fn with_context(mut self, context: Option<String>) -> Self {
        self.context = context;
        self.selected = 0;
        self
    }

    /// Задаёт дополнительный фильтр по статусу выполнения.
    pub fn with_status(mut self, status: Option<StatusFilter>) -> Self {
        self.status = status;
        self.selected = 0;
        self
    }

    /// Возвращает все совпадающие записи (от новых к старым).
    pub fn matches<'a>(&self, entries: &'a [HistoryEntry]) -> Vec<&'a HistoryEntry> {
        let mut q = SearchQuery::new();
        if !self.query.is_empty() {
            q = q.with_substring(&self.query);
        }
        if let Some(ctx) = self.context.as_deref() {
            q = q.with_context(ctx);
        }
        if let Some(status) = self.status {
            q = q.with_status(status);
        }
        search_entries(entries, &q)
    }

    /// Возвращает текущую выбранную запись поиска.
    pub fn current_match<'a>(&self, entries: &'a [HistoryEntry]) -> Option<&'a HistoryEntry> {
        let list = self.matches(entries);
        list.get(self.selected).copied()
    }

    /// Переключается к следующему (более старому) совпадению (`Ctrl-R` повторно).
    pub fn next_match<'a>(&mut self, entries: &'a [HistoryEntry]) -> Option<&'a HistoryEntry> {
        let list = self.matches(entries);
        if list.is_empty() {
            return None;
        }
        self.selected = (self.selected + 1) % list.len();
        list.get(self.selected).copied()
    }
}
