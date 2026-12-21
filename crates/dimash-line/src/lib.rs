//! Интерактивный редактор строки терминала для командного интерпретатора `dimash`.
//!
//! Крейт реализован без внешних зависимостей поверх `dimash-syntax`,
//! `dimash-context` и `dimash-history`:
//! - минимальный изолированный слой `extern "C"` только в [`terminal::sys`]
//!   для `termios`, `ioctl(TIOCGWINSZ)`, `isatty` и `read` с повтором `EINTR`;
//! - RAII-охранник [`RawModeGuard`], гарантирующий восстановление терминала
//!   при выходе, ошибке или отмене;
//! - потоковый разбор клавиш [`KeyDecoder`] (стрелки, `Home`/`End`/`Delete`,
//!   `Ctrl`/`Alt`, UTF-8 и безопасный bracketed paste);
//! - дифференциальный рендерер [`DiffRenderer`];
//! - UTF-8-безопасный буфер [`LineBuffer`] с проверкой многострочного ввода
//!   через `dimash_syntax::parse_source`;
//! - раскладки [`KeymapMode::Emacs`] и [`KeymapMode::Vi`] с хуком [`KeymapHook`];
//! - подсветка синтаксиса и рисков `AST-guard` через [`Highlighter`];
//! - автодополнение [`CompletionEngine`] и промпт [`PromptEngine`] с жёстким
//!   таймаутом и безопасным fallback;
//! - навигация по истории [`HistoryNavigator`] и поиск `Ctrl-R`
//!   [`IncrementalSearch`];
//! - точки расширения [`LineHooks`] без циклической зависимости с `dimash-lua`.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod buffer;
pub mod completion;
pub mod error;
pub mod highlight;
pub mod hooks;
pub mod keymap;
pub mod prompt;
pub mod search_ui;
pub mod terminal;

pub use buffer::LineBuffer;
pub use completion::{
    CompletionEngine, CompletionItem, CompletionMenu, CompletionRequest, CompletionResult,
    CompletionRule, DEFAULT_COMPLETION_TIMEOUT, complete_executables, complete_paths,
    complete_rules,
};
pub use error::{LineError, LineErrorCode, LineResult};
pub use highlight::{ColorTheme, HighlightSpan, Highlighter, Style};
pub use hooks::{
    CompletionProvider, HighlightTheme, KeymapHook, LineHooks, NoopLineHooks, PromptProvider,
};
pub use keymap::{EditorAction, Keymap, KeymapMode, ViMode};
pub use prompt::{
    DEFAULT_PROMPT_TIMEOUT, PromptContext, PromptEngine, PromptResult, default_prompt,
};
pub use search_ui::{HistoryNavigator, IncrementalSearch};
pub use terminal::{
    BRACKETED_PASTE_DISABLE, BRACKETED_PASTE_ENABLE, DiffRenderer, Key, KeyDecoder, KeyEvent,
    PASTE_END, PASTE_START, RawModeGuard, TerminalBackend, Termios, UnixTerminalBackend, WinSize,
    Winsize, retry_on_eintr,
};
