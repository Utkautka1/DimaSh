//! Форматирование сводки активного контекста для встроенной команды `context`.
//!
//! Отделено от [`crate::profile::ContextManager`], чтобы формат отображения
//! можно было менять независимо от логики слияния профилей.

use crate::profile::ContextProfile;

/// Форматирует многострочную человекочитаемую сводку активного профиля контекста.
pub fn format_context_summary(profile: &ContextProfile) -> String {
    let root = profile
        .root
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "—".to_string());
    let tags = if profile.env_tags.is_empty() {
        "—".to_string()
    } else {
        profile.env_tags.join(", ")
    };
    let prod = if profile.is_prod { "да" } else { "нет" };
    format!(
        "Профиль: {} (id={})\nИсточник: {}\nКорень: {}\nProduction: {}\nТеги: {}\nРежим guard: {}",
        profile.name,
        profile.id,
        profile.source.as_str(),
        root,
        prod,
        tags,
        profile.guard_mode.as_str(),
    )
}
