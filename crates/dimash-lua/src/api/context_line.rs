//! Адаптеры Lua callbacks для контекста и интерактивного редактора строки.

use std::collections::BTreeMap;
use std::path::Path;

use dimash_context::hooks::{ContextDetector, ContextHooks, GuardRule};
use dimash_context::{ContextProfile, GuardFinding};
use dimash_line::completion::{CompletionItem, CompletionRequest};
use dimash_line::error::LineError;
use dimash_line::highlight::ColorTheme;
use dimash_line::hooks::KeymapHook;
use dimash_line::hooks::{CompletionProvider, HighlightTheme, LineHooks, PromptProvider};
use dimash_line::keymap::{EditorAction, KeymapMode, ViMode};
use dimash_line::prompt::PromptContext;
use dimash_line::terminal::key::{Key, KeyEvent};
use dimash_syntax::ast::Command;

use crate::api::{HookRegistry, table_field};
use crate::bridge::{context_profile_to_lua, guard_finding_to_lua};
use crate::engine::value::LuaValue;

/// Реестр-хуков для context callbacks; владеет адаптерами, чтобы trait slices были стабильны.
pub struct LuaContextHooks {
    registry: HookRegistry,
    detectors: Vec<Box<dyn ContextDetector>>,
    rules: Vec<Box<dyn GuardRule>>,
}

impl LuaContextHooks {
    /// Создаёт адаптеры для всех callbacks `context.detector.*` и `guard.rule.*`.
    pub fn from_registry(registry: HookRegistry) -> Self {
        let names = registry.names();
        let detectors = names
            .iter()
            .filter_map(|name| name.strip_prefix("context.detector.").map(str::to_owned))
            .collect();
        let rules = names
            .iter()
            .filter_map(|name| name.strip_prefix("guard.rule.").map(str::to_owned))
            .collect();
        Self::new(registry, detectors, rules)
    }

    /// Создаёт адаптеры поверх общего реестра callbacks.
    pub fn new(registry: HookRegistry, detector_names: Vec<String>, rule_ids: Vec<String>) -> Self {
        let detectors = detector_names
            .into_iter()
            .map(|name| {
                Box::new(LuaDetector::new(name, registry.clone())) as Box<dyn ContextDetector>
            })
            .collect();
        let rules = rule_ids
            .into_iter()
            .map(|id| Box::new(LuaGuardRule::new(id, registry.clone())) as Box<dyn GuardRule>)
            .collect();
        Self {
            registry,
            detectors,
            rules,
        }
    }

    /// Вызывает пользовательский шаблон подтверждения и возвращает его ответ.
    pub fn confirm(&self, finding: &GuardFinding) -> Option<bool> {
        self.registry
            .call("guard.confirm", &[guard_finding_to_lua(finding)])
            .ok()
            .flatten()?
            .first()?
            .as_bool()
    }

    /// Возвращает пользовательский режим guard (`off`, `warn`, `block`).
    pub fn guard_mode(&self) -> Option<dimash_context::guard::GuardMode> {
        let value = self
            .registry
            .config_value("guard_mode")?
            .as_str()?
            .to_owned();
        match value.as_str() {
            "off" => Some(dimash_context::guard::GuardMode::Off),
            "warn" => Some(dimash_context::guard::GuardMode::Warn),
            "block" => Some(dimash_context::guard::GuardMode::Block),
            _ => None,
        }
    }

    /// Создаёт отдельные пользовательские правила для AST-guard CLI.
    pub fn rules_for_guard(&self) -> Vec<Box<dyn GuardRule>> {
        self.rules
            .iter()
            .map(|rule| {
                Box::new(LuaGuardRule::new(
                    rule.id().to_owned(),
                    self.registry.clone(),
                )) as Box<dyn GuardRule>
            })
            .collect()
    }

    /// Возвращает первый дополнительный профиль, подходящий текущему каталогу.
    pub fn detect_profile(
        &self,
        cwd: &Path,
        env: &BTreeMap<String, String>,
    ) -> Option<ContextProfile> {
        self.detectors
            .iter()
            .find_map(|detector| detector.detect(cwd, env))
    }
}

impl ContextHooks for LuaContextHooks {
    fn on_profile_changed(&mut self, profile: &ContextProfile) {
        let _ = self.registry.call(
            "context.profile_changed",
            &[context_profile_to_lua(profile)],
        );
    }
    fn on_guard_findings(&mut self, findings: &[GuardFinding]) {
        let mut table = crate::engine::value::LuaTable::new();
        for finding in findings {
            table.push_array(guard_finding_to_lua(finding));
        }
        let _ = self
            .registry
            .call("guard.findings", &[LuaValue::Table(table.shared())]);
    }
    fn detectors(&self) -> &[Box<dyn ContextDetector>] {
        &self.detectors
    }
    fn guard_rules(&self) -> &[Box<dyn GuardRule>] {
        &self.rules
    }
}

struct LuaDetector {
    name: String,
    registry: HookRegistry,
}
impl LuaDetector {
    fn new(name: String, registry: HookRegistry) -> Self {
        Self { name, registry }
    }
}
impl ContextDetector for LuaDetector {
    fn name(&self) -> &str {
        &self.name
    }
    fn detect(&self, cwd: &Path, env: &BTreeMap<String, String>) -> Option<ContextProfile> {
        let args = [LuaValue::Str(cwd.display().to_string()), env_to_lua(env)];
        let result = self
            .registry
            .call(&format!("context.detector.{}", self.name), &args)
            .ok()
            .flatten()?
            .into_iter()
            .next()?;
        profile_from_lua(result)
    }
}

struct LuaGuardRule {
    id: String,
    registry: HookRegistry,
}
impl LuaGuardRule {
    fn new(id: String, registry: HookRegistry) -> Self {
        Self { id, registry }
    }
}
impl GuardRule for LuaGuardRule {
    fn id(&self) -> &str {
        &self.id
    }
    fn check_command(&self, cmd: &Command, is_prod: bool) -> Vec<GuardFinding> {
        let name = LuaValue::Str(command_name(cmd));
        let result = self
            .registry
            .call(
                &format!("guard.rule.{}", self.id),
                &[name, LuaValue::Bool(is_prod)],
            )
            .ok()
            .flatten();
        finding_from_result(result, cmd.span)
    }
}

/// Предоставляет Lua промпт и список дополняемых кандидатов.
pub struct LuaLineHooks {
    registry: HookRegistry,
    prompt: std::sync::Arc<LuaPrompt>,
    completion: std::sync::Arc<LuaCompletion>,
    theme: LuaTheme,
    keymap: LuaKeymap,
}
impl LuaLineHooks {
    /// Создаёт провайдеры строки; таймаут задаётся в общем `HookRegistry`.
    pub fn new(registry: HookRegistry) -> Self {
        Self {
            prompt: std::sync::Arc::new(LuaPrompt(registry.clone())),
            completion: std::sync::Arc::new(LuaCompletion(registry.clone())),
            theme: LuaTheme(registry.clone()),
            keymap: LuaKeymap(registry.clone()),
            registry,
        }
    }

    /// Возвращает разделяемый Lua prompt provider для таймаутного движка редактора.
    pub fn prompt_arc(&self) -> Option<std::sync::Arc<dyn PromptProvider>> {
        ["prompt.left", "prompt.right", "prompt.multiline"]
            .iter()
            .any(|name| self.registry.contains(name))
            .then(|| self.prompt.clone() as std::sync::Arc<dyn PromptProvider>)
    }

    /// Возвращает разделяемый Lua completion provider.
    pub fn completion_arc(&self) -> Option<std::sync::Arc<dyn CompletionProvider>> {
        self.registry
            .contains("completion.provider")
            .then(|| self.completion.clone() as std::sync::Arc<dyn CompletionProvider>)
    }
}
impl LineHooks for LuaLineHooks {
    fn prompt_provider(&self) -> Option<&dyn PromptProvider> {
        ["prompt.left", "prompt.right", "prompt.multiline"]
            .iter()
            .any(|name| self.registry.contains(name))
            .then_some(self.prompt.as_ref())
    }
    fn completion_provider(&self) -> Option<&dyn CompletionProvider> {
        self.registry
            .contains("completion.provider")
            .then_some(self.completion.as_ref())
    }
    fn highlight_theme(&self) -> Option<&dyn HighlightTheme> {
        self.registry
            .contains("theme.colors")
            .then_some(&self.theme)
    }
    fn keymap_hook(&self) -> &dyn KeymapHook {
        &self.keymap
    }
}

struct LuaPrompt(HookRegistry);
impl PromptProvider for LuaPrompt {
    fn render_prompt(&self, ctx: &PromptContext) -> Result<String, LineError> {
        self.render_named("prompt.left", ctx)
    }

    fn render_right_prompt(&self, ctx: &PromptContext) -> Result<Option<String>, LineError> {
        if !self.0.contains("prompt.right") {
            return Ok(None);
        }
        self.render_named("prompt.right", ctx).map(Some)
    }

    fn render_multiline_prompt(&self, ctx: &PromptContext) -> Result<String, LineError> {
        if self.0.contains("prompt.multiline") {
            self.render_named("prompt.multiline", ctx)
        } else {
            self.render_named("prompt.left", ctx)
        }
    }
}

impl LuaPrompt {
    fn render_named(&self, name: &str, ctx: &PromptContext) -> Result<String, LineError> {
        let arg = prompt_context(ctx);
        let result = self.0.call(name, &[arg]).map_err(line_error)?;
        match result.and_then(|values| values.first().cloned()) {
            Some(LuaValue::Str(text)) => Ok(text),
            _ => Err(LineError::provider("Lua prompt must return a string")),
        }
    }
}

struct LuaKeymap(HookRegistry);
impl KeymapHook for LuaKeymap {
    fn map_key(&self, event: &KeyEvent, mode: KeymapMode, vi_mode: ViMode) -> Option<EditorAction> {
        let args = [
            key_to_lua(&event.key),
            LuaValue::Str(format!("{mode:?}").to_lowercase()),
            LuaValue::Str(format!("{vi_mode:?}").to_lowercase()),
        ];
        let value = self
            .0
            .call("keymap.map", &args)
            .ok()
            .flatten()?
            .into_iter()
            .next()?;
        action_from_lua(value)
    }
}

struct LuaCompletion(HookRegistry);
impl CompletionProvider for LuaCompletion {
    fn complete(&self, req: &CompletionRequest) -> Result<Vec<CompletionItem>, LineError> {
        let result = self
            .0
            .call("completion.provider", &[completion_request(req)])
            .map_err(line_error)?;
        result
            .and_then(|values| values.first().cloned())
            .map(parse_completion)
            .ok_or_else(|| LineError::provider("Lua completion must return a table"))
    }
}

struct LuaTheme(HookRegistry);
impl HighlightTheme for LuaTheme {
    fn theme(&self) -> ColorTheme {
        let Ok(Some(values)) = self.0.call("theme.colors", &[]) else {
            return ColorTheme::default();
        };
        theme_from_lua(values.first())
    }
}

fn key_to_lua(key: &Key) -> LuaValue {
    match key {
        Key::Char(ch) => LuaValue::Str(format!("char:{ch}")),
        Key::Ctrl(ch) => LuaValue::Str(format!("ctrl:{ch}")),
        Key::Alt(ch) => LuaValue::Str(format!("alt:{ch}")),
        Key::Paste(text) => LuaValue::Str(format!("paste:{text}")),
        other => LuaValue::Str(format!("{other:?}").to_lowercase()),
    }
}
fn action_from_lua(value: LuaValue) -> Option<EditorAction> {
    let LuaValue::Str(name) = value else {
        return None;
    };
    if let Some(text) = name.strip_prefix("insert_char:") {
        return single_char_action(text);
    }
    if let Some(text) = name.strip_prefix("insert_paste:") {
        return Some(EditorAction::InsertPaste(text.to_owned()));
    }
    let action = match name.as_str() {
        "backspace" => EditorAction::Backspace,
        "delete" => EditorAction::DeleteChar,
        "delete_word_left" => EditorAction::DeleteWordLeft,
        "kill_to_start" => EditorAction::KillToStart,
        "kill_to_end" => EditorAction::KillToEnd,
        "move_left" => EditorAction::MoveLeft,
        "move_right" => EditorAction::MoveRight,
        "move_word_left" => EditorAction::MoveWordLeft,
        "move_word_right" => EditorAction::MoveWordRight,
        "home" => EditorAction::MoveHome,
        "end" => EditorAction::MoveEnd,
        "history_prev" => EditorAction::HistoryPrev,
        "history_next" => EditorAction::HistoryNext,
        "search_reverse" => EditorAction::SearchReverse,
        "complete" => EditorAction::Complete,
        "clear_screen" => EditorAction::ClearScreen,
        "submit" => EditorAction::Submit,
        "interrupt" => EditorAction::Interrupt,
        "eof" => EditorAction::Eof,
        "vi_normal" => EditorAction::EnterViNormal,
        "vi_insert" => EditorAction::EnterViInsert,
        "noop" => EditorAction::Noop,
        _ => return None,
    };
    Some(action)
}

fn single_char_action(text: &str) -> Option<EditorAction> {
    let mut chars = text.chars();
    let ch = chars.next()?;
    chars
        .next()
        .is_none()
        .then_some(EditorAction::InsertChar(ch))
}

fn command_name(cmd: &Command) -> String {
    cmd.name
        .parts
        .iter()
        .filter_map(|part| match part {
            dimash_syntax::ast::WordPart::Literal(text)
            | dimash_syntax::ast::WordPart::SingleQuoted(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}
fn line_error(error: crate::error::LuaError) -> LineError {
    LineError::provider(error.to_string())
}
fn prompt_context(ctx: &PromptContext) -> LuaValue {
    record(vec![
        ("cwd", LuaValue::Str(ctx.cwd.display().to_string())),
        ("context", LuaValue::Str(ctx.context_name.clone())),
        ("is_prod", LuaValue::Bool(ctx.is_prod)),
        (
            "last_exit_code",
            LuaValue::Int(i64::from(ctx.last_exit_code)),
        ),
        ("multiline", LuaValue::Bool(ctx.multiline)),
    ])
}
fn completion_request(req: &CompletionRequest) -> LuaValue {
    record(vec![
        ("line", LuaValue::Str(req.line.clone())),
        ("cursor", LuaValue::Int(req.cursor as i64)),
        ("cwd", LuaValue::Str(req.cwd.display().to_string())),
        ("prefix", LuaValue::Str(req.prefix.clone())),
    ])
}
fn record(fields: Vec<(&str, LuaValue)>) -> LuaValue {
    let mut table = crate::engine::value::LuaTable::new();
    for (key, value) in fields {
        let _ = table.set(LuaValue::Str(key.into()), value);
    }
    LuaValue::Table(table.shared())
}
fn env_to_lua(env: &BTreeMap<String, String>) -> LuaValue {
    record(
        env.iter()
            .map(|(k, v)| (k.as_str(), LuaValue::Str(v.clone())))
            .collect(),
    )
}
fn profile_from_lua(value: LuaValue) -> Option<ContextProfile> {
    let id = table_field(&value, "id")?.as_str()?.to_owned();
    let name = table_field(&value, "name")
        .and_then(|item| item.as_str().map(str::to_owned))
        .unwrap_or_else(|| "Custom".to_string());
    let is_prod = matches!(table_field(&value, "is_prod"), Some(LuaValue::Bool(true)));
    Some(ContextProfile {
        id,
        name,
        is_prod,
        ..ContextProfile::default()
    })
}
fn finding_from_result(
    result: Option<Vec<LuaValue>>,
    span: dimash_syntax::Span,
) -> Vec<GuardFinding> {
    result
        .and_then(|values| values.into_iter().next())
        .and_then(|value| finding_from_value(value, span))
        .into_iter()
        .collect()
}
fn finding_from_value(value: LuaValue, span: dimash_syntax::Span) -> Option<GuardFinding> {
    let (message, severity, targets) = match value {
        LuaValue::Str(message) => (
            message,
            dimash_context::guard::GuardSeverity::Warn,
            Vec::new(),
        ),
        LuaValue::Table(_) => (
            table_field(&value, "message")?.as_str()?.to_owned(),
            finding_severity(&value),
            finding_targets(&value),
        ),
        _ => return None,
    };
    Some(GuardFinding::new(
        "lua.custom",
        severity,
        message,
        targets,
        span,
    ))
}
fn finding_severity(value: &LuaValue) -> dimash_context::guard::GuardSeverity {
    match table_field(value, "severity")
        .and_then(|item| item.as_str().map(str::to_owned))
        .as_deref()
    {
        Some("critical") => dimash_context::guard::GuardSeverity::Critical,
        _ => dimash_context::guard::GuardSeverity::Warn,
    }
}
fn finding_targets(value: &LuaValue) -> Vec<String> {
    let Some(LuaValue::Table(table)) = table_field(value, "targets") else {
        return Vec::new();
    };
    crate::engine::value::lock_table(&table)
        .entries()
        .iter()
        .filter_map(|(_, item)| item.as_str().map(str::to_owned))
        .collect()
}
fn parse_completion(value: LuaValue) -> Vec<CompletionItem> {
    let LuaValue::Table(table) = value else {
        return Vec::new();
    };
    crate::engine::value::lock_table(&table)
        .entries()
        .iter()
        .filter_map(|(_, item)| {
            let value = table_field(item, "value")?.as_str()?.to_owned();
            let description = table_field(item, "description")
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            Some(CompletionItem::new(value, description))
        })
        .collect()
}
fn theme_from_lua(value: Option<&LuaValue>) -> ColorTheme {
    let Some(value) = value else {
        return ColorTheme::default();
    };
    let mut theme = ColorTheme::default();
    set_color(value, "valid_command", &mut theme.valid_command);
    set_color(value, "unknown_command", &mut theme.unknown_command);
    set_color(value, "string", &mut theme.string);
    set_color(value, "operator", &mut theme.operator);
    set_color(value, "keyword", &mut theme.keyword);
    set_color(value, "comment", &mut theme.comment);
    set_color(value, "variable", &mut theme.variable);
    set_color(value, "guard_risk", &mut theme.guard_risk);
    theme
}
fn set_color(value: &LuaValue, name: &str, target: &mut String) {
    if let Some(LuaValue::Str(color)) = table_field(value, name) {
        *target = color;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::value::NativeFunc;
    use crate::engine::vm::LuaVm;
    use std::sync::{Arc, Mutex};

    #[test]
    fn lua_prompt_callback_returns_text() {
        let registry = HookRegistry::new(Arc::new(Mutex::new(LuaVm::new())));
        let callback = LuaValue::NativeFn(NativeFunc::new("prompt", |_| {
            Ok(vec![LuaValue::Str("ok> ".to_string())])
        }));
        assert!(registry.register("prompt.left", callback).is_ok());
        let provider = LuaPrompt(registry);
        let context = PromptContext {
            cwd: "/tmp".into(),
            context_name: "test".into(),
            is_prod: false,
            last_exit_code: 0,
            multiline: false,
        };
        assert_eq!(
            provider.render_prompt(&context).ok().as_deref(),
            Some("ok> ")
        );
    }

    #[test]
    fn lua_keymap_callback_returns_editor_action() {
        let vm = Arc::new(Mutex::new(LuaVm::new()));
        let registry = HookRegistry::new(Arc::clone(&vm));
        registry.install_api();
        if let Ok(mut vm) = vm.lock() {
            assert!(
                vm.eval(
                    "key.lua",
                    "dimash.keymap.map(function() return 'move_left' end)"
                )
                .is_ok()
            );
        }
        let hooks = LuaLineHooks::new(registry);
        let event = KeyEvent::new(Key::Char('x'));
        assert_eq!(
            hooks
                .keymap_hook()
                .map_key(&event, KeymapMode::Emacs, ViMode::Insert),
            Some(EditorAction::MoveLeft)
        );
    }

    #[test]
    fn lua_keymap_supports_insert_actions() {
        assert_eq!(
            action_from_lua(LuaValue::Str("insert_char:λ".into())),
            Some(EditorAction::InsertChar('λ'))
        );
        assert_eq!(
            action_from_lua(LuaValue::Str("insert_paste:a\nb".into())),
            Some(EditorAction::InsertPaste("a\nb".into()))
        );
        assert_eq!(
            action_from_lua(LuaValue::Str("insert_char:ab".into())),
            None
        );
    }

    #[test]
    fn context_detector_is_created_from_dynamic_namespace_registration() {
        let vm = Arc::new(Mutex::new(LuaVm::new()));
        let registry = HookRegistry::new(Arc::clone(&vm));
        registry.install_api();
        if let Ok(mut vm) = vm.lock() {
            assert!(vm.eval("context.lua", "dimash.context.detector('local', function(cwd, env) return {id='local', name='Local', is_prod=true} end)").is_ok());
        }
        assert!(registry.contains("context.detector.local"));
        let direct = registry.call(
            "context.detector.local",
            &[LuaValue::Str("/tmp".into()), record(Vec::new())],
        );
        assert!(direct.is_ok(), "direct={direct:?}");
        let direct_value = direct
            .ok()
            .flatten()
            .and_then(|values| values.first().cloned());
        assert!(
            direct_value
                .as_ref()
                .and_then(|value| table_field(value, "id"))
                .is_some_and(|id| id.as_str() == Some("local")),
            "value={direct_value:?}"
        );
        assert!(profile_from_lua(direct_value.clone().unwrap_or(LuaValue::Nil)).is_some());
        let check = registry.clone();
        let hooks = LuaContextHooks::from_registry(registry);
        let second = check.call(
            "context.detector.local",
            &[LuaValue::Str("/tmp".into()), record(Vec::new())],
        );
        assert!(second.is_ok(), "second={second:?}");
        let second_profile = second
            .ok()
            .flatten()
            .and_then(|values| values.first().cloned())
            .and_then(profile_from_lua);
        assert!(
            second_profile.is_some(),
            "second_profile={second_profile:?}"
        );
        assert_eq!(hooks.detectors().len(), 1);
        assert_eq!(hooks.detectors()[0].name(), "local");
        let detected = hooks.detectors()[0].detect(std::path::Path::new("/tmp"), &BTreeMap::new());
        assert!(
            detected
                .as_ref()
                .is_some_and(|profile| profile.id == "local" && profile.is_prod),
            "detected={detected:?}"
        );
    }

    #[test]
    fn prompt_engine_falls_back_when_lua_watchdog_expires() {
        use dimash_line::prompt::PromptEngine;
        use std::time::Duration;
        let vm = Arc::new(Mutex::new(LuaVm::new()));
        let registry = HookRegistry::new(vm);
        registry.set_timeout(crate::timeout::TimeoutConfig::with_duration(
            Duration::from_millis(5),
        ));
        let callback = LuaValue::Function({
            let vm = LuaVm::new();
            let compiled = vm.compile_source("loop.lua", "while true do end");
            assert!(compiled.is_ok());
            let Some(proto) = compiled.ok() else { return };
            crate::engine::value::LuaClosure::new(proto, Vec::new())
        });
        assert!(registry.register("prompt.left", callback).is_ok());
        let provider: Arc<dyn PromptProvider> = Arc::new(LuaPrompt(registry));
        let context = PromptContext {
            cwd: "/tmp".into(),
            context_name: "test".into(),
            is_prod: false,
            last_exit_code: 0,
            multiline: false,
        };
        let rendered =
            PromptEngine::new(Duration::from_millis(100)).render(&context, Some(provider));
        assert!(rendered.used_fallback);
    }
}
