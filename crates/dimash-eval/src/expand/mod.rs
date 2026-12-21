//! Раскрытие составных слов, переменных, подстановок команд и явных glob-шаблонов.
//!
//! Гарантирует отсутствие неявного word splitting: результат [`expand_word`]
//! всегда остаётся единым аргументом. Glob-раскрытие выполняется исключительно
//! для некавыченного одиночного [`WordPart::GlobPattern`], поэтому кавычки
//! полностью защищают символы `*`, `?` и `[...]`.

pub mod glob;

#[cfg(test)]
mod tests;

use dimash_syntax::{Span, Stmt, WordExpr, WordPart, parse_source};

use crate::error::{EvalError, EvalErrorCode, EvalErrorKind};
use crate::executor::{CommandExecutor, CommandOutput, CommandRequest};
use crate::hooks::EvalHooks;
use crate::scope::ScopeStack;

/// Максимальный допустимый объём stdout от подстановки `$(...)` (16 МиБ).
///
/// Защищает интерпретатор от исчерпания памяти при случайной подстановке
/// вывода бесконечного или слишком большого потока данных.
pub const MAX_SUBST_BYTES: usize = 16 * 1024 * 1024;

/// Контекст раскрытия слов, объединяющий область видимости, исполнитель и хуки.
pub struct ExpandContext<'a> {
    /// Лексический стек областей видимости для чтения переменных и экспорта окружения.
    pub scope: &'a ScopeStack,
    /// Абстрактный исполнитель внешних команд (реальный процесс или тестовый мок).
    pub executor: &'a mut dyn CommandExecutor,
    /// Пользовательские хуки, позволяющие перехватывать обращение к отсутствующей переменной.
    pub hooks: &'a mut dyn EvalHooks,
    /// Если `true`, обращение к неопределённой переменной завершается ошибкой.
    pub unset_var_is_error: bool,
    /// Максимально допустимый размер stdout подстановки команды в байтах.
    pub max_subst_bytes: usize,
}

/// Раскрывает составное слово в единую строку без разбиения на слова.
///
/// Конкатенирует все фрагменты [`WordPart`] в порядке следования, сохраняя
/// пробелы и переводы строк внутри значений переменных.
pub fn expand_word(word: &WordExpr, ctx: &mut ExpandContext<'_>) -> Result<String, EvalError> {
    let mut result = String::new();
    for part in &word.parts {
        let piece = expand_part(part, ctx)?;
        result.push_str(&piece);
    }
    Ok(result)
}

/// Раскрывает слово в список аргументов команды.
///
/// Для некавыченного одиночного [`WordPart::GlobPattern`] выполняет поиск файлов
/// через [`glob::expand_glob`] (при отсутствии совпадений возвращает исходный шаблон).
/// Во всех остальных случаях гарантирует ровно один аргумент без word splitting.
pub fn expand_word_to_args(
    word: &WordExpr,
    ctx: &mut ExpandContext<'_>,
) -> Result<Vec<String>, EvalError> {
    if let [WordPart::GlobPattern(pattern)] = word.parts.as_slice() {
        let matches = glob::expand_glob(pattern);
        return if matches.is_empty() {
            Ok(vec![pattern.clone()])
        } else {
            Ok(matches)
        };
    }
    Ok(vec![expand_word(word, ctx)?])
}

/// Вычисляет один фрагмент [`WordPart`] в строку.
fn expand_part(part: &WordPart, ctx: &mut ExpandContext<'_>) -> Result<String, EvalError> {
    match part {
        WordPart::Literal(s)
        | WordPart::SingleQuoted(s)
        | WordPart::RawString(s)
        | WordPart::GlobPattern(s) => Ok(s.clone()),
        WordPart::Var { name, span } => expand_var(name, *span, ctx),
        WordPart::CmdSubst { raw, span } => execute_cmd_subst(raw, *span, ctx),
    }
}

/// Разрешает переменную через стек областей видимости и хук `on_var_missing`.
///
/// При отсутствии значения и `unset_var_is_error == true` возвращает
/// [`EvalErrorCode::UndefinedVariable`], иначе — пустую строку.
fn expand_var(name: &str, span: Span, ctx: &mut ExpandContext<'_>) -> Result<String, EvalError> {
    if let Some(value) = ctx.scope.get(name) {
        return Ok(value.to_arg_string());
    }
    if let Some(value) = ctx.hooks.on_var_missing(name, span) {
        return Ok(value.to_arg_string());
    }
    if ctx.unset_var_is_error {
        return Err(EvalError::new(
            EvalErrorCode::UndefinedVariable,
            EvalErrorKind::Variable,
            format!("неопределённая переменная '${name}'"),
            span,
        ));
    }
    Ok(String::new())
}

/// Выполняет подстановку команды `$(raw)` с захватом stdout и проверкой лимита размера.
fn execute_cmd_subst(
    raw: &str,
    span: Span,
    ctx: &mut ExpandContext<'_>,
) -> Result<String, EvalError> {
    let (name, args) = parse_simple_command(raw, span, ctx)?;
    let request = CommandRequest {
        name,
        args,
        env: ctx.scope.exported_pairs(),
        redirects: Vec::new(),
        background: false,
        capture_stdout: true,
        span,
    };
    let output = ctx.executor.execute(&request)?;
    finalize_subst_output(output, raw, span, ctx.max_subst_bytes)
}

/// Разбирает содержимое `$(...)` как простую команду для выполнения через `CommandExecutor`.
///
/// Разбор выполняется локально через `dimash_syntax::parse_source`, чтобы модуль
/// `expand` не создавал циклической зависимости от `control`.
fn parse_simple_command(
    raw: &str,
    span: Span,
    ctx: &mut ExpandContext<'_>,
) -> Result<(String, Vec<String>), EvalError> {
    let parsed = parse_source(raw);
    let Some(Stmt::Command(cmd)) = parsed.program.stmts.first() else {
        return Err(EvalError::new(
            EvalErrorCode::CommandFailed,
            EvalErrorKind::Command,
            format!("подстановка '$({raw})' должна содержать команду"),
            span,
        ));
    };
    let name = expand_word(&cmd.name, ctx)?;
    let mut args = Vec::with_capacity(cmd.args.len());
    for arg in &cmd.args {
        args.extend(expand_word_to_args(arg, ctx)?);
    }
    Ok((name, args))
}

/// Проверяет код возврата, лимит байт и обрезает завершающие переводы строк.
fn finalize_subst_output(
    output: CommandOutput,
    raw: &str,
    span: Span,
    max_bytes: usize,
) -> Result<String, EvalError> {
    if output.exit_code != 0 {
        return Err(EvalError::command_failed(raw, span, output.exit_code));
    }
    if output.stdout.len() > max_bytes {
        return Err(EvalError::new(
            EvalErrorCode::SubstLimitExceeded,
            EvalErrorKind::Runtime,
            format!(
                "вывод подстановки ({} байт) превышает лимит ({max_bytes} байт)",
                output.stdout.len()
            ),
            span,
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}
