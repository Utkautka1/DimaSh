//! Чтение единой темы `~/.local/state/dimas/theme.json`, экспортируемой DimaSter.
//!
//! Использует встроенный парсер `dimash_data::decode_json` (0 внешних крейтов).
//! Повторный парсинг выполняется только при изменении `mtime` файла, чтобы не
//! нагружать интерактивный цикл отрисовки строки.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dimash_data::{DataValue, decode_json};

/// Палитра экосистемы, загруженная из `theme.json` (RGB-цвета `#rrggbb`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EcosystemTheme {
    /// Версия схемы `theme.json`.
    pub version: i64,
    /// Основной цвет фона.
    pub background: String,
    /// Основной цвет текста.
    pub foreground: String,
    /// Акцентный цвет (команды, выделения).
    pub accent: String,
    /// Цвет успеха.
    pub success: String,
    /// Цвет предупреждения.
    pub warning: String,
    /// Цвет ошибки.
    pub error: String,
    /// Приглушённый цвет (подсказки, комментарии).
    pub muted: String,
}

impl EcosystemTheme {
    /// Преобразует hex-цвет `#rrggbb` в truecolor ANSI-код `38;2;r;g;b`.
    pub fn ansi_fg(hex: &str) -> Option<String> {
        let stripped = hex.trim().strip_prefix('#')?;
        if stripped.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&stripped[0..2], 16).ok()?;
        let g = u8::from_str_radix(&stripped[2..4], 16).ok()?;
        let b = u8::from_str_radix(&stripped[4..6], 16).ok()?;
        Some(format!("\x1b[38;2;{r};{g};{b}m"))
    }

    /// Преобразует палитру `theme.json` в тему подсветки строки `dimash-line`.
    pub fn to_color_theme(&self) -> dimash_line::ColorTheme {
        let mut theme = dimash_line::ColorTheme::default();
        if let Some(c) = Self::ansi_fg(&self.success) {
            theme.valid_command = c;
        }
        if let Some(c) = Self::ansi_fg(&self.error) {
            theme.unknown_command = c;
        }
        if let Some(c) = Self::ansi_fg(&self.warning) {
            theme.string = c;
        }
        if let Some(c) = Self::ansi_fg(&self.accent) {
            theme.variable = c;
            theme.keyword = theme.variable.clone();
        }
        if let Some(c) = Self::ansi_fg(&self.muted) {
            theme.comment = c;
        }
        theme
    }

    /// Формирует значение `FZF_DEFAULT_OPTS` из палитры `theme.json`.
    pub fn to_fzf_default_opts(&self) -> String {
        format!(
            "--color=bg+:{bg},bg:{bg},spinner:{acc},hl:{err},fg:{fg},header:{err},info:{acc},pointer:{acc},marker:{ok},fg+:{fg},prompt:{acc},hl+:{err}",
            bg = self.background,
            fg = self.foreground,
            acc = self.accent,
            ok = self.success,
            err = self.error,
        )
    }
}

/// Кэш прочитанной темы с проверкой `mtime`.
#[derive(Debug, Default)]
pub struct ThemeCache {
    mtime: Option<SystemTime>,
    theme: Option<EcosystemTheme>,
}

impl ThemeCache {
    /// Возвращает актуальную тему, перечитывая файл только при изменении `mtime`.
    pub fn get_or_reload(&mut self) -> Option<&EcosystemTheme> {
        let path = theme_json_path()?;
        self.get_or_reload_from(&path)
    }

    /// Версия для тестов и явного пути к `theme.json`.
    pub fn get_or_reload_from(&mut self, path: &Path) -> Option<&EcosystemTheme> {
        let mtime = fs::metadata(path).ok()?.modified().ok()?;
        if self.mtime == Some(mtime) {
            return self.theme.as_ref();
        }
        let loaded = load_theme_file(path);
        self.mtime = Some(mtime);
        self.theme = loaded;
        self.theme.as_ref()
    }
}

/// Возвращает путь `$XDG_STATE_HOME/dimas/theme.json` (fallback `~/.local/state/dimas/theme.json`).
pub fn theme_json_path() -> Option<PathBuf> {
    if let Some(state) = std::env::var_os("XDG_STATE_HOME") {
        let dir = PathBuf::from(state);
        if !dir.as_os_str().is_empty() {
            return Some(dir.join("dimas").join("theme.json"));
        }
    }
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("dimas")
            .join("theme.json"),
    )
}

/// Загружает и разбирает `theme.json` со схемой `version == 1`.
pub fn load_theme_file(path: &Path) -> Option<EcosystemTheme> {
    let raw = fs::read_to_string(path).ok()?;
    parse_theme_json(&raw)
}

/// Разбирает содержимое `theme.json` без внешних зависимостей.
pub fn parse_theme_json(raw: &str) -> Option<EcosystemTheme> {
    let value = decode_json(raw).ok()?;
    let fields = match value {
        DataValue::Record(map) => map,
        _ => return None,
    };
    let version = get_int(&fields, "version")?;
    if version != 1 {
        return None;
    }
    Some(EcosystemTheme {
        version,
        background: get_str(&fields, "background")?,
        foreground: get_str(&fields, "foreground")?,
        accent: get_str(&fields, "accent")?,
        success: get_str(&fields, "success")?,
        warning: get_str(&fields, "warning")?,
        error: get_str(&fields, "error")?,
        muted: get_str(&fields, "muted")?,
    })
}

fn get_str(fields: &[(String, DataValue)], key: &str) -> Option<String> {
    fields.iter().find_map(|(k, v)| match (k == key, v) {
        (true, DataValue::String(s)) => Some(s.clone()),
        _ => None,
    })
}

fn get_int(fields: &[(String, DataValue)], key: &str) -> Option<i64> {
    fields.iter().find_map(|(k, v)| match (k == key, v) {
        (true, DataValue::Int(n)) => Some(*n),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"{
      "version": 1,
      "background": "#1e1e2e",
      "foreground": "#cdd6f4",
      "accent": "#89b4fa",
      "success": "#a6e3a1",
      "warning": "#f9e2af",
      "error": "#f38ba8",
      "muted": "#6c7086"
    }"##;

    #[test]
    fn parses_valid_theme_json() {
        let Some(theme) = parse_theme_json(SAMPLE) else {
            assert!(parse_theme_json(SAMPLE).is_some());
            return;
        };
        assert_eq!(theme.version, 1);
        assert_eq!(theme.accent, "#89b4fa");
        assert_eq!(
            EcosystemTheme::ansi_fg(&theme.error),
            Some("\x1b[38;2;243;139;168m".to_owned())
        );
        assert!(theme.to_fzf_default_opts().contains("--color=bg+:#1e1e2e"));
        assert!(theme.to_fzf_default_opts().contains("hl:#f38ba8"));
    }

    #[test]
    fn rejects_unsupported_schema_version() {
        let raw = SAMPLE.replace("\"version\": 1", "\"version\": 99");
        assert!(parse_theme_json(&raw).is_none());
    }

    #[test]
    fn caches_by_mtime_until_file_changes() {
        let path = std::env::temp_dir().join(format!("dimash-theme-{}.json", std::process::id()));
        assert!(fs::write(&path, SAMPLE).is_ok());
        let mut cache = ThemeCache::default();
        assert_eq!(
            cache.get_or_reload_from(&path).map(|t| t.accent.as_str()),
            Some("#89b4fa")
        );
        assert!(cache.get_or_reload_from(&path).is_some());
        let _ = fs::remove_file(&path);
    }
}
