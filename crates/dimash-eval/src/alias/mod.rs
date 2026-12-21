//! Таблица командных алиасов с защитой от циклов и чрезмерной рекурсии.
//!
//! Алиасы в `dimash` раскрываются только для первого слова (имени команды),
//! чтобы аргументы и строки не подменялись неявно. Хвостовые аргументы
//! промежуточных раскрытий сохраняются в естественном порядке вызова.

use std::collections::{BTreeMap, BTreeSet};

use dimash_syntax::Span;

use crate::error::{EvalError, EvalErrorCode, EvalErrorKind};

#[cfg(test)]
mod tests;

/// Максимально допустимая глубина цепочки раскрытия алиасов по умолчанию.
pub const MAX_ALIAS_DEPTH: usize = 16;

/// Реестр пользовательских алиасов команд.
///
/// Использует [`BTreeMap`] ради детерминированного порядка обхода при выводе
/// списка алиасов и в диагностических тестах.
#[derive(Debug, Clone, Default)]
pub struct AliasTable {
    /// Соответствие имени алиаса строке его раскрытия.
    entries: BTreeMap<String, String>,
}

impl AliasTable {
    /// Создаёт пустую таблицу алиасов.
    pub fn new() -> Self {
        Self::default()
    }

    /// Регистрирует новый алиас или перезаписывает существующий.
    pub fn set(&mut self, name: impl Into<String>, expansion: impl Into<String>) {
        self.entries.insert(name.into(), expansion.into());
    }

    /// Удаляет алиас по имени и возвращает `true`, если он существовал.
    pub fn unset(&mut self, name: &str) -> bool {
        self.entries.remove(name).is_some()
    }

    /// Возвращает строку раскрытия алиаса, если он зарегистрирован.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries.get(name).map(String::as_str)
    }

    /// Возвращает ссылку на полную карту алиасов.
    pub fn entries(&self) -> &BTreeMap<String, String> {
        &self.entries
    }

    /// Рекурсивно раскрывает алиас в позиции имени команды с проверкой циклов и глубины.
    ///
    /// Хвостовые аргументы промежуточных шагов накапливаются и дописываются
    /// в обратном порядке (от самого глубокого раскрытия к исходному).
    pub fn expand(&self, name: &str, max_depth: usize, span: Span) -> Result<String, EvalError> {
        let mut current = name.to_owned();
        let mut visited = BTreeSet::from([current.clone()]);
        let mut tails: Vec<String> = Vec::new();
        let mut depth = 0usize;

        while let Some(expansion) = self.entries.get(&current) {
            check_alias_depth(depth, max_depth, &current, span)?;
            depth += 1;
            let Some((next, tail)) = split_first_word(expansion) else {
                return Ok(join_expansion("", &tails));
            };
            record_tail(&mut tails, tail);
            check_alias_cycle(&visited, next, span)?;
            visited.insert(next.to_owned());
            current = next.to_owned();
        }
        Ok(join_expansion(&current, &tails))
    }
}

/// Проверяет, что глубина цепочки алиасов не превысила установленный лимит.
fn check_alias_depth(
    depth: usize,
    max_depth: usize,
    name: &str,
    span: Span,
) -> Result<(), EvalError> {
    if depth >= max_depth {
        return Err(EvalError::new(
            EvalErrorCode::MaxAliasDepthExceeded,
            EvalErrorKind::Alias,
            format!("превышена максимальная глубина раскрытия алиаса `{name}` ({max_depth})"),
            span,
        ));
    }
    Ok(())
}

/// Останавливает раскрытие при повторном появлении имени в текущей цепочке.
fn check_alias_cycle(visited: &BTreeSet<String>, next: &str, span: Span) -> Result<(), EvalError> {
    if visited.contains(next) {
        return Err(EvalError::new(
            EvalErrorCode::AliasCycleDetected,
            EvalErrorKind::Alias,
            format!("обнаружен цикл при раскрытии алиаса `{next}`"),
            span,
        ));
    }
    Ok(())
}

/// Делит строку раскрытия на первое слово-команду и оставшиеся аргументы.
fn split_first_word(expansion: &str) -> Option<(&str, &str)> {
    let trimmed = expansion.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.find(char::is_whitespace) {
        Some(idx) => Some((&trimmed[..idx], trimmed[idx..].trim_start())),
        None => Some((trimmed, "")),
    }
}

/// Сохраняет непустой хвост аргументов для последующей сборки итоговой команды.
fn record_tail(tails: &mut Vec<String>, tail: &str) {
    if !tail.is_empty() {
        tails.push(tail.to_owned());
    }
}

/// Собирает итоговую команду, приклеивая накопленные аргументы от внутренних к внешним.
fn join_expansion(command: &str, tails: &[String]) -> String {
    let mut parts = Vec::with_capacity(tails.len() + 1);
    if !command.is_empty() {
        parts.push(command);
    }
    for tail in tails.iter().rev() {
        parts.push(tail.as_str());
    }
    parts.join(" ")
}
