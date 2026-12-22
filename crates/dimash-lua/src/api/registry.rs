//! Потокобезопасный реестр скомпилированных Lua-хуков.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::engine::value::{LuaTable, LuaValue, NativeFunc, lock_table};
use crate::engine::vm::LuaVm;
use crate::error::{LuaError, LuaErrorCode, LuaResult};
use crate::timeout::TimeoutConfig;

/// Реестр Lua-функций, вызываемых адаптерами подсистем dimash.
///
/// Имена хранятся отдельно от глобальной таблицы, чтобы замена callback
/// была атомарной относительно вызовов из интерактивных провайдеров.
#[derive(Clone)]
pub struct HookRegistry {
    vm: Arc<Mutex<LuaVm>>,
    hooks: Arc<Mutex<BTreeMap<String, LuaValue>>>,
    timeout: Arc<Mutex<TimeoutConfig>>,
}

impl HookRegistry {
    /// Создаёт реестр поверх общего Lua VM.
    pub fn new(vm: Arc<Mutex<LuaVm>>) -> Self {
        Self {
            vm,
            hooks: Arc::new(Mutex::new(BTreeMap::new())),
            timeout: Arc::new(Mutex::new(TimeoutConfig::with_duration(
                std::time::Duration::from_millis(50),
            ))),
        }
    }

    /// Устанавливает глобальную таблицу `dimash` с регистраторами ключевых callbacks.
    pub fn install_api(&self) {
        let mut root = LuaTable::new();
        let mut config = LuaTable::new();
        config.set_str("strict_errors", LuaValue::Bool(false));
        config.set_str("guard_mode", LuaValue::Str("warn".into()));
        config.set_str("provider_timeout_ms", LuaValue::Int(50));
        let timeout_cell = Arc::clone(&self.timeout);
        config.set_str(
            "set_provider_timeout_ms",
            LuaValue::NativeFn(NativeFunc::new(
                "dimash.config.set_provider_timeout_ms",
                move |args| set_timeout(&timeout_cell, args),
            )),
        );
        root.set_str("config", LuaValue::Table(shared_table(config)));
        root.set_str("hooks", LuaValue::Table(self.hooks_namespace()));
        install_callback_namespace(&mut root, "diagnostics", &["hint"], &self.hooks);
        install_callback_namespace(
            &mut root,
            "prompt",
            &["left", "right", "multiline"],
            &self.hooks,
        );
        install_callback_namespace(&mut root, "completion", &["provider"], &self.hooks);
        install_callback_namespace(
            &mut root,
            "theme",
            &["colors", "highlight", "table"],
            &self.hooks,
        );
        install_callback_namespace(&mut root, "keymap", &["map"], &self.hooks);
        install_callback_namespace(
            &mut root,
            "guard",
            &["rule", "confirm", "findings"],
            &self.hooks,
        );
        install_callback_namespace(&mut root, "builtin", &["register"], &self.hooks);
        install_callback_namespace(
            &mut root,
            "history",
            &[
                "should_record",
                "should_snapshot",
                "max_tail_bytes",
                "secret_patterns",
                "markdown_template",
                "transform_snapshot",
            ],
            &self.hooks,
        );
        install_callback_namespace(
            &mut root,
            "context",
            &["profile_changed", "detector"],
            &self.hooks,
        );
        install_callback_namespace(
            &mut root,
            "data",
            &["operator", "format_table", "compare", "bridge_format"],
            &self.hooks,
        );
        super::ecosystem::install_ecosystem_namespace(&mut root);
        lock_recover(&self.vm).set_global("dimash", LuaValue::Table(shared_table(root)));
    }

    fn hooks_namespace(&self) -> Arc<Mutex<LuaTable>> {
        let mut hooks = LuaTable::new();
        let store = Arc::clone(&self.hooks);
        hooks.set_str(
            "on",
            LuaValue::NativeFn(NativeFunc::new("dimash.hooks.on", move |args| {
                register_callback(&store, args)
            })),
        );
        shared_table(hooks)
    }

    /// Регистрирует или заменяет callback по стабильному имени события.
    pub fn register(&self, name: impl Into<String>, callback: LuaValue) -> LuaResult<()> {
        if !matches!(callback, LuaValue::Function(_) | LuaValue::NativeFn(_)) {
            return Err(LuaError::new(
                LuaErrorCode::RuntimeError,
                "hook must be a function",
            ));
        }
        lock_recover(&self.hooks).insert(name.into(), callback);
        Ok(())
    }

    /// Удаляет callback и сообщает, был ли он зарегистрирован.
    pub fn unregister(&self, name: &str) -> bool {
        lock_recover(&self.hooks).remove(name).is_some()
    }

    /// Проверяет наличие callback без вызова Lua.
    pub fn contains(&self, name: &str) -> bool {
        lock_recover(&self.hooks).contains_key(name)
    }

    /// Настраивает лимит, используемый последующими вызовами callback.
    pub fn set_timeout(&self, timeout: TimeoutConfig) {
        *lock_recover(&self.timeout) = timeout;
    }

    /// Вызывает callback, если он зарегистрирован, передавая аргументы позиционно.
    pub fn call(&self, name: &str, args: &[LuaValue]) -> LuaResult<Option<Vec<LuaValue>>> {
        let Some(callback) = lock_recover(&self.hooks).get(name).cloned() else {
            return Ok(None);
        };
        let timeout = *lock_recover(&self.timeout);
        let result = lock_recover(&self.vm).call_value_with_timeout(&callback, args, timeout)?;
        Ok(Some(result))
    }

    /// Возвращает имена callback для построения динамических detector/rule списков.
    pub fn names(&self) -> Vec<String> {
        lock_recover(&self.hooks).keys().cloned().collect()
    }

    /// Применяет Lua-изменения `provider_timeout_ms` к hot-path hooks.
    pub fn sync_config_timeout(&self) {
        let millis = self
            .config_value("provider_timeout_ms")
            .and_then(|value| value.as_i64());
        let timeout = millis
            .and_then(|ms| u64::try_from(ms).ok())
            .filter(|ms| *ms > 0)
            .map(std::time::Duration::from_millis)
            .map(TimeoutConfig::with_duration)
            .unwrap_or_else(TimeoutConfig::disabled);
        self.set_timeout(timeout);
    }

    /// Читает верхнеуровневое поле таблицы `dimash`.
    pub(crate) fn root_field(&self, name: &str) -> Option<LuaValue> {
        let vm = lock_recover(&self.vm);
        table_field(&vm.get_global("dimash"), name)
    }

    /// Читает скалярную настройку из `dimash.config`.
    pub fn config_value(&self, name: &str) -> Option<LuaValue> {
        let vm = lock_recover(&self.vm);
        table_field(&table_field(&vm.get_global("dimash"), "config")?, name)
    }

    /// Возвращает число активных callback для диагностики и тестов.
    pub fn len(&self) -> usize {
        lock_recover(&self.hooks).len()
    }

    /// Указывает, что реестр пуст.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Применяет callback-настройку timeout в миллисекундах (`0` отключает).
fn set_timeout(cell: &Arc<Mutex<TimeoutConfig>>, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
    let Some(value) = args.first().and_then(LuaValue::as_i64) else {
        return callback_error("timeout milliseconds expected");
    };
    let timeout = u64::try_from(value)
        .ok()
        .filter(|ms| *ms > 0)
        .map(std::time::Duration::from_millis)
        .map(TimeoutConfig::with_duration)
        .unwrap_or_else(TimeoutConfig::disabled);
    *lock_recover(cell) = timeout;
    Ok(Vec::new())
}

/// Создаёт таблицу Lua, доступную по общей ссылке.
fn shared_table(table: LuaTable) -> Arc<Mutex<LuaTable>> {
    table.shared()
}

/// Создаёт namespace, чьи методы регистрируют callback в общем hook store.
fn install_callback_namespace(
    root: &mut LuaTable,
    name: &str,
    methods: &[&str],
    store: &Arc<Mutex<BTreeMap<String, LuaValue>>>,
) {
    let mut namespace = LuaTable::new();
    for method in methods {
        let key = format!("{name}.{method}");
        let callbacks = Arc::clone(store);
        let fn_name = format!("dimash.{key}");
        namespace.set_str(
            *method,
            LuaValue::NativeFn(NativeFunc::new(fn_name, move |args| {
                register_namespace_callback(&callbacks, &key, args)
            })),
        );
    }
    root.set_str(name, LuaValue::Table(shared_table(namespace)));
}

/// Регистрирует callbacks с динамическим именем для операторов, детекторов и builtins.
fn register_namespace_callback(
    store: &Arc<Mutex<BTreeMap<String, LuaValue>>>,
    key: &str,
    args: &[LuaValue],
) -> LuaResult<Vec<LuaValue>> {
    if matches!(
        key,
        "data.operator" | "context.detector" | "guard.rule" | "builtin.register"
    ) {
        let Some(LuaValue::Str(name)) = args.first() else {
            return callback_error("registration name expected");
        };
        let callback_name = if key == "builtin.register" {
            format!("builtin:{name}")
        } else {
            format!("{key}.{name}")
        };
        return register_named_callback(store, &callback_name, &args[1..]);
    }
    let callback_name = if key == "theme.table" {
        "data.format_table"
    } else {
        key
    };
    register_named_callback(store, callback_name, args)
}

/// Регистрирует `hooks.on(event, fn)` после проверки аргументов.
fn register_callback(
    store: &Arc<Mutex<BTreeMap<String, LuaValue>>>,
    args: &[LuaValue],
) -> LuaResult<Vec<LuaValue>> {
    let Some(LuaValue::Str(name)) = args.first() else {
        return callback_error("hook event name expected");
    };
    register_named_callback(store, name, &args[1..])
}

/// Регистрирует callback под заранее заданным именем namespace API.
fn register_named_callback(
    store: &Arc<Mutex<BTreeMap<String, LuaValue>>>,
    name: &str,
    args: &[LuaValue],
) -> LuaResult<Vec<LuaValue>> {
    let Some(callback) = args.first() else {
        return callback_error("callback function expected");
    };
    if !matches!(callback, LuaValue::Function(_) | LuaValue::NativeFn(_)) {
        return callback_error("callback must be a function");
    };
    lock_recover(store).insert(name.to_string(), callback.clone());
    Ok(Vec::new())
}

/// Возвращает типизированную ошибку некорректной регистрации callback.
fn callback_error<T>(message: &str) -> LuaResult<T> {
    Err(LuaError::new(LuaErrorCode::RuntimeError, message))
}

/// Извлекает строковое поле Lua-таблицы для компактных адаптеров API.
pub fn table_field(table: &LuaValue, key: &str) -> Option<LuaValue> {
    match table {
        LuaValue::Table(value) => Some(lock_table(value).get_str(key)),
        _ => None,
    }
}

/// Извлекает mutex-пayload даже после паники внешнего Rust-плагина.
fn lock_recover<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_stores_and_removes_callbacks() {
        let registry = HookRegistry::new(Arc::new(Mutex::new(LuaVm::new())));
        let callback = LuaValue::NativeFn(crate::engine::value::NativeFunc::new("hook", |_| {
            Ok(vec![])
        }));
        assert!(registry.register("preexec", callback).is_ok());
        assert!(registry.contains("preexec"));
        assert!(registry.unregister("preexec"));
        assert!(registry.is_empty());
    }

    #[test]
    fn lua_namespace_registers_callbacks_for_adapters() {
        let vm = Arc::new(Mutex::new(LuaVm::new()));
        let registry = HookRegistry::new(Arc::clone(&vm));
        registry.install_api();
        if let Ok(mut vm) = vm.lock() {
            assert!(vm.eval("init.lua", "dimash.hooks.on('preexec', function() return true end); dimash.prompt.left(function() return '>' end); dimash.config.strict_errors = true; dimash.config.set_provider_timeout_ms(0)").is_ok());
        }
        assert!(registry.contains("preexec"));
        assert!(registry.contains("prompt.left"));
        if let Ok(mut vm) = vm.lock() {
            assert!(vm.eval("registrations.lua", "dimash.builtin.register('hello', function() return 0 end); dimash.data.operator('map', function(value) return value end); dimash.context.detector('local', function() return {id='local', name='Local'} end); dimash.guard.rule('safe', function() return nil end)").is_ok());
        }
        assert!(registry.contains("builtin:hello"));
        assert!(registry.contains("data.operator.map"));
        assert!(registry.contains("context.detector.local"));
        assert!(registry.contains("guard.rule.safe"));
        assert_eq!(
            registry
                .config_value("strict_errors")
                .and_then(|value| value.as_bool()),
            Some(true)
        );
        assert!(!lock_recover(&registry.timeout).is_enabled());
    }

    #[test]
    fn registry_rejects_non_functions() {
        let registry = HookRegistry::new(Arc::new(Mutex::new(LuaVm::new())));
        assert!(registry.register("preexec", LuaValue::Int(1)).is_err());
    }
}
