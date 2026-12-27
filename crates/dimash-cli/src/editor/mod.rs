//! POSIX-редактор интерактивного ввода на основе `dimash-line`.

mod dimaster_history;
mod features;
mod osc;

pub use self::osc::hyperlink_seq;

use std::collections::{HashMap, VecDeque};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;

use dimash_context::{ConfirmPrompter, GuardFinding};
use dimash_history::HistoryEntry;
use dimash_line::{
    BRACKETED_PASTE_DISABLE, BRACKETED_PASTE_ENABLE, CompletionEngine, CompletionRequest,
    EditorAction, Highlighter, Key, KeyDecoder, KeyEvent, Keymap, KeymapMode, LineBuffer,
    LineHooks, NoopLineHooks, PromptEngine, RawModeGuard, TerminalBackend, UnixTerminalBackend,
};
use dimash_runtime::BuiltinRegistry;
use dimash_syntax::{ParseStatus, parse_source};

use self::dimaster_history::{HistoryChoice, open_dimaster_history, record_dimaster_history};
pub(crate) use self::features::resolve_z_target;
use self::features::{
    AbbrTable, SearchOverlay, maybe_run_dimaster_startup_fetch, next_suggestion_word,
    underline_existing_paths,
};
use crate::runner::ShellSession;

/// Запускает REPL; при перенаправленном stdin исполняет его как поток скрипта.
pub fn run_repl(no_config: bool) -> u8 {
    let backend = UnixTerminalBackend::stdio();
    if !backend.is_tty() {
        return run_stdin(no_config);
    }
    repl_loop(no_config)
}

fn run_stdin(no_config: bool) -> u8 {
    let source = match std::fs::read_to_string("/dev/stdin") {
        Ok(source) => source,
        Err(error) => {
            eprintln!("dimash: stdin: {error}");
            return 1;
        }
    };
    ShellSession::new(no_config).execute(
        &source,
        "<stdin>",
        &mut dimash_context::AlwaysDenyPrompter,
    )
}

fn repl_loop(no_config: bool) -> u8 {
    maybe_run_dimaster_startup_fetch();
    let mut session = ShellSession::new(no_config);
    session.set_record_history(true);
    session.set_interactive_colors(true);
    session.enable_ecosystem();
    let mut backend = UnixTerminalBackend::stdio();
    let mut raw = match RawModeGuard::enter(&mut backend) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("dimash: terminal: {error}");
            return 1;
        }
    };
    let _ = io::stdout().write_all(BRACKETED_PASTE_ENABLE.as_bytes());
    let _ = io::stdout().flush();
    let result = input_loop(&mut raw, &mut session);
    let _ = io::stdout().write_all(BRACKETED_PASTE_DISABLE.as_bytes());
    let _ = io::stdout().flush();
    let _ = raw.restore();
    result
}

fn input_loop(raw: &mut RawModeGuard<'_, UnixTerminalBackend>, session: &mut ShellSession) -> u8 {
    let mut decoder = KeyDecoder::new();
    let mut keymap = Keymap::new(KeymapMode::Emacs);
    let mut pending = VecDeque::new();
    let mut last_status = 0u8;
    let mut last_duration_ms = 0u64;
    let session_id = new_session_id();
    loop {
        match read_line(
            raw,
            &mut decoder,
            &mut keymap,
            &mut pending,
            last_status,
            last_duration_ms,
            &session_id,
            session,
        ) {
            None => return finish_eof(),
            Some(None) => write_raw_bytes(b"^C\r\n"),
            Some(Some(line)) => {
                match submit_line(
                    raw,
                    session,
                    &line,
                    &mut last_status,
                    &mut last_duration_ms,
                    &session_id,
                ) {
                    Some(exit_code) => return exit_code,
                    None => continue,
                }
            }
        }
    }
}

fn new_session_id() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("dimash-{}-{secs}", std::process::id())
}

fn finish_eof() -> u8 {
    write_raw_bytes(b"\r\n");
    0
}

fn submit_line(
    raw: &mut RawModeGuard<'_, UnixTerminalBackend>,
    session: &mut ShellSession,
    line: &str,
    last_status: &mut u8,
    last_duration_ms: &mut u64,
    session_id: &str,
) -> Option<u8> {
    write_raw_bytes(b"\r\n");
    if line.trim().is_empty() {
        return None;
    }
    write_raw_bytes(b"\r\n");
    let caps = session.ecosystem().clone();
    let command = rewrite_z_command(line, &session.history_entries(), &caps);
    if let Some(hint) = crate::ecosystem::trash_hint_for_command(&command, &caps) {
        eprintln!("\x1b[33m{hint}\x1b[0m");
    }
    write_raw_bytes(BRACKETED_PASTE_DISABLE.as_bytes());
    let _ = raw.restore();
    let use_osc = caps.has(crate::ecosystem::EcosystemModule::Osc);
    if use_osc {
        osc::emit(&osc::preexec_seq(&command));
    }
    let started = std::time::Instant::now();
    *last_status = session.execute(&command, "<repl>", &mut TerminalPrompter(raw.backend_mut()));
    *last_duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    if caps.has(crate::ecosystem::EcosystemModule::History)
        && let Some(bin) = caps.dimaster_bin()
    {
        record_dimaster_history(bin, &command, *last_status, *last_duration_ms, session_id);
    }
    if use_osc {
        osc::emit(&osc::postexec_seq(*last_status));
    }
    if session.take_exit_request() {
        return Some(*last_status);
    }
    if let Err(error) = raw.reenter() {
        eprintln!("dimash: terminal: {error}");
        return Some(1);
    }
    write_raw_bytes(BRACKETED_PASTE_ENABLE.as_bytes());
    None
}

/// Поддержка встроенного `z [query]` (`dimaster jump` с fallback на `history.jsonl`).
fn rewrite_z_command(
    line: &str,
    history: &[HistoryEntry],
    caps: &crate::ecosystem::EcosystemCaps,
) -> String {
    let trimmed = line.trim();
    let arg = if trimmed == "z" {
        ""
    } else if let Some(rest) = trimmed.strip_prefix("z ") {
        rest
    } else {
        return line.to_owned();
    };
    let Some(target) = crate::ecosystem::resolve_z_with_ecosystem(arg, history, caps) else {
        return line.to_owned();
    };
    let escaped = target.display().to_string().replace('\'', "'\\''");
    format!("cd '{escaped}'")
}

fn write_raw_bytes(bytes: &[u8]) {
    let _ = io::stdout().write_all(bytes);
    let _ = io::stdout().flush();
}

#[allow(clippy::too_many_arguments)]
fn read_line(
    raw: &mut RawModeGuard<'_, UnixTerminalBackend>,
    decoder: &mut KeyDecoder,
    keymap: &mut Keymap,
    pending: &mut VecDeque<KeyEvent>,
    status: u8,
    duration_ms: u64,
    session_id: &str,
    session: &ShellSession,
) -> Option<Option<String>> {
    let mut state = LineReadState::new(session, status, duration_ms);
    if session
        .ecosystem()
        .has(crate::ecosystem::EcosystemModule::Osc)
    {
        if let Ok(cwd) = std::env::current_dir() {
            osc::emit(&osc::cwd_seq(&cwd));
        }
        osc::emit(osc::prompt_start_seq());
    }
    if !state.prompt_header.is_empty() {
        write_raw_bytes(state.prompt_header.as_bytes());
    }
    loop {
        let cols = raw
            .backend_mut()
            .window_size()
            .map_or(80, |size| usize::from(size.ws_col));
        redraw(&mut state, status, session, cols);
        if pending.is_empty() {
            let events = read_events(raw.backend_mut(), decoder)?;
            pending.extend(events);
        }
        if let Some(line) = handle_events(raw, pending, keymap, &mut state, session_id, session) {
            if line.is_some() && state.buffer.cursor() != state.buffer.as_str().len() {
                state.buffer.move_end();
                redraw(&mut state, status, session, cols);
            }
            return Some(line);
        }
    }
}

struct LineReadState {
    buffer: LineBuffer,
    entries: Vec<HistoryEntry>,
    history: Vec<String>,
    history_index: usize,
    continuation: bool,
    rendered_cursor_row: usize,
    lookup: CommandLookup,
    highlighter: Highlighter,
    abbrs: AbbrTable,
    search: Option<SearchOverlay>,
    prompt_header: String,
    prompt_tail: String,
}

impl LineReadState {
    fn new(session: &ShellSession, status: u8, duration_ms: u64) -> Self {
        let entries = session.history_entries();
        let history: Vec<String> = entries.iter().map(|entry| entry.cmd.clone()).collect();
        let history_index = history.len();
        let context = session.prompt_context(i32::from(status), false);
        let (prompt_header, prompt_tail) = resolve_prompt_parts(&context, duration_ms, session);
        Self {
            buffer: LineBuffer::new(),
            entries,
            history,
            history_index,
            continuation: false,
            rendered_cursor_row: 0,
            lookup: CommandLookup::new(),
            highlighter: Highlighter::default(),
            abbrs: AbbrTable::default(),
            search: None,
            prompt_header,
            prompt_tail,
        }
    }
}

/// Кэш проверки существования команд для мгновенной подсветки (≤ 1 мкс на повтор).
struct CommandLookup {
    builtins: BuiltinRegistry,
    cache: HashMap<String, bool>,
}

impl CommandLookup {
    fn new() -> Self {
        Self {
            builtins: BuiltinRegistry::new(),
            cache: HashMap::new(),
        }
    }

    fn is_known(&mut self, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        if name == "data" || self.builtins.is_builtin(name) {
            return true;
        }
        if let Some(&cached) = self.cache.get(name) {
            return cached;
        }
        let found = command_exists_on_disk(name);
        self.cache.insert(name.to_owned(), found);
        found
    }
}

fn command_exists_on_disk(name: &str) -> bool {
    if name.contains('/') {
        return is_executable_file(std::path::Path::new(name));
    }
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| is_executable_file(&dir.join(name)))
}

fn is_executable_file(path: &std::path::Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
}

fn handle_events(
    raw: &mut RawModeGuard<'_, UnixTerminalBackend>,
    pending: &mut VecDeque<KeyEvent>,
    keymap: &mut Keymap,
    state: &mut LineReadState,
    session_id: &str,
    session: &ShellSession,
) -> Option<Option<String>> {
    while let Some(event) = pending.pop_front() {
        if let Some(line) = handle_event(raw, event, keymap, state, session_id, session) {
            return Some(line);
        }
    }
    None
}

fn read_events(
    backend: &mut UnixTerminalBackend,
    decoder: &mut KeyDecoder,
) -> Option<Vec<KeyEvent>> {
    let mut bytes = [0; 128];
    let length = backend.read_bytes(&mut bytes).ok()?;
    (length > 0).then(|| decoder.push_bytes(&bytes[..length]))
}

fn handle_event(
    raw: &mut RawModeGuard<'_, UnixTerminalBackend>,
    event: KeyEvent,
    keymap: &mut Keymap,
    state: &mut LineReadState,
    session_id: &str,
    session: &ShellSession,
) -> Option<Option<String>> {
    if state.search.is_some() {
        handle_search_event(event, state);
        return None;
    }
    let action = resolve_action(&event, keymap, session);
    if matches!(
        action,
        EditorAction::SearchReverse | EditorAction::HistoryPrev
    ) {
        if session
            .ecosystem()
            .has(crate::ecosystem::EcosystemModule::History)
            && let Some(bin) = session.ecosystem().dimaster_bin()
            && let Some(choice) = open_dimaster_history(raw, bin, state.buffer.as_str(), session_id)
        {
            return apply_dimaster_history_choice(choice, state);
        }
        if action == EditorAction::SearchReverse {
            state.search = Some(SearchOverlay::open());
            return None;
        }
    }
    if matches!(event.key, Key::Char(' ')) && state.abbrs.expand_in_place(&mut state.buffer) {
        state.buffer.insert_char(' ');
        return None;
    }
    if intercept_editor_action(&action, state, session) {
        return None;
    }
    if matches!(event.key, Key::Enter) {
        state.abbrs.expand_in_place(&mut state.buffer);
        if is_incomplete(&state.buffer) {
            state.buffer.insert_char('\n');
            state.continuation = true;
            return None;
        }
    }
    finish_action(action, &mut state.buffer)
}

fn apply_dimaster_history_choice(
    choice: HistoryChoice,
    state: &mut LineReadState,
) -> Option<Option<String>> {
    match choice {
        HistoryChoice::Run(cmd) => {
            state.buffer.set_text(cmd.clone());
            Some(Some(cmd))
        }
        HistoryChoice::Edit(cmd) => {
            state.buffer.set_text(cmd);
            None
        }
        HistoryChoice::Cancel => None,
    }
}

fn handle_search_event(event: KeyEvent, state: &mut LineReadState) {
    let Some(mut overlay) = state.search.take() else {
        return;
    };
    match event.key {
        Key::Enter => {
            if let Some(entry) = overlay.current_match(&state.entries) {
                state.buffer.set_text(entry.cmd.clone());
            }
        }
        Key::Esc | Key::Ctrl('c') | Key::Ctrl('g') => {}
        Key::Ctrl('r') | Key::Up => {
            overlay.match_index = overlay.match_index.saturating_add(1);
            state.search = Some(overlay);
        }
        Key::Down => {
            overlay.match_index = overlay.match_index.saturating_sub(1);
            state.search = Some(overlay);
        }
        Key::Backspace => {
            let mut q = overlay.search.query().to_owned();
            q.pop();
            overlay.search.set_query(q);
            overlay.match_index = 0;
            state.search = Some(overlay);
        }
        Key::Char(ch) => {
            let mut q = overlay.search.query().to_owned();
            q.push(ch);
            overlay.search.set_query(q);
            overlay.match_index = 0;
            state.search = Some(overlay);
        }
        _ => state.search = Some(overlay),
    }
}

fn intercept_editor_action(
    action: &EditorAction,
    state: &mut LineReadState,
    session: &ShellSession,
) -> bool {
    if action == &EditorAction::Complete {
        apply_completion(&mut state.buffer, session);
        return true;
    }
    if accept_autosuggestion(action, &mut state.buffer, &state.history) {
        return true;
    }
    navigate_history(
        action.clone(),
        &state.history,
        &mut state.history_index,
        &mut state.buffer,
    )
}

/// Принимает fish-style подсказку: целиком по `Right`/`End`/`Ctrl-E` или по слову по `Alt-→`/`Alt-F`.
fn accept_autosuggestion(
    action: &EditorAction,
    buffer: &mut LineBuffer,
    history: &[String],
) -> bool {
    if buffer.cursor() != buffer.as_str().len() {
        return false;
    }
    let Some(suggestion) = autosuggest_suffix(buffer.as_str(), history) else {
        return false;
    };
    match action {
        EditorAction::MoveRight | EditorAction::MoveEnd => {
            buffer.insert_str(suggestion);
            true
        }
        EditorAction::MoveWordRight => {
            buffer.insert_str(next_suggestion_word(suggestion));
            true
        }
        _ => false,
    }
}

fn autosuggest_suffix<'a>(prefix: &str, history: &'a [String]) -> Option<&'a str> {
    if prefix.is_empty() || prefix.contains('\n') {
        return None;
    }
    // Пропускаем многострочные записи истории, чтобы серая подсказка не
    // переводила курсор на новую строку и не ломала перерисовку.
    history
        .iter()
        .rev()
        .find(|entry| {
            !entry.contains('\n')
                && !entry.contains('\r')
                && entry.starts_with(prefix)
                && entry.as_str() != prefix
        })
        .map(|entry| &entry[prefix.len()..])
}

fn is_incomplete(buffer: &LineBuffer) -> bool {
    parse_source(buffer.as_str()).status == ParseStatus::Incomplete
}

fn finish_action(action: EditorAction, buffer: &mut LineBuffer) -> Option<Option<String>> {
    match apply_action(action, buffer) {
        EditResult::Submit => return Some(Some(buffer.as_str().to_owned())),
        EditResult::Interrupt => return Some(None),
        EditResult::Eof if buffer.as_str().is_empty() => return Some(None),
        _ => {}
    }
    None
}

fn resolve_action(event: &KeyEvent, keymap: &mut Keymap, session: &ShellSession) -> EditorAction {
    if let Some(hooks) = session.line_hooks() {
        return keymap.resolve(event, hooks.keymap_hook());
    }
    keymap.resolve(event, NoopLineHooks.keymap_hook())
}

fn navigate_history(
    action: EditorAction,
    history: &[String],
    index: &mut usize,
    buffer: &mut LineBuffer,
) -> bool {
    match action {
        EditorAction::HistoryPrev if *index > 0 => *index -= 1,
        EditorAction::HistoryNext if *index < history.len() => *index += 1,
        EditorAction::HistoryPrev | EditorAction::HistoryNext => return true,
        _ => return false,
    }
    buffer.set_text(history.get(*index).cloned().unwrap_or_default());
    true
}

fn apply_completion(buffer: &mut LineBuffer, session: &ShellSession) {
    let request = CompletionRequest::from_line(
        buffer.as_str(),
        buffer.cursor(),
        std::env::current_dir().unwrap_or_default(),
    );
    let result = CompletionEngine::default().complete(&request, session.completion_provider());
    if let Some(item) = result.items.first() {
        buffer.delete_word_left();
        buffer.insert_paste(&item.value);
    }
}

enum EditResult {
    Continue,
    Submit,
    Interrupt,
    Eof,
}

fn apply_action(action: EditorAction, buffer: &mut LineBuffer) -> EditResult {
    match action {
        EditorAction::Submit => return EditResult::Submit,
        EditorAction::Interrupt => return EditResult::Interrupt,
        EditorAction::Eof => return EditResult::Eof,
        _ => apply_buffer_action(action, buffer),
    }
    EditResult::Continue
}

fn apply_buffer_action(action: EditorAction, buffer: &mut LineBuffer) {
    match action {
        EditorAction::InsertChar(ch) => buffer.insert_char(ch),
        EditorAction::InsertPaste(text) => buffer.insert_paste(&text),
        action @ (EditorAction::Backspace
        | EditorAction::DeleteChar
        | EditorAction::DeleteWordLeft) => apply_delete_action(action, buffer),
        action @ (EditorAction::MoveLeft
        | EditorAction::MoveRight
        | EditorAction::MoveWordLeft
        | EditorAction::MoveWordRight
        | EditorAction::MoveHome
        | EditorAction::MoveEnd) => apply_cursor_action(action, buffer),
        action @ (EditorAction::KillToStart | EditorAction::KillToEnd) => {
            apply_kill_action(action, buffer)
        }
        _ => {}
    }
}

fn apply_delete_action(action: EditorAction, buffer: &mut LineBuffer) {
    match action {
        EditorAction::Backspace => {
            buffer.backspace();
        }
        EditorAction::DeleteChar => {
            buffer.delete_char();
        }
        EditorAction::DeleteWordLeft => {
            buffer.delete_word_left();
        }
        _ => {}
    }
}

fn apply_cursor_action(action: EditorAction, buffer: &mut LineBuffer) {
    match action {
        EditorAction::MoveLeft => {
            buffer.move_left();
        }
        EditorAction::MoveRight => {
            buffer.move_right();
        }
        EditorAction::MoveWordLeft => {
            buffer.move_word_left();
        }
        EditorAction::MoveWordRight => {
            buffer.move_word_right();
        }
        EditorAction::MoveHome => buffer.move_home(),
        EditorAction::MoveEnd => buffer.move_end(),
        _ => {}
    }
}

fn apply_kill_action(action: EditorAction, buffer: &mut LineBuffer) {
    match action {
        EditorAction::KillToStart => {
            buffer.kill_to_start();
        }
        EditorAction::KillToEnd => {
            buffer.kill_to_end();
        }
        _ => {}
    }
}

fn redraw(state: &mut LineReadState, status: u8, session: &ShellSession, cols: usize) {
    if let Some(overlay) = &state.search {
        write_raw_bytes(overlay.render_line(&state.entries).as_bytes());
        return;
    }
    let context = session.prompt_context(i32::from(status), state.continuation);
    let prompt = if state.continuation {
        "\x1b[90m...❯\x1b[0m "
    } else {
        state.prompt_tail.as_str()
    };
    let text = state.buffer.as_str();
    let spans =
        state
            .highlighter
            .highlight(text, Some(session.guard()), session.is_prod(), |cmd| {
                state.lookup.is_known(cmd)
            });
    let highlighted = state.highlighter.render_ansi(text, &spans);
    let highlighted = underline_existing_paths(text, &highlighted, &context.cwd);
    let ghost = if state.buffer.cursor() == text.len() {
        autosuggest_suffix(text, &state.history).unwrap_or("")
    } else {
        ""
    };
    let (frame, next_cursor_row) = format_redraw_frame_with_cols(
        prompt,
        text,
        &highlighted,
        state.buffer.cursor(),
        ghost,
        state.rendered_cursor_row,
        cols,
    );
    state.rendered_cursor_row = next_cursor_row;
    write_raw_bytes(frame.as_bytes());
}

/// Разделяет многострочный промпт на заголовок (пишется 1 раз) и активную строку ввода.
fn resolve_prompt_parts(
    context: &dimash_line::PromptContext,
    duration_ms: u64,
    session: &ShellSession,
) -> (String, String) {
    let full = render_prompt(context, duration_ms, session);
    split_multiline_prompt(&full)
}

fn split_multiline_prompt(full: &str) -> (String, String) {
    let normalized = full.replace("\r\n", "\n");
    let Some((head, tail)) = normalized.rsplit_once('\n') else {
        return (String::new(), normalized);
    };
    let mut header = head.replace('\n', "\r\n");
    header.push_str("\r\n");
    (header, tail.to_owned())
}

fn render_prompt(
    context: &dimash_line::PromptContext,
    duration_ms: u64,
    session: &ShellSession,
) -> String {
    if let Some(provider) = session.prompt_provider() {
        let rendered = PromptEngine::default().render(context, Some(provider));
        if !rendered.used_fallback && !rendered.text.is_empty() {
            return rendered.text;
        }
    }
    if session
        .ecosystem()
        .has(crate::ecosystem::EcosystemModule::Prompt)
        && let Some(bin) = session.ecosystem().dimaster_bin()
        && let Some(native) = run_dimaster_prompt(bin, context.last_exit_code, duration_ms)
    {
        return native;
    }
    format_colored_default_prompt(context)
}

/// Вызывает нативный `dimaster prompt` (замена starship из DimaSter), если установлен.
fn run_dimaster_prompt(bin: &std::path::Path, exit_code: i32, duration_ms: u64) -> Option<String> {
    let mut cmd = std::process::Command::new(bin);
    cmd.args(["prompt", "--shell", "fish", "--status"])
        .arg(exit_code.to_string());
    if duration_ms > 0 {
        cmd.args(["--duration", &duration_ms.to_string()]);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    (!text.is_empty()).then_some(text)
}

/// Красивый промпт по умолчанию с Nerd Font иконками и git-веткой (без spawn `git`).
fn format_colored_default_prompt(ctx: &dimash_line::PromptContext) -> String {
    if ctx.multiline {
        return "\x1b[90m...❯\x1b[0m ".to_string();
    }
    let cwd = format_short_cwd(&ctx.cwd);
    let git_part = read_git_branch(&ctx.cwd)
        .map(|branch| format!(" \x1b[33m\u{e0a0} {branch}\x1b[0m"))
        .unwrap_or_default();
    let badge = format_prompt_badge(ctx);
    let arrow = if ctx.last_exit_code == 0 {
        "\x1b[1;32m\u{276f}\x1b[0m"
    } else {
        "\x1b[1;31m\u{2717} \u{276f}\x1b[0m"
    };
    format!("{badge} \x1b[1;34m\u{f07b} {cwd}\x1b[0m{git_part} {arrow} ")
}

fn format_prompt_badge(ctx: &dimash_line::PromptContext) -> String {
    if ctx.is_prod {
        return format!("\x1b[1;31m[\u{f071} {}!]\x1b[0m", ctx.context_name);
    }
    let user = std::env::var("USER").unwrap_or_else(|_| ctx.context_name.clone());
    format!("\x1b[36m\u{f007} {user}\x1b[0m")
}

/// Читает текущую git-ветку напрямую из `.git/HEAD` без запуска внешнего процесса.
fn read_git_branch(start: &std::path::Path) -> Option<String> {
    let mut dir = start;
    loop {
        let head_path = dir.join(".git/HEAD");
        if let Ok(content) = std::fs::read_to_string(&head_path) {
            return parse_git_head(content.trim());
        }
        dir = dir.parent()?;
    }
}

fn parse_git_head(head: &str) -> Option<String> {
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        return (!branch.is_empty()).then(|| branch.to_owned());
    }
    if head.len() >= 7 && head.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Some(head[..7].to_owned());
    }
    None
}

fn format_short_cwd(cwd: &std::path::Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from)
        && let Ok(rel) = cwd.strip_prefix(&home)
    {
        return if rel.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rel.display())
        };
    }
    cwd.display().to_string()
}

/// Формирует ANSI-кадр без переноса по ширине окна (для тестов и широких терминалов).
#[cfg(test)]
fn format_redraw_frame(
    prompt: &str,
    plain_text: &str,
    rendered_text: &str,
    cursor_byte: usize,
    ghost: &str,
    prev_cursor_row: usize,
) -> (String, usize) {
    format_redraw_frame_with_cols(
        prompt,
        plain_text,
        rendered_text,
        cursor_byte,
        ghost,
        prev_cursor_row,
        usize::MAX,
    )
}

/// Формирует ANSI-кадр с учётом переноса строк по ширине `cols` и возвращает
/// визуальную строку курсора относительно начала активного блока.
fn format_redraw_frame_with_cols(
    prompt: &str,
    plain_text: &str,
    rendered_text: &str,
    cursor_byte: usize,
    ghost: &str,
    prev_cursor_row: usize,
    cols: usize,
) -> (String, usize) {
    let rendered = rendered_text.replace('\n', "\r\n");
    let mut frame = String::new();
    // Поднимаемся на первую строку прошлого кадра и чистим всё ниже, чтобы
    // многострочный ввод и soft-wrap не дублировали строки при каждой перерисовке.
    if prev_cursor_row > 0 {
        frame.push_str(&format!("\x1b[{prev_cursor_row}A"));
    }
    frame.push_str("\r\x1b[J");
    frame.push_str(prompt);
    frame.push_str(&rendered);
    let ghost = ghost.split(['\n', '\r']).next().unwrap_or("");
    if !ghost.is_empty() {
        frame.push_str("\x1b[90m");
        frame.push_str(ghost);
        frame.push_str("\x1b[0m");
    }
    let cursor_row =
        append_cursor_position(&mut frame, prompt, plain_text, cursor_byte, ghost, cols);
    (frame, cursor_row)
}

fn append_cursor_position(
    frame: &mut String,
    prompt: &str,
    text: &str,
    cursor_byte: usize,
    ghost: &str,
    cols: usize,
) -> usize {
    let clamped = cursor_byte.min(text.len());
    let before = &text[..clamped];
    let after = &text[clamped..];
    let prompt_width = visible_ansi_width(prompt);
    let full_text = if ghost.is_empty() {
        text.to_owned()
    } else {
        format!("{text}{ghost}")
    };
    let (cursor_row, cursor_col) = visual_pos(prompt_width, before, cols);
    let (end_row, _) = visual_pos(prompt_width, &full_text, cols);
    let rows_after = end_row.saturating_sub(cursor_row);
    if rows_after == 0 {
        let back = after.chars().count() + ghost.chars().count();
        if back > 0 {
            frame.push_str(&format!("\x1b[{back}D"));
        }
        return cursor_row;
    }
    frame.push_str(&format!("\x1b[{rows_after}A\r"));
    if cursor_col > 0 {
        frame.push_str(&format!("\x1b[{cursor_col}C"));
    }
    cursor_row
}

/// Вычисляет визуальную позицию `(row, col)` с учётом явных `\n` и soft-wrap.
fn visual_pos(prompt_width: usize, text: &str, cols: usize) -> (usize, usize) {
    let cols = cols.max(1);
    let mut row = 0usize;
    let mut lines = text.split('\n').peekable();
    let mut first = true;
    while let Some(line) = lines.next() {
        let width = (if first { prompt_width } else { 0 }) + line.chars().count();
        first = false;
        if lines.peek().is_some() {
            row += width.saturating_sub(1) / cols + 1;
        } else {
            let extra = width.saturating_sub(1) / cols;
            let col = if width == 0 { 0 } else { width - extra * cols };
            return (row + extra, col);
        }
    }
    (row, 0)
}

/// Вычисляет видимую ширину строки с пропуском CSI (`\x1b[...`) и OSC (`\x1b]...\x07`/ST).
fn visible_ansi_width(text: &str) -> usize {
    let mut width = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            width += 1;
            continue;
        }
        skip_escape_sequence(&mut chars);
    }
    width
}

fn skip_escape_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.peek().copied() {
        Some(']') => skip_osc_sequence(chars),
        Some('[') => skip_csi_sequence(chars),
        Some(_) => {
            chars.next();
        }
        None => {}
    }
}

fn skip_osc_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    chars.next();
    while let Some(ch) = chars.next() {
        if ch == '\x07' {
            return;
        }
        if ch == '\x1b' && chars.peek() == Some(&'\\') {
            chars.next();
            return;
        }
    }
}

fn skip_csi_sequence(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    chars.next();
    for ch in chars.by_ref() {
        if ('@'..='~').contains(&ch) {
            return;
        }
    }
}

struct TerminalPrompter<'a>(&'a mut UnixTerminalBackend);

impl ConfirmPrompter for TerminalPrompter<'_> {
    fn confirm(&mut self, findings: &[GuardFinding], preview: &str) -> bool {
        eprintln!("{}", preview);
        if findings.is_empty() {
            return true;
        }
        let _ = io::stdout().write_all("Выполнить опасную команду? [y/N] ".as_bytes());
        let _ = io::stdout().flush();
        let mut byte = [0; 1];
        self.0
            .read_bytes(&mut byte)
            .is_ok_and(|length| length > 0 && matches!(byte[0], b'y' | b'Y'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraw_frame_moves_cursor_back_to_buffer_position() {
        let mut buffer = LineBuffer::from_text("echo hello");
        assert!(buffer.move_left());
        assert!(buffer.move_left());
        let (frame, row) = format_redraw_frame(
            "[default] ~> ",
            buffer.as_str(),
            buffer.as_str(),
            buffer.cursor(),
            "",
            0,
        );
        assert_eq!(row, 0);
        assert_eq!(frame, "\r\x1b[J[default] ~> echo hello\x1b[2D");
    }

    #[test]
    fn redraw_frame_handles_cyrillic_and_end_cursor() {
        let mut buffer = LineBuffer::from_text("привет");
        let (end_frame, row) = format_redraw_frame(
            "[default] ~> ",
            buffer.as_str(),
            buffer.as_str(),
            buffer.cursor(),
            "",
            0,
        );
        assert_eq!(row, 0);
        assert_eq!(end_frame, "\r\x1b[J[default] ~> привет");

        buffer.move_home();
        let (home_frame, row) = format_redraw_frame(
            "[default] ~> ",
            buffer.as_str(),
            buffer.as_str(),
            buffer.cursor(),
            "",
            0,
        );
        assert_eq!(row, 0);
        assert_eq!(home_frame, "\r\x1b[J[default] ~> привет\x1b[6D");
    }

    #[test]
    fn redraw_frame_renders_ghost_autosuggestion_and_repositions_cursor() {
        let buffer = LineBuffer::from_text("git st");
        let (frame, row) = format_redraw_frame(
            "> ",
            buffer.as_str(),
            buffer.as_str(),
            buffer.cursor(),
            "atus",
            0,
        );
        assert_eq!(row, 0);
        assert_eq!(frame, "\r\x1b[J> git st\x1b[90matus\x1b[0m\x1b[4D");
    }

    #[test]
    fn redraw_frame_clears_previous_multiline_block_and_tracks_cursor_row() {
        let text = "ls -l /home/u/.local/bin/dimash\nwhich dimash";
        let (frame, row) = format_redraw_frame("> ", text, text, text.len(), "", 1);
        assert_eq!(row, 1);
        assert_eq!(
            frame,
            "\x1b[1A\r\x1b[J> ls -l /home/u/.local/bin/dimash\r\nwhich dimash"
        );
    }

    #[test]
    fn redraw_frame_positions_cursor_inside_first_line_of_multiline_input() {
        let text = "echo hi\nwhich dimash";
        let (frame, row) = format_redraw_frame("\x1b[32m> \x1b[0m", text, text, 4, "", 1);
        assert_eq!(row, 0);
        assert_eq!(
            frame,
            "\x1b[1A\r\x1b[J\x1b[32m> \x1b[0mecho hi\r\nwhich dimash\x1b[1A\r\x1b[6C"
        );
    }

    #[test]
    fn autosuggest_skips_multiline_history_entries() {
        let history = vec![
            "ls -la".to_owned(),
            "ls -l /home/u/.local/bin/dimash\nwhich dimash".to_owned(),
        ];
        assert_eq!(autosuggest_suffix("ls", &history), Some(" -la"));
    }

    #[test]
    fn accepts_autosuggestion_from_history_at_line_end() {
        let history = vec!["git status".to_string(), "git log".to_string()];
        let mut buffer = LineBuffer::from_text("git s");
        assert!(accept_autosuggestion(
            &EditorAction::MoveRight,
            &mut buffer,
            &history
        ));
        assert_eq!(buffer.as_str(), "git status");
    }

    #[test]
    fn parses_git_head_branch_and_detached_commit() {
        assert_eq!(
            parse_git_head("ref: refs/heads/main"),
            Some("main".to_owned())
        );
        assert_eq!(
            parse_git_head("8b26823abcdef0123456789"),
            Some("8b26823".to_owned())
        );
        assert_eq!(parse_git_head("invalid"), None);
    }

    #[test]
    fn splits_multiline_dimaster_prompt_into_header_and_tail() {
        let (head, tail) = split_multiline_prompt("\npill1 pill2\n➜ ");
        assert_eq!(head, "\r\npill1 pill2\r\n");
        assert_eq!(tail, "➜ ");
    }

    #[test]
    fn redraw_frame_tracks_soft_wrap_and_clears_wrapped_lines() {
        let text = "1234567890";
        let (frame, row) = format_redraw_frame_with_cols("> ", text, text, text.len(), "", 1, 10);
        assert_eq!(row, 1);
        assert_eq!(frame, "\x1b[1A\r\x1b[J> 1234567890");
    }

    #[test]
    fn redraw_frame_repositions_cursor_above_soft_wrap() {
        let text = "1234567890";
        let (frame, row) = format_redraw_frame_with_cols("> ", text, text, 4, "", 1, 10);
        assert_eq!(row, 0);
        assert_eq!(frame, "\x1b[1A\r\x1b[J> 1234567890\x1b[1A\r\x1b[6C");
    }

    #[test]
    fn visible_ansi_width_skips_csi_and_osc_sequences() {
        let prompt = "\x1b[1;34m\x1b]8;;file:///tmp\x07~/tmp\x1b]8;;\x1b\\\x1b[0m > ";
        assert_eq!(visible_ansi_width(prompt), "~/tmp > ".chars().count());
    }

    #[test]
    fn redraw_frame_handles_exact_column_boundary() {
        let text = "12345678";
        let (_, row_exact) = format_redraw_frame_with_cols("> ", text, text, text.len(), "", 0, 10);
        assert_eq!(row_exact, 0);
        let wrapped = "123456789";
        let (frame, row_wrap) =
            format_redraw_frame_with_cols("> ", wrapped, wrapped, wrapped.len(), "", 0, 10);
        assert_eq!(row_wrap, 1);
        assert_eq!(frame, "\r\x1b[J> 123456789");
    }

    #[test]
    fn cursor_actions_support_word_movement() {
        let mut buffer = LineBuffer::from_text("echo one two");
        apply_cursor_action(EditorAction::MoveWordLeft, &mut buffer);
        assert_eq!(buffer.cursor(), 9);
        apply_cursor_action(EditorAction::MoveWordRight, &mut buffer);
        assert_eq!(buffer.cursor(), 12);
    }
}
