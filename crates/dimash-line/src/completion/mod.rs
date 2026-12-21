//! Автодополнение команд, путей, декларативных правил и провайдеров с таймаутом.
//!
//! [`CompletionEngine`] объединяет встроенные источники (`builtins`, `PATH`,
//! файловая система, декларативные правила флагов/подкоманд) с внешним
//! [`CompletionProvider`]. Вызов провайдера выполняется в отдельном потоке с
//! жёстким лимитом времени (`mpsc::recv_timeout`), чтобы зависший Lua-хук
//! никогда не блокировал ввод.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use crate::error::{LineError, LineResult};
use crate::hooks::CompletionProvider;

/// Таймаут внешнего провайдера автодополнения по умолчанию.
pub const DEFAULT_COMPLETION_TIMEOUT: Duration = Duration::from_millis(120);

/// Один кандидат автодополнения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// Подставляемый текст.
    pub value: String,
    /// Краткое описание (например, назначение флага).
    pub description: String,
}

impl CompletionItem {
    /// Создаёт новый кандидат автодополнения.
    pub fn new(value: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            description: description.into(),
        }
    }
}

/// Запрос на вычисление кандидатов автодополнения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRequest {
    /// Полный текст строки.
    pub line: String,
    /// Байтовая позиция курсора.
    pub cursor: usize,
    /// Текущий рабочий каталог.
    pub cwd: PathBuf,
    /// Последний токен (префикс), который дополняется.
    pub prefix: String,
    /// Имя команды (если дополняется аргумент или флаг).
    pub command: Option<String>,
}

impl CompletionRequest {
    /// Разбирает строку и курсор в структурированный запрос автодополнения.
    pub fn from_line(line: &str, cursor: usize, cwd: PathBuf) -> Self {
        let safe_cursor = cursor.min(line.len());
        let before = &line[..safe_cursor];
        let words: Vec<&str> = before.split_whitespace().collect();
        let ends_with_ws = before.chars().last().is_some_and(char::is_whitespace);
        let (command, prefix) = if words.is_empty() {
            (None, String::new())
        } else if ends_with_ws {
            (Some(words[0].to_string()), String::new())
        } else if words.len() == 1 {
            (None, words[0].to_string())
        } else {
            (
                Some(words[0].to_string()),
                words.last().copied().unwrap_or_default().to_string(),
            )
        };
        Self {
            line: line.to_string(),
            cursor: safe_cursor,
            cwd,
            prefix,
            command,
        }
    }
}

/// Декларативное правило автодополнения подкоманд и флагов для команды.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRule {
    /// Имя команды (например, `"git"` или `"cargo"`).
    pub command: String,
    /// Допустимые подкоманды и флаги.
    pub items: Vec<CompletionItem>,
}

impl CompletionRule {
    /// Создаёт новое правило для указанной команды.
    pub fn new(command: impl Into<String>, items: Vec<CompletionItem>) -> Self {
        Self {
            command: command.into(),
            items,
        }
    }
}

/// Состояние навигации по меню кандидатов автодополнения.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompletionMenu {
    items: Vec<CompletionItem>,
    selected: usize,
}

impl CompletionMenu {
    /// Создаёт меню из готового списка кандидатов.
    pub fn new(items: Vec<CompletionItem>) -> Self {
        Self { items, selected: 0 }
    }

    /// Возвращает все доступные кандидаты меню.
    pub fn items(&self) -> &[CompletionItem] {
        &self.items
    }

    /// Возвращает выбранный элемент меню, если список не пуст.
    pub fn current(&self) -> Option<&CompletionItem> {
        self.items.get(self.selected)
    }

    /// Переключается на следующий элемент (по кругу).
    pub fn select_next(&mut self) -> Option<&CompletionItem> {
        if self.items.is_empty() {
            return None;
        }
        self.selected = (self.selected + 1) % self.items.len();
        self.current()
    }

    /// Переключается на предыдущий элемент (по кругу).
    pub fn select_prev(&mut self) -> Option<&CompletionItem> {
        if self.items.is_empty() {
            return None;
        }
        self.selected = if self.selected == 0 {
            self.items.len() - 1
        } else {
            self.selected - 1
        };
        self.current()
    }
}

/// Результат вычисления автодополнения с признаком деградации по таймауту.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionResult {
    /// Итоговый отсортированный список кандидатов без дубликатов.
    pub items: Vec<CompletionItem>,
    /// `true`, если внешний провайдер не уложился в таймаут или вернул ошибку.
    pub used_fallback: bool,
    /// Причина срабатывания fallback (если была).
    pub warning: Option<LineError>,
}

/// Движок автодополнения с жёстким таймаутом на внешний провайдер.
pub struct CompletionEngine {
    builtins: Vec<String>,
    rules: Vec<CompletionRule>,
    timeout: Duration,
}

impl Default for CompletionEngine {
    fn default() -> Self {
        Self::new(Vec::new(), Vec::new(), DEFAULT_COMPLETION_TIMEOUT)
    }
}

impl CompletionEngine {
    /// Создаёт движок с набором встроенных команд, правил и таймаутом провайдера.
    pub fn new(builtins: Vec<String>, rules: Vec<CompletionRule>, timeout: Duration) -> Self {
        Self {
            builtins,
            rules,
            timeout,
        }
    }

    /// Вычисляет кандидаты, вызывая `provider` с жёстким таймаутом и fallback.
    pub fn complete(
        &self,
        req: &CompletionRequest,
        provider: Option<Arc<dyn CompletionProvider>>,
    ) -> CompletionResult {
        let mut items = self.builtin_candidates(req);
        let mut used_fallback = false;
        let mut warning = None;

        if let Some(ext) = provider {
            match run_provider_with_timeout(ext, req.clone(), self.timeout) {
                Ok(extra) => items.extend(extra),
                Err(err) => {
                    used_fallback = true;
                    warning = Some(err);
                }
            }
        }
        dedup_sort(&mut items);
        CompletionResult {
            items,
            used_fallback,
            warning,
        }
    }

    fn builtin_candidates(&self, req: &CompletionRequest) -> Vec<CompletionItem> {
        let mut out = Vec::new();
        if req.command.is_none() && !req.prefix.contains('/') {
            out.extend(complete_executables(&req.prefix, &self.builtins));
        } else if let Some(cmd) = req.command.as_deref() {
            out.extend(complete_rules(cmd, &req.prefix, &self.rules));
        }
        out.extend(complete_paths(&req.prefix, &req.cwd));
        out
    }
}

/// Подбирает декларативные подкоманды и флаги для указанной команды.
pub fn complete_rules(cmd: &str, prefix: &str, rules: &[CompletionRule]) -> Vec<CompletionItem> {
    let mut out = Vec::new();
    for rule in rules {
        if rule.command != cmd {
            continue;
        }
        for item in &rule.items {
            if item.value.starts_with(prefix) {
                out.push(item.clone());
            }
        }
    }
    out
}

/// Подбирает пути файлов и каталогов относительно `cwd`.
pub fn complete_paths(prefix: &str, cwd: &Path) -> Vec<CompletionItem> {
    let (dir_prefix, file_prefix) = split_path_prefix(prefix);
    let search_dir = if dir_prefix.is_empty() {
        cwd.to_path_buf()
    } else if Path::new(dir_prefix).is_absolute() {
        PathBuf::from(dir_prefix)
    } else {
        cwd.join(dir_prefix)
    };
    let Ok(entries) = fs::read_dir(search_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(file_prefix) {
            continue;
        }
        let suffix = if entry.path().is_dir() { "/" } else { "" };
        out.push(CompletionItem::new(
            format!("{dir_prefix}{name}{suffix}"),
            "путь",
        ));
    }
    out
}

/// Подбирает встроенные команды и исполняемые имена из `PATH`.
pub fn complete_executables(prefix: &str, builtins: &[String]) -> Vec<CompletionItem> {
    let mut out = Vec::new();
    for name in builtins {
        if name.starts_with(prefix) {
            out.push(CompletionItem::new(name.clone(), "builtin"));
        }
    }
    let Some(path_var) = std::env::var_os("PATH") else {
        return out;
    };
    for dir in std::env::split_paths(&path_var) {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(prefix) && entry.path().is_file() {
                out.push(CompletionItem::new(name, "PATH"));
            }
        }
    }
    out
}

fn split_path_prefix(prefix: &str) -> (&str, &str) {
    match prefix.rfind('/') {
        Some(idx) => (&prefix[..=idx], &prefix[idx + 1..]),
        None => ("", prefix),
    }
}

fn run_provider_with_timeout(
    provider: Arc<dyn CompletionProvider>,
    req: CompletionRequest,
    timeout: Duration,
) -> LineResult<Vec<CompletionItem>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(provider.complete(&req));
    });
    match rx.recv_timeout(timeout) {
        Ok(res) => res,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(LineError::timeout(
            "провайдер автодополнения превысил таймаут",
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(LineError::provider(
            "поток провайдера автодополнения завершился без ответа",
        )),
    }
}

fn dedup_sort(items: &mut Vec<CompletionItem>) {
    items.sort_by(|a, b| a.value.cmp(&b.value));
    let mut seen = BTreeSet::new();
    items.retain(|item| seen.insert(item.value.clone()));
}
