//! Адаптеры структурированных данных и истории для Lua callback registry.

use std::cmp::Ordering;

use dimash_data::{
    BridgeFormat, DataError, DataHooks as DataHooksTrait, DataOperator, DataResult, DataValue,
    TableFormatter,
};
use dimash_history::{HistoryEntry, HistoryFilter, IncidentSnapshot, SnapshotPolicy};

use crate::api::HookRegistry;
use crate::bridge::{data_to_lua, history_entry_to_lua, lua_to_data};
use crate::engine::value::LuaValue;

/// Реализует пользовательские data operators и table formatter через Lua.
#[derive(Clone)]
pub struct LuaDataHooks {
    /// Общий реестр callbacks Lua.
    registry: HookRegistry,
}

impl LuaDataHooks {
    /// Создаёт адаптер для callback-ов `data.operator.<name>` и `data.format_table`.
    pub fn new(registry: HookRegistry) -> Self {
        Self { registry }
    }
}

impl DataHooksTrait for LuaDataHooks {
    fn on_custom_operator(
        &mut self,
        name: &str,
        input: &DataValue,
        args: &[String],
    ) -> Option<DataResult<DataValue>> {
        let callback = format!("data.operator.{name}");
        let mut values = vec![data_to_lua(input)];
        values.extend(args.iter().cloned().map(LuaValue::Str));
        self.registry
            .contains(&callback)
            .then(|| call_data(&self.registry, &callback, &values))
    }

    fn table_formatter(&self) -> Option<&dyn TableFormatter> {
        self.registry.contains("data.format_table").then_some(self)
    }

    fn custom_comparator(&mut self, left: &DataValue, right: &DataValue) -> Option<Ordering> {
        let a = data_to_lua(left);
        let b = data_to_lua(right);
        let value = self
            .registry
            .call("data.compare", &[a, b])
            .ok()
            .flatten()?
            .first()?
            .as_i64()?;
        Some(if value < 0 {
            Ordering::Less
        } else if value > 0 {
            Ordering::Greater
        } else {
            Ordering::Equal
        })
    }

    fn default_bridge_format(&self) -> BridgeFormat {
        self.registry
            .call("data.bridge_format", &[])
            .ok()
            .flatten()
            .and_then(|values| values.first().cloned())
            .and_then(|value| value.as_str().map(str::to_owned))
            .filter(|value| value.eq_ignore_ascii_case("table"))
            .map_or(BridgeFormat::Jsonl, |_| BridgeFormat::Table)
    }
}

impl TableFormatter for LuaDataHooks {
    fn format_table(&self, value: &DataValue) -> DataResult<String> {
        let result = call_data(&self.registry, "data.format_table", &[data_to_lua(value)])?;
        match result {
            DataValue::String(text) => Ok(text),
            _ => Err(DataError::hook("formatter must return a string")),
        }
    }
}

/// Реестр стандартных Lua operators реализуется по имени Lua callback.
impl DataOperator for LuaDataHooks {
    fn name(&self) -> &str {
        "lua"
    }
    fn apply(&mut self, input: &DataValue, args: &[String]) -> DataResult<DataValue> {
        self.on_custom_operator("lua", input, args)
            .unwrap_or_else(|| Err(DataError::hook("operator is not registered")))
    }
}

/// Адаптер правил фильтрации и снимков истории.
pub struct LuaHistoryHooks {
    registry: HookRegistry,
    secrets: Vec<String>,
    markdown: Option<String>,
}

impl LuaHistoryHooks {
    /// Создаёт адаптер для callbacks `history.*`.
    pub fn new(registry: HookRegistry) -> Self {
        let secrets = read_string_list(&registry, "history.secret_patterns");
        let markdown = read_string(&registry, "history.markdown_template");
        Self {
            registry,
            secrets,
            markdown,
        }
    }

    fn call(&self, name: &str, args: &[LuaValue]) -> Option<Vec<LuaValue>> {
        self.registry.call(name, args).ok().flatten()
    }
}

impl HistoryFilter for LuaHistoryHooks {
    fn should_record(&self, entry: &HistoryEntry) -> bool {
        let Some(values) = self.call("history.should_record", &[history_entry_to_lua(entry)])
        else {
            return true;
        };
        matches!(values.first(), Some(LuaValue::Bool(true)))
    }
}

impl SnapshotPolicy for LuaHistoryHooks {
    fn should_snapshot(&self, exit_code: i32, command: &str, manual_report: bool) -> bool {
        let args = [
            LuaValue::Int(i64::from(exit_code)),
            LuaValue::Str(command.into()),
            LuaValue::Bool(manual_report),
        ];
        self.call("history.should_snapshot", &args)
            .and_then(|v| v.first().cloned())
            .and_then(|v| v.as_bool())
            .unwrap_or(manual_report || exit_code != 0)
    }

    fn max_tail_bytes(&self) -> usize {
        self.call("history.max_tail_bytes", &[])
            .and_then(|v| v.first().cloned())
            .and_then(|v| v.as_i64())
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(dimash_history::DEFAULT_MAX_TAIL_BYTES)
    }

    fn secret_patterns(&self) -> &[String] {
        &self.secrets
    }

    fn markdown_template(&self) -> Option<&str> {
        self.markdown.as_deref()
    }

    fn transform_snapshot(&self, snapshot: IncidentSnapshot) -> IncidentSnapshot {
        let input = data_to_lua(&snapshot.to_data_value());
        let Some(changed) = self
            .call("history.transform_snapshot", &[input])
            .and_then(|values| values.first().cloned())
        else {
            return snapshot;
        };
        let Ok(value) = lua_to_data(&changed) else {
            return snapshot;
        };
        dimash_history::IncidentSnapshot::from_data_value(&value).unwrap_or(snapshot)
    }
}

fn read_string(registry: &HookRegistry, name: &str) -> Option<String> {
    registry
        .call(name, &[])
        .ok()
        .flatten()?
        .first()?
        .as_str()
        .map(str::to_owned)
}

fn read_string_list(registry: &HookRegistry, name: &str) -> Vec<String> {
    registry
        .call(name, &[])
        .ok()
        .flatten()
        .and_then(|values| values.first().cloned())
        .and_then(|value| lua_to_data(&value).ok())
        .and_then(|value| match value {
            DataValue::List(items) => Some(
                items
                    .into_iter()
                    .filter_map(|item| match item {
                        DataValue::String(text) => Some(text),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default()
}

fn call_data(registry: &HookRegistry, name: &str, args: &[LuaValue]) -> DataResult<DataValue> {
    let output = registry
        .call(name, args)
        .map_err(|error| DataError::hook(error.to_string()))?
        .ok_or_else(|| DataError::hook(format!("Lua callback {name} is missing")))?;
    output
        .first()
        .ok_or_else(|| DataError::hook("callback returned no value"))
        .and_then(|value| lua_to_data(value).map_err(|error| DataError::hook(error.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::value::NativeFunc;
    use crate::engine::vm::LuaVm;
    use std::sync::{Arc, Mutex};

    #[test]
    fn custom_data_operator_roundtrips_bridge_value() {
        let registry = HookRegistry::new(Arc::new(Mutex::new(LuaVm::new())));
        let callback = LuaValue::NativeFn(NativeFunc::new("op", |args| Ok(vec![args[0].clone()])));
        assert!(registry.register("data.operator.echo", callback).is_ok());
        let mut hooks = LuaDataHooks::new(registry);
        assert_eq!(
            hooks.on_custom_operator("echo", &DataValue::Int(7), &[]),
            Some(Ok(DataValue::Int(7)))
        );
    }

    #[test]
    fn history_callback_uses_fallback_when_missing() {
        let registry = HookRegistry::new(Arc::new(Mutex::new(LuaVm::new())));
        let hooks = LuaHistoryHooks::new(registry);
        let entry = HistoryEntry {
            id: 1,
            ts: 1,
            cmd: "ls".into(),
            cwd: "/tmp".into(),
            exit_code: 0,
            duration_ms: 0,
            context: "default".into(),
            host: "host".into(),
        };
        assert!(hooks.should_record(&entry));
        assert!(!hooks.should_snapshot(0, "true", false));
        assert!(hooks.should_snapshot(1, "false", false));
    }

    #[test]
    fn history_transform_callback_can_update_snapshot() {
        let vm = Arc::new(Mutex::new(LuaVm::new()));
        let registry = HookRegistry::new(Arc::clone(&vm));
        registry.install_api();
        if let Ok(mut vm) = vm.lock() {
            assert!(vm.eval("history.lua", "dimash.history.transform_snapshot(function(s) s.command = 'changed'; return s end)").is_ok());
        }
        let hooks = LuaHistoryHooks::new(registry);
        assert_eq!(
            hooks.transform_snapshot(sample_snapshot()).command,
            "changed"
        );
    }

    fn sample_snapshot() -> IncidentSnapshot {
        IncidentSnapshot {
            id: 1,
            ts: 1,
            command: "before".into(),
            args: Vec::new(),
            cwd: "/tmp".into(),
            exit_code: 1,
            duration_ms: 2,
            context: "default".into(),
            host: "host".into(),
            env_diff: dimash_history::EnvDiff::default(),
            stdout_tail: String::new(),
            stderr_tail: String::new(),
        }
    }
}
