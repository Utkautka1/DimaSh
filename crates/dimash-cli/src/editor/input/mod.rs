//! Состояние строки ввода, кэш команд и диспетчеризация клавиатурных событий.

mod actions;
mod history;

use std::collections::{HashMap, VecDeque};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use dimash_history::HistoryEntry;
use dimash_line::{
    EditorAction, Highlighter, Key, KeyDecoder, KeyEvent, Keymap, LineBuffer, RawModeGuard,
    TerminalBackend, UnixTerminalBackend,
};
use dimash_runtime::BuiltinRegistry;

use self::actions::{apply_completion, finish_action, is_incomplete, resolve_action};
pub(in crate::editor) use self::history::autosuggest_suffix;
use self::history::{accept_autosuggestion, navigate_history};
use super::dimaster_history::{HistoryChoice, open_dimaster_history};
use super::features::{AbbrTable, SearchOverlay};
use super::prompt::resolve_prompt_parts;
use crate::ecosystem::EcosystemModule;
use crate::runner::ShellSession;

/// Изменяемое состояние одной итерации чтения команды в REPL.
pub(super) struct LineReadState {
    pub(super) buffer: LineBuffer,
    pub(super) entries: Vec<HistoryEntry>,
    pub(super) history: Vec<String>,
    pub(super) history_index: usize,
    pub(super) continuation: bool,
    pub(super) rendered_cursor_row: usize,
    pub(super) lookup: CommandLookup,
    pub(super) highlighter: Highlighter,
    pub(super) abbrs: AbbrTable,
    pub(super) search: Option<SearchOverlay>,
    pub(super) prompt_header: String,
    pub(super) prompt_tail: String,
}

impl LineReadState {
    /// Создаёт новое состояние строки, предварительно отрендерив промпт.
    pub(super) fn new(session: &ShellSession, status: u8, duration_ms: u64) -> Self {
        let entries = session.history_entries();
        let history: Vec<String> = entries.iter().map(|entry| entry.cmd.clone()).collect();
        let history_index = history.len();
        let context = session.prompt_context(i32::from(status), false);
        let (prompt_header, prompt_tail) = resolve_prompt_parts(&context, duration_ms, session);
        let highlighter = build_highlighter(session);
        Self {
            buffer: LineBuffer::new(),
            entries,
            history,
            history_index,
            continuation: false,
            rendered_cursor_row: 0,
            lookup: CommandLookup::new(),
            highlighter,
            abbrs: AbbrTable::default(),
            search: None,
            prompt_header,
            prompt_tail,
        }
    }
}

fn build_highlighter(session: &ShellSession) -> Highlighter {
    if !session.ecosystem().has(EcosystemModule::Theme) {
        return Highlighter::default();
    }
    let mut cache = crate::ecosystem::ThemeCache::default();
    match cache.get_or_reload() {
        Some(theme) => Highlighter::new(theme.to_color_theme()),
        None => Highlighter::default(),
    }
}

/// Кэш проверки существования команд для мгновенной подсветки (≤ 1 мкс на повтор).
pub(super) struct CommandLookup {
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

    pub(super) fn is_known(&mut self, name: &str) -> bool {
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
        return is_executable_file(Path::new(name));
    }
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| is_executable_file(&dir.join(name)))
}

fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
}

/// Читает порцию байт из терминала и декодирует её в очередь `KeyEvent`.
pub(super) fn read_events(
    backend: &mut UnixTerminalBackend,
    decoder: &mut KeyDecoder,
) -> Option<Vec<KeyEvent>> {
    let mut bytes = [0; 128];
    let length = backend.read_bytes(&mut bytes).ok()?;
    (length > 0).then(|| decoder.push_bytes(&bytes[..length]))
}

/// Последовательно обрабатывает накопленные события до завершения строки.
pub(super) fn handle_events(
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
        if session.ecosystem().has(EcosystemModule::History)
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
