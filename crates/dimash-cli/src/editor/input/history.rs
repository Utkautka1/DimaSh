//! Навигация по истории и fish-style ghost-подсказки для редактора.

use dimash_line::{EditorAction, LineBuffer};

use super::super::features::next_suggestion_word;

/// Принимает fish-style подсказку: целиком по `Right`/`End`/`Ctrl-E` или по слову по `Alt-→`/`Alt-F`.
pub(super) fn accept_autosuggestion(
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

/// Возвращает суффикс подходящей однострочной записи истории для ghost-подсказки.
pub(in crate::editor) fn autosuggest_suffix<'a>(
    prefix: &str,
    history: &'a [String],
) -> Option<&'a str> {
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

/// Передвигает курсор по списку истории вверх/вниз и обновляет текст буфера.
pub(super) fn navigate_history(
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
