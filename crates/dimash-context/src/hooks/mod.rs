//! Точки расширения (trait-хуки) подсистемы `dimash-context` для Lua-кастомизации.
//!
//! Определяют контракты без зависимости от `dimash-lua`, чтобы сохранить
//! ациклический DAG крейтов. По умолчанию используется [`NoopContextHooks`].

use std::collections::BTreeMap;
use std::path::Path;

use dimash_syntax::ast::Command;

use crate::guard::rules::GuardFinding;
use crate::profile::ContextProfile;

/// Trait пользовательского детектора контекста (например, из Lua-плагина).
pub trait ContextDetector {
    /// Стабильное имя детектора для логов и диагностики.
    fn name(&self) -> &str;

    /// Пробует определить дополнительный профиль по каталогу и env-переменным.
    fn detect(&self, cwd: &Path, env: &BTreeMap<String, String>) -> Option<ContextProfile>;
}

/// Trait пользовательского правила статического анализа команд в AST-guard.
pub trait GuardRule {
    /// Уникальный идентификатор правила (например, `"lua.no_force_push"`).
    fn id(&self) -> &str;

    /// Проверяет одиночную команду и возвращает найденные нарушения.
    fn check_command(&self, cmd: &Command, is_prod: bool) -> Vec<GuardFinding>;
}

/// Набор хуков кастомизации подсистемы контекста и защиты.
///
/// Позволяет подключать пользовательские детекторы, дополнительные правила
/// AST-guard и реагировать на смену активного профиля или срабатывания защиты.
pub trait ContextHooks {
    /// Уведомляет об изменении активного профиля контекста.
    fn on_profile_changed(&mut self, profile: &ContextProfile) {
        let _ = profile;
    }

    /// Уведомляет о найденных нарушениях AST-guard перед выполнением команды.
    fn on_guard_findings(&mut self, findings: &[GuardFinding]) {
        let _ = findings;
    }

    /// Возвращает дополнительные детекторы контекста.
    fn detectors(&self) -> &[Box<dyn ContextDetector>] {
        &[]
    }

    /// Возвращает дополнительные пользовательские правила guard.
    fn guard_rules(&self) -> &[Box<dyn GuardRule>] {
        &[]
    }
}

/// Заглушка хуков по умолчанию для режимов без Lua-конфига.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopContextHooks;

impl ContextHooks for NoopContextHooks {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_hooks_are_empty() {
        let mut hooks = NoopContextHooks;
        let profile = ContextProfile::default();
        hooks.on_profile_changed(&profile);
        hooks.on_guard_findings(&[]);
        assert!(hooks.detectors().is_empty());
        assert!(hooks.guard_rules().is_empty());
    }
}
