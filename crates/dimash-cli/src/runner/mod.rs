//! Выбирает режим запуска и исполняет исходный код без лишней инициализации.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use dimash_context::{
    AlwaysDenyPrompter, ContextManager, GuardDecision, collect_process_env, detect_context,
};
use dimash_eval::{EvalConfig, EvalHooks, EvalValue, Evaluator, ScopeStack, format_eval_error};
use dimash_syntax::{ParseStatus, SourceFile, SourceId, format_diagnostic, parse_source};

use crate::args::{CliArgs, RunMode};
use crate::editor::run_repl;
use crate::exit;
use crate::wiring::{
    EvalAdapter, MetaManager, ProcessExecutor, RuntimeAdapter, project_is_trusted, trust_store_path,
};

type ShellEvaluator = Evaluator<ProcessExecutor<RuntimeAdapter, MetaManager>, EvalAdapter>;

/// Долгоживущая сессия сохраняет переменные, алиасы, хуки и статус между строками.
pub struct ShellSession {
    evaluator: ShellEvaluator,
    exit_requested: bool,
    record_history: bool,
    is_prod: bool,
    context_name: String,
    ecosystem: crate::ecosystem::EcosystemCaps,
    ecosystem_config: crate::ecosystem::EcosystemConfig,
    line_hooks: Option<dimash_lua::api::LuaLineHooks>,
    hint_provider: Option<dimash_lua::api::LuaHintProvider>,
}

impl ShellSession {
    /// Собирает окружение, контекст, Lua и runtime один раз на всю сессию.
    pub fn new(no_config: bool) -> Self {
        if let Err(error) = dimash_runtime::SignalController::new().install_shell_handlers() {
            eprintln!("dimash: не удалось настроить сигналы shell: {error}");
        }
        let config = SessionConfig::new(no_config);
        let wiring = SessionWiring::new(&config);
        let is_prod = config.detected.is_prod();
        let SessionWiring {
            context_name,
            meta,
            runtime,
            hooks,
            strict,
            data_hooks,
            line_hooks,
            hint_provider,
        } = wiring;
        let ecosystem_config = read_ecosystem_config(config.registry.as_ref());
        let evaluator = build_evaluator(config.env, runtime, meta, hooks, strict, data_hooks);
        Self {
            evaluator,
            exit_requested: false,
            record_history: false,
            is_prod,
            context_name,
            ecosystem: crate::ecosystem::EcosystemCaps::disabled(),
            ecosystem_config,
            line_hooks,
            hint_provider,
        }
    }

    /// Включает запись команд в `history.jsonl` (используется только в REPL).
    pub fn set_record_history(&mut self, enabled: bool) {
        self.record_history = enabled;
    }

    /// Включает автоматическую подсветку файлов/совпадений (`--color=auto`) в REPL.
    pub fn set_interactive_colors(&mut self, enabled: bool) {
        self.evaluator.executor.set_interactive_colors(enabled);
    }

    /// Выполняет однократное обнаружение `dimaster` и экспортирует `DIMASTER_SHELL`/`DIMASTER_CAPS`.
    pub fn enable_ecosystem(&mut self) {
        let caps = crate::ecosystem::EcosystemCaps::discover(self.ecosystem_config.clone());
        for (key, value) in caps.session_env_pairs() {
            self.evaluator
                .scope
                .export(key, Some(EvalValue::Str(value)));
        }
        export_theme_cli_env(&caps, &mut self.evaluator.scope);
        self.evaluator.executor.set_ecosystem_caps(caps.clone());
        self.ecosystem = caps;
    }

    /// Возвращает закэшированные возможности экосистемы текущей сессии.
    pub const fn ecosystem(&self) -> &crate::ecosystem::EcosystemCaps {
        &self.ecosystem
    }

    /// Разбирает, проверяет guard и исполняет одну программу в текущей сессии.
    pub fn execute(
        &mut self,
        source: &str,
        name: &str,
        prompter: &mut dyn dimash_context::ConfirmPrompter,
    ) -> u8 {
        let parsed = parse_source(source);
        if parsed.status != ParseStatus::Ok {
            self.print_diagnostics(source, name, &parsed.diagnostics);
            return 2;
        }
        let report =
            self.evaluator
                .executor
                .guard()
                .evaluate(&parsed.program, self.is_prod, prompter);
        if report.decision == GuardDecision::Blocked {
            eprintln!("{}", report.preview);
            return 1;
        }
        self.run_program(&parsed.program, source, name)
    }

    /// Возвращает пользовательские line hooks, если Lua-конфиг их объявил.
    pub fn line_hooks(&self) -> Option<&dimash_lua::api::LuaLineHooks> {
        self.line_hooks.as_ref()
    }

    /// Возвращает разделяемый Lua prompt provider для таймаутного движка REPL.
    pub fn prompt_provider(&self) -> Option<std::sync::Arc<dyn dimash_line::PromptProvider>> {
        self.line_hooks
            .as_ref()
            .and_then(|hooks| hooks.prompt_arc())
    }

    /// Возвращает разделяемый Lua completion provider редактора строки.
    pub fn completion_provider(
        &self,
    ) -> Option<std::sync::Arc<dyn dimash_line::CompletionProvider>> {
        self.line_hooks
            .as_ref()
            .and_then(|hooks| hooks.completion_arc())
    }

    /// Возвращает записи истории текущего профиля для UI поиска и навигации.
    pub fn history_entries(&self) -> Vec<dimash_history::HistoryEntry> {
        self.evaluator.executor.history_entries()
    }

    /// Возвращает guard для live-подсветки опасных фрагментов.
    pub fn guard(&self) -> &dimash_context::GuardEngine {
        self.evaluator.executor.guard()
    }

    /// Возвращает признак production-контекста для live-подсветки рисков.
    pub const fn is_prod(&self) -> bool {
        self.is_prod
    }

    /// Формирует контекст для Lua и встроенного prompt provider.
    pub fn prompt_context(
        &self,
        last_exit_code: i32,
        multiline: bool,
    ) -> dimash_line::PromptContext {
        dimash_line::PromptContext {
            cwd: std::env::current_dir().unwrap_or_default(),
            context_name: self.context_name.clone(),
            is_prod: self.is_prod,
            last_exit_code,
            multiline,
        }
    }

    fn print_diagnostics(
        &self,
        source: &str,
        name: &str,
        diagnostics: &[dimash_syntax::Diagnostic],
    ) {
        let file = SourceFile::new(SourceId(0), name, source);
        for diagnostic in diagnostics {
            eprint!(
                "{}",
                format_diagnostic(
                    &file,
                    diagnostic,
                    self.hint_provider
                        .as_ref()
                        .map(|provider| provider as &dyn dimash_syntax::HintProvider)
                )
            );
        }
    }

    fn run_program(&mut self, program: &dimash_syntax::Program, source: &str, name: &str) -> u8 {
        let started = std::time::Instant::now();
        let result = self.evaluator.eval_program(program);
        self.record_result(source, started, &result);
        match result {
            Ok(_) => self.success_status(),
            Err(error) => print_eval_failure(&error, name, source),
        }
    }

    fn record_result(
        &self,
        source: &str,
        started: std::time::Instant,
        result: &Result<EvalValue, dimash_eval::EvalError>,
    ) {
        if !self.record_history {
            return;
        }
        let status = result
            .as_ref()
            .map_or_else(|error| error.exit_code, |_| self.evaluator.last_exit_code);
        let duration = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.evaluator
            .executor
            .record_command(source, status, duration);
    }

    fn success_status(&mut self) -> u8 {
        if let Some(code) = self.evaluator.executor.take_exit_status() {
            self.exit_requested = true;
            return exit::normalize(code);
        }
        exit::normalize(self.evaluator.last_exit_code)
    }

    /// Возвращает и сбрасывает запрос builtin `exit` на завершение REPL.
    pub fn take_exit_request(&mut self) -> bool {
        std::mem::take(&mut self.exit_requested)
    }

    /// Устанавливает позиционные параметры скрипта в глобальную область.
    pub fn set_script_args(&mut self, path: &Path, args: &[String]) {
        self.evaluator
            .scope
            .define_local("0", EvalValue::Str(path.display().to_string()));
        for (index, value) in args.iter().enumerate() {
            self.evaluator
                .scope
                .define_local((index + 1).to_string(), EvalValue::Str(value.clone()));
        }
    }
}

fn print_eval_failure(error: &dimash_eval::EvalError, name: &str, source: &str) -> u8 {
    let file = SourceFile::new(SourceId(0), name, source);
    eprintln!("{}", format_eval_error(error, &file));
    exit::from_eval(error)
}

struct SessionConfig {
    no_config: bool,
    env: std::collections::BTreeMap<String, String>,
    cwd: std::path::PathBuf,
    detected: dimash_context::DetectedContext,
    registry: Option<dimash_lua::api::HookRegistry>,
}

impl SessionConfig {
    fn new(no_config: bool) -> Self {
        let env = collect_process_env();
        let cwd = std::env::current_dir().unwrap_or_default();
        // При --no-config не обходим дерево директорий в поисках маркеров проекта.
        let depth = if no_config { 0 } else { 32 };
        let markers = if no_config {
            &[][..]
        } else {
            dimash_context::DEFAULT_PROJECT_MARKERS
        };
        let detected = detect_context(&cwd, &env, markers, depth);
        let registry = load_config(no_config);
        Self {
            no_config,
            env,
            cwd,
            detected,
            registry,
        }
    }
}

struct SessionWiring {
    context_name: String,
    meta: MetaManager,
    runtime: RuntimeAdapter,
    hooks: EvalAdapter,
    strict: bool,
    data_hooks: Option<dimash_lua::api::LuaDataHooks>,
    line_hooks: Option<dimash_lua::api::LuaLineHooks>,
    hint_provider: Option<dimash_lua::api::LuaHintProvider>,
}

impl SessionWiring {
    fn new(config: &SessionConfig) -> Self {
        let context_hooks = config
            .registry
            .clone()
            .map(dimash_lua::api::LuaContextHooks::from_registry);
        let profile = active_profile(
            &config.detected,
            context_hooks.as_ref(),
            &config.env,
            &config.cwd,
        );
        build_session_wiring(config, context_hooks, profile)
    }
}

fn build_session_wiring(
    config: &SessionConfig,
    context_hooks: Option<dimash_lua::api::LuaContextHooks>,
    profile: dimash_context::ContextProfile,
) -> SessionWiring {
    let (context_name, rules) = context_profile_parts(&profile, context_hooks.as_ref());
    let meta = MetaManager::new(profile, rules, config.registry.clone(), !config.no_config);
    let runtime = runtime_adapter(config.registry.clone());
    let hooks = eval_adapter(config.registry.clone());
    let (line_hooks, hint_provider) = line_adapters(config.registry.clone());
    SessionWiring {
        context_name,
        meta,
        runtime,
        strict: strict_errors(&hooks),
        hooks,
        data_hooks: config
            .registry
            .clone()
            .map(dimash_lua::api::LuaDataHooks::new),
        line_hooks,
        hint_provider,
    }
}

fn line_adapters(
    registry: Option<dimash_lua::api::HookRegistry>,
) -> (
    Option<dimash_lua::api::LuaLineHooks>,
    Option<dimash_lua::api::LuaHintProvider>,
) {
    (
        registry.clone().map(dimash_lua::api::LuaLineHooks::new),
        registry.map(dimash_lua::api::LuaHintProvider::new),
    )
}

fn context_profile_parts(
    profile: &dimash_context::ContextProfile,
    hooks: Option<&dimash_lua::api::LuaContextHooks>,
) -> (String, Vec<Box<dyn dimash_context::GuardRule>>) {
    let rules = hooks.map_or_else(Vec::new, dimash_lua::api::LuaContextHooks::rules_for_guard);
    (profile.name.clone(), rules)
}

fn runtime_adapter(registry: Option<dimash_lua::api::HookRegistry>) -> RuntimeAdapter {
    registry.map_or(RuntimeAdapter::Plain, |store| {
        RuntimeAdapter::Lua(dimash_lua::api::LuaHookAdapter::new(store))
    })
}

fn eval_adapter(registry: Option<dimash_lua::api::HookRegistry>) -> EvalAdapter {
    registry.map_or(EvalAdapter::Plain, |store| {
        EvalAdapter::Lua(dimash_lua::api::LuaHookAdapter::new(store))
    })
}

fn strict_errors(hooks: &EvalAdapter) -> bool {
    match hooks {
        EvalAdapter::Plain => true,
        EvalAdapter::Lua(lua) => lua.strict_errors_override().unwrap_or(true),
    }
}

fn read_ecosystem_config(
    registry: Option<&dimash_lua::api::HookRegistry>,
) -> crate::ecosystem::EcosystemConfig {
    let Some(registry) = registry else {
        return crate::ecosystem::EcosystemConfig::default();
    };
    let lua = dimash_lua::api::read_ecosystem_config(registry);
    crate::ecosystem::EcosystemConfig {
        enabled: lua.enabled,
        dimaster_bin: lua.dimaster_bin,
        modules: lua.modules,
        trash_policy: crate::ecosystem::TrashPolicy::parse(&lua.trash_policy),
        fallbacks: lua.fallbacks,
    }
}

fn build_evaluator(
    env: std::collections::BTreeMap<String, String>,
    runtime: RuntimeAdapter,
    meta: MetaManager,
    hooks: EvalAdapter,
    strict: bool,
    data_hooks: Option<dimash_lua::api::LuaDataHooks>,
) -> ShellEvaluator {
    let executor = ProcessExecutor::new(runtime, meta).with_data_hooks(data_hooks);
    Evaluator::new(
        executor,
        hooks,
        EvalConfig {
            strict_errors: strict,
            ..EvalConfig::default()
        },
    )
    .with_scope(ScopeStack::from_env(env))
}

/// Запускает выбранный CLI-режим и возвращает POSIX-код завершения.
pub fn run(args: CliArgs) -> u8 {
    match args.mode {
        RunMode::Help => print_help(),
        RunMode::Version => print_version(),
        RunMode::Check(path) => check_file(path.as_deref()),
        RunMode::CheckSource(source) => check_source(&source, "<command>"),
        RunMode::GuardCheck { command, json } => run_guard_check(&command, json),
        RunMode::Doctor { json } => run_doctor(json),
        RunMode::Command {
            source,
            args: positionals,
        } => run_command(&source, &positionals, args.no_config),
        RunMode::Script {
            path,
            args: positionals,
        } => run_script(&path, &positionals, args.no_config),
        RunMode::Repl => run_repl(args.no_config),
    }
}

fn check_file(path: Option<&Path>) -> u8 {
    let Some(path) = path else {
        eprintln!("dimash: --check требует путь или `-c <код>`");
        return exit::usage_error();
    };
    match fs::read_to_string(path) {
        Ok(source) => check_source(&source, &path.display().to_string()),
        Err(error) => io_failure(path, &error),
    }
}

fn export_theme_cli_env(caps: &crate::ecosystem::EcosystemCaps, scope: &mut ScopeStack) {
    if !caps.has(crate::ecosystem::EcosystemModule::Theme)
        || std::env::var_os("FZF_DEFAULT_OPTS").is_some()
    {
        return;
    }
    let mut cache = crate::ecosystem::ThemeCache::default();
    if let Some(theme) = cache.get_or_reload() {
        scope.export(
            "FZF_DEFAULT_OPTS".to_owned(),
            Some(EvalValue::Str(theme.to_fzf_default_opts())),
        );
    }
}

fn run_doctor(as_json: bool) -> u8 {
    let caps =
        crate::ecosystem::EcosystemCaps::discover(crate::ecosystem::EcosystemConfig::default());
    let Some(bin) = caps.dimaster_bin() else {
        eprintln!("dimash: dimaster не найден — установите DimaSter для запуска doctor");
        return 1;
    };
    let mut cmd = std::process::Command::new(bin);
    cmd.arg("doctor");
    if as_json {
        cmd.arg("--json");
    }
    match cmd.status() {
        Ok(status) => status.code().unwrap_or(1) as u8,
        Err(err) => {
            eprintln!("dimash: не удалось запустить dimaster doctor: {err}");
            1
        }
    }
}

fn run_guard_check(command: &str, as_json: bool) -> u8 {
    let findings = dimash_context::GuardEngine::default().check_source(command, false);
    if as_json {
        print_guard_json(&findings);
    } else if findings.is_empty() {
        println!("ok");
    } else {
        for f in &findings {
            println!("[{}] {}: {}", f.severity.as_str(), f.rule_id, f.message);
        }
    }
    u8::from(!findings.is_empty())
}

fn print_guard_json(findings: &[dimash_context::GuardFinding]) {
    let items: Vec<dimash_data::DataValue> = findings
        .iter()
        .map(|f| {
            dimash_data::DataValue::Record(vec![
                (
                    "severity".to_owned(),
                    dimash_data::DataValue::String(f.severity.as_str().to_owned()),
                ),
                (
                    "rule_id".to_owned(),
                    dimash_data::DataValue::String(f.rule_id.clone()),
                ),
                (
                    "message".to_owned(),
                    dimash_data::DataValue::String(f.message.clone()),
                ),
            ])
        })
        .collect();
    let payload = dimash_data::DataValue::Record(vec![
        (
            "safe".to_owned(),
            dimash_data::DataValue::Bool(findings.is_empty()),
        ),
        ("findings".to_owned(), dimash_data::DataValue::List(items)),
    ]);
    if let Ok(encoded) = dimash_data::encode_json_compact(&payload) {
        println!("{encoded}");
    }
}

fn check_source(source: &str, name: &str) -> u8 {
    let parsed = parse_source(source);
    if parsed.status != ParseStatus::Ok {
        print_diagnostics(source, name, &parsed.diagnostics);
        return 2;
    }
    0
}

fn run_script(path: &Path, positionals: &[String], no_config: bool) -> u8 {
    match fs::read_to_string(path) {
        Ok(source) => {
            let mut session = ShellSession::new(no_config);
            session.set_script_args(path, positionals);
            session.execute(
                &source,
                &path.display().to_string(),
                &mut AlwaysDenyPrompter,
            )
        }
        Err(error) => io_failure(path, &error),
    }
}

fn run_command(source: &str, positionals: &[String], no_config: bool) -> u8 {
    let mut session = ShellSession::new(no_config);
    session.set_script_args(Path::new("dimash"), positionals);
    session.execute(source, "<command>", &mut AlwaysDenyPrompter)
}

fn load_config(no_config: bool) -> Option<dimash_lua::api::HookRegistry> {
    if no_config {
        return None;
    }
    let init_path = dimash_lua::loader::LuaLoader::default_init_path();
    let (project_config, trust, project_is_trusted) = trusted_project_config();
    let init_exists = init_path.as_ref().is_some_and(|path| path.exists());
    if !init_exists && !project_is_trusted {
        return None;
    }
    let mut loader = dimash_lua::loader::LuaLoader::new(init_path.unwrap_or_default());
    if report_config_failure(loader.load_init()) {
        return None;
    }
    load_trusted_project(&mut loader, project_config, trust, project_is_trusted);
    loader.is_initialized().then(|| loader.hooks().clone())
}

fn trusted_project_config() -> (
    Option<std::path::PathBuf>,
    Option<dimash_context::TrustStore>,
    bool,
) {
    let path = project_config_path();
    let trust = dimash_context::TrustStore::load(trust_store_path()).ok();
    let trusted = path
        .as_ref()
        .zip(trust.as_ref())
        .is_some_and(|(path, store)| project_is_trusted(store, path));
    (path, trust, trusted)
}

fn report_config_failure(result: Result<(), dimash_lua::loader::LoadFailure>) -> bool {
    let Err(failure) = result else {
        return false;
    };
    eprintln!(
        "dimash: config {}: {}",
        failure.path.display(),
        failure.error
    );
    true
}

fn load_trusted_project(
    loader: &mut dimash_lua::loader::LuaLoader,
    path: Option<std::path::PathBuf>,
    trust: Option<dimash_context::TrustStore>,
    is_trusted: bool,
) {
    let (Some(path), Some(trust)) = (path, trust) else {
        return;
    };
    if is_trusted {
        report_config_failure(loader.load_project(&path, &trust));
    }
}

fn project_config_path() -> Option<std::path::PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    let detected = detect_context(
        &cwd,
        &collect_process_env(),
        dimash_context::DEFAULT_PROJECT_MARKERS,
        32,
    );
    detected
        .project_root
        .map(|root| root.join(".dimash.lua"))
        .filter(|path| path.exists())
}

fn active_profile(
    detected: &dimash_context::DetectedContext,
    hooks: Option<&dimash_lua::api::LuaContextHooks>,
    env: &std::collections::BTreeMap<String, String>,
    cwd: &Path,
) -> dimash_context::ContextProfile {
    let mut manager = ContextManager::from_detected(detected);
    if let Some(profile) = hooks.and_then(|hooks| hooks.detect_profile(cwd, env)) {
        manager.set_layer(profile);
    }
    if let Some(mode) = hooks.and_then(dimash_lua::api::LuaContextHooks::guard_mode) {
        let mut profile = manager.active().clone();
        profile.guard_mode = mode;
        profile.source = dimash_context::ProfileSource::UserLua;
        manager.set_layer(profile);
    }
    manager.active().clone()
}

fn print_diagnostics(source: &str, name: &str, diagnostics: &[dimash_syntax::Diagnostic]) {
    let file = SourceFile::new(SourceId(0), name, source);
    for diagnostic in diagnostics {
        eprint!("{}", format_diagnostic(&file, diagnostic, None));
    }
}

fn io_failure(path: &Path, error: &io::Error) -> u8 {
    eprintln!("dimash: {}: {error}", path.display());
    1
}

fn print_help() -> u8 {
    let _ = io::stdout().write_all(HELP.as_bytes());
    0
}

fn print_version() -> u8 {
    println!("dimash {}", env!("CARGO_PKG_VERSION"));
    0
}

const HELP: &str = "dimash — shell на Rust\n\nИспользование:\n  dimash                 интерактивный режим\n  dimash -c <команда>    выполнить команду\n  dimash <файл.dsh>      выполнить скрипт\n  dimash --check <файл>  проверить синтаксис\n  dimash --check -c <код> проверить строку\n  dimash --no-config     отключить пользовательский конфиг\n  dimash --help          показать справку\n  dimash --version       показать версию\n";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_builtin_marks_session_exit_request() {
        let mut session = ShellSession::new(true);
        let code = session.execute("exit 5", "<repl>", &mut AlwaysDenyPrompter);
        assert_eq!(code, 5);
        assert!(session.take_exit_request());
        assert!(!session.take_exit_request());
    }
}
