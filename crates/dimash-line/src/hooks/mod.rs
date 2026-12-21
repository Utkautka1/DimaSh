//! Точки расширения `dimash-line` для будущей интеграции с `dimash-lua`.
//!
//! Трейты в этом модуле намеренно не зависят от `dimash-lua`, чтобы избежать
//! циклической зависимости крейтов. По умолчанию используется [`NoopLineHooks`].

use crate::completion::{CompletionItem, CompletionRequest};
use crate::error::LineResult;
use crate::highlight::ColorTheme;
use crate::keymap::{EditorAction, KeymapMode, ViMode};
use crate::prompt::PromptContext;
use crate::terminal::key::KeyEvent;

/// Провайдер пользовательского промпта (например, Lua-функция).
pub trait PromptProvider: Send + Sync {
    /// Формирует левую строку промпта для текущего контекста оболочки.
    fn render_prompt(&self, ctx: &PromptContext) -> LineResult<String>;

    /// Формирует правый промпт; `None` оставляет область пустой.
    fn render_right_prompt(&self, _ctx: &PromptContext) -> LineResult<Option<String>> {
        Ok(None)
    }

    /// Формирует многострочный prompt; по умолчанию использует левый prompt.
    fn render_multiline_prompt(&self, ctx: &PromptContext) -> LineResult<String> {
        self.render_prompt(ctx)
    }
}

/// Провайдер пользовательских кандидатов автодополнения.
pub trait CompletionProvider: Send + Sync {
    /// Возвращает дополнительные кандидаты автодополнения для запроса.
    fn complete(&self, req: &CompletionRequest) -> LineResult<Vec<CompletionItem>>;
}

/// Провайдер цветовой темы подсветки.
pub trait HighlightTheme: Send + Sync {
    /// Возвращает активную палитру подсветки синтаксиса.
    fn theme(&self) -> ColorTheme;
}

/// Хук переопределения клавиш для `emacs` / `vi` режимов.
pub trait KeymapHook: Send + Sync {
    /// Возвращает кастомное действие или `None` для стандартного поведения.
    fn map_key(&self, event: &KeyEvent, mode: KeymapMode, vi_mode: ViMode) -> Option<EditorAction>;
}

/// Сводный контракт расширений редактора строки `dimash-line`.
pub trait LineHooks: Send + Sync {
    /// Возвращает провайдер промпта, если задан.
    fn prompt_provider(&self) -> Option<&dyn PromptProvider> {
        None
    }

    /// Возвращает провайдер автодополнения, если задан.
    fn completion_provider(&self) -> Option<&dyn CompletionProvider> {
        None
    }

    /// Возвращает провайдер темы подсветки, если задан.
    fn highlight_theme(&self) -> Option<&dyn HighlightTheme> {
        None
    }

    /// Возвращает хук карты клавиш.
    fn keymap_hook(&self) -> &dyn KeymapHook;
}

/// Реализация [`LineHooks`] и отдельных трейтов по умолчанию (ничего не переопределяет).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopLineHooks;

impl KeymapHook for NoopLineHooks {
    fn map_key(
        &self,
        _event: &KeyEvent,
        _mode: KeymapMode,
        _vi_mode: ViMode,
    ) -> Option<EditorAction> {
        None
    }
}

impl LineHooks for NoopLineHooks {
    fn keymap_hook(&self) -> &dyn KeymapHook {
        self
    }
}
