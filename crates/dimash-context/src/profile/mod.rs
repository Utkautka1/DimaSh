//! Профили контекста, приоритет наложения слоёв и [`ContextManager`].
//!
//! Поддерживает строгий порядок слияния профилей:
//! `global -> user Lua -> trusted project -> session override`.
//! Более высокий приоритет переопределяет поля `name`, `root`, `is_prod`,
//! `guard_mode`, а теги `env_tags` объединяются без дубликатов.

mod format;

use std::path::PathBuf;

use crate::detect::DetectedContext;
use crate::guard::mode::GuardMode;

pub use format::format_context_summary;

/// Источник слоя профиля контекста (от самого низкого к самому высокому приоритету).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProfileSource {
    /// Базовый глобальный профиль по умолчанию.
    Global,
    /// Пользовательская конфигурация из доверенного Lua-профиля.
    UserLua,
    /// Проектный профиль, прошедший проверку доверия `TrustStore` (SHA-256).
    TrustedProject,
    /// Временное переопределение в рамках текущей интерактивной сессии.
    SessionOverride,
}

impl ProfileSource {
    /// Возвращает строковое обозначение источника слоя для CLI и логов.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::UserLua => "user_lua",
            Self::TrustedProject => "trusted_project",
            Self::SessionOverride => "session_override",
        }
    }
}

/// Полное описание профиля рабочего контекста сессии.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextProfile {
    /// Стабильный идентификатор профиля (например, `"default"`, `"prod-k8s"`).
    pub id: String,
    /// Человекочитаемое имя профиля для промпта и команды `context`.
    pub name: String,
    /// Корневая директория проекта, если профиль привязан к каталогу.
    pub root: Option<PathBuf>,
    /// Признак production-окружения (усиливает правила AST-guard).
    pub is_prod: bool,
    /// Теги окружения (`ssh`, `k8s`, `prod`, `env:staging` и т. п.).
    pub env_tags: Vec<String>,
    /// Активный режим защиты статического анализатора команд.
    pub guard_mode: GuardMode,
    /// Источник слоя, определившего итоговый профиль.
    pub source: ProfileSource,
}

impl Default for ContextProfile {
    fn default() -> Self {
        Self {
            id: "default".to_string(),
            name: "Default".to_string(),
            root: None,
            is_prod: false,
            env_tags: Vec::new(),
            guard_mode: GuardMode::Warn,
            source: ProfileSource::Global,
        }
    }
}

/// Объединяет слои профилей в порядке приоритета `Global -> UserLua -> TrustedProject -> SessionOverride`.
pub fn merge_profiles(layers: &[ContextProfile]) -> ContextProfile {
    let mut ordered: Vec<&ContextProfile> = layers.iter().collect();
    ordered.sort_by_key(|p| p.source);

    let mut result = ContextProfile::default();
    for layer in ordered {
        apply_layer(&mut result, layer);
    }
    result
}

/// Применяет один слой профиля поверх аккумулированного результата.
fn apply_layer(target: &mut ContextProfile, layer: &ContextProfile) {
    target.id = layer.id.clone();
    target.name = layer.name.clone();
    if layer.root.is_some() {
        target.root = layer.root.clone();
    }
    target.is_prod = target.is_prod || layer.is_prod;
    target.guard_mode = layer.guard_mode;
    target.source = layer.source;
    merge_tags(&mut target.env_tags, &layer.env_tags);
}

/// Добавляет новые теги в `target`, сохраняя порядок и исключая дубликаты.
fn merge_tags(target: &mut Vec<String>, incoming: &[String]) {
    for tag in incoming {
        if !target.iter().any(|existing| existing == tag) {
            target.push(tag.clone());
        }
    }
}

/// Менеджер слоёв контекста, обеспечивающий API для встроенной команды `context`.
#[derive(Debug, Clone)]
pub struct ContextManager {
    layers: Vec<ContextProfile>,
    active: ContextProfile,
}

impl Default for ContextManager {
    fn default() -> Self {
        let base = ContextProfile::default();
        Self {
            layers: vec![base.clone()],
            active: base,
        }
    }
}

impl ContextManager {
    /// Создаёт менеджер с базовым глобальным профилем по умолчанию.
    pub fn new() -> Self {
        Self::default()
    }

    /// Создаёт менеджер, сразу применяя автоматически обнаруженный контекст.
    pub fn from_detected(detected: &DetectedContext) -> Self {
        let mut manager = Self::new();
        let guard_mode = if detected.is_prod() {
            GuardMode::Block
        } else {
            GuardMode::Warn
        };
        let profile = ContextProfile {
            id: "detected".to_string(),
            name: if detected.is_prod() {
                "Production".to_string()
            } else {
                "Default".to_string()
            },
            root: detected.project_root.clone(),
            is_prod: detected.is_prod(),
            env_tags: detected.env.tags.clone(),
            guard_mode,
            source: ProfileSource::Global,
        };
        manager.set_layer(profile);
        manager
    }

    /// Устанавливает или заменяет слой профиля для соответствующего [`ProfileSource`].
    pub fn set_layer(&mut self, profile: ContextProfile) {
        self.layers.retain(|item| item.source != profile.source);
        self.layers.push(profile);
        self.recompute();
    }

    /// Удаляет слой с указанным источником (если он был установлен).
    pub fn clear_layer(&mut self, source: ProfileSource) {
        self.layers.retain(|item| item.source != source);
        self.recompute();
    }

    /// Возвращает ссылку на итоговый активный профиль после слияния всех слоёв.
    pub fn active(&self) -> &ContextProfile {
        &self.active
    }

    /// Возвращает активный режим `guard` из результирующего профиля.
    pub fn guard_mode(&self) -> GuardMode {
        self.active.guard_mode
    }

    /// Возвращает перечень всех активных слоёв в порядке возрастания приоритета.
    pub fn sources(&self) -> Vec<ProfileSource> {
        let mut list: Vec<ProfileSource> = self.layers.iter().map(|p| p.source).collect();
        list.sort();
        list
    }

    /// Формирует текстовую сводку активного контекста для команды `context`.
    pub fn summary(&self) -> String {
        format_context_summary(&self.active)
    }

    /// Пересчитывает активный профиль после изменения слоёв.
    fn recompute(&mut self) {
        self.active = merge_profiles(&self.layers);
    }
}
