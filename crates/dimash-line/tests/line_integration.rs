//! Интеграционные тесты крейта `dimash-line`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use dimash_context::GuardEngine;
use dimash_history::{HistoryEntry, StatusFilter};
use dimash_line::{
    ColorTheme, CompletionEngine, CompletionItem, CompletionProvider, CompletionRequest,
    CompletionRule, DiffRenderer, EditorAction, Highlighter, HistoryNavigator, IncrementalSearch,
    Key, KeyDecoder, KeyEvent, Keymap, KeymapMode, LineBuffer, LineErrorCode, LineResult,
    NoopLineHooks, PromptContext, PromptEngine, PromptProvider, RawModeGuard, Style,
    TerminalBackend, Termios, ViMode, Winsize,
};

struct MockTerminal {
    current: Termios,
    writes: usize,
}

impl TerminalBackend for MockTerminal {
    fn is_tty(&self) -> bool {
        true
    }

    fn get_termios(&self) -> LineResult<Termios> {
        Ok(self.current)
    }

    fn set_termios(&mut self, termios: &Termios) -> LineResult<()> {
        self.current = *termios;
        self.writes += 1;
        Ok(())
    }

    fn window_size(&self) -> LineResult<Winsize> {
        Ok(Winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        })
    }

    fn read_bytes(&mut self, _buf: &mut [u8]) -> LineResult<usize> {
        Ok(0)
    }
}

struct SlowPromptProvider;

impl PromptProvider for SlowPromptProvider {
    fn render_prompt(&self, _ctx: &PromptContext) -> LineResult<String> {
        thread::sleep(Duration::from_millis(250));
        Ok("never> ".to_string())
    }
}

struct SlowCompletionProvider;

impl CompletionProvider for SlowCompletionProvider {
    fn complete(&self, _req: &CompletionRequest) -> LineResult<Vec<CompletionItem>> {
        thread::sleep(Duration::from_millis(250));
        Ok(vec![CompletionItem::new("never", "late")])
    }
}

fn sample_history() -> Vec<HistoryEntry> {
    vec![
        HistoryEntry {
            id: 1,
            ts: 1,
            cmd: "git status".to_string(),
            cwd: "/repo".to_string(),
            exit_code: 0,
            duration_ms: 10,
            context: "dev".to_string(),
            host: "box".to_string(),
        },
        HistoryEntry {
            id: 2,
            ts: 2,
            cmd: "git push origin main".to_string(),
            cwd: "/repo".to_string(),
            exit_code: 1,
            duration_ms: 20,
            context: "prod".to_string(),
            host: "box".to_string(),
        },
        HistoryEntry {
            id: 3,
            ts: 3,
            cmd: "cargo test".to_string(),
            cwd: "/repo".to_string(),
            exit_code: 0,
            duration_ms: 50,
            context: "dev".to_string(),
            host: "box".to_string(),
        },
    ]
}

#[test]
fn raw_mode_guard_restores_termios_and_paste_does_not_submit() {
    let initial = Termios {
        c_lflag: 0x000b,
        ..Termios::default()
    };
    let mut term = MockTerminal {
        current: initial,
        writes: 0,
    };
    {
        let _guard = RawModeGuard::enter(&mut term).unwrap();
    }
    assert_eq!(term.current, initial);
    assert_eq!(term.writes, 2);

    let mut dec = KeyDecoder::new();
    let events = dec.push_bytes(b"\x1b[200~echo 1\necho 2\x1b[201~");
    let mut km = Keymap::new(KeymapMode::Emacs);
    let hook = NoopLineHooks;
    let action = km.resolve(&events[0], &hook);
    assert!(matches!(action, EditorAction::InsertPaste(_)));
    if let EditorAction::InsertPaste(text) = action {
        let mut buf = LineBuffer::new();
        buf.insert_paste(&text);
        assert_eq!(buf.as_str(), "echo 1\necho 2");
    }
}

#[test]
fn buffer_utf8_multiline_renderer_keymap_and_highlighter() {
    let mut buf = LineBuffer::from_text("if true {");
    assert!(buf.is_incomplete());
    buf.set_text("привет 🚀 мир");
    assert!(buf.move_word_left());
    assert!(buf.delete_word_left());
    assert_eq!(buf.as_str(), "привет мир");

    let mut renderer = DiffRenderer::new();
    let _ = renderer.render_diff("dimash> echo hi", 15);
    assert_eq!(renderer.render_diff("dimash> echo hi!", 16), "!");

    let mut km = Keymap::new(KeymapMode::Vi);
    let hook = NoopLineHooks;
    assert_eq!(
        km.resolve(&KeyEvent::new(Key::Esc), &hook),
        EditorAction::EnterViNormal
    );
    assert_eq!(km.vi_mode(), ViMode::Normal);

    let hl = Highlighter::new(ColorTheme::default());
    let guard = GuardEngine::default();
    let spans = hl.highlight("rm -rf /", Some(&guard), false, |_| true);
    assert!(spans.iter().any(|s| s.style == Style::GuardRisk));
}

#[test]
fn completion_and_prompt_fall_back_on_timeout() {
    let dir = std::env::temp_dir().join(format!("dimash_line_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("notes.txt"), "hi").unwrap();

    let engine = CompletionEngine::new(
        vec!["help".to_string()],
        vec![CompletionRule::new(
            "git",
            vec![CompletionItem::new("status", "статус")],
        )],
        Duration::from_millis(30),
    );
    let req_rule = CompletionRequest::from_line("git st", 6, dir.clone());
    let res_rule = engine.complete(&req_rule, None);
    assert!(res_rule.items.iter().any(|i| i.value == "status"));

    let req_path = CompletionRequest::from_line("cat no", 6, dir.clone());
    let res_path = engine.complete(&req_path, None);
    assert!(res_path.items.iter().any(|i| i.value == "notes.txt"));

    let start = Instant::now();
    let res_timeout = engine.complete(&req_rule, Some(Arc::new(SlowCompletionProvider)));
    assert!(res_timeout.used_fallback);
    assert_eq!(
        res_timeout.warning.unwrap().code,
        LineErrorCode::ProviderTimeout
    );
    assert!(start.elapsed() < Duration::from_millis(180));

    let prompt_engine = PromptEngine::new(Duration::from_millis(30));
    let ctx = PromptContext {
        cwd: PathBuf::from("/tmp/demo"),
        context_name: "prod".to_string(),
        is_prod: true,
        last_exit_code: 1,
        multiline: false,
    };
    let p_start = Instant::now();
    let p_res = prompt_engine.render(&ctx, Some(Arc::new(SlowPromptProvider)));
    assert!(p_res.used_fallback);
    assert_eq!(p_res.warning.unwrap().code, LineErrorCode::ProviderTimeout);
    assert!(p_res.text.contains("prod!"));
    assert!(p_start.elapsed() < Duration::from_millis(180));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn history_navigator_and_ctrl_r_search_filter_entries() {
    let entries = sample_history();
    let mut nav = HistoryNavigator::new();
    assert_eq!(nav.prev(&entries, "git"), Some("git push origin main"));
    assert_eq!(nav.prev(&entries, "git"), Some("git status"));
    assert_eq!(nav.next(&entries), Some("git push origin main"));

    let mut search = IncrementalSearch::new()
        .with_context(Some("prod".to_string()))
        .with_status(Some(StatusFilter::Failure));
    search.set_query("git");
    assert_eq!(search.current_match(&entries).unwrap().id, 2);
}
