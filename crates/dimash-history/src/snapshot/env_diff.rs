//! Вычисление разницы окружения (`EnvDiff`) с маскированием секретов.
//!
//! Перед сохранением в снимок сбоя ключи проверяются без учёта регистра
//! по базовым шаблонам (`*TOKEN*`, `*SECRET*`, `*PASSWORD*`, `*KEY*`) и
//! дополнительным паттернам из политики/Lua. Значения секретных переменных
//! заменяются строкой [`MASKED_VALUE`].

use std::collections::BTreeMap;

/// Строка-заглушка вместо значений замаскированных секретных переменных.
pub const MASKED_VALUE: &str = "***MASKED***";

/// Базовый набор регистронезависимых шаблонов секретных переменных окружения.
pub const DEFAULT_SECRET_PATTERNS: &[&str] = &["*TOKEN*", "*SECRET*", "*PASSWORD*", "*KEY*"];

/// Изменённая переменная окружения (с уже замаскированными секретами).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvChange {
    /// Имя переменной окружения.
    pub name: String,
    /// Значение до выполнения команды (или `***MASKED***`).
    pub before: String,
    /// Значение после выполнения команды (или `***MASKED***`).
    pub after: String,
}

/// Структурированная разница между окружением до и после команды.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvDiff {
    /// Добавленные переменные (`имя -> значение`).
    pub added: Vec<(String, String)>,
    /// Изменившиеся переменные.
    pub changed: Vec<EnvChange>,
    /// Удалённые переменные (`имя -> прежнее значение`).
    pub removed: Vec<(String, String)>,
}

impl EnvDiff {
    /// Возвращает `true`, если окружение не изменилось.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.removed.is_empty()
    }
}

/// Проверяет, совпадает ли имя переменной с базовым или пользовательским
/// шаблоном секрета (регистронезависимый glob с `*`).
pub fn is_secret_key(name: &str, extra_patterns: &[String]) -> bool {
    let upper = name.to_ascii_uppercase();
    if DEFAULT_SECRET_PATTERNS
        .iter()
        .any(|pat| wildcard_match_upper(&upper, pat))
    {
        return true;
    }
    extra_patterns
        .iter()
        .any(|pat| wildcard_match_upper(&upper, pat))
}

/// Маскирует значение переменной, если её имя соответствует шаблону секрета.
pub fn mask_secret_value(name: &str, value: &str, extra_patterns: &[String]) -> String {
    if is_secret_key(name, extra_patterns) {
        MASKED_VALUE.to_string()
    } else {
        value.to_string()
    }
}

/// Вычисляет детерминированный `EnvDiff` между двумя снимками окружения,
/// маскируя секретные значения в `added`, `changed` и `removed`.
pub fn compute_env_diff(
    before: &[(String, String)],
    after: &[(String, String)],
    extra_patterns: &[String],
) -> EnvDiff {
    let before_map: BTreeMap<&str, &str> = before
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let after_map: BTreeMap<&str, &str> = after
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    let mut diff = EnvDiff::default();
    collect_added_and_changed(&before_map, &after_map, extra_patterns, &mut diff);
    collect_removed(&before_map, &after_map, extra_patterns, &mut diff);
    diff
}

fn collect_added_and_changed(
    before: &BTreeMap<&str, &str>,
    after: &BTreeMap<&str, &str>,
    extra_patterns: &[String],
    diff: &mut EnvDiff,
) {
    for (&key, &new_val) in after {
        match before.get(key) {
            None => diff.added.push((
                key.to_string(),
                mask_secret_value(key, new_val, extra_patterns),
            )),
            Some(&old_val) if old_val != new_val => diff.changed.push(EnvChange {
                name: key.to_string(),
                before: mask_secret_value(key, old_val, extra_patterns),
                after: mask_secret_value(key, new_val, extra_patterns),
            }),
            Some(_) => {}
        }
    }
}

fn collect_removed(
    before: &BTreeMap<&str, &str>,
    after: &BTreeMap<&str, &str>,
    extra_patterns: &[String],
    diff: &mut EnvDiff,
) {
    for (&key, &old_val) in before {
        if !after.contains_key(key) {
            diff.removed.push((
                key.to_string(),
                mask_secret_value(key, old_val, extra_patterns),
            ));
        }
    }
}

/// Регистронезависимое сопоставление простого шаблона с `*` (без regex).
fn wildcard_match_upper(text_upper: &str, pattern: &str) -> bool {
    let pat_upper = pattern.to_ascii_uppercase();
    let text = text_upper.as_bytes();
    let pat = pat_upper.as_bytes();
    match_bytes(text, pat)
}

fn match_bytes(text: &[u8], pat: &[u8]) -> bool {
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star_idx, mut match_idx) = (None, 0usize);
    while ti < text.len() {
        if pi < pat.len() && pat[pi] == text[ti] {
            ti += 1;
            pi += 1;
        } else if pi < pat.len() && pat[pi] == b'*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(star) = star_idx {
            pi = star + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_default_and_custom_secret_patterns_case_insensitively() {
        let custom = vec!["*CREDENTIAL*".to_string()];
        assert!(is_secret_key("github_token", &custom));
        assert!(is_secret_key("DB_PASSWORD", &custom));
        assert!(is_secret_key("my_secret_val", &custom));
        assert!(is_secret_key("api_key", &custom));
        assert!(is_secret_key("aws_credential_id", &custom));
        assert!(!is_secret_key("RUST_LOG", &custom));
    }

    #[test]
    fn computes_diff_with_masked_values() {
        let before = vec![
            ("PATH".into(), "/usr/bin".into()),
            ("API_TOKEN".into(), "old".into()),
            ("OLD_SECRET".into(), "gone".into()),
        ];
        let after = vec![
            ("PATH".into(), "/usr/bin:/local".into()),
            ("API_TOKEN".into(), "new".into()),
            ("MY_PASS_CRED".into(), "s3cr3t".into()),
        ];
        let custom = vec!["*CRED".to_string()];
        let diff = compute_env_diff(&before, &after, &custom);
        assert_eq!(
            diff.added,
            vec![("MY_PASS_CRED".into(), MASKED_VALUE.into())]
        );
        assert_eq!(
            diff.removed,
            vec![("OLD_SECRET".into(), MASKED_VALUE.into())]
        );
        assert_eq!(diff.changed.len(), 2);
        assert_eq!(diff.changed[0].before, MASKED_VALUE);
        assert_eq!(diff.changed[0].after, MASKED_VALUE);
        assert_eq!(diff.changed[1].before, "/usr/bin");
        assert_eq!(diff.changed[1].after, "/usr/bin:/local");
    }
}
