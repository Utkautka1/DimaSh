//! Абстрактный контракт запуска внешних команд, конвейеров и legacy `sh`.
//!
//! Вычислитель `dimash-eval` намеренно не обращается к `std::process::Command`
//! напрямую: все побочные эффекты проходят через trait [`CommandExecutor`].
//! Это позволяет тестировать семантику языка на детерминированных моках и
//! подключать собственный runtime/песочницу на уровне оболочки.

use dimash_syntax::Span;

use crate::error::EvalError;

#[cfg(test)]
mod tests;

/// Вид перенаправления ввода-вывода для подготовленного запроса команды.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedirectSpecKind {
    /// Перенаправление стандартного ввода (`<`).
    Read,
    /// Перенаправление стандартного вывода с перезаписью (`>`).
    Write,
    /// Дозапись в стандартный вывод (`>>`).
    Append,
    /// Перенаправление потока ошибок (`2>`).
    WriteErr,
    /// Объединение потока ошибок со стандартным выводом (`2>&1`).
    ErrToOut,
    /// Перенаправление stdout и stderr одновременно (`&>`).
    WriteAll,
}

/// Цель перенаправления: вычисленный путь к файлу или номер файлового дескриптора.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirectSpecTarget {
    /// Путь к файлу на диске.
    Path(String),
    /// Числовой номер файлового дескриптора.
    Fd(u32),
}

/// Вычисленное описание одного перенаправления ввода-вывода команды.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectSpec {
    /// Операция перенаправления.
    pub kind: RedirectSpecKind,
    /// Цель перенаправления (файл или дескриптор).
    pub target: RedirectSpecTarget,
    /// Исходный байтовый диапазон перенаправления для диагностики.
    pub span: Span,
}

/// Полностью подготовленный запрос на запуск одной внешней команды.
///
/// Все слова и переменные окружения уже вычислены без неявного word splitting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRequest {
    /// Имя исполняемого файла или команды.
    pub name: String,
    /// Список позиционных аргументов.
    pub args: Vec<String>,
    /// Переменные окружения, передаваемые в дочерний процесс.
    pub env: Vec<(String, String)>,
    /// Список перенаправлений ввода-вывода.
    pub redirects: Vec<RedirectSpec>,
    /// Признак фонового запуска (`&`).
    pub background: bool,
    /// Флаг захвата stdout для подстановки вывода `$(...)`.
    pub capture_stdout: bool,
    /// Байтовый диапазон вызова команды.
    pub span: Span,
}

/// Результат выполнения внешней команды или конвейера.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandOutput {
    /// Код завершения процесса (0 означает успех).
    pub exit_code: i32,
    /// Захваченные байты стандартного вывода.
    pub stdout: Vec<u8>,
    /// Захваченные байты стандартного потока ошибок.
    pub stderr: Vec<u8>,
}

/// Изменения состояния shell, созданные builtin-командой.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandStateUpdate {
    /// Экспортированные переменные; `None` удаляет имя из окружения.
    pub env: Vec<(String, Option<String>)>,
    /// Алиасы; `None` удаляет имя.
    pub aliases: Vec<(String, Option<String>)>,
}

/// Интерфейс исполнителя команд, отделяющий вычислитель от ОС.
pub trait CommandExecutor {
    /// Сообщает, нужно ли передавать снимок окружения для команды `name`.
    fn needs_env(&self, _name: &str) -> bool {
        true
    }

    /// Выполняет одиночную внешнюю команду и возвращает её код и захваченный вывод.
    fn execute(&mut self, request: &CommandRequest) -> Result<CommandOutput, EvalError>;

    /// Передаёт изменения переменных/алиасов builtin-команды вычислителю.
    fn take_state_update(&mut self) -> CommandStateUpdate {
        CommandStateUpdate::default()
    }

    /// Передаёт вычислителю запрос завершить текущую shell-сессию.
    fn take_exit_request(&mut self) -> Option<i32> {
        None
    }

    /// Выполняет последовательность ступеней конвейера и возвращает результат последней.
    ///
    /// Реализация по умолчанию запускает ступени строго по порядку, пробрасывая
    /// первую ошибку; реальный runtime может переопределить метод для настоящих pipe.
    fn execute_pipeline(&mut self, stages: &[CommandRequest]) -> Result<CommandOutput, EvalError> {
        let mut last = CommandOutput::default();
        for stage in stages {
            last = self.execute(stage)?;
        }
        Ok(last)
    }

    /// Выполняет legacy-фрагмент в `/bin/sh`, изолируя POSIX-совместимость от основного AST.
    ///
    /// Стандартная реализация собирает [`CommandRequest`] для `/bin/sh -c`
    /// с именем скрипта `dimash-sh` и делегирует запуск в [`Self::execute`].
    fn execute_legacy_sh(
        &mut self,
        script: &str,
        args: &[String],
        env: &[(String, String)],
        _cwd: Option<&str>,
        span: Span,
    ) -> Result<CommandOutput, EvalError> {
        let request = build_legacy_request(script, args, env, span);
        self.execute(&request)
    }
}

/// Формирует стандартный запрос запуска `/bin/sh -c <script> dimash-sh <args...>`.
fn build_legacy_request(
    script: &str,
    args: &[String],
    env: &[(String, String)],
    span: Span,
) -> CommandRequest {
    let mut full_args = Vec::with_capacity(args.len() + 3);
    full_args.push("-c".to_owned());
    full_args.push(script.to_owned());
    full_args.push("dimash-sh".to_owned());
    full_args.extend(args.iter().cloned());
    CommandRequest {
        name: "/bin/sh".to_owned(),
        args: full_args,
        env: env.to_vec(),
        redirects: Vec::new(),
        background: false,
        capture_stdout: true,
        span,
    }
}
