//! Контексты проекта/SSH, доверие к локальным конфигам (SHA-256) и AST-guard для `dimash`.
//!
//! Крейт обеспечивает безопасность и предсказуемость окружения без внешних зависимостей:
//! - `#![forbid(unsafe_code)]`: полностью безопасный Rust поверх `std` и `dimash-syntax`;
//! - `0` `unwrap()` / `expect()` / `panic!()` в продакшн-коде;
//! - автообнаружение корня проекта (с защитой от symlink-циклов и лимитом `max_depth`),
//!   SSH-сессий и prod-окружения по env-маркерам (`DIMASH_ENV`, `KUBECONFIG`);
//! - нативная реализация SHA-256 (FIPS 180-4) и fail-safe [`TrustStore`] с атомарной
//!   записью и правами `0600` на Unix;
//! - многоуровневое слияние профилей `global -> user Lua -> trusted project -> session override`
//!   через [`ContextManager`];
//! - полный статический рекурсивный обход AST в [`GuardEngine`] с режимами `off`/`warn`/`block`
//!   и контрактом подтверждения [`ConfirmPrompter`];
//! - точки расширения [`ContextHooks`], [`ContextDetector`] и [`GuardRule`] без цикла с `dimash-lua`.

#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod detect;
pub mod error;
pub mod guard;
pub mod hooks;
pub mod profile;
pub mod trust;

pub use detect::{
    DEFAULT_MAX_WALK_DEPTH, DEFAULT_PROJECT_MARKERS, DetectedContext, EnvDetection, SSH_ENV_VARS,
    WalkResult, collect_process_env, detect_context, detect_env, find_project_markers,
    is_ssh_session,
};
pub use error::{ContextError, ContextErrorCode, ContextErrorKind, ContextResult};
pub use guard::{
    AlwaysAllowPrompter, AlwaysDenyPrompter, CRITICAL_PATHS, ConfirmPrompter, GuardDecision,
    GuardEngine, GuardFinding, GuardMode, GuardReport, GuardSeverity, MAX_GUARD_DEPTH,
    PROD_DESTRUCTIVE_COMMANDS, format_preview_targets,
};
pub use hooks::{ContextDetector, ContextHooks, GuardRule, NoopContextHooks};
pub use profile::{
    ContextManager, ContextProfile, ProfileSource, format_context_summary, merge_profiles,
};
pub use trust::{
    SHA256_DIGEST_LEN, TrustDecision, TrustEntry, TrustStore, encode_hex, is_valid_sha256_hex,
    sha256_bytes, sha256_hex,
};
