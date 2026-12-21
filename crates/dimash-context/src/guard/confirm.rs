//! Контракт интерактивного подтверждения опасных команд (`ConfirmPrompter`).
//!
//! Отделяет принятие решения о запуске опасной операции от TTY/UI, позволяя
//! тестировать режим `warn` детерминированно и переопределять диалог из Lua.

use crate::guard::rules::GuardFinding;

/// Абстракция запроса подтверждения у пользователя при срабатывании `GuardMode::Warn`.
pub trait ConfirmPrompter {
    /// Запрашивает разрешение на выполнение команды по списку находок и целей.
    fn confirm(&mut self, findings: &[GuardFinding], preview: &str) -> bool;
}

/// Заглушка, всегда подтверждающая выполнение (для тестов или non-interactive allow).
#[derive(Debug, Default, Clone, Copy)]
pub struct AlwaysAllowPrompter;

impl ConfirmPrompter for AlwaysAllowPrompter {
    fn confirm(&mut self, _findings: &[GuardFinding], _preview: &str) -> bool {
        true
    }
}

/// Fail-safe заглушка, всегда отклоняющая опасную команду (по умолчанию в headless-режиме).
#[derive(Debug, Default, Clone, Copy)]
pub struct AlwaysDenyPrompter;

impl ConfirmPrompter for AlwaysDenyPrompter {
    fn confirm(&mut self, _findings: &[GuardFinding], _preview: &str) -> bool {
        false
    }
}

/// Форматирует человекочитаемый предпросмотр находок и затронутых целей.
pub fn format_preview_targets(findings: &[GuardFinding]) -> String {
    let mut lines = Vec::new();
    for finding in findings {
        if finding.targets.is_empty() {
            lines.push(format!("[{}] {}", finding.rule_id, finding.message));
        } else {
            let targets = finding.targets.join(", ");
            lines.push(format!(
                "[{}] {} (цели: {})",
                finding.rule_id, finding.message, targets
            ));
        }
    }
    lines.join("\n")
}
