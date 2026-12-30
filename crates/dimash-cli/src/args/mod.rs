//! Разбирает пользовательский CLI до инициализации тяжёлых подсистем.

use std::ffi::OsString;
use std::path::PathBuf;

/// Режим запуска после разбора аргументов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunMode {
    /// Выполняет одну строку исходного кода.
    Command {
        /// Исходная строка для вычислителя.
        source: String,
        /// Позиционные аргументы после команды.
        args: Vec<String>,
    },
    /// Выполняет файл скрипта и передаёт позиционные аргументы.
    Script {
        /// Путь к файлу shell-скрипта.
        path: PathBuf,
        /// Позиционные аргументы, переданные после пути.
        args: Vec<String>,
    },
    /// Проверяет синтаксис файла либо заданной строки.
    Check(Option<PathBuf>),
    /// Проверяет синтаксис inline-команды.
    CheckSource(String),
    /// Запускает интерактивный редактор.
    Repl,
    /// Проверяет команду AST-guard без её запуска (`dimash guard check [--json] <cmd>`).
    GuardCheck {
        /// Исходная строка команды для проверки.
        command: String,
        /// Форматировать ответ как JSON.
        json: bool,
    },
    /// Запускает `dimaster doctor [--json]`.
    Doctor {
        /// Передать флаг `--json`.
        json: bool,
    },
    /// Печатает справку.
    Help,
    /// Печатает версию.
    Version,
}

/// Полностью разобранная конфигурация CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliArgs {
    /// Выбранный режим исполнения.
    pub mode: RunMode,
    /// Отключает пользовательские и проектные конфиги.
    pub no_config: bool,
}

/// Ошибка командной строки до запуска shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError {
    /// Понятное сообщение об аргументах.
    pub message: String,
}

impl CliError {
    /// Возвращает стабильный статус аргументной ошибки.
    pub fn exit_code(&self) -> std::process::ExitCode {
        eprintln!("dimash: {}\nTry 'dimash --help' for usage.", self.message);
        std::process::ExitCode::from(2)
    }
}

/// Разбирает аргументы без чтения конфигов или инициализации VM.
pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<CliArgs, CliError> {
    let values = args.into_iter().collect::<Vec<_>>();
    parse_values(&values)
}

fn parse_values(values: &[OsString]) -> Result<CliArgs, CliError> {
    let mut no_config = false;
    let mut index = 0;
    while index < values.len() {
        let arg = values[index].to_string_lossy();
        match arg.as_ref() {
            "--no-config" | "--norc" | "-f" => no_config = true,
            "--login" | "--interactive" | "-l" | "-i" => {}
            "--" => return parse_after_separator(values, index + 1, no_config),
            "--help" | "-h" => return Ok(result(RunMode::Help, no_config)),
            "--version" | "-V" => return Ok(result(RunMode::Version, no_config)),
            "-c" => return parse_command(values, index + 1, no_config),
            "--check" | "-n" => return parse_check(values, index + 1, no_config),
            "guard" if index == 0 => return parse_guard_check(values, index + 1, no_config),
            "doctor" if index == 0 => return parse_doctor(values, index + 1, no_config),
            value if is_combined_shell_flags(value) => {
                if let Some(parsed) = parse_combined_flags(value, values, index + 1, no_config)? {
                    return Ok(parsed);
                }
            }
            value if value.starts_with('-') => {
                return cli_error(format!("неизвестный флаг `{value}`"));
            }
            _ => return parse_script(values, index, no_config),
        }
        index += 1;
    }
    Ok(result(RunMode::Repl, no_config))
}

fn parse_after_separator(
    values: &[OsString],
    index: usize,
    no_config: bool,
) -> Result<CliArgs, CliError> {
    if index >= values.len() {
        return Ok(result(RunMode::Repl, no_config));
    }
    parse_script(values, index, no_config)
}

/// Распознаёт комбинированные флаги редакторов/IDE (`-lc`, `-ilc`, `-ic`, `-il`, `-li`).
fn is_combined_shell_flags(flag: &str) -> bool {
    flag.len() > 2
        && flag.starts_with('-')
        && !flag.starts_with("--")
        && flag[1..]
            .chars()
            .all(|ch| matches!(ch, 'l' | 'i' | 'c' | 'f'))
}

fn parse_combined_flags(
    flag: &str,
    values: &[OsString],
    next_index: usize,
    no_config: bool,
) -> Result<Option<CliArgs>, CliError> {
    let flags = &flag[1..];
    let no_cfg = no_config || flags.contains('f');
    if flags.contains('c') {
        return parse_command(values, next_index, no_cfg).map(Some);
    }
    if no_cfg != no_config {
        return Ok(Some(result(RunMode::Repl, no_cfg)));
    }
    Ok(None)
}

fn parse_command(values: &[OsString], index: usize, no_config: bool) -> Result<CliArgs, CliError> {
    let command = values
        .get(index)
        .ok_or_else(|| error("после -c нужна команда"))?;
    let args = values[index + 1..]
        .iter()
        .map(|value| value.to_string_lossy().into_owned())
        .collect();
    Ok(result(
        RunMode::Command {
            source: command.to_string_lossy().into_owned(),
            args,
        },
        no_config,
    ))
}

fn parse_check(values: &[OsString], index: usize, no_config: bool) -> Result<CliArgs, CliError> {
    if values.get(index).is_some_and(|value| value == "-c") {
        return values
            .get(index + 1)
            .map(|code| {
                result(
                    RunMode::CheckSource(code.to_string_lossy().into_owned()),
                    no_config,
                )
            })
            .ok_or_else(|| error("после --check -c нужна команда"));
    }
    let path = values.get(index).map(PathBuf::from);
    Ok(result(RunMode::Check(path), no_config))
}

fn parse_guard_check(
    values: &[OsString],
    index: usize,
    no_config: bool,
) -> Result<CliArgs, CliError> {
    if values.get(index).map(|v| v.to_string_lossy()) != Some(std::borrow::Cow::Borrowed("check")) {
        return cli_error("использование: dimash guard check [--json] <команда>".to_owned());
    }
    let mut json = false;
    let mut pos = index + 1;
    if values.get(pos).is_some_and(|v| v == "--json") {
        json = true;
        pos += 1;
    }
    let command = values
        .get(pos)
        .ok_or_else(|| error("после guard check нужна команда"))?
        .to_string_lossy()
        .into_owned();
    Ok(result(RunMode::GuardCheck { command, json }, no_config))
}

fn parse_doctor(values: &[OsString], index: usize, no_config: bool) -> Result<CliArgs, CliError> {
    let json = values.get(index).is_some_and(|v| v == "--json");
    Ok(result(RunMode::Doctor { json }, no_config))
}

fn parse_script(values: &[OsString], index: usize, no_config: bool) -> Result<CliArgs, CliError> {
    let path = PathBuf::from(&values[index]);
    let args = values[index + 1..]
        .iter()
        .map(|value| value.to_string_lossy().into_owned())
        .collect();
    Ok(result(RunMode::Script { path, args }, no_config))
}

fn result(mode: RunMode, no_config: bool) -> CliArgs {
    CliArgs { mode, no_config }
}

fn error(message: &str) -> CliError {
    CliError {
        message: message.to_owned(),
    }
}

fn cli_error<T>(message: String) -> Result<T, CliError> {
    Err(CliError { message })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modes_and_config_flag() {
        assert_eq!(
            parse_args(["-c".into(), "true".into()])
                .ok()
                .map(|a| a.mode),
            Some(RunMode::Command {
                source: "true".into(),
                args: Vec::new()
            })
        );
        assert_eq!(
            parse_args(["--no-config".into()]).ok().map(|a| a.no_config),
            Some(true)
        );
        assert!(parse_args(["--wrong".into()]).is_err());
    }

    #[test]
    fn accepts_standard_editor_login_and_interactive_flags() {
        assert_eq!(
            parse_args(["-l".into()]).ok().map(|a| a.mode),
            Some(RunMode::Repl)
        );
        assert_eq!(
            parse_args(["--login".into(), "-i".into()])
                .ok()
                .map(|a| a.mode),
            Some(RunMode::Repl)
        );
        assert_eq!(
            parse_args(["-ilc".into(), "echo ok".into()])
                .ok()
                .map(|a| a.mode),
            Some(RunMode::Command {
                source: "echo ok".into(),
                args: Vec::new()
            })
        );
        assert_eq!(
            parse_args(["-flc".into(), "true".into()])
                .ok()
                .map(|a| a.no_config),
            Some(true)
        );
    }
}
