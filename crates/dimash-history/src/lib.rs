//! Структурированная история команд, поиск, снимки сбоев и экспорт для `dimash`.
//!
//! Крейт реализован поверх нативного JSON/JSONL-кодека [`dimash_data`] без
//! внешних зависимостей:
//! - `#![forbid(unsafe_code)]`: полностью безопасный Rust на чистом `std`;
//! - `0` `unwrap()` / `expect()` / `panic!()` в продакшн-коде;
//! - типизированная модель ошибок [`HistoryError`] (`E0601`–`E0607`);
//! - журнал [`HistoryStore`] в формате JSONL с правами `0600` на Unix,
//!   восстановлением после битых строк/невалидного UTF-8 и атомарной ротацией;
//! - Unicode-безопасный поиск [`search_entries`] по префиксу, подстроке,
//!   статусу, коду возврата, контексту и `cwd`;
//! - снимки сбоев [`IncidentSnapshot`] с [`TailRingBuffer`] (без разрыва
//!   многобайтовых UTF-8 символов) и маскированием секретов в [`EnvDiff`];
//! - экспорт снимков в pretty JSON и Markdown через [`export_snapshot_json`]
//!   и [`export_snapshot_markdown`];
//! - расширяемость через [`HistoryHooks`], [`HistoryFilter`] и
//!   [`SnapshotPolicy`] без циклической зависимости с `dimash-lua`.

#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod error;
pub mod export;
pub mod hooks;
pub mod model;
pub mod search;
pub mod snapshot;
pub mod store;

pub use error::{HistoryError, HistoryErrorCode, HistoryErrorKind, HistoryResult};
pub use export::{
    DEFAULT_MARKDOWN_TEMPLATE, export_snapshot_json, export_snapshot_markdown,
    render_markdown_template,
};
pub use hooks::{HistoryFilter, HistoryHooks, NoopHistoryHooks, SnapshotPolicy};
pub use model::HistoryEntry;
pub use search::{SearchQuery, StatusFilter, matches_query, search_entries};
pub use snapshot::{
    DEFAULT_MAX_SNAPSHOT_BYTES, DEFAULT_MAX_SNAPSHOT_COUNT, DEFAULT_MAX_TAIL_BYTES,
    DEFAULT_SECRET_PATTERNS, EnvChange, EnvDiff, IncidentSnapshot, MASKED_VALUE, SnapshotConfig,
    SnapshotLoadReport, SnapshotStore, TailRingBuffer, compute_env_diff, is_secret_key,
    mask_secret_value,
};
pub use store::{DEFAULT_MAX_ENTRIES, HistoryStore, LoadReport, StoreConfig};
