//! Движок статической защиты команд AST-guard (`GuardEngine`).
//!
//! Объединяет режимы [`GuardMode`], встроенные правила [`rules`], полный
//! рекурсивный обход AST `analyzer` и интерактивный запрос подтверждения
//! [`ConfirmPrompter`]. Обеспечивает API для встроенной команды
//! `guard off|warn|block|status|check <cmd>`.

mod analyzer;
pub mod confirm;
pub mod mode;
pub mod rules;

use dimash_syntax::ast::Program;
use dimash_syntax::parse_source;

use crate::error::{ContextError, ContextResult};
use crate::hooks::GuardRule;

pub use analyzer::MAX_GUARD_DEPTH;
pub use confirm::{
    AlwaysAllowPrompter, AlwaysDenyPrompter, ConfirmPrompter, format_preview_targets,
};
pub use mode::GuardMode;
pub use rules::{CRITICAL_PATHS, GuardFinding, GuardSeverity, PROD_DESTRUCTIVE_COMMANDS};

/// Итоговое решение AST-guard о допустимости выполнения команды.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardDecision {
    /// Команда безопасна или защита отключена (`off`).
    Allow,
    /// Команда опасна, но пользователь явно подтвердил её в режиме `warn`.
    AllowWithWarning,
    /// Выполнение команды заблокировано (режим `block` или отказ в `warn`).
    Blocked,
}

impl GuardDecision {
    /// Возвращает `true`, если выполнение команды разрешено.
    pub const fn is_allowed(self) -> bool {
        !matches!(self, Self::Blocked)
    }
}

/// Подробный отчёт о проверке команды движком [`GuardEngine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardReport {
    /// Принятое решение о запуске команды.
    pub decision: GuardDecision,
    /// Режим работы движка в момент проверки.
    pub mode: GuardMode,
    /// Все обнаруженные нарушения безопасности.
    pub findings: Vec<GuardFinding>,
    /// Отформатированный предпросмотр целей для вывода пользователю.
    pub preview: String,
}

impl GuardReport {
    /// Преобразует заблокированный отчёт в типизированную ошибку `E0506`.
    pub fn into_result(self) -> ContextResult<Self> {
        if self.decision.is_allowed() {
            Ok(self)
        } else {
            Err(ContextError::guard_blocked(self.preview))
        }
    }
}

/// Статический анализатор и контроллер политики выполнения опасных команд.
pub struct GuardEngine {
    mode: GuardMode,
    custom_rules: Vec<Box<dyn GuardRule>>,
}

impl Default for GuardEngine {
    fn default() -> Self {
        Self::new(GuardMode::Warn)
    }
}

impl GuardEngine {
    /// Создаёт движок с заданным начальным режимом работы.
    pub fn new(mode: GuardMode) -> Self {
        Self {
            mode,
            custom_rules: Vec::new(),
        }
    }

    /// Возвращает текущий режим работы AST-guard.
    pub const fn mode(&self) -> GuardMode {
        self.mode
    }

    /// Устанавливает режим работы AST-guard.
    pub fn set_mode(&mut self, mode: GuardMode) {
        self.mode = mode;
    }

    /// Разбирает строковое имя режима (`off|warn|block`) и применяет его.
    pub fn set_mode_str(&mut self, raw: &str) -> ContextResult<GuardMode> {
        let mode = GuardMode::parse(raw)?;
        self.mode = mode;
        Ok(mode)
    }

    /// Регистрирует пользовательское правило проверки команд (например, из Lua).
    pub fn register_rule(&mut self, rule: Box<dyn GuardRule>) {
        self.custom_rules.push(rule);
    }

    /// Запускает только статический анализ AST без учёта режима блокировки.
    pub fn check_program(&self, program: &Program, is_prod: bool) -> Vec<GuardFinding> {
        analyzer::analyze_program(program, is_prod, &self.custom_rules)
    }

    /// Разбирает исходную строку команды и возвращает список найденных нарушений.
    pub fn check_source(&self, source: &str, is_prod: bool) -> Vec<GuardFinding> {
        let parsed = parse_source(source);
        self.check_program(&parsed.program, is_prod)
    }

    /// Применяет политику текущего режима к разобранному AST программы.
    pub fn evaluate(
        &self,
        program: &Program,
        is_prod: bool,
        prompter: &mut dyn ConfirmPrompter,
    ) -> GuardReport {
        if self.mode == GuardMode::Off {
            return GuardReport {
                decision: GuardDecision::Allow,
                mode: self.mode,
                findings: Vec::new(),
                preview: String::new(),
            };
        }
        let findings = self.check_program(program, is_prod);
        let preview = format_preview_targets(&findings);
        let decision = decide(self.mode, &findings, &preview, prompter);
        GuardReport {
            decision,
            mode: self.mode,
            findings,
            preview,
        }
    }

    /// Разбирает строку команды и оценивает её согласно текущему режиму.
    pub fn evaluate_source(
        &self,
        source: &str,
        is_prod: bool,
        prompter: &mut dyn ConfirmPrompter,
    ) -> GuardReport {
        let parsed = parse_source(source);
        self.evaluate(&parsed.program, is_prod, prompter)
    }

    /// Возвращает краткую строку статуса для команды `guard status`.
    pub fn status_text(&self, is_prod: bool) -> String {
        let prod_label = if is_prod { "да" } else { "нет" };
        format!(
            "AST-guard: режим={}, production={}, доп. правил={}",
            self.mode.as_str(),
            prod_label,
            self.custom_rules.len(),
        )
    }
}

/// Вычисляет итоговое решение по режиму, находкам и ответу пользователя.
fn decide(
    mode: GuardMode,
    findings: &[GuardFinding],
    preview: &str,
    prompter: &mut dyn ConfirmPrompter,
) -> GuardDecision {
    if findings.is_empty() {
        return GuardDecision::Allow;
    }
    match mode {
        GuardMode::Off => GuardDecision::Allow,
        GuardMode::Block => GuardDecision::Blocked,
        GuardMode::Warn => {
            if prompter.confirm(findings, preview) {
                GuardDecision::AllowWithWarning
            } else {
                GuardDecision::Blocked
            }
        }
    }
}
