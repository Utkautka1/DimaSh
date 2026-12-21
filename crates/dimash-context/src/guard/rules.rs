//! Встроенные правила статического анализа безопасности для AST-guard.
//!
//! Проверяет отдельные команды и перенаправления на известные разрушительные
//! паттерны: массовое удаление (`rm -rf /`, `~`, `*`), перезапись критических
//! системных путей (`/etc`, `/boot`, `/dev/*`), опасный `dd` в блочные устройства
//! и потенциально разрушительные команды в `is_prod`-контексте.

use dimash_syntax::ast::{Command, Redirect, RedirectKind, RedirectTarget, WordExpr, WordPart};
use dimash_syntax::span::Span;

/// Критические системные префиксы путей, защита которых всегда активна.
pub const CRITICAL_PATHS: &[&str] = &["/etc", "/boot", "/dev/"];

/// Команды, считающиеся потенциально разрушительными в production-контексте.
pub const PROD_DESTRUCTIVE_COMMANDS: &[&str] = &[
    "rm", "rmdir", "dd", "mkfs", "fdisk", "shutdown", "reboot", "kill", "pkill", "dropdb",
    "truncate",
];

/// Уровень серьёзности сработавшего правила AST-guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GuardSeverity {
    /// Потенциально рискованная операция, требующая внимания.
    Warn,
    /// Критически опасная операция с риском потери данных или поломки системы.
    Critical,
}

impl GuardSeverity {
    /// Возвращает строковое имя уровня для логов и сообщений.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warn => "warn",
            Self::Critical => "critical",
        }
    }
}

/// Единичное срабатывание правила AST-guard с привязкой к узлу исходника.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardFinding {
    /// Стабильный идентификатор правила (например, `"guard.mass_delete"`).
    pub rule_id: String,
    /// Уровень серьёзности находки.
    pub severity: GuardSeverity,
    /// Человекочитаемое описание причины срабатывания.
    pub message: String,
    /// Выявленные опасные цели (пути, устройства, шаблоны).
    pub targets: Vec<String>,
    /// Байтовый диапазон команды или перенаправления в исходнике.
    pub span: Span,
}

impl GuardFinding {
    /// Создаёт новую находку правила безопасности.
    pub fn new(
        rule_id: impl Into<String>,
        severity: GuardSeverity,
        message: impl Into<String>,
        targets: Vec<String>,
        span: Span,
    ) -> Self {
        Self {
            rule_id: rule_id.into(),
            severity,
            message: message.into(),
            targets,
            span,
        }
    }
}

/// Запускает все встроенные проверки безопасности для одной команды `cmd`.
pub(crate) fn check_builtin_command(cmd: &Command, is_prod: bool) -> Vec<GuardFinding> {
    let mut findings = Vec::new();
    let name = word_to_static_string(&cmd.name);
    let base = command_basename(&name);
    let args: Vec<String> = cmd.args.iter().map(word_to_static_string).collect();

    if base == "rm" {
        check_rm_command(&args, cmd.span, &mut findings);
    }
    if base == "dd" {
        check_dd_command(&args, cmd.span, &mut findings);
    }
    check_redirects(&cmd.redirects, &mut findings);
    if is_prod && is_prod_destructive(base) {
        findings.push(GuardFinding::new(
            "guard.prod_destructive",
            GuardSeverity::Critical,
            format!("разрушительная команда '{base}' в production-контексте"),
            args,
            cmd.span,
        ));
    }
    findings
}

/// Извлекает базовое имя команды без директории (например, `/bin/rm` -> `rm`).
fn command_basename(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// Проверяет, считается ли команда разрушительной в production-контексте.
fn is_prod_destructive(base: &str) -> bool {
    PROD_DESTRUCTIVE_COMMANDS.contains(&base) || base.starts_with("mkfs.")
}

/// Превращает [`WordExpr`] в плоскую строку для статического сопоставления правил.
pub(crate) fn word_to_static_string(word: &WordExpr) -> String {
    let mut out = String::new();
    for part in &word.parts {
        match part {
            WordPart::Literal(s)
            | WordPart::SingleQuoted(s)
            | WordPart::RawString(s)
            | WordPart::GlobPattern(s) => out.push_str(s),
            WordPart::Var { name, .. } => {
                out.push('$');
                out.push_str(name);
            }
            WordPart::CmdSubst { raw, .. } => {
                out.push_str("$(");
                out.push_str(raw);
                out.push(')');
            }
        }
    }
    out
}

/// Проверяет `rm` на массовое удаление (`/`, `~`, `*`) и критические системные пути.
fn check_rm_command(args: &[String], span: Span, out: &mut Vec<GuardFinding>) {
    let (recursive, force, targets) = parse_rm_args(args);
    if recursive && force {
        let mass = filter_targets(&targets, is_mass_delete_target);
        push_rm_finding(
            out,
            "guard.mass_delete",
            "обнаружено массовое принудительное удаление (rm -rf)",
            mass,
            span,
        );
    }
    let critical = filter_targets(&targets, is_critical_path);
    push_rm_finding(
        out,
        "guard.critical_path",
        "попытка удаления критического системного пути",
        critical,
        span,
    );
}

/// Отбирает цели, удовлетворяющие предикату `pred`.
fn filter_targets(targets: &[String], pred: impl Fn(&str) -> bool) -> Vec<String> {
    targets.iter().filter(|t| pred(t)).cloned().collect()
}

/// Добавляет критическую находку `rm`, если список целей не пуст.
fn push_rm_finding(
    out: &mut Vec<GuardFinding>,
    rule_id: &str,
    message: &str,
    targets: Vec<String>,
    span: Span,
) {
    if !targets.is_empty() {
        out.push(GuardFinding::new(
            rule_id,
            GuardSeverity::Critical,
            message,
            targets,
            span,
        ));
    }
}

/// Разбирает аргументы `rm` на флаги `-r`/`-f` и позиционные цели.
fn parse_rm_args(args: &[String]) -> (bool, bool, Vec<String>) {
    let mut recursive = false;
    let mut force = false;
    let mut end_of_flags = false;
    let mut targets = Vec::new();
    for arg in args {
        if !end_of_flags && arg == "--" {
            end_of_flags = true;
            continue;
        }
        if !end_of_flags && arg.starts_with('-') && arg != "-" {
            recursive |=
                arg == "--recursive" || has_short_flag(arg, 'r') || has_short_flag(arg, 'R');
            force |= arg == "--force" || has_short_flag(arg, 'f');
            continue;
        }
        targets.push(arg.clone());
    }
    (recursive, force, targets)
}

/// Проверяет наличие короткого флага внутри объединённого аргумента (например, `-rf`).
fn has_short_flag(arg: &str, ch: char) -> bool {
    !arg.starts_with("--") && arg.chars().skip(1).any(|c| c == ch)
}

/// Проверяет `dd` на запись напрямую в устройство `/dev/*`.
fn check_dd_command(args: &[String], span: Span, out: &mut Vec<GuardFinding>) {
    let dangerous: Vec<String> = args
        .iter()
        .filter_map(|arg| arg.strip_prefix("of="))
        .filter(|target| {
            let norm = normalize_posix_path(target);
            norm.starts_with("/dev/") && norm != "/dev/null"
        })
        .map(ToOwned::to_owned)
        .collect();
    if !dangerous.is_empty() {
        out.push(GuardFinding::new(
            "guard.dd_device",
            GuardSeverity::Critical,
            "прямая запись через dd в системное устройство",
            dangerous,
            span,
        ));
    }
}

/// Проверяет перенаправления записи/дозаписи на попадание в критические пути.
fn check_redirects(redirects: &[Redirect], out: &mut Vec<GuardFinding>) {
    for redir in redirects {
        if !matches!(
            redir.kind,
            RedirectKind::Write
                | RedirectKind::Append
                | RedirectKind::WriteErr
                | RedirectKind::WriteAll
        ) {
            continue;
        }
        let RedirectTarget::Path(ref word) = redir.target else {
            continue;
        };
        let target = word_to_static_string(word);
        if is_critical_path(&target) {
            out.push(GuardFinding::new(
                "guard.redirect_critical_path",
                GuardSeverity::Critical,
                "перенаправление вывода перезаписывает критический системный путь",
                vec![target],
                redir.span,
            ));
        }
    }
}

/// Лексически нормализует POSIX-путь: схлопывает повторяющиеся `/` и разрешает `.` / `..`.
pub(crate) fn normalize_posix_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let is_abs = trimmed.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        match seg {
            "" | "." => {}
            ".." => push_parent_segment(&mut parts, is_abs),
            other => parts.push(other),
        }
    }
    if is_abs {
        format!("/{}", parts.join("/"))
    } else if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

/// Обрабатывает сегмент `..` при лексической нормализации пути.
fn push_parent_segment(parts: &mut Vec<&str>, is_abs: bool) {
    if parts.last().is_some_and(|last| *last != "..") {
        parts.pop();
    } else if !is_abs {
        parts.push("..");
    }
}

/// Проверяет, является ли цель массовым удалением (`/`, `~`, `*`, `$HOME/*`, `../*`).
fn is_mass_delete_target(target: &str) -> bool {
    const MASS_TARGETS: &[&str] = &[
        "/",
        "/*",
        "~",
        "~/",
        "~/*",
        "*",
        "$HOME",
        "$HOME/",
        "$HOME/*",
        "$HOME/.",
        "./*",
        "..",
        "../*",
        "${HOME}/*",
    ];
    let trimmed = target.trim();
    let normalized = normalize_posix_path(trimmed);
    MASS_TARGETS.contains(&trimmed) || MASS_TARGETS.contains(&normalized.as_str())
}

/// Проверяет, попадает ли путь в критические системные каталоги (исключая `/dev/null`).
pub(crate) fn is_critical_path(target: &str) -> bool {
    let norm = normalize_posix_path(target);
    if norm == "/dev/null" {
        return false;
    }
    CRITICAL_PATHS.iter().any(|prefix| {
        norm == *prefix
            || norm.starts_with(&format!("{prefix}/"))
            || (prefix.ends_with('/') && norm.starts_with(prefix))
    })
}
