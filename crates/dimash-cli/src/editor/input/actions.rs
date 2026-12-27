//! Применение действий редактора, автодополнения и проверки завершённости ввода.

use dimash_line::{
    CompletionEngine, CompletionRequest, EditorAction, KeyEvent, Keymap, LineBuffer, LineHooks,
    NoopLineHooks,
};
use dimash_syntax::{ParseStatus, parse_source};

use crate::runner::ShellSession;

enum EditResult {
    Continue,
    Submit,
    Interrupt,
    Eof,
}

/// Проверяет, требует ли текущий буфер продолжения на следующей строке.
pub(super) fn is_incomplete(buffer: &LineBuffer) -> bool {
    parse_source(buffer.as_str()).status == ParseStatus::Incomplete
}

/// Завершает обработку действия и возвращает итоговую строку при `Submit`/`Interrupt`/`Eof`.
pub(super) fn finish_action(
    action: EditorAction,
    buffer: &mut LineBuffer,
) -> Option<Option<String>> {
    match apply_action(action, buffer) {
        EditResult::Submit => return Some(Some(buffer.as_str().to_owned())),
        EditResult::Interrupt => return Some(None),
        EditResult::Eof if buffer.as_str().is_empty() => return Some(None),
        _ => {}
    }
    None
}

/// Преобразует событие клавиши в `EditorAction` с учётом Lua-хуков.
pub(super) fn resolve_action(
    event: &KeyEvent,
    keymap: &mut Keymap,
    session: &ShellSession,
) -> EditorAction {
    if let Some(hooks) = session.line_hooks() {
        return keymap.resolve(event, hooks.keymap_hook());
    }
    keymap.resolve(event, NoopLineHooks.keymap_hook())
}

/// Применяет первое предложенное автодополнение к текущему слову.
pub(super) fn apply_completion(buffer: &mut LineBuffer, session: &ShellSession) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_actions_support_word_movement() {
        let mut buffer = LineBuffer::from_text("echo one two");
        apply_cursor_action(EditorAction::MoveWordLeft, &mut buffer);
        assert_eq!(buffer.cursor(), 9);
        apply_cursor_action(EditorAction::MoveWordRight, &mut buffer);
        assert_eq!(buffer.cursor(), 12);
    }
}
