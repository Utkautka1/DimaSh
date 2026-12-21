//! Адаптер пользовательских Lua-подсказок к синтаксическим диагностикам.

use dimash_syntax::diagnostics::{DiagnosticCode, HintProvider};

use crate::api::HookRegistry;
use crate::engine::value::LuaValue;

/// Подменяет отдельные встроенные подсказки, сохраняя `None` для fallback.
pub struct LuaHintProvider {
    registry: HookRegistry,
}

impl LuaHintProvider {
    /// Создаёт provider поверх общей таблицы Lua callbacks.
    pub fn new(registry: HookRegistry) -> Self {
        Self { registry }
    }
}

impl HintProvider for LuaHintProvider {
    fn hint_for(&self, code: DiagnosticCode) -> Option<String> {
        let values = self
            .registry
            .call("diagnostics.hint", &[LuaValue::Str(code.as_str().into())])
            .ok()
            .flatten()?;
        match values.first()? {
            LuaValue::Str(text) => Some(text.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::value::NativeFunc;
    use crate::engine::vm::LuaVm;
    use std::sync::{Arc, Mutex};

    #[test]
    fn returns_custom_hint_for_registered_diagnostic() {
        let registry = HookRegistry::new(Arc::new(Mutex::new(LuaVm::new())));
        let callback = LuaValue::NativeFn(NativeFunc::new("hint", |_| {
            Ok(vec![LuaValue::Str("fix it".into())])
        }));
        assert!(registry.register("diagnostics.hint", callback).is_ok());
        assert_eq!(
            LuaHintProvider::new(registry)
                .hint_for(DiagnosticCode::InvalidSyntax)
                .as_deref(),
            Some("fix it")
        );
    }
}
