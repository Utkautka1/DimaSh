//! Кэш разрешения исполняемых файлов по переменной окружения `PATH`.
//!
//! Ускоряет повторные запуски внешних команд, сохраняя найденный абсолютный
//! путь и время модификации (`mtime`) родительской директории. Автоматически
//! инвалидируется при изменении `PATH` или обновлении содержимого каталога.

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::RuntimeError;

/// Кэш соответствий «имя команды -> полный путь к исполняемому файлу».
#[derive(Debug, Default)]
pub struct PathCache {
    last_path_var: Option<String>,
    entries: HashMap<String, PathBuf>,
    dir_mtimes: HashMap<PathBuf, Option<SystemTime>>,
}

impl PathCache {
    /// Создаёт пустой кэш без привязки к значению `PATH`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Создаёт кэш, сразу фиксируя ожидаемое значение переменной `PATH`.
    pub fn with_path(path_var: impl Into<String>) -> Self {
        Self {
            last_path_var: Some(path_var.into()),
            entries: HashMap::new(),
            dir_mtimes: HashMap::new(),
        }
    }

    /// Разрешает имя команды в путь к исполняемому файлу.
    ///
    /// Прямые пути с символом `'/'` не кэшируются и проверяются напрямую.
    /// При изменении `PATH` или `mtime` каталога закэшированного файла
    /// выполняется инвалидация и повторное сканирование.
    pub fn resolve(&mut self, name: &str, path_var: &str) -> Result<PathBuf, RuntimeError> {
        if name.is_empty() {
            return Err(RuntimeError::command_not_found(name));
        }
        if name.contains('/') {
            let expanded = expand_tilde_path(name);
            return check_direct_path(&expanded, name);
        }
        self.sync_path_var(path_var);
        if let Some(cached) = self.get_fresh_cached(name, path_var) {
            return Ok(cached);
        }
        self.scan_and_cache(name, path_var)
    }

    /// Полностью очищает кэш путей и сохранённые `mtime` директорий.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.dir_mtimes.clear();
    }

    /// Возвращает число закэшированных команд.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Возвращает `true`, если в кэше нет ни одной записи.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Проверяет, присутствует ли команда в кэше.
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    fn sync_path_var(&mut self, path_var: &str) {
        if self.last_path_var.as_deref() != Some(path_var) {
            self.clear();
            self.last_path_var = Some(path_var.to_owned());
        }
    }

    fn get_fresh_cached(&mut self, name: &str, path_var: &str) -> Option<PathBuf> {
        let cached = self.entries.get(name)?.clone();
        let parent = cached.parent()?;
        let stored_mtime = self.dir_mtimes.get(parent).copied().flatten();
        let current_mtime = dir_mtime(parent);
        if stored_mtime == current_mtime {
            return Some(cached);
        }
        self.clear();
        self.last_path_var = Some(path_var.to_owned());
        None
    }

    fn scan_and_cache(&mut self, name: &str, path_var: &str) -> Result<PathBuf, RuntimeError> {
        let mut first_denied: Option<RuntimeError> = None;
        for raw_dir in path_var.split(':') {
            let dir = if raw_dir.is_empty() {
                Path::new(".")
            } else {
                Path::new(raw_dir)
            };
            self.dir_mtimes.insert(dir.to_path_buf(), dir_mtime(dir));
            let candidate = dir.join(name);
            match inspect_candidate(&candidate, name) {
                CandidateState::Executable => {
                    self.entries.insert(name.to_owned(), candidate.clone());
                    return Ok(candidate);
                }
                CandidateState::Denied(err) if first_denied.is_none() => {
                    first_denied = Some(err);
                }
                CandidateState::Denied(_) | CandidateState::Missing => {}
            }
        }
        Err(first_denied.unwrap_or_else(|| RuntimeError::command_not_found(name)))
    }
}

enum CandidateState {
    Executable,
    Denied(RuntimeError),
    Missing,
}

fn check_direct_path(path: &Path, display: &str) -> Result<PathBuf, RuntimeError> {
    match inspect_candidate(path, display) {
        CandidateState::Executable => Ok(path.to_path_buf()),
        CandidateState::Denied(err) => Err(err),
        CandidateState::Missing => Err(RuntimeError::command_not_found(display)),
    }
}

fn inspect_candidate(path: &Path, display: &str) -> CandidateState {
    let Ok(meta) = fs::metadata(path) else {
        return CandidateState::Missing;
    };
    if meta.is_dir() {
        return CandidateState::Denied(RuntimeError::permission_denied(display, "это директория"));
    }
    if meta.permissions().mode() & 0o111 == 0 {
        return CandidateState::Denied(RuntimeError::permission_denied(
            display,
            "нет бита выполнения",
        ));
    }
    CandidateState::Executable
}

fn dir_mtime(dir: &Path) -> Option<SystemTime> {
    fs::metadata(dir).ok()?.modified().ok()
}

fn expand_tilde_path(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(raw)
}
