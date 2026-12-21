//! Восходящий обход каталогов для поиска проектных маркеров с защитой от циклов.
//!
//! Останавливается при достижении корня ФС, лимита глубины `max_depth`
//! или при повторном посещении канонического пути (защита от symlink-циклов).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Стандартный список имён файлов/каталогов, обозначающих корень проекта.
pub const DEFAULT_PROJECT_MARKERS: &[&str] = &[
    ".git",
    ".dimash.lua",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
];

/// Максимальная глубина подъёма по дереву каталогов по умолчанию.
pub const DEFAULT_MAX_WALK_DEPTH: usize = 32;

/// Результат поиска маркеров проекта при подъёме вверх от стартовой директории.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkResult {
    /// Ближайший каталог, в котором обнаружен хотя бы один маркер.
    pub root: Option<PathBuf>,
    /// Список найденных маркеров внутри `root`.
    pub markers: Vec<String>,
    /// Количество реально проверенных уровней каталогов.
    pub depth_visited: usize,
    /// `true`, если обход был прерван из-за обнаруженного цикла симлинков.
    pub cycle_detected: bool,
    /// `true`, если обход остановился по лимиту `max_depth`.
    pub depth_limited: bool,
}

/// Поднимается от `start_dir` к родителю и ищет первый каталог с любым из `markers`.
pub fn find_project_markers(start_dir: &Path, markers: &[&str], max_depth: usize) -> WalkResult {
    let mut visited = HashSet::new();
    let mut current = Some(start_dir.to_path_buf());
    let mut depth = 0usize;

    while let Some(dir) = current {
        match walk_step(&dir, markers, max_depth, &mut visited, &mut depth) {
            StepOutcome::Done(result) => return result,
            StepOutcome::Continue => current = dir.parent().map(Path::to_path_buf),
        }
    }
    empty_walk_result(depth, false, false)
}

/// Исход проверки одного уровня каталогов при подъёме вверх.
enum StepOutcome {
    Done(WalkResult),
    Continue,
}

/// Проверяет лимит глубины, symlink-цикл и наличие маркеров на одном уровне.
fn walk_step(
    dir: &Path,
    markers: &[&str],
    max_depth: usize,
    visited: &mut HashSet<PathBuf>,
    depth: &mut usize,
) -> StepOutcome {
    if *depth >= max_depth {
        return StepOutcome::Done(empty_walk_result(*depth, false, true));
    }
    if !visited.insert(canonical_or_self(dir)) {
        return StepOutcome::Done(empty_walk_result(*depth, true, false));
    }
    *depth += 1;
    let found = collect_markers_in_dir(dir, markers);
    if found.is_empty() {
        return StepOutcome::Continue;
    }
    StepOutcome::Done(WalkResult {
        root: Some(dir.to_path_buf()),
        markers: found,
        depth_visited: *depth,
        cycle_detected: false,
        depth_limited: false,
    })
}

/// Формирует результат обхода без найденного корня проекта.
fn empty_walk_result(
    depth_visited: usize,
    cycle_detected: bool,
    depth_limited: bool,
) -> WalkResult {
    WalkResult {
        root: None,
        markers: Vec::new(),
        depth_visited,
        cycle_detected,
        depth_limited,
    }
}

/// Проверяет, какие из указанных маркеров присутствуют непосредственно в `dir`.
fn collect_markers_in_dir(dir: &Path, markers: &[&str]) -> Vec<String> {
    markers
        .iter()
        .filter(|name| dir.join(name).exists())
        .map(|name| (*name).to_string())
        .collect()
}

/// Возвращает канонический путь для защиты от symlink-циклов либо исходный путь при ошибке.
fn canonical_or_self(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
