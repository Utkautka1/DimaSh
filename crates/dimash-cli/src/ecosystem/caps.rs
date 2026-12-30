//! Однократное обнаружение возможностей `dimaster` и политики экосистемы.
//!
//! Слой не делает ни одного `spawn` в неинтерактивных режимах (`-c`, скрипт,
//! `--no-config`): обнаружение запускается явно из интерактивного REPL и
//! кэшируется в `EcosystemCaps` на всю сессию.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Имя env-переменной, через которую `dimash` объявляет себя терминалу.
pub const DIMASTER_SHELL_ENV: &str = "DIMASTER_SHELL";

/// Стабильное значение `DIMASTER_SHELL` для сессий `dimash`.
pub const DIMASTER_SHELL_VALUE: &str = "dimash";

/// Имя env-переменной со списком активных возможностей экосистемы.
pub const DIMASTER_CAPS_ENV: &str = "DIMASTER_CAPS";

/// Политика безопасного удаления `trash` при опасном `rm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrashPolicy {
    /// Показывать подсказку с эквивалентной командой `dimaster trash`.
    #[default]
    Hint,
    /// Запрашивать подтверждение перед опасным `rm` (обрабатывается guard).
    Confirm,
    /// Полностью отключить подсказки `trash`.
    Off,
}

impl TrashPolicy {
    /// Разбирает строковое значение политики из Lua-конфига.
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "confirm" => Self::Confirm,
            "off" | "disabled" | "false" => Self::Off,
            _ => Self::Hint,
        }
    }

    /// Возвращает стабильное строковое представление политики.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hint => "hint",
            Self::Confirm => "confirm",
            Self::Off => "off",
        }
    }
}

/// Логические группы модулей экосистемы, управляемые через Lua.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EcosystemModule {
    /// Frecency-навигация `dimaster jump` для `z`.
    Jump,
    /// TUI и запись истории `dimaster history`.
    History,
    /// Интерактивный просмотрщик данных `dimaster view`.
    View,
    /// Нативный промпт `dimaster prompt`.
    Prompt,
    /// Shell-интеграция терминала `OSC 7/8/133/633`.
    Osc,
    /// Политика `trash` для опасного `rm`.
    Trash,
    /// Обёртки `find`/`search`/`tree`/`list`/`show`/`changes`/`pack`/`unpack`.
    Pretty,
    /// TUI-обёртки `docker`, `top`, `icat`.
    Tui,
    /// Синхронизация палитры через `~/.local/state/dimas/theme.json`.
    Theme,
}

impl EcosystemModule {
    /// Полный список модулей для детерминированного перебора.
    pub const ALL: [Self; 9] = [
        Self::Jump,
        Self::History,
        Self::View,
        Self::Prompt,
        Self::Osc,
        Self::Trash,
        Self::Pretty,
        Self::Tui,
        Self::Theme,
    ];

    /// Возвращает стабильное имя модуля для `DIMASTER_CAPS` и Lua.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Jump => "jump",
            Self::History => "history",
            Self::View => "view",
            Self::Prompt => "prompt",
            Self::Osc => "osc",
            Self::Trash => "trash",
            Self::Pretty => "pretty",
            Self::Tui => "tui",
            Self::Theme => "theme",
        }
    }
}

/// Настройки экосистемы, собранные из Lua-конфига или значений по умолчанию.
#[derive(Debug, Clone)]
pub struct EcosystemConfig {
    /// Глобальный переключатель авто-интеграции с `dimaster`.
    pub enabled: bool,
    /// Ручное переопределение пути к бинарнику `dimaster`.
    pub dimaster_bin: Option<PathBuf>,
    /// Включение/выключение конкретных модулей по ключу.
    pub modules: BTreeMap<String, bool>,
    /// Политика `trash` при опасном `rm`.
    pub trash_policy: TrashPolicy,
    /// Пользовательские fallback-команды (имя -> бинарник).
    pub fallbacks: BTreeMap<String, String>,
}

impl Default for EcosystemConfig {
    fn default() -> Self {
        let mut modules = BTreeMap::new();
        for module in EcosystemModule::ALL {
            modules.insert(module.key().to_owned(), true);
        }
        Self {
            enabled: true,
            dimaster_bin: None,
            modules,
            trash_policy: TrashPolicy::Hint,
            fallbacks: BTreeMap::new(),
        }
    }
}

impl EcosystemConfig {
    /// Сообщает, разрешён ли модуль в конфигурации.
    pub fn is_module_enabled(&self, module: EcosystemModule) -> bool {
        self.enabled && self.modules.get(module.key()).copied().unwrap_or(true)
    }

    /// Возвращает переопределённую fallback-команду, если задана в Lua.
    pub fn fallback_for(&self, name: &str) -> Option<&str> {
        self.fallbacks.get(name).map(String::as_str)
    }
}

/// Закэшированные возможности текущей интерактивной сессии.
#[derive(Debug, Clone)]
pub struct EcosystemCaps {
    bin: Option<PathBuf>,
    config: EcosystemConfig,
    inside_dimaster: bool,
}

impl EcosystemCaps {
    /// Создаёт пустой набор возможностей без обращения к диску и `PATH`.
    pub fn disabled() -> Self {
        Self {
            bin: None,
            config: EcosystemConfig {
                enabled: false,
                ..EcosystemConfig::default()
            },
            inside_dimaster: false,
        }
    }

    /// Обнаруживает `dimaster` один раз для интерактивной сессии.
    pub fn discover(config: EcosystemConfig) -> Self {
        let inside_dimaster = std::env::var("TERM_PROGRAM").as_deref() == Ok("dimaster");
        let bin = if config.enabled {
            find_dimaster_bin(config.dimaster_bin.as_deref())
        } else {
            None
        };
        Self {
            bin,
            config,
            inside_dimaster,
        }
    }

    /// Собирает возможности с явно переданным путём (удобно для unit-тестов).
    pub fn with_bin(bin: Option<PathBuf>, config: EcosystemConfig, inside_dimaster: bool) -> Self {
        Self {
            bin,
            config,
            inside_dimaster,
        }
    }

    /// Возвращает путь к найденному `dimaster`, если он доступен.
    pub fn dimaster_bin(&self) -> Option<&Path> {
        self.bin.as_deref()
    }

    /// Сообщает, запущен ли `dimash` внутри терминала DimaSter.
    pub const fn is_inside_dimaster(&self) -> bool {
        self.inside_dimaster
    }

    /// Сообщает, активен ли указанный модуль с учётом наличия `dimaster`.
    pub fn has(&self, module: EcosystemModule) -> bool {
        if !self.config.is_module_enabled(module) {
            return false;
        }
        match module {
            EcosystemModule::Osc | EcosystemModule::Theme => true,
            _ => self.bin.is_some(),
        }
    }

    /// Возвращает текущую политику `trash`.
    pub const fn trash_policy(&self) -> TrashPolicy {
        self.config.trash_policy
    }

    /// Возвращает настроенный fallback для указанной команды.
    pub fn fallback_for(&self, name: &str) -> Option<&str> {
        self.config.fallback_for(name)
    }

    /// Формирует стабильное значение env-переменной `DIMASTER_CAPS`.
    pub fn caps_env_value(&self) -> String {
        let mut names: Vec<&str> = EcosystemModule::ALL
            .into_iter()
            .filter(|&module| self.has(module))
            .map(EcosystemModule::key)
            .collect();
        names.sort_unstable();
        names.join(",")
    }

    /// Возвращает пары env для экспорта в интерактивную сессию `dimash`.
    pub fn session_env_pairs(&self) -> Vec<(String, String)> {
        vec![
            (
                DIMASTER_SHELL_ENV.to_owned(),
                DIMASTER_SHELL_VALUE.to_owned(),
            ),
            (DIMASTER_CAPS_ENV.to_owned(), self.caps_env_value()),
        ]
    }
}

fn find_dimaster_bin(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = override_path {
        return is_executable(path).then(|| path.to_path_buf());
    }
    if let Some(env_bin) = std::env::var_os("DIMASTER_BIN") {
        let candidate = PathBuf::from(env_bin);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    find_in_path("dimaster").or_else(find_in_local_bin)
}

/// Проверяет стандартный пользовательский каталог `~/.local/bin/dimaster`,
/// если он не добавлен в `$PATH` (частый случай при запуске из IDE или tty).
fn find_in_local_bin() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let candidate = PathBuf::from(home).join(".local/bin/dimaster");
    is_executable(&candidate).then_some(candidate)
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_caps_expose_no_modules() {
        let caps = EcosystemCaps::disabled();
        assert!(caps.dimaster_bin().is_none());
        assert!(!caps.has(EcosystemModule::Jump));
        assert!(!caps.has(EcosystemModule::Osc));
        assert_eq!(caps.caps_env_value(), "");
    }

    #[test]
    fn osc_stays_available_without_dimaster_binary() {
        let caps = EcosystemCaps::with_bin(None, EcosystemConfig::default(), false);
        assert!(caps.has(EcosystemModule::Osc));
        assert!(!caps.has(EcosystemModule::Jump));
        assert_eq!(caps.caps_env_value(), "osc,theme");
    }

    #[test]
    fn enabled_caps_respect_per_module_overrides() {
        let mut cfg = EcosystemConfig::default();
        cfg.modules.insert("tui".to_owned(), false);
        cfg.trash_policy = TrashPolicy::Confirm;
        let caps = EcosystemCaps::with_bin(Some(PathBuf::from("/bin/true")), cfg, true);
        assert!(caps.has(EcosystemModule::Jump));
        assert!(!caps.has(EcosystemModule::Tui));
        assert_eq!(caps.trash_policy(), TrashPolicy::Confirm);
        assert_eq!(
            caps.caps_env_value(),
            "history,jump,osc,pretty,prompt,theme,trash,view"
        );
    }

    #[test]
    fn trash_policy_parses_known_values() {
        assert_eq!(TrashPolicy::parse("hint"), TrashPolicy::Hint);
        assert_eq!(TrashPolicy::parse("confirm"), TrashPolicy::Confirm);
        assert_eq!(TrashPolicy::parse("off"), TrashPolicy::Off);
        assert_eq!(TrashPolicy::parse("unknown"), TrashPolicy::Hint);
    }
}
