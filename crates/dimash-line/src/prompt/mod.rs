//! Формирование промпта с жёстким таймаутом на внешний провайдер.
//!
//! [`PromptEngine`] вызывает [`PromptProvider`] в отдельном потоке с
//! ограничением времени (`mpsc::recv_timeout`). При таймауте или ошибке
//! провайдера возвращается безопасный [`default_prompt`], чтобы интерактивная
//! сессия не зависала.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use crate::error::{LineError, LineResult};
use crate::hooks::PromptProvider;

/// Таймаут внешнего провайдера промпта по умолчанию.
pub const DEFAULT_PROMPT_TIMEOUT: Duration = Duration::from_millis(80);

/// Контекст, передаваемый провайдеру промпта.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptContext {
    /// Текущий рабочий каталог.
    pub cwd: PathBuf,
    /// Имя активного контекста/профиля (`default`, `prod-k8s`, ...).
    pub context_name: String,
    /// Признак production-окружения.
    pub is_prod: bool,
    /// Код возврата последней команды.
    pub last_exit_code: i32,
    /// Признак строки продолжения многострочного ввода.
    pub multiline: bool,
}

/// Результат генерации промпта с информацией об откате к fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptResult {
    /// Отрендеренная строка промпта.
    pub text: String,
    /// `true`, если использован [`default_prompt`] вместо внешнего провайдера.
    pub used_fallback: bool,
    /// Описание таймаута или ошибки провайдера (если произошёл откат).
    pub warning: Option<LineError>,
}

/// Формирует стандартный безопасный промпт `dimash`.
pub fn default_prompt(ctx: &PromptContext) -> String {
    if ctx.multiline {
        return "...> ".to_string();
    }
    let dir = ctx.cwd.file_name().map_or_else(
        || ctx.cwd.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let prod_tag = if ctx.is_prod { "!" } else { "" };
    let status = if ctx.last_exit_code == 0 {
        ""
    } else {
        " [err]"
    };
    format!("[{}{}] {dir}{status}> ", ctx.context_name, prod_tag)
}

/// Движок вычисления промпта с жёстким таймаутом внешнего провайдера.
#[derive(Debug, Clone, Copy)]
pub struct PromptEngine {
    timeout: Duration,
}

impl Default for PromptEngine {
    fn default() -> Self {
        Self::new(DEFAULT_PROMPT_TIMEOUT)
    }
}

impl PromptEngine {
    /// Создаёт движок промпта с заданным лимитом времени.
    pub const fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// Возвращает активный таймаут провайдера.
    pub const fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Вызывает `provider` с таймаутом, откатываясь к [`default_prompt`] при сбое.
    pub fn render(
        &self,
        ctx: &PromptContext,
        provider: Option<Arc<dyn PromptProvider>>,
    ) -> PromptResult {
        let Some(ext) = provider else {
            return PromptResult {
                text: default_prompt(ctx),
                used_fallback: false,
                warning: None,
            };
        };
        let render = if ctx.multiline {
            run_multiline_with_timeout(ext, ctx.clone(), self.timeout)
        } else {
            run_prompt_with_timeout(ext, ctx.clone(), self.timeout)
        };
        match render {
            Ok(text) => PromptResult {
                text,
                used_fallback: false,
                warning: None,
            },
            Err(err) => PromptResult {
                text: default_prompt(ctx),
                used_fallback: true,
                warning: Some(err),
            },
        }
    }

    /// Вызывает правый prompt с тем же лимитом и возвращает `None` при штатном отсутствии.
    pub fn render_right(
        &self,
        ctx: &PromptContext,
        provider: Option<Arc<dyn PromptProvider>>,
    ) -> LineResult<Option<String>> {
        let Some(provider) = provider else {
            return Ok(None);
        };
        run_right_prompt_with_timeout(provider, ctx.clone(), self.timeout)
    }
}

fn run_multiline_with_timeout(
    provider: Arc<dyn PromptProvider>,
    ctx: PromptContext,
    timeout: Duration,
) -> LineResult<String> {
    run_prompt_with_timeout_kind(provider, ctx, timeout, true)
}

fn run_right_prompt_with_timeout(
    provider: Arc<dyn PromptProvider>,
    ctx: PromptContext,
    timeout: Duration,
) -> LineResult<Option<String>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(provider.render_right_prompt(&ctx));
    });
    rx.recv_timeout(timeout)
        .unwrap_or_else(|_| Err(LineError::timeout("правый prompt превысил таймаут")))
}

fn run_prompt_with_timeout(
    provider: Arc<dyn PromptProvider>,
    ctx: PromptContext,
    timeout: Duration,
) -> LineResult<String> {
    run_prompt_with_timeout_kind(provider, ctx, timeout, false)
}

fn run_prompt_with_timeout_kind(
    provider: Arc<dyn PromptProvider>,
    ctx: PromptContext,
    timeout: Duration,
    multiline: bool,
) -> LineResult<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = if multiline {
            provider.render_multiline_prompt(&ctx)
        } else {
            provider.render_prompt(&ctx)
        };
        let _ = tx.send(result);
    });
    match rx.recv_timeout(timeout) {
        Ok(res) => res,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            Err(LineError::timeout("провайдер промпта превысил таймаут"))
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(LineError::provider(
            "поток провайдера промпта завершился без ответа",
        )),
    }
}
