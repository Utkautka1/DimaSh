//! Композиция evaluator с нативным runtime внешних процессов.

mod data;

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{self, Write};

use dimash_context::{
    ContextProfile, GuardEngine, GuardMode, GuardRule, TrustDecision, TrustStore,
    format_context_summary,
};
use dimash_eval::{
    CommandExecutor, CommandOutput, CommandRequest, CommandStateUpdate, EvalError, EvalErrorCode,
    EvalErrorKind, EvalHooks, EvalValue, RedirectSpecKind, RedirectSpecTarget,
};
use dimash_history::{
    HistoryEntry, HistoryFilter, HistoryStore, IncidentSnapshot, NoopHistoryHooks, SnapshotConfig,
    SnapshotPolicy, SnapshotStore, StoreConfig, export_snapshot_json, export_snapshot_markdown,
};
use dimash_lua::api::{HookRegistry, LuaDataHooks, LuaHistoryHooks, LuaHookAdapter};
use dimash_runtime::{
    BuiltinContext, BuiltinEnv, BuiltinOutcome, BuiltinRegistry, InMemoryEnv, JobState, JobTable,
    MetaPorts, PathCache, PipelineSpec, PipelineStage, ProcessSpec, Redirect, RedirectKind,
    RedirectTarget, RuntimeError, RuntimeHooks, run_pipeline, run_process, spawn_background,
};
use dimash_syntax::Span;

/// Исполнитель команд, соединяющий evaluator с `dimash-runtime`.
pub struct ProcessExecutor<H, M> {
    path_cache: PathCache,
    hooks: H,
    meta: M,
    builtins: BuiltinRegistry,
    jobs: JobTable,
    aliases: BTreeMap<String, String>,
    state_update: CommandStateUpdate,
    exit_status: Option<i32>,
    session_exit_status: Option<i32>,
    interactive_colors: bool,
    last_exit_code: i32,
    last_stdout: Vec<u8>,
    last_stderr: Vec<u8>,
    data_hooks: Option<LuaDataHooks>,
}

/// Подключает builtin-метакоманды к истории, guard и обнаруженному контексту.
pub struct MetaManager {
    guard: GuardEngine,
    profile: ContextProfile,
    history: HistoryStore,
    snapshots: SnapshotStore,
    history_hooks: Option<LuaHistoryHooks>,
    trust: TrustStore,
}

/// Выбирает Lua hooks только после обнаружения и загрузки пользовательского init.
pub enum RuntimeAdapter {
    /// Пустые hooks сохраняют ленивый старт без Lua-конфига.
    Plain,
    /// Пользовательский Lua адаптер использует общий hook registry.
    Lua(LuaHookAdapter),
}

/// Унифицированный evaluator hook, чтобы одна сессия сохраняла Lua-состояние.
pub enum EvalAdapter {
    /// No-op вариант не создаёт Lua VM.
    Plain,
    /// Вариант Lua переиспользует кэшированные callback.
    Lua(LuaHookAdapter),
}

impl EvalHooks for EvalAdapter {
    fn on_eval_start(&mut self, kind: &str, span: Span) -> Result<(), String> {
        match self {
            Self::Plain => Ok(()),
            Self::Lua(hooks) => hooks.on_eval_start(kind, span),
        }
    }
    fn on_eval_error(&mut self, error: &EvalError) {
        if let Self::Lua(hooks) = self {
            hooks.on_eval_error(error);
        }
    }
    fn on_var_missing(&mut self, name: &str, span: Span) -> Option<EvalValue> {
        match self {
            Self::Plain => None,
            Self::Lua(hooks) => hooks.on_var_missing(name, span),
        }
    }
    fn strict_errors_override(&self) -> Option<bool> {
        match self {
            Self::Plain => None,
            Self::Lua(hooks) => hooks.strict_errors_override(),
        }
    }
    fn call_external_fn(
        &mut self,
        name: &str,
        args: &[EvalValue],
        span: Span,
    ) -> Option<Result<EvalValue, EvalError>> {
        match self {
            Self::Plain => None,
            Self::Lua(hooks) => hooks.call_external_fn(name, args, span),
        }
    }
}

impl RuntimeHooks for RuntimeAdapter {
    fn preexec(&mut self, ctx: &dimash_runtime::ExecContext<'_>) -> Result<(), RuntimeError> {
        match self {
            Self::Plain => Ok(()),
            Self::Lua(hooks) => hooks.preexec(ctx),
        }
    }
    fn postexec(&mut self, ctx: &dimash_runtime::PostExecContext<'_>) {
        if let Self::Lua(hooks) = self {
            hooks.postexec(ctx);
        }
    }
    fn on_cd(&mut self, old_cwd: &str, new_cwd: &str) {
        if let Self::Lua(hooks) = self {
            hooks.on_cd(old_cwd, new_cwd);
        }
    }
    fn has_custom_builtin(&self, name: &str) -> bool {
        matches!(self, Self::Lua(hooks) if hooks.has_custom_builtin(name))
    }
    fn call_custom_builtin(
        &mut self,
        name: &str,
        args: &[String],
    ) -> Option<Result<i32, RuntimeError>> {
        match self {
            Self::Plain => None,
            Self::Lua(hooks) => hooks.call_custom_builtin(name, args),
        }
    }
}

impl MetaManager {
    /// Создаёт реальные приватные хранилища и активный профиль shell-сессии.
    pub fn new(
        profile: ContextProfile,
        rules: Vec<Box<dyn GuardRule>>,
        registry: Option<HookRegistry>,
        load_trust: bool,
    ) -> Self {
        let data = data_dir();
        let mut guard = GuardEngine::new(profile.guard_mode);
        for rule in rules {
            guard.register_rule(rule);
        }
        let trust_path = trust_store_path();
        let trust = if load_trust {
            TrustStore::load(trust_path.clone()).unwrap_or_else(|_| TrustStore::new(trust_path))
        } else {
            TrustStore::new(trust_path)
        };
        Self {
            guard,
            profile,
            history: HistoryStore::new(StoreConfig::new(data.join("history.jsonl"))),
            snapshots: SnapshotStore::new(SnapshotConfig::new(data.join("incidents"))),
            history_hooks: registry.map(LuaHistoryHooks::new),
            trust,
        }
    }

    /// Проверяет AST перед выполнением команды.
    pub fn guard(&self) -> &GuardEngine {
        &self.guard
    }

    fn record(&self, entry: &HistoryEntry) {
        let filter = self
            .history_hooks
            .as_ref()
            .map_or(&NoopHistoryHooks as &dyn HistoryFilter, |hooks| hooks);
        if let Err(error) = self.history.append(entry, filter) {
            eprintln!("dimash: history: {error}");
        }
    }

    fn snapshot(&self, snapshot: IncidentSnapshot) {
        let policy = self
            .history_hooks
            .as_ref()
            .map_or(&NoopHistoryHooks as &dyn SnapshotPolicy, |hooks| hooks);
        if let Err(error) = self.snapshots.save_if_allowed(snapshot, false, policy) {
            eprintln!("dimash: report: {error}");
        }
    }
}

impl MetaPorts for MetaManager {
    fn run_history(&mut self, args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        let report = self.history.load().map_err(history_error)?;
        let query = args.join(" ");
        for entry in report
            .entries
            .iter()
            .filter(|entry| query.is_empty() || entry.cmd.contains(&query))
        {
            writeln!(out, "{}  {}", entry.id, entry.cmd)?;
        }
        Ok(0)
    }

    fn run_guard(&mut self, args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        run_guard_command(self, args, out)
    }

    fn run_report(&mut self, args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        report_command(&self.snapshots, args, out)
    }

    fn run_context(&mut self, args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        if args.first().is_some_and(|arg| arg == "trust") {
            return context_trust(&mut self.trust, &args[1..], out);
        }
        if args.first().is_some_and(|arg| arg == "status") {
            writeln!(out, "{}", format_context_summary(&self.profile))?;
            return Ok(0);
        }
        writeln!(out, "{}", self.profile.name)?;
        Ok(0)
    }
}

fn data_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/share"))
        })
        .unwrap_or_else(std::env::temp_dir)
        .join("dimash")
}

/// Возвращает приватный путь allowlist проектных конфигов.
pub fn trust_store_path() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
        })
        .unwrap_or_else(std::env::temp_dir)
        .join("dimash/trusted-projects.json")
}

fn context_trust(
    store: &mut TrustStore,
    args: &[String],
    out: &mut dyn Write,
) -> Result<i32, RuntimeError> {
    match args.first().map(String::as_str).unwrap_or("list") {
        "allow" => trust_allow(store, args.get(1), out),
        "revoke" => trust_revoke(store, args.get(1), out),
        "list" => trust_list(store, out),
        _ => {
            writeln!(out, "usage: context trust allow|revoke <path>|list")?;
            Ok(2)
        }
    }
}

fn trust_allow(
    store: &mut TrustStore,
    path: Option<&String>,
    out: &mut dyn Write,
) -> Result<i32, RuntimeError> {
    let Some(path) = path else {
        writeln!(out, "usage: context trust allow <path>")?;
        return Ok(2);
    };
    match store.allow(std::path::Path::new(path)) {
        Ok(entry) => {
            store.save().map_err(context_error)?;
            writeln!(out, "доверено: {} ({})", entry.path.display(), entry.sha256)?;
            Ok(0)
        }
        Err(error) => {
            writeln!(out, "context trust: {error}")?;
            Ok(1)
        }
    }
}

fn trust_revoke(
    store: &mut TrustStore,
    path: Option<&String>,
    out: &mut dyn Write,
) -> Result<i32, RuntimeError> {
    let Some(path) = path else {
        writeln!(out, "usage: context trust revoke <path>")?;
        return Ok(2);
    };
    let removed = store.revoke(std::path::Path::new(path));
    if removed {
        store.save().map_err(context_error)?;
    }
    writeln!(
        out,
        "{}",
        if removed {
            "доверие отозвано"
        } else {
            "запись доверия не найдена"
        }
    )?;
    Ok(i32::from(!removed))
}

fn trust_list(store: &TrustStore, out: &mut dyn Write) -> Result<i32, RuntimeError> {
    for entry in store.list() {
        writeln!(out, "{} {}", entry.sha256, entry.path.display())?;
    }
    Ok(0)
}

fn context_error(error: dimash_context::ContextError) -> RuntimeError {
    RuntimeError::new(
        dimash_runtime::RuntimeErrorKind::BuiltinError,
        error.to_string(),
    )
}

/// Проверяет, что hash исходного файла совпадает с ранее подтверждённым.
pub fn project_is_trusted(store: &TrustStore, path: &std::path::Path) -> bool {
    matches!(store.check(path), Ok(TrustDecision::Trusted { .. }))
}

fn run_guard_command(
    meta: &mut MetaManager,
    args: &[String],
    out: &mut dyn Write,
) -> Result<i32, RuntimeError> {
    let profile = &meta.profile;
    match args.first().map(String::as_str).unwrap_or("status") {
        "off" | "warn" | "block" => set_guard_from_arg(meta, args, out),
        "status" => {
            writeln!(out, "{}", meta.guard.status_text(profile.is_prod))?;
            Ok(0)
        }
        "check" => check_guard_source(&meta.guard, profile, args, out),
        _ => {
            writeln!(out, "usage: guard off|warn|block|status|check <command>")?;
            Ok(2)
        }
    }
}

fn set_guard_from_arg(
    meta: &mut MetaManager,
    args: &[String],
    out: &mut dyn Write,
) -> Result<i32, RuntimeError> {
    let mode = args.first().map(String::as_str).unwrap_or("warn");
    match GuardMode::parse(mode) {
        Ok(mode) => {
            meta.guard.set_mode(mode);
            meta.profile.guard_mode = mode;
            writeln!(out, "guard: режим -> {mode}")?;
            Ok(0)
        }
        Err(error) => {
            writeln!(out, "guard: {error}")?;
            Ok(2)
        }
    }
}

fn check_guard_source(
    guard: &GuardEngine,
    profile: &ContextProfile,
    args: &[String],
    out: &mut dyn Write,
) -> Result<i32, RuntimeError> {
    let source = args.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
    let findings = guard.check_source(&source, profile.is_prod);
    if findings.is_empty() {
        writeln!(out, "guard: рисков не найдено")?;
        return Ok(0);
    }
    for finding in findings {
        writeln!(out, "[{}] {}", finding.rule_id, finding.message)?;
    }
    Ok(1)
}

fn report_command(
    store: &SnapshotStore,
    args: &[String],
    out: &mut dyn Write,
) -> Result<i32, RuntimeError> {
    let report = store.load_all().map_err(history_error)?;
    let Some(snapshot) = report.snapshots.last() else {
        writeln!(out, "report: снимков нет")?;
        return Ok(1);
    };
    let format = args.first().map(String::as_str).unwrap_or("markdown");
    let text = if format == "json" {
        export_snapshot_json(snapshot)
    } else {
        Ok(export_snapshot_markdown(
            snapshot,
            &dimash_history::NoopHistoryHooks,
        ))
    }
    .map_err(history_error)?;
    write!(out, "{text}")?;
    Ok(0)
}

fn history_error(error: dimash_history::HistoryError) -> RuntimeError {
    RuntimeError::new(
        dimash_runtime::RuntimeErrorKind::BuiltinError,
        error.to_string(),
    )
}

impl<H: RuntimeHooks, M: MetaPorts> ProcessExecutor<H, M> {
    /// Создаёт исполнитель с отдельным кэшем `PATH` и пользовательскими хуками.
    pub fn new(hooks: H, meta: M) -> Self {
        Self {
            path_cache: PathCache::new(),
            hooks,
            meta,
            builtins: BuiltinRegistry::new(),
            jobs: JobTable::new(),
            aliases: BTreeMap::new(),
            state_update: CommandStateUpdate::default(),
            exit_status: None,
            session_exit_status: None,
            interactive_colors: false,
            last_exit_code: 0,
            last_stdout: Vec::new(),
            last_stderr: Vec::new(),
            data_hooks: None,
        }
    }

    /// Включает автоматический `--color=auto` для `ls`, `grep` и `diff` в REPL.
    pub fn set_interactive_colors(&mut self, enabled: bool) {
        self.interactive_colors = enabled;
    }

    /// Подключает Lua data operators, используя общий registry остальных hooks.
    pub fn with_data_hooks(mut self, hooks: Option<LuaDataHooks>) -> Self {
        self.data_hooks = hooks;
        self
    }

    /// Возвращает код, переданный builtin `exit`, для текущего блока eval.
    pub fn exit_status(&self) -> Option<i32> {
        self.exit_status
    }

    /// Считывает и очищает запрос на выход, чтобы сессия могла продолжить работу.
    ///
    /// Хранится отдельно от `exit_status`, потому что `dimash-eval` забирает
    /// `exit_status` первым, чтобы прервать выполнение текущего блока.
    pub fn take_exit_status(&mut self) -> Option<i32> {
        self.session_exit_status.take()
    }

    fn execute_builtin(
        &mut self,
        request: &CommandRequest,
    ) -> Result<Option<CommandOutput>, EvalError> {
        if request.name == "data" {
            return self.execute_data_builtin(request).map(Some);
        }
        if !self.builtins.is_builtin(&request.name) && !self.hooks.has_custom_builtin(&request.name)
        {
            return Ok(None);
        }
        let mut env = builtin_env(request, &self.aliases);
        let before_env = env.list_exported();
        let before_aliases = env.list_aliases();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let outcome = self.run_builtin(request, &mut env, &mut stdout, &mut stderr)?;
        self.update_shell_state(before_env, before_aliases, &env);
        self.finish_builtin(request, outcome, stdout, stderr)
            .map(Some)
    }

    fn execute_data_builtin(
        &mut self,
        request: &CommandRequest,
    ) -> Result<CommandOutput, EvalError> {
        let output = data::execute(&request.args, &mut self.data_hooks).map_err(runtime_error)?;
        let mut bytes = output.into_bytes();
        bytes.push(b'\n');
        let (stdout, stderr) = self.write_builtin_output(request, bytes, Vec::new())?;
        self.last_exit_code = 0;
        self.last_stdout.clone_from(&stdout);
        self.last_stderr.clone_from(&stderr);
        Ok(CommandOutput {
            exit_code: 0,
            stdout,
            stderr,
        })
    }

    fn finish_builtin(
        &mut self,
        request: &CommandRequest,
        outcome: BuiltinOutcome,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    ) -> Result<CommandOutput, EvalError> {
        let (exit_code, should_exit) = builtin_status(outcome);
        let (stdout, stderr) = self.write_builtin_output(request, stdout, stderr)?;
        self.last_exit_code = exit_code;
        self.last_stdout.clone_from(&stdout);
        self.last_stderr.clone_from(&stderr);
        if should_exit {
            self.exit_status = Some(exit_code);
            self.session_exit_status = Some(exit_code);
        }
        Ok(CommandOutput {
            exit_code,
            stdout,
            stderr,
        })
    }

    fn run_builtin(
        &mut self,
        request: &CommandRequest,
        env: &mut InMemoryEnv,
        stdout: &mut Vec<u8>,
        stderr: &mut Vec<u8>,
    ) -> Result<BuiltinOutcome, EvalError> {
        let mut context = BuiltinContext {
            env,
            jobs: &mut self.jobs,
            path_cache: &mut self.path_cache,
            hooks: &mut self.hooks,
            meta: &mut self.meta,
            stdout,
            stderr,
            last_exit_code: self.last_exit_code,
        };
        self.builtins
            .execute(&request.name, &request.args, &mut context)
            .unwrap_or(Ok(BuiltinOutcome::Continue(127)))
            .map_err(runtime_error)
    }

    fn update_shell_state(
        &mut self,
        before_env: Vec<(String, String)>,
        before_aliases: Vec<(String, String)>,
        env: &InMemoryEnv,
    ) {
        self.state_update = state_diff(
            before_env,
            env.list_exported(),
            before_aliases,
            env.list_aliases(),
        );
        self.aliases = env.list_aliases().into_iter().collect();
    }

    fn write_builtin_output(
        &self,
        request: &CommandRequest,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    ) -> Result<(Vec<u8>, Vec<u8>), EvalError> {
        let (out, err) = apply_builtin_redirects(request, stdout, stderr)?;
        if request.capture_stdout {
            io::stderr().write_all(&err).map_err(io_error)?;
            return Ok((out, err));
        }
        io::stdout().write_all(&out).map_err(io_error)?;
        io::stderr().write_all(&err).map_err(io_error)?;
        Ok((out, err))
    }
}

fn builtin_env(request: &CommandRequest, aliases: &BTreeMap<String, String>) -> InMemoryEnv {
    let mut env = InMemoryEnv::new();
    for (key, value) in &request.env {
        env.set_exported(key.clone(), value.clone());
    }
    for (name, value) in aliases {
        env.set_alias(name.clone(), value.clone());
    }
    env
}

fn builtin_status(outcome: BuiltinOutcome) -> (i32, bool) {
    match outcome {
        BuiltinOutcome::Continue(code) => (code, false),
        BuiltinOutcome::Exit(code) => (code, true),
    }
}

impl<H: RuntimeHooks> ProcessExecutor<H, MetaManager> {
    /// Предоставляет guard-сеансу общий статический анализатор перед исполнением.
    pub fn guard(&self) -> &GuardEngine {
        &self.meta.guard
    }

    /// Записывает историю и при ненулевом статусе сохраняет снимок инцидента.
    pub fn record_command(&self, command: &str, status: i32, duration_ms: u64) {
        self.meta.record(&history_entry(
            command,
            status,
            duration_ms,
            &self.meta.profile,
        ));
        if status != 0 {
            self.meta.snapshot(incident_snapshot(
                command,
                status,
                duration_ms,
                &self.meta.profile,
                &self.last_stdout,
                &self.last_stderr,
            ));
        }
    }

    /// Загружает записи для навигации редактора по истории.
    pub fn history_entries(&self) -> Vec<HistoryEntry> {
        self.meta
            .history
            .load()
            .map(|report| report.entries)
            .unwrap_or_default()
    }
}

fn history_entry(
    command: &str,
    status: i32,
    duration_ms: u64,
    profile: &ContextProfile,
) -> HistoryEntry {
    let ts = unix_seconds();
    HistoryEntry {
        id: unique_id(ts),
        ts,
        cmd: command.to_owned(),
        cwd: current_dir_text(),
        exit_code: status,
        duration_ms,
        context: profile.name.clone(),
        host: hostname(),
    }
}

fn incident_snapshot(
    command: &str,
    status: i32,
    duration_ms: u64,
    profile: &ContextProfile,
    stdout: &[u8],
    stderr: &[u8],
) -> IncidentSnapshot {
    IncidentSnapshot {
        id: unique_id(unix_seconds()),
        ts: unix_seconds(),
        command: command.to_owned(),
        args: Vec::new(),
        cwd: current_dir_text(),
        exit_code: status,
        duration_ms,
        context: profile.name.clone(),
        host: hostname(),
        env_diff: Default::default(),
        stdout_tail: String::from_utf8_lossy(stdout).into_owned(),
        stderr_tail: String::from_utf8_lossy(stderr).into_owned(),
    }
}

fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn unique_id(seconds: u64) -> u64 {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    seconds
        .saturating_mul(1_000_000)
        .saturating_add(NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

fn current_dir_text() -> String {
    std::env::current_dir()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn hostname() -> String {
    std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_owned())
}

impl<H: RuntimeHooks, M: MetaPorts> CommandExecutor for ProcessExecutor<H, M> {
    fn execute(&mut self, request: &CommandRequest) -> Result<CommandOutput, EvalError> {
        self.state_update = CommandStateUpdate::default();
        if let Some(output) = self.execute_builtin(request)? {
            return Ok(output);
        }
        let process = process_spec(request, self.interactive_colors)?;
        if request.background {
            let launch = spawn_background(&process, &mut self.path_cache, &mut self.hooks)
                .map_err(runtime_error)?;
            self.jobs.add(
                launch.pgid,
                vec![launch.pid],
                request.name.clone(),
                true,
                JobState::Running,
            );
            return Ok(CommandOutput::default());
        }
        let output =
            run_process(&process, &mut self.path_cache, &mut self.hooks).map_err(runtime_error)?;
        if matches!(output.status, dimash_runtime::ExitStatus::Stopped(_)) {
            self.jobs.add(
                output.pgid,
                vec![output.pid],
                request.name.clone(),
                false,
                JobState::Stopped,
            );
        }
        self.last_stdout.clone_from(&output.stdout);
        self.last_stderr.clone_from(&output.stderr);
        if !request.capture_stdout {
            write_output(&output.stdout, &output.stderr)?;
        }
        self.last_exit_code = output.status.code();
        Ok(CommandOutput {
            exit_code: output.status.code(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    fn execute_pipeline(
        &mut self,
        requests: &[CommandRequest],
    ) -> Result<CommandOutput, EvalError> {
        let stages = requests
            .iter()
            .map(pipeline_stage)
            .collect::<Result<Vec<_>, _>>()?;
        let mut spec = PipelineSpec::new(stages);
        // Последняя стадия наследует терминал, чтобы TTY job control работал как ожидается.
        spec.capture_stdout = false;
        spec.capture_stderr = false;
        let result =
            run_pipeline(&spec, &mut self.path_cache, &mut self.hooks).map_err(runtime_error)?;
        self.last_stdout.clone_from(&result.stdout);
        self.last_stderr.clone_from(&result.stderr);
        self.last_exit_code = result.exit_code;
        write_output(&result.stdout, &result.stderr)?;
        Ok(CommandOutput {
            exit_code: result.exit_code,
            ..CommandOutput::default()
        })
    }

    fn take_state_update(&mut self) -> CommandStateUpdate {
        std::mem::take(&mut self.state_update)
    }

    fn take_exit_request(&mut self) -> Option<i32> {
        self.exit_status.take()
    }
}

fn process_spec(
    request: &CommandRequest,
    interactive_colors: bool,
) -> Result<ProcessSpec, EvalError> {
    let (name, args) = resolve_interactive_command(
        &request.name,
        &request.args,
        request.capture_stdout,
        interactive_colors,
    );
    let mut spec = ProcessSpec::new(name, args);
    spec.env = request.env.clone();
    spec.pgid = Some(0);
    spec.redirects = convert_redirects(&request.redirects)?;
    spec.capture_stdout = request.capture_stdout && !request.background;
    spec.capture_stderr = request.capture_stdout && !request.background;
    Ok(spec)
}

/// Подключает иконки (`eza`/`lsd`) и `--color=auto` для интерактивных `ls`/`grep`/`diff`.
fn resolve_interactive_command(
    name: &str,
    args: &[String],
    capture_stdout: bool,
    enabled: bool,
) -> (String, Vec<String>) {
    if !enabled || capture_stdout {
        return (name.to_owned(), args.to_vec());
    }
    if name == "ls" {
        return resolve_interactive_ls(args);
    }
    if name == "cat" {
        return resolve_interactive_cat(args);
    }
    if name == "nano" {
        return resolve_interactive_nano(args);
    }
    let args = with_color_flag(name, args);
    (name.to_owned(), args)
}

/// Подменяет интерактивный `cat` на `bat` с подсветкой синтаксиса, номерами строк и заголовком.
fn resolve_interactive_cat(args: &[String]) -> (String, Vec<String>) {
    let has_flags = args.iter().any(|arg| arg.starts_with('-') && arg != "-");
    if args.is_empty() || has_flags || !command_in_path("bat") {
        return ("cat".to_owned(), args.to_vec());
    }
    let mut out = vec![
        "--paging=never".to_owned(),
        "--style=numbers,changes,header".to_owned(),
    ];
    out.extend_from_slice(args);
    ("bat".to_owned(), out)
}

fn resolve_interactive_nano(args: &[String]) -> (String, Vec<String>) {
    let has_rcfile = args
        .iter()
        .any(|arg| arg == "--rcfile" || arg.starts_with("--rcfile=") || arg == "-f");
    if has_rcfile || std::env::var_os("DIMASTER_COLOR_NANO").is_none() {
        return ("nano".to_owned(), args.to_vec());
    }
    let Some(nanorc) = dimaster_nanorc_path() else {
        return ("nano".to_owned(), args.to_vec());
    };
    let mut out = vec!["--rcfile".to_owned(), nanorc.display().to_string()];
    out.extend_from_slice(args);
    ("nano".to_owned(), out)
}

fn dimaster_nanorc_path() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
    if home.join(".nanorc").exists() || home.join(".config/nano/nanorc").exists() {
        return None;
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let path = data.join("dimaster/shell/nanorc");
    path.is_file().then_some(path)
}

fn resolve_interactive_ls(args: &[String]) -> (String, Vec<String>) {
    let explicit_color = args
        .iter()
        .any(|arg| arg == "--color" || arg.starts_with("--color="));
    if !explicit_color && supports_eza_flags(args) {
        if command_in_path("eza") {
            let mut out = vec![
                "--icons=auto".to_owned(),
                "--group-directories-first".to_owned(),
                "--hyperlink".to_owned(),
            ];
            out.extend_from_slice(args);
            return ("eza".to_owned(), out);
        }
        if command_in_path("lsd") {
            let mut out = vec!["--icon=auto".to_owned(), "--group-dirs=first".to_owned()];
            out.extend_from_slice(args);
            return ("lsd".to_owned(), out);
        }
    }
    ("ls".to_owned(), with_color_flag("ls", args))
}

fn supports_eza_flags(args: &[String]) -> bool {
    args.iter().all(|arg| {
        if !arg.starts_with('-') || arg == "-" {
            return true;
        }
        matches!(
            arg.as_str(),
            "-l" | "-a"
                | "-A"
                | "-h"
                | "-d"
                | "-1"
                | "-R"
                | "-la"
                | "-al"
                | "-lh"
                | "-lah"
                | "-lha"
        )
    })
}

fn command_in_path(name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| {
        std::fs::metadata(dir.join(name))
            .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
    })
}

/// Добавляет `--color=auto` для `ls`/`grep`/`diff`, не ломая явные флаги.
fn with_color_flag(name: &str, args: &[String]) -> Vec<String> {
    let supports_color = matches!(name, "ls" | "grep" | "diff");
    let already_set = args
        .iter()
        .any(|arg| arg == "--color" || arg.starts_with("--color="));
    if !supports_color || already_set {
        return args.to_vec();
    }
    let mut out = Vec::with_capacity(args.len() + 1);
    out.push("--color=auto".to_owned());
    out.extend_from_slice(args);
    out
}

fn pipeline_stage(request: &CommandRequest) -> Result<PipelineStage, EvalError> {
    let mut stage = PipelineStage::new(&request.name, request.args.clone());
    stage.env = request.env.clone();
    stage.redirects = convert_redirects(&request.redirects)?;
    Ok(stage)
}

fn convert_redirects(requests: &[dimash_eval::RedirectSpec]) -> Result<Vec<Redirect>, EvalError> {
    requests.iter().map(convert_redirect).collect()
}

fn convert_redirect(request: &dimash_eval::RedirectSpec) -> Result<Redirect, EvalError> {
    let kind = match request.kind {
        RedirectSpecKind::Read => RedirectKind::Read,
        RedirectSpecKind::Write => RedirectKind::Write,
        RedirectSpecKind::Append => RedirectKind::Append,
        RedirectSpecKind::WriteErr => RedirectKind::WriteErr,
        RedirectSpecKind::ErrToOut => RedirectKind::ErrToOut,
        RedirectSpecKind::WriteAll => RedirectKind::WriteAll,
    };
    let target = match &request.target {
        RedirectSpecTarget::Path(path) => RedirectTarget::Path(path.clone()),
        RedirectSpecTarget::Fd(fd) => RedirectTarget::Fd(i32::try_from(*fd).map_err(|_| {
            EvalError::new(
                EvalErrorCode::CommandFailed,
                EvalErrorKind::Command,
                "fd вне диапазона",
                request.span,
            )
        })?),
    };
    Ok(Redirect { kind, target })
}

fn write_output(stdout: &[u8], stderr: &[u8]) -> Result<(), EvalError> {
    io::stdout().write_all(stdout).map_err(io_error)?;
    io::stderr().write_all(stderr).map_err(io_error)
}

fn runtime_error(error: dimash_runtime::RuntimeError) -> EvalError {
    EvalError::new(
        EvalErrorCode::CommandFailed,
        EvalErrorKind::Command,
        error.to_string(),
        dimash_syntax::Span::default(),
    )
    .with_exit_code(error.exit_code())
}

fn io_error(error: io::Error) -> EvalError {
    EvalError::new(
        EvalErrorCode::CommandFailed,
        EvalErrorKind::Io,
        error.to_string(),
        dimash_syntax::Span::default(),
    )
}

fn state_diff(
    before_env: Vec<(String, String)>,
    after_env: Vec<(String, String)>,
    before_aliases: Vec<(String, String)>,
    after_aliases: Vec<(String, String)>,
) -> CommandStateUpdate {
    CommandStateUpdate {
        env: pairs_diff(before_env, after_env),
        aliases: pairs_diff(before_aliases, after_aliases),
    }
}

fn pairs_diff(
    before: Vec<(String, String)>,
    after: Vec<(String, String)>,
) -> Vec<(String, Option<String>)> {
    let before = before.into_iter().collect::<BTreeMap<_, _>>();
    let after = after.into_iter().collect::<BTreeMap<_, _>>();
    before
        .keys()
        .chain(after.keys())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter(|key| before.get(*key) != after.get(*key))
        .map(|key| (key.clone(), after.get(key).cloned()))
        .collect()
}

fn apply_builtin_redirects(
    request: &CommandRequest,
    mut stdout: Vec<u8>,
    mut stderr: Vec<u8>,
) -> Result<(Vec<u8>, Vec<u8>), EvalError> {
    for spec in &request.redirects {
        redirect_builtin_output(spec, &mut stdout, &mut stderr)?;
    }
    Ok((stdout, stderr))
}

fn redirect_builtin_output(
    spec: &dimash_eval::RedirectSpec,
    stdout: &mut Vec<u8>,
    stderr: &mut Vec<u8>,
) -> Result<(), EvalError> {
    let RedirectSpecTarget::Path(path) = &spec.target else {
        return Ok(());
    };
    match spec.kind {
        RedirectSpecKind::Write | RedirectSpecKind::Append | RedirectSpecKind::WriteAll => {
            redirect_main_output(path, spec.kind, stdout, stderr)?;
        }
        RedirectSpecKind::WriteErr => redirect_stderr(path, stderr)?,
        RedirectSpecKind::ErrToOut => stdout.extend(std::mem::take(stderr)),
        RedirectSpecKind::Read => {}
    }
    Ok(())
}

fn redirect_main_output(
    path: &str,
    kind: RedirectSpecKind,
    stdout: &mut Vec<u8>,
    stderr: &mut Vec<u8>,
) -> Result<(), EvalError> {
    let mut file = output_file(path, kind == RedirectSpecKind::Append)?;
    file.write_all(stdout).map_err(io_error)?;
    if kind == RedirectSpecKind::WriteAll {
        file.write_all(stderr).map_err(io_error)?;
    }
    stdout.clear();
    if kind == RedirectSpecKind::WriteAll {
        stderr.clear();
    }
    Ok(())
}

fn redirect_stderr(path: &str, stderr: &mut Vec<u8>) -> Result<(), EvalError> {
    output_file(path, false)?
        .write_all(stderr)
        .map_err(io_error)?;
    stderr.clear();
    Ok(())
}

fn output_file(path: &str, append: bool) -> Result<std::fs::File, EvalError> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(!append)
        .append(append)
        .open(path)
        .map_err(io_error)
}
