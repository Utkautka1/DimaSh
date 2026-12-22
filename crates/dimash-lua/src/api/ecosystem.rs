//! Lua-конфигурация экосистемы `dimash.ecosystem`.
//!
//! Позволяет пользователю включать/выключать отдельные модули `dimaster`,
//! задавать путь к бинарнику, переопределять политику `trash` и fallback-команды
//! без перекомпиляции shell.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use crate::engine::value::{LuaKey, LuaTable, LuaValue, lock_table};

use super::registry::{HookRegistry, table_field};

/// Ключи модулей, доступных в таблице `dimash.ecosystem.modules`.
pub const ECOSYSTEM_MODULE_KEYS: &[&str] = &[
    "jump", "history", "view", "prompt", "osc", "trash", "pretty", "tui",
];

/// Снимок настроек `dimash.ecosystem` для передачи в `dimash-cli`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuaEcosystemConfig {
    /// Глобальный флаг активности интеграции с `dimaster`.
    pub enabled: bool,
    /// Ручной путь к бинарнику `dimaster` (`nil`/пустая строка — автопоиск).
    pub dimaster_bin: Option<PathBuf>,
    /// Карта `имя_модуля -> включён`.
    pub modules: BTreeMap<String, bool>,
    /// Политика `trash`: `"hint"` | `"confirm"` | `"off"`.
    pub trash_policy: String,
    /// Пользовательские fallback-команды (`имя -> команда`).
    pub fallbacks: BTreeMap<String, String>,
}

impl Default for LuaEcosystemConfig {
    fn default() -> Self {
        let mut modules = BTreeMap::new();
        for &key in ECOSYSTEM_MODULE_KEYS {
            modules.insert(key.to_owned(), true);
        }
        Self {
            enabled: true,
            dimaster_bin: None,
            modules,
            trash_policy: "hint".to_owned(),
            fallbacks: BTreeMap::new(),
        }
    }
}

/// Устанавливает таблицу `dimash.ecosystem` в корневой namespace `dimash`.
pub(crate) fn install_ecosystem_namespace(root: &mut LuaTable) {
    let mut eco = LuaTable::new();
    eco.set_str("enabled", LuaValue::Bool(true));
    eco.set_str("trash_policy", LuaValue::Str("hint".into()));
    eco.set_str("modules", LuaValue::Table(default_modules_table()));
    eco.set_str("fallbacks", LuaValue::Table(LuaTable::new().shared()));
    root.set_str("ecosystem", LuaValue::Table(eco.shared()));
}

fn default_modules_table() -> Arc<Mutex<LuaTable>> {
    let mut modules = LuaTable::new();
    for &key in ECOSYSTEM_MODULE_KEYS {
        modules.set_str(key, LuaValue::Bool(true));
    }
    modules.shared()
}

/// Читает текущие настройки `dimash.ecosystem` из `HookRegistry`.
pub fn read_ecosystem_config(registry: &HookRegistry) -> LuaEcosystemConfig {
    let Some(table) = registry.root_field("ecosystem") else {
        return LuaEcosystemConfig::default();
    };
    let mut config = LuaEcosystemConfig::default();
    apply_scalar_fields(&table, &mut config);
    apply_modules_table(&table, &mut config.modules);
    apply_fallbacks_table(&table, &mut config.fallbacks);
    config
}

fn apply_scalar_fields(table: &LuaValue, config: &mut LuaEcosystemConfig) {
    if let Some(enabled) = table_field(table, "enabled").and_then(|v| v.as_bool()) {
        config.enabled = enabled;
    }
    if let Some(LuaValue::Str(policy)) = table_field(table, "trash_policy") {
        config.trash_policy = policy;
    }
    if let Some(LuaValue::Str(bin)) = table_field(table, "dimaster_bin")
        && !bin.trim().is_empty()
    {
        config.dimaster_bin = Some(PathBuf::from(bin));
    }
}

fn apply_modules_table(table: &LuaValue, target: &mut BTreeMap<String, bool>) {
    let Some(modules) = table_field(table, "modules") else {
        return;
    };
    for &key in ECOSYSTEM_MODULE_KEYS {
        if let Some(flag) = table_field(&modules, key).and_then(|v| v.as_bool()) {
            target.insert(key.to_owned(), flag);
        }
    }
}

fn apply_fallbacks_table(table: &LuaValue, target: &mut BTreeMap<String, String>) {
    let Some(LuaValue::Table(fallbacks)) = table_field(table, "fallbacks") else {
        return;
    };
    let guard = lock_table(&fallbacks);
    for (key, value) in guard.entries() {
        if let (LuaKey::Str(name), LuaValue::Str(cmd)) = (key, value) {
            target.insert(name.clone(), cmd.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::engine::vm::LuaVm;

    #[test]
    fn reads_ecosystem_overrides_from_lua() {
        let vm = Arc::new(Mutex::new(LuaVm::new()));
        let registry = HookRegistry::new(Arc::clone(&vm));
        registry.install_api();
        if let Ok(mut guard) = vm.lock() {
            let script = "dimash.ecosystem.enabled = true; \
                          dimash.ecosystem.trash_policy = 'off'; \
                          dimash.ecosystem.dimaster_bin = '/opt/dimaster'; \
                          dimash.ecosystem.modules.tui = false; \
                          dimash.ecosystem.fallbacks.tree = 'ls -R'";
            assert!(guard.eval("eco.lua", script).is_ok());
        }
        let cfg = read_ecosystem_config(&registry);
        assert!(cfg.enabled);
        assert_eq!(cfg.trash_policy, "off");
        assert_eq!(cfg.dimaster_bin, Some(PathBuf::from("/opt/dimaster")));
        assert_eq!(cfg.modules.get("tui"), Some(&false));
        assert_eq!(cfg.modules.get("jump"), Some(&true));
        assert_eq!(cfg.fallbacks.get("tree").map(String::as_str), Some("ls -R"));
    }
}
