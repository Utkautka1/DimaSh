//! Реестр встроенных команд (`builtins`) и абстрактные порты окружения.
//!
//! Встроенные команды работают поверх абстракций [`BuiltinEnv`], [`MetaPorts`]
//! и `&mut dyn Write`, чтобы:
//! - выполнять их напрямую внутри конвейеров и с редиректами;
//! - тестировать поведение без модификации реальных fd 1/2 процесса;
//! - позволять Lua-скриптам переопределять любые builtin через [`RuntimeHooks`].

use std::collections::BTreeMap;
use std::io::Write;

use crate::error::RuntimeError;
use crate::hooks::RuntimeHooks;
use crate::job::JobTable;
use crate::path_cache::PathCache;

mod env;
mod jobs;
mod meta;
mod nav;
mod printf;
mod status;

pub use self::printf::{MAX_INLINE_PIPE_BYTES, format_printf};

#[cfg(test)]
mod tests;

/// Абстрактный мост к переменным окружения и алиасам для встроенных команд.
///
/// Избавляет `dimash-runtime` от прямой зависимости от `dimash-eval`.
pub trait BuiltinEnv {
    /// Возвращает значение переменной окружения по ключу, если она задана.
    fn get_var(&self, key: &str) -> Option<&str>;

    /// Устанавливает и помечает переменную как экспортируемую.
    fn set_exported(&mut self, key: String, value: String);

    /// Удаляет переменную; возвращает `true`, если она существовала.
    fn unset_var(&mut self, key: &str) -> bool;

    /// Возвращает пары `(KEY, VALUE)` всех экспортируемых переменных.
    fn list_exported(&self) -> Vec<(String, String)>;

    /// Создаёт или обновляет алиас `name -> value`.
    fn set_alias(&mut self, name: String, value: String);

    /// Удаляет алиас; возвращает `true`, если он существовал.
    fn remove_alias(&mut self, name: &str) -> bool;

    /// Возвращает пары `(NAME, VALUE)` всех зарегистрированных алиасов.
    fn list_aliases(&self) -> Vec<(String, String)>;
}

/// Простая реализация [`BuiltinEnv`] в памяти на основе `BTreeMap`.
///
/// Удобна для автономного запуска рантайма и модульного тестирования.
#[derive(Debug, Default, Clone)]
pub struct InMemoryEnv {
    vars: BTreeMap<String, String>,
    aliases: BTreeMap<String, String>,
}

impl InMemoryEnv {
    /// Создаёт пустое окружение без переменных и алиасов.
    pub fn new() -> Self {
        Self::default()
    }

    /// Инициализирует экспортированные переменные из окружения текущего процесса.
    pub fn from_os() -> Self {
        let vars = std::env::vars().collect();
        Self {
            vars,
            aliases: BTreeMap::new(),
        }
    }
}

impl BuiltinEnv for InMemoryEnv {
    fn get_var(&self, key: &str) -> Option<&str> {
        self.vars.get(key).map(String::as_str)
    }

    fn set_exported(&mut self, key: String, value: String) {
        self.vars.insert(key, value);
    }

    fn unset_var(&mut self, key: &str) -> bool {
        self.vars.remove(key).is_some()
    }

    fn list_exported(&self) -> Vec<(String, String)> {
        self.vars
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    fn set_alias(&mut self, name: String, value: String) {
        self.aliases.insert(name, value);
    }

    fn remove_alias(&mut self, name: &str) -> bool {
        self.aliases.remove(name).is_some()
    }

    fn list_aliases(&self) -> Vec<(String, String)> {
        self.aliases
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}

/// Порты подключения мета-команд (`history`, `guard`, `report`, `context`).
///
/// Конкретные реализации подключаются на уровне `dimash-cli/src/wiring/`.
pub trait MetaPorts {
    /// Выполняет встроенную команду `history`.
    fn run_history(&mut self, _args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        write_unconnected_port("history", out)
    }

    /// Выполняет встроенную команду `guard`.
    fn run_guard(&mut self, _args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        write_unconnected_port("guard", out)
    }

    /// Выполняет встроенную команду `report`.
    fn run_report(&mut self, _args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        write_unconnected_port("report", out)
    }

    /// Выполняет встроенную команду `context`.
    fn run_context(&mut self, _args: &[String], out: &mut dyn Write) -> Result<i32, RuntimeError> {
        write_unconnected_port("context", out)
    }
}

/// Заглушка [`MetaPorts`] для окружений без подключённой истории и защит.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopMetaPorts;

impl MetaPorts for NoopMetaPorts {}

/// Пишет диагностическое сообщение о неподключённом порте мета-команды.
fn write_unconnected_port(name: &str, out: &mut dyn Write) -> Result<i32, RuntimeError> {
    writeln!(out, "{name}: порт не подключён")?;
    Ok(1)
}

/// Результат выполнения встроенной команды.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinOutcome {
    /// Продолжить работу оболочки с указанным кодом завершения команды.
    Continue(i32),
    /// Завершить оболочку с указанным кодом выхода.
    Exit(i32),
}

/// Контекст выполнения встроенной команды с явными потоками ввода-вывода.
pub struct BuiltinContext<'a> {
    /// Окружение и алиасы оболочки.
    pub env: &'a mut dyn BuiltinEnv,
    /// Таблица фоновых и остановленных задач.
    pub jobs: &'a mut JobTable,
    /// Кэш разрешения имён исполняемых файлов в `PATH`.
    pub path_cache: &'a mut PathCache,
    /// Хуки расширения (включая Lua-переопределения builtin).
    pub hooks: &'a mut dyn RuntimeHooks,
    /// Порты мета-команд (`history`, `guard`, `report`, `context`).
    pub meta: &'a mut dyn MetaPorts,
    /// Поток стандартного вывода команды.
    pub stdout: &'a mut dyn Write,
    /// Поток вывода ошибок команды.
    pub stderr: &'a mut dyn Write,
    /// Код завершения предыдущей команды (значение по умолчанию для `exit`).
    pub last_exit_code: i32,
}

type BuiltinHandler =
    fn(&[String], &mut BuiltinContext<'_>) -> Result<BuiltinOutcome, RuntimeError>;

/// Реестр стандартных встроенных команд с поддержкой переопределения через хуки.
pub struct BuiltinRegistry {
    handlers: BTreeMap<&'static str, BuiltinHandler>,
}

impl BuiltinRegistry {
    /// Создаёт реестр со всеми стандартными встроенными командами `dimash`.
    pub fn new() -> Self {
        let mut handlers: BTreeMap<&'static str, BuiltinHandler> = BTreeMap::new();
        handlers.insert("cd", nav::cmd_cd);
        handlers.insert("pwd", nav::cmd_pwd);
        handlers.insert("export", env::cmd_export);
        handlers.insert("unset", env::cmd_unset);
        handlers.insert("alias", env::cmd_alias);
        handlers.insert("unalias", env::cmd_unalias);
        handlers.insert("jobs", jobs::cmd_jobs);
        handlers.insert("fg", jobs::cmd_fg);
        handlers.insert("bg", jobs::cmd_bg);
        handlers.insert("exit", status::cmd_exit);
        handlers.insert("true", status::cmd_true);
        handlers.insert("false", status::cmd_false);
        handlers.insert("printf", printf::cmd_printf);
        handlers.insert("history", meta::cmd_history);
        handlers.insert("guard", meta::cmd_guard);
        handlers.insert("report", meta::cmd_report);
        handlers.insert("context", meta::cmd_context);
        Self { handlers }
    }

    /// Проверяет, является ли `name` стандартной встроенной командой.
    pub fn is_builtin(&self, name: &str) -> bool {
        self.handlers.contains_key(name)
    }

    /// Возвращает отсортированный список имён стандартных встроенных команд.
    pub fn names(&self) -> Vec<&'static str> {
        self.handlers.keys().copied().collect()
    }

    /// Выполняет команду, проверяя сначала пользовательский хук, затем реестр.
    ///
    /// Приоритет хука позволяет Lua-конфигурации переопределять любую
    /// стандартную встроенную команду. Возвращает `None`, если команда не найдена.
    pub fn execute(
        &self,
        name: &str,
        args: &[String],
        ctx: &mut BuiltinContext<'_>,
    ) -> Option<Result<BuiltinOutcome, RuntimeError>> {
        if ctx.hooks.has_custom_builtin(name) {
            return ctx
                .hooks
                .call_custom_builtin(name, args)
                .map(|res| res.map(BuiltinOutcome::Continue));
        }
        let handler = self.handlers.get(name)?;
        Some(handler(args, ctx))
    }
}

impl Default for BuiltinRegistry {
    fn default() -> Self {
        Self::new()
    }
}
