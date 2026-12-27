//! Отрисовка кадра активной строки ввода с подсветкой, ghost-подсказками и soft-wrap.

mod width;

use self::width::{visible_ansi_width, visual_pos};
use super::features::underline_existing_paths;
use super::input::{LineReadState, autosuggest_suffix};
use super::write_raw_bytes;
use crate::runner::ShellSession;

/// Перерисовывает текущую строку ввода (или оверлей поиска `Ctrl-R`).
pub(super) fn redraw(state: &mut LineReadState, status: u8, session: &ShellSession, cols: usize) {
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

#[cfg(test)]
mod tests {
    use dimash_line::LineBuffer;

    use super::*;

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
}
