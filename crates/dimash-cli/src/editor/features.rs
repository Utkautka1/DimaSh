//! Интерактивные улучшения REPL: аббревиатуры (`abbr`), `z` (frecency),
//! принятие ghost-подсказки по слову, подчёркивание путей и поиск `Ctrl-R`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use dimash_history::HistoryEntry;
use dimash_line::{IncrementalSearch, LineBuffer};

/// Таблица fish-style аббревиатур, раскрываемых прямо в командной строке.
#[derive(Debug, Clone)]
pub struct AbbrTable {
    entries: HashMap<String, String>,
}

impl Default for AbbrTable {
    fn default() -> Self {
        let mut entries = HashMap::new();
        for (short, full) in DEFAULT_ABBRS {
            entries.insert((*short).to_owned(), (*full).to_owned());
        }
        Self { entries }
    }
}

const DEFAULT_ABBRS: &[(&str, &str)] = &[
    // Git
    ("gs", "git status"),
    ("ga", "git add"),
    ("gaa", "git add -A"),
    ("gc", "git commit"),
    ("gcm", "git commit -m"),
    ("gp", "git push"),
    ("gpl", "git pull"),
    ("gl", "git log --oneline --graph --decorate -n 15"),
    ("gco", "git checkout"),
    ("gcb", "git checkout -b"),
    ("gd", "git diff"),
    ("gds", "git diff --staged"),
    ("gb", "git branch"),
    ("gst", "git stash"),
    // Docker
    ("dps", "docker ps"),
    ("dpa", "docker ps -a"),
    ("di", "docker images"),
    ("dc", "docker compose"),
    ("dcu", "docker compose up -d"),
    ("dcd", "docker compose down"),
    ("dcl", "docker compose logs -f"),
    // Rust / Cargo
    ("cb", "cargo build"),
    ("cbr", "cargo build --release"),
    ("cr", "cargo run"),
    ("ct", "cargo test"),
    ("cc", "cargo check"),
    ("cf", "cargo fmt"),
    (
        "ccl",
        "cargo clippy --workspace --all-targets -- -D warnings",
    ),
    // Kubernetes
    ("k", "kubectl"),
    ("kg", "kubectl get"),
    ("kgp", "kubectl get pods"),
    ("kgs", "kubectl get svc"),
    ("kgd", "kubectl get deployments"),
    ("kgn", "kubectl get nodes"),
    ("kd", "kubectl describe"),
    ("kl", "kubectl logs -f"),
    ("kex", "kubectl exec -it"),
    ("ka", "kubectl apply -f"),
    ("kctx", "kubectl config current-context"),
    ("kns", "kubectl config set-context --current --namespace"),
    ("k9", "k9s"),
    // Python
    ("py", "python3"),
    ("pip", "python3 -m pip"),
    ("venv", "python3 -m venv .venv"),
    ("pt", "pytest"),
    ("uvr", "uv run"),
    // Helix & TUI tools
    ("lg", "lazygit"),
    ("ld", "lazydocker"),
    ("bt", "btop"),
    ("yz", "yazi"),
    ("h", "hx"),
    // Files & Navigation
    ("ll", "ls -la"),
    ("la", "ls -a"),
    ("lt", "tree"),
    ("v", "nvim"),
    ("..", "cd .."),
    ("...", "cd ../.."),
    ("cls", "clear"),
];

impl AbbrTable {
    /// Раскрывает аббревиатуру на позиции команды, если курсор стоит в конце слова.
    pub fn expand_in_place(&self, buffer: &mut LineBuffer) -> bool {
        let text = buffer.as_str();
        let cursor = buffer.cursor();
        let before = &text[..cursor];
        let trimmed = before.trim_start();
        if trimmed.contains(char::is_whitespace) || trimmed.is_empty() {
            return false;
        }
        let Some(expansion) = self.entries.get(trimmed) else {
            return false;
        };
        let rest = text[cursor..].to_owned();
        let leading = before.len() - trimmed.len();
        let new_prefix = format!("{}{}", &before[..leading], expansion);
        let new_text = format!("{new_prefix}{rest}");
        buffer.set_text(new_text);
        let target_back = rest.chars().count();
        for _ in 0..target_back {
            buffer.move_left();
        }
        true
    }
}

/// Выбирает следующую часть (одно слово) из ghost-подсказки для `Alt-→` / `Alt-F`.
pub fn next_suggestion_word(suffix: &str) -> &str {
    if suffix.is_empty() {
        return "";
    }
    let mut seen_non_ws = false;
    for (idx, ch) in suffix.char_indices() {
        if ch.is_whitespace() {
            if seen_non_ws {
                return &suffix[..idx];
            }
        } else {
            seen_non_ws = true;
        }
    }
    suffix
}

/// Резолвит команду `z [query]` по частоте и недавности директорий в истории.
pub fn resolve_z_target(args: &str, history: &[HistoryEntry]) -> Option<PathBuf> {
    let query = args.trim();
    if query.is_empty() {
        return std::env::var_os("HOME").map(PathBuf::from);
    }
    let needle = query.to_lowercase();
    let mut scores: HashMap<&str, f64> = HashMap::new();
    let total = history.len().max(1) as f64;
    for (idx, entry) in history.iter().enumerate() {
        if entry.cwd.is_empty() || !entry.cwd.to_lowercase().contains(&needle) {
            continue;
        }
        let recency = 1.0 + (idx as f64 / total);
        let bonus = last_segment_bonus(&entry.cwd, &needle);
        *scores.entry(entry.cwd.as_str()).or_insert(0.0) += recency * bonus;
    }
    best_existing_dir(scores)
}

fn last_segment_bonus(cwd: &str, needle: &str) -> f64 {
    let leaf = Path::new(cwd)
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if leaf == needle {
        4.0
    } else if leaf.contains(needle) {
        2.0
    } else {
        1.0
    }
}

fn best_existing_dir(scores: HashMap<&str, f64>) -> Option<PathBuf> {
    let mut ranked: Vec<(&str, f64)> = scores.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked
        .into_iter()
        .map(|(dir, _)| PathBuf::from(dir))
        .find(|path| path.is_dir())
}

/// Подчёркивает существующие пути среди аргументов (в духе `zsh-syntax-highlighting`).
pub fn underline_existing_paths(plain: &str, rendered: &str, cwd: &Path) -> String {
    let mut out = rendered.to_owned();
    let mut seen = Vec::new();
    for (idx, token) in plain.split_whitespace().enumerate() {
        if idx == 0 || token.starts_with('-') || token.contains('$') || seen.contains(&token) {
            continue;
        }
        if token_is_existing_path(token, cwd) {
            seen.push(token);
            let underlined = format!("\x1b[4m{token}\x1b[0m");
            out = out.replacen(token, &underlined, 1);
        }
    }
    out
}

fn token_is_existing_path(token: &str, cwd: &Path) -> bool {
    let trimmed = token.trim_matches(|ch| ch == '\'' || ch == '"');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return !trimmed.is_empty();
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return path.exists();
    }
    cwd.join(path).exists()
}

/// Состояние интерактивного поиска по истории (`Ctrl-R`).
pub struct SearchOverlay {
    /// Движок инкрементального поиска `dimash-line`.
    pub search: IncrementalSearch,
    /// Индекс выбранного совпадения (`0` — самое свежее).
    pub match_index: usize,
}

impl SearchOverlay {
    /// Открывает оверлей поиска с пустым запросом.
    pub fn open() -> Self {
        Self {
            search: IncrementalSearch::new(),
            match_index: 0,
        }
    }

    /// Возвращает текущее выбранное совпадение из истории.
    pub fn current_match<'a>(&self, history: &'a [HistoryEntry]) -> Option<&'a HistoryEntry> {
        let matches = self.search.matches(history);
        matches.get(self.match_index).copied()
    }

    /// Формирует компактную ANSI-строку оверлея `Ctrl-R` с метаданными.
    pub fn render_line(&self, history: &[HistoryEntry]) -> String {
        let query = self.search.query();
        let Some(entry) = self.current_match(history) else {
            return format!(
                "\r\x1b[2K\x1b[35m(bck-i-search)\x1b[0m `{query}`: \x1b[90m<нет совпадений>\x1b[0m"
            );
        };
        let status_color = if entry.exit_code == 0 { "32" } else { "31" };
        format!(
            "\r\x1b[2K\x1b[35m(bck-i-search)\x1b[0m `{query}`: {} \x1b[90m[\x1b[{status_color}m{}\x1b[90m {}ms]\x1b[0m",
            entry.cmd, entry.exit_code, entry.duration_ms
        )
    }
}

/// Однократно выполняет `<bin> fetch`, если DimaSter передал `DIMASTER_STARTUP_FETCH`.
pub fn maybe_run_dimaster_startup_fetch() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FETCHED: AtomicBool = AtomicBool::new(false);
    if FETCHED.swap(true, Ordering::Relaxed) {
        return;
    }
    if std::env::var_os("DIMASTER_STARTUP_FETCH").is_none() {
        return;
    }
    let bin = std::env::var_os("DIMASTER_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("dimaster"));
    let mut cmd = std::process::Command::new(bin);
    cmd.arg("fetch");
    if let Ok(exe) = std::env::current_exe() {
        cmd.env("SHELL", exe);
    }
    let _ = cmd.status();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, cwd: &str, cmd: &str) -> HistoryEntry {
        HistoryEntry {
            id,
            ts: id,
            cmd: cmd.to_owned(),
            cwd: cwd.to_owned(),
            exit_code: 0,
            duration_ms: 12,
            context: "default".to_owned(),
            host: "test".to_owned(),
        }
    }

    #[test]
    fn expands_abbr_only_in_command_position() {
        let abbrs = AbbrTable::default();
        let mut buf = LineBuffer::from_text("gs");
        assert!(abbrs.expand_in_place(&mut buf));
        assert_eq!(buf.as_str(), "git status");

        let mut arg_buf = LineBuffer::from_text("echo gs");
        assert!(!abbrs.expand_in_place(&mut arg_buf));
        assert_eq!(arg_buf.as_str(), "echo gs");
    }

    #[test]
    fn extracts_next_word_from_autosuggestion() {
        assert_eq!(next_suggestion_word("status --short"), "status");
        assert_eq!(next_suggestion_word(" --short"), " --short");
        assert_eq!(next_suggestion_word(""), "");
    }

    #[test]
    fn resolves_z_target_by_frecency_among_existing_dirs() {
        let tmp = std::env::temp_dir();
        let alpha = tmp.join(format!("dimash-z-alpha-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&alpha);
        let alpha_s = alpha.display().to_string();
        let history = vec![
            entry(1, &alpha_s, "ls"),
            entry(2, &alpha_s, "pwd"),
            entry(3, "/nonexistent/dimash-z-missing", "ls"),
        ];
        assert_eq!(resolve_z_target("alpha", &history), Some(alpha.clone()));
        let _ = std::fs::remove_dir_all(&alpha);
    }
}
