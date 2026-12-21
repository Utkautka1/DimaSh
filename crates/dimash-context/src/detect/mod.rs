//! Автоматическое обнаружение рабочего контекста (проект, env, SSH/prod).
//!
//! Анализирует дерево каталогов вверх от текущей директории и переменные
//! окружения (`DIMASH_ENV`, `KUBECONFIG`, `SSH_CONNECTION`, `SSH_CLIENT`,
//! `SSH_TTY`), чтобы безопасно активировать профили и правила защиты.

mod walker;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use walker::{
    DEFAULT_MAX_WALK_DEPTH, DEFAULT_PROJECT_MARKERS, WalkResult, find_project_markers,
};

/// Имена переменных окружения, указывающих на удалённую SSH-сессию.
pub const SSH_ENV_VARS: &[&str] = &["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"];

/// Результат анализа переменных окружения сессии.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvDetection {
    /// Значение `DIMASH_ENV`, если оно задано и не пусто.
    pub dimash_env: Option<String>,
    /// Значение `KUBECONFIG`, если оно задано и не пусто.
    pub kubeconfig: Option<String>,
    /// Обнаружена ли удалённая SSH-сессия.
    pub is_ssh: bool,
    /// Обнаружены ли признаки prod-окружения по env-маркерам.
    pub is_prod: bool,
    /// Выявленные теги окружения (например, `env:prod`, `ssh`, `k8s`).
    pub tags: Vec<String>,
}

/// Полный снимок автоматически обнаруженного контекста.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DetectedContext {
    /// Найденный корень проекта (если обнаружены маркеры).
    pub project_root: Option<PathBuf>,
    /// Найденные файлы-маркеры в корне проекта.
    pub markers: Vec<String>,
    /// Результат проверки переменных окружения.
    pub env: EnvDetection,
    /// Было ли обнаружено зацикливание симлинков при подъёме.
    pub cycle_detected: bool,
    /// Был ли достигнут предел глубины подъёма `max_depth`.
    pub depth_limited: bool,
}

impl DetectedContext {
    /// Возвращает `true`, если контекст помечен как production.
    pub fn is_prod(&self) -> bool {
        self.env.is_prod
    }

    /// Возвращает `true`, если активна SSH-сессия.
    pub fn is_ssh(&self) -> bool {
        self.env.is_ssh
    }
}

/// Определяет, указывает ли карта переменных окружения на SSH-сессию.
pub fn is_ssh_session(env: &BTreeMap<String, String>) -> bool {
    SSH_ENV_VARS
        .iter()
        .any(|key| env.get(*key).is_some_and(|val| !val.trim().is_empty()))
}

/// Анализирует переменные окружения на предмет SSH, Kubernetes и prod-маркеров.
pub fn detect_env(env: &BTreeMap<String, String>) -> EnvDetection {
    let dimash_env = non_empty(env, "DIMASH_ENV");
    let kubeconfig = non_empty(env, "KUBECONFIG");
    let is_ssh = is_ssh_session(env);
    let is_prod = check_is_prod(dimash_env.as_deref(), kubeconfig.as_deref());
    let tags = build_env_tags(dimash_env.as_deref(), kubeconfig.is_some(), is_ssh, is_prod);
    EnvDetection {
        dimash_env,
        kubeconfig,
        is_ssh,
        is_prod,
        tags,
    }
}

/// Формирует список тегов окружения по выявленным признакам.
fn build_env_tags(
    dimash_env: Option<&str>,
    has_kube: bool,
    is_ssh: bool,
    is_prod: bool,
) -> Vec<String> {
    let mut tags = Vec::new();
    if let Some(e) = dimash_env {
        tags.push(format!("env:{}", e.to_ascii_lowercase()));
    }
    if has_kube {
        tags.push("k8s".to_string());
    }
    if is_ssh {
        tags.push("ssh".to_string());
    }
    if is_prod {
        tags.push("prod".to_string());
    }
    tags
}

/// Выполняет полное обнаружение контекста по `cwd`, переменным `env` и лимиту `max_depth`.
pub fn detect_context(
    cwd: &Path,
    env: &BTreeMap<String, String>,
    markers: &[&str],
    max_depth: usize,
) -> DetectedContext {
    let walk = find_project_markers(cwd, markers, max_depth);
    let env_info = detect_env(env);
    DetectedContext {
        project_root: walk.root,
        markers: walk.markers,
        env: env_info,
        cycle_detected: walk.cycle_detected,
        depth_limited: walk.depth_limited,
    }
}

/// Собирает переменные окружения текущего процесса в отсортированную карту.
pub fn collect_process_env() -> BTreeMap<String, String> {
    std::env::vars().collect()
}

/// Возвращает непустое обрезанное значение переменной окружения.
fn non_empty(env: &BTreeMap<String, String>, key: &str) -> Option<String> {
    env.get(key)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Проверяет, указывают ли `DIMASH_ENV` или `KUBECONFIG` на production-окружение.
fn check_is_prod(dimash_env: Option<&str>, kubeconfig: Option<&str>) -> bool {
    let env_prod = dimash_env.is_some_and(|val| {
        let low = val.to_ascii_lowercase();
        low == "prod" || low == "production"
    });
    let kube_prod = kubeconfig.is_some_and(|val| {
        let low = val.to_ascii_lowercase();
        low.contains("prod")
    });
    env_prod || kube_prod
}
