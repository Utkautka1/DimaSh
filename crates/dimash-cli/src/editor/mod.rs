//! POSIX-редактор интерактивного ввода на основе `dimash-line`.
//!
//! Модуль разбит на подпапки:
//! - `prompt/` — сборка промпта (Lua, `dimaster prompt`, встроенный fallback, `.git/HEAD`).
//! - `render/` — перерисовка строки, подсветка, ghost-подсказки и расчёт soft-wrap.
//! - `input/`  — состояние ввода, кэш команд, автодополнение, история и действия редактора.

mod dimaster_history;
mod features;
mod input;
mod osc;
mod prompt;
mod render;

pub use self::osc::hyperlink_seq;

use std::collections::VecDeque;
use std::io::{self, Write};

use dimash_context::{ConfirmPrompter, GuardFinding};
use dimash_history::HistoryEntry;
use dimash_line::{
    BRACKETED_PASTE_DISABLE, BRACKETED_PASTE_ENABLE, KeyDecoder, KeyEvent, Keymap, KeymapMode,
    RawModeGuard, TerminalBackend, UnixTerminalBackend,
};

use self::dimaster_history::record_dimaster_history;
use self::features::maybe_run_dimaster_startup_fetch;
pub(crate) use self::features::resolve_z_target;
use self::input::{LineReadState, handle_events, read_events};
use self::render::redraw;
use crate::ecosystem::EcosystemModule;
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
    write_raw_bytes(BRACKETED_PASTE_ENABLE.as_bytes());
    let result = input_loop(&mut raw, &mut session);
    write_raw_bytes(BRACKETED_PASTE_DISABLE.as_bytes());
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
                if let Some(exit_code) = submit_line(
                    raw,
                    session,
                    &line,
                    &mut last_status,
                    &mut last_duration_ms,
                    &session_id,
                ) {
                    return exit_code;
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
    let use_osc = caps.has(EcosystemModule::Osc);
    if use_osc {
        osc::emit(&osc::preexec_seq(&command));
    }
    let started = std::time::Instant::now();
    *last_status = session.execute(&command, "<repl>", &mut TerminalPrompter(raw.backend_mut()));
    *last_duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    if caps.has(EcosystemModule::History)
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

/// Пишет сырые байты в `stdout` с немедленным flush.
pub(super) fn write_raw_bytes(bytes: &[u8]) {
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
    emit_prompt_osc(session);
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
            pending.extend(read_events(raw.backend_mut(), decoder)?);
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

fn emit_prompt_osc(session: &ShellSession) {
    if !session.ecosystem().has(EcosystemModule::Osc) {
        return;
    }
    if let Ok(cwd) = std::env::current_dir() {
        osc::emit(&osc::cwd_seq(&cwd));
    }
    osc::emit(osc::prompt_start_seq());
}

struct TerminalPrompter<'a>(&'a mut UnixTerminalBackend);

impl ConfirmPrompter for TerminalPrompter<'_> {
    fn confirm(&mut self, findings: &[GuardFinding], preview: &str) -> bool {
        eprintln!("{}", preview);
        if findings.is_empty() {
            return true;
        }
        write_raw_bytes("Выполнить опасную команду? [y/N] ".as_bytes());
        let mut byte = [0; 1];
        self.0
            .read_bytes(&mut byte)
            .is_ok_and(|length| length > 0 && matches!(byte[0], b'y' | b'Y'))
    }
}
