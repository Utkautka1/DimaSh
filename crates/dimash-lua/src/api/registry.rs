//! Потокобезопасный реестр скомпилированных Lua-хуков.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::engine::value::{LuaValue, lock_table};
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
            timeout: Arc::new(Mutex::new(TimeoutConfig::default())),
        }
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

    /// Возвращает число активных callback для диагностики и тестов.
    pub fn len(&self) -> usize {
        lock_recover(&self.hooks).len()
    }

    /// Указывает, что реестр пуст.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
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
    fn registry_rejects_non_functions() {
        let registry = HookRegistry::new(Arc::new(Mutex::new(LuaVm::new())));
        assert!(registry.register("preexec", LuaValue::Int(1)).is_err());
    }
}
