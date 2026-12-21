//! POSIX-редактор интерактивного ввода на основе `dimash-line`.

use std::io::{self, Write};

use dimash_context::{ConfirmPrompter, GuardFinding};
use dimash_line::{
    BRACKETED_PASTE_DISABLE, BRACKETED_PASTE_ENABLE, CompletionEngine, CompletionRequest,
    EditorAction, Key, KeyDecoder, KeyEvent, Keymap, KeymapMode, LineBuffer, LineHooks,
    NoopLineHooks, PromptEngine, RawModeGuard, TerminalBackend, UnixTerminalBackend,
    default_prompt,
};
use dimash_syntax::{ParseStatus, parse_source};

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
    let mut session = ShellSession::new(no_config);
    session.set_record_history(true);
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
    let mut last_status = 0u8;
    loop {
        match read_line(
            raw.backend_mut(),
            &mut decoder,
            &mut keymap,
            last_status,
            session,
        ) {
            None => return finish_eof(),
            Some(None) => write_raw_bytes(b"^C\r\n"),
            Some(Some(line)) => match submit_line(raw, session, &line, &mut last_status) {
                Some(exit_code) => return exit_code,
                None => continue,
            },
        }
    }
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
) -> Option<u8> {
    write_raw_bytes(b"\r\n");
    if line.trim().is_empty() {
        return None;
    }
    *last_status = execute_in_cooked_mode(raw, session, line);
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

/// Временно возвращает терминал в cooked mode на время команды,
/// чтобы работали `OPOST` (`\n` -> `\r\n`) и сигналы `Ctrl-C`/`Ctrl-Z`.
fn execute_in_cooked_mode(
    raw: &mut RawModeGuard<'_, UnixTerminalBackend>,
    session: &mut ShellSession,
    line: &str,
) -> u8 {
    write_raw_bytes(BRACKETED_PASTE_DISABLE.as_bytes());
    let _ = raw.restore();
    session.execute(line, "<repl>", &mut TerminalPrompter(raw.backend_mut()))
}

fn write_raw_bytes(bytes: &[u8]) {
    let _ = io::stdout().write_all(bytes);
    let _ = io::stdout().flush();
}

fn read_line(
    backend: &mut UnixTerminalBackend,
    decoder: &mut KeyDecoder,
    keymap: &mut Keymap,
    status: u8,
    session: &ShellSession,
) -> Option<Option<String>> {
    let mut state = LineReadState::new(session);
    loop {
        redraw(&state.buffer, state.continuation, status, session);
        if let Some(line) = read_and_dispatch(backend, decoder, keymap, &mut state, session)? {
            return Some(line);
        }
    }
}

struct LineReadState {
    buffer: LineBuffer,
    history: Vec<String>,
    history_index: usize,
    continuation: bool,
}

impl LineReadState {
    fn new(session: &ShellSession) -> Self {
        let history = history_for_session(session);
        let history_index = history.len();
        Self {
            buffer: LineBuffer::new(),
            history,
            history_index,
            continuation: false,
        }
    }
}

fn history_for_session(session: &ShellSession) -> Vec<String> {
    session
        .history_entries()
        .into_iter()
        .map(|entry| entry.cmd)
        .collect()
}

fn read_and_dispatch(
    backend: &mut UnixTerminalBackend,
    decoder: &mut KeyDecoder,
    keymap: &mut Keymap,
    state: &mut LineReadState,
    session: &ShellSession,
) -> Option<Option<Option<String>>> {
    let events = read_events(backend, decoder)?;
    Some(handle_events(events, keymap, state, session))
}

fn handle_events(
    events: Vec<KeyEvent>,
    keymap: &mut Keymap,
    state: &mut LineReadState,
    session: &ShellSession,
) -> Option<Option<String>> {
    for event in events {
        if let Some(line) = handle_event(event, keymap, state, session) {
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
    event: KeyEvent,
    keymap: &mut Keymap,
    state: &mut LineReadState,
    session: &ShellSession,
) -> Option<Option<String>> {
    let action = resolve_action(&event, keymap, session);
    if intercept_editor_action(&action, state, session) {
        return None;
    }
    if matches!(event.key, Key::Enter) && is_incomplete(&state.buffer) {
        state.buffer.insert_char('\n');
        state.continuation = true;
        return None;
    }
    finish_action(action, &mut state.buffer)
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
    navigate_history(
        action.clone(),
        &state.history,
        &mut state.history_index,
        &mut state.buffer,
    )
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

fn redraw(buffer: &LineBuffer, continuation: bool, status: u8, session: &ShellSession) {
    let context = session.prompt_context(i32::from(status), continuation);
    let provider = session.prompt_provider();
    let prompt = PromptEngine::default().render(&context, provider).text;
    let prompt = if prompt.is_empty() {
        default_prompt(&context)
    } else {
        prompt
    };
    let frame = format_redraw_frame(&prompt, buffer);
    write_raw_bytes(frame.as_bytes());
}

/// Формирует ANSI-кадр строки и возвращает терминальный курсор на позицию буфера.
fn format_redraw_frame(prompt: &str, buffer: &LineBuffer) -> String {
    let text = buffer.as_str();
    let rendered = text.replace('\n', "\r\n");
    let mut frame = format!("\r\x1b[2K{prompt}{rendered}");
    let back = cursor_backward_chars(text, buffer.cursor());
    if back > 0 {
        frame.push_str(&format!("\x1b[{back}D"));
    }
    frame
}

fn cursor_backward_chars(text: &str, cursor_byte: usize) -> usize {
    let clamped = cursor_byte.min(text.len());
    let tail = &text[clamped..];
    if tail.contains('\n') {
        return 0;
    }
    tail.chars().count()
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
        let frame = format_redraw_frame("[default] ~> ", &buffer);
        assert_eq!(frame, "\r\x1b[2K[default] ~> echo hello\x1b[2D");
    }

    #[test]
    fn redraw_frame_handles_cyrillic_and_end_cursor() {
        let mut buffer = LineBuffer::from_text("привет");
        let end_frame = format_redraw_frame("[default] ~> ", &buffer);
        assert_eq!(end_frame, "\r\x1b[2K[default] ~> привет");

        buffer.move_home();
        let home_frame = format_redraw_frame("[default] ~> ", &buffer);
        assert_eq!(home_frame, "\r\x1b[2K[default] ~> привет\x1b[6D");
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
