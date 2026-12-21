//! Лексические области видимости, явный экспорт окружения и вычисление `EnvDiff`.
//!
//! В отличие от классического POSIX shell, где любая переменная без `local`
//! утекает в глобальную область, `dimash` всегда хранит стек кадров
//! [`ScopeStack`]:
//! - `define_local` пишет строго в верхний кадр;
//! - `set_existing_or_local` обновляет ближайший кадр с уже объявленной
//!   переменной или создаёт локальную в текущем;
//! - `export` явно переносит строковое представление значения в окружение
//!   дочерних процессов (`global_exports`), не смешивая внутренние типы
//!   [`EvalValue`] с таблицей окружения ОС.

use std::collections::{BTreeMap, BTreeSet};

use crate::value::EvalValue;

#[cfg(test)]
mod tests;

/// Один кадр лексической области видимости (глобальный, функции или блока).
///
/// Хранит собственные переменные и множество имён, помеченных как экспортируемые
/// именно в этом кадре, чтобы не потерять признак экспорта при присваивании.
#[derive(Debug, Clone, Default)]
pub struct ScopeFrame {
    /// Локальные привязки имён к типизированным значениям.
    vars: BTreeMap<String, EvalValue>,
    /// Имена переменных, экспортированных в данном кадре.
    exported: BTreeSet<String>,
}

/// Структурированная разница между двумя снимками экспортируемого окружения.
///
/// Используется для аудита, тестирования изоляции и Lua-хуков, которым нужно
/// знать, какие переменные окружения добавились, изменились или были удалены.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnvDiff {
    /// Новые переменные окружения (`имя -> значение`).
    pub added: BTreeMap<String, String>,
    /// Изменившиеся переменные окружения (`имя -> (было, стало)`).
    pub changed: BTreeMap<String, (String, String)>,
    /// Удалённые переменные окружения в отсортированном порядке.
    pub removed: Vec<String>,
}

/// Стек лексических кадров с таблицей явно экспортированного окружения.
///
/// Гарантирует инвариант: в стеке всегда остаётся хотя бы один глобальный кадр,
/// поэтому `pop_frame` никогда не разрушает корневое состояние интерпретатора.
#[derive(Debug, Clone)]
pub struct ScopeStack {
    /// Кадры от глобального (индекс 0) к самому вложенному (последний элемент).
    frames: Vec<ScopeFrame>,
    /// Детерминированная таблица переменных окружения, видимых внешним командам.
    global_exports: BTreeMap<String, String>,
}

impl Default for ScopeStack {
    fn default() -> Self {
        Self::new()
    }
}

impl ScopeStack {
    /// Создаёт новый стек областей видимости с одним пустым глобальным кадром.
    pub fn new() -> Self {
        Self {
            frames: vec![ScopeFrame::default()],
            global_exports: BTreeMap::new(),
        }
    }

    /// Создаёт стек и инициализирует глобальный кадр переменными окружения процесса.
    ///
    /// Каждая пара сразу регистрируется и как переменная глобального кадра,
    /// и как экспортируемая запись в `global_exports`.
    pub fn from_env(env: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut stack = Self::new();
        for (name, value) in env {
            stack.export(name, Some(EvalValue::Str(value)));
        }
        stack
    }

    /// Открывает новый вложенный кадр области видимости поверх текущего.
    pub fn push_frame(&mut self) {
        self.frames.push(ScopeFrame::default());
    }

    /// Закрывает верхний кадр области видимости, не трогая глобальный.
    ///
    /// Возвращает `false`, если в стеке остался только корневой глобальный кадр.
    pub fn pop_frame(&mut self) -> bool {
        if self.frames.len() <= 1 {
            return false;
        }
        self.frames.pop().is_some()
    }

    /// Возвращает текущую глубину стека (минимум 1 для глобального кадра).
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// Определяет переменную строго в верхнем кадре без утечки во внешние области.
    pub fn define_local(&mut self, name: impl Into<String>, value: EvalValue) {
        let top = self.ensure_top_frame();
        top.vars.insert(name.into(), value);
    }

    /// Обновляет ближайший кадр, уже содержащий `name`, или создаёт локальную запись.
    ///
    /// Если найденная переменная была помечена как экспортируемая в своём кадре,
    /// синхронно обновляет строковое значение в `global_exports`.
    pub fn set_existing_or_local(&mut self, name: impl Into<String>, value: EvalValue) {
        let key = name.into();
        let exported_str = value.to_arg_string();
        if let Some(is_exported) = self.update_existing(&key, value.clone()) {
            if is_exported {
                self.global_exports.insert(key, exported_str);
            }
            return;
        }
        self.define_local(key, value);
    }

    /// Явно экспортирует переменную в окружение дочерних процессов.
    ///
    /// При передаче `Some(value)` записывает значение в верхний кадр и обновляет
    /// `global_exports`. При `None` помечает имя экспортируемым и переносит
    /// текущее видимое значение, если переменная уже определена.
    pub fn export(&mut self, name: impl Into<String>, value: Option<EvalValue>) {
        let key = name.into();
        if let Some(val) = value {
            self.export_with_value(key, val);
            return;
        }
        self.export_existing(key);
    }

    /// Удаляет переменную из ближайшего кадра и из таблицы `global_exports`.
    ///
    /// Возвращает `true`, если запись была найдена хотя бы в одном хранилище.
    pub fn unset(&mut self, name: &str) -> bool {
        let mut removed = self.remove_from_nearest_frame(name);
        if self.global_exports.remove(name).is_some() {
            removed = true;
        }
        removed
    }

    /// Ищет переменную от верхнего кадра к глобальному.
    pub fn get(&self, name: &str) -> Option<&EvalValue> {
        for frame in self.frames.iter().rev() {
            if let Some(value) = frame.vars.get(name) {
                return Some(value);
            }
        }
        None
    }

    /// Возвращает детерминированный снимок всех экспортируемых переменных окружения.
    pub fn env_snapshot(&self) -> BTreeMap<String, String> {
        self.global_exports.clone()
    }

    /// Возвращает пары `(имя, значение)` для передачи в дочерние команды.
    pub fn exported_pairs(&self) -> Vec<(String, String)> {
        self.global_exports
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Вычисляет добавленные, изменённые и удалённые переменные между снимками.
    pub fn env_diff(
        before: &BTreeMap<String, String>,
        after: &BTreeMap<String, String>,
    ) -> EnvDiff {
        let mut diff = EnvDiff::default();
        collect_added_and_changed(before, after, &mut diff);
        collect_removed(before, after, &mut diff);
        diff
    }

    /// Возвращает изменяемую ссылку на верхний кадр, восстанавливая инвариант при пустоте.
    fn ensure_top_frame(&mut self) -> &mut ScopeFrame {
        if self.frames.is_empty() {
            self.frames.push(ScopeFrame::default());
        }
        let idx = self.frames.len() - 1;
        &mut self.frames[idx]
    }

    /// Обновляет существующую привязку в ближайшем кадре и возвращает признак экспорта.
    fn update_existing(&mut self, name: &str, value: EvalValue) -> Option<bool> {
        for frame in self.frames.iter_mut().rev() {
            if frame.vars.contains_key(name) {
                frame.vars.insert(name.to_owned(), value);
                return Some(frame.exported.contains(name));
            }
        }
        None
    }

    /// Записывает новое значение в верхний кадр и немедленно регистрирует экспорт.
    fn export_with_value(&mut self, key: String, value: EvalValue) {
        let rendered = value.to_arg_string();
        let top = self.ensure_top_frame();
        top.vars.insert(key.clone(), value);
        top.exported.insert(key.clone());
        self.global_exports.insert(key, rendered);
    }

    /// Помечает уже существующую переменную как экспортируемую в текущем кадре.
    fn export_existing(&mut self, key: String) {
        let rendered = self.get(&key).map(EvalValue::to_arg_string);
        let top = self.ensure_top_frame();
        top.exported.insert(key.clone());
        if let Some(val) = rendered {
            self.global_exports.insert(key, val);
        }
    }

    /// Удаляет переменную из первого сверху кадра, где она определена.
    fn remove_from_nearest_frame(&mut self, name: &str) -> bool {
        for frame in self.frames.iter_mut().rev() {
            let had_var = frame.vars.remove(name).is_some();
            let had_export = frame.exported.remove(name);
            if had_var || had_export {
                return true;
            }
        }
        false
    }
}

/// Заполняет поля `added` и `changed`, сравнивая новый снимок со старым.
fn collect_added_and_changed(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    diff: &mut EnvDiff,
) {
    for (key, new_val) in after {
        match before.get(key) {
            None => {
                diff.added.insert(key.clone(), new_val.clone());
            }
            Some(old_val) if old_val != new_val => {
                diff.changed
                    .insert(key.clone(), (old_val.clone(), new_val.clone()));
            }
            Some(_) => {}
        }
    }
}

/// Заполняет список `removed` ключами, исчезнувшими в новом снимке окружения.
fn collect_removed(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    diff: &mut EnvDiff,
) {
    for key in before.keys() {
        if !after.contains_key(key) {
            diff.removed.push(key.clone());
        }
    }
}
