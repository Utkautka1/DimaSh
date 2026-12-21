//! Подсветка синтаксиса в реальном времени и рисков `AST-guard`.
//!
//! [`Highlighter`] использует [`dimash_syntax::tokenize_lossy`] для устойчивого
//! разбора даже незавершённой строки, отличает известные команды от неизвестных
//! через предикат резолвера и накладывает спаны риска от
//! [`dimash_context::GuardEngine`].

use dimash_context::GuardEngine;
use dimash_syntax::{Span, Token, TokenKind, tokenize_lossy};

/// Логический стиль подсветки фрагмента командной строки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    /// Обычный текст / аргумент.
    Plain,
    /// Существующая команда (builtin или найденная в `PATH`).
    ValidCommand,
    /// Неизвестная команда.
    UnknownCommand,
    /// Строка в кавычках или raw-строка.
    String,
    /// Оператор (`|`, `&&`, `||`, `;`, редирект).
    Operator,
    /// Ключевое слово языка (`if`, `for`, `let`, ...).
    Keyword,
    /// Комментарий `# ...`.
    Comment,
    /// Подстановка переменной `$VAR`.
    Variable,
    /// Риск, обнаруженный анализатором `dimash-context::GuardEngine`.
    GuardRisk,
}

/// Окрашенный байтовый диапазон исходной строки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSpan {
    /// Байтовый диапазон `[start, end)` в исходной строке.
    pub span: Span,
    /// Назначенный стиль отображения.
    pub style: Style,
}

/// Настраиваемая палитра ANSI-кодов для каждого [`Style`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorTheme {
    /// ANSI SGR для известной команды.
    pub valid_command: String,
    /// ANSI SGR для неизвестной команды.
    pub unknown_command: String,
    /// ANSI SGR для строк и кавычек.
    pub string: String,
    /// ANSI SGR для операторов.
    pub operator: String,
    /// ANSI SGR для ключевых слов.
    pub keyword: String,
    /// ANSI SGR для комментариев.
    pub comment: String,
    /// ANSI SGR для переменных.
    pub variable: String,
    /// ANSI SGR для опасных фрагментов `guard`.
    pub guard_risk: String,
}

impl Default for ColorTheme {
    fn default() -> Self {
        Self {
            valid_command: "\x1b[32m".to_string(),
            unknown_command: "\x1b[31m".to_string(),
            string: "\x1b[33m".to_string(),
            operator: "\x1b[36m".to_string(),
            keyword: "\x1b[35m".to_string(),
            comment: "\x1b[90m".to_string(),
            variable: "\x1b[34m".to_string(),
            guard_risk: "\x1b[1;37;41m".to_string(),
        }
    }
}

impl ColorTheme {
    /// Возвращает ANSI SGR-последовательность для заданного стиля.
    pub fn ansi_for(&self, style: Style) -> &str {
        match style {
            Style::Plain => "",
            Style::ValidCommand => &self.valid_command,
            Style::UnknownCommand => &self.unknown_command,
            Style::String => &self.string,
            Style::Operator => &self.operator,
            Style::Keyword => &self.keyword,
            Style::Comment => &self.comment,
            Style::Variable => &self.variable,
            Style::GuardRisk => &self.guard_risk,
        }
    }
}

/// Анализатор подсветки строки с поддержкой темы и проверки рисков `GuardEngine`.
pub struct Highlighter {
    theme: ColorTheme,
}

impl Default for Highlighter {
    fn default() -> Self {
        Self::new(ColorTheme::default())
    }
}

impl Highlighter {
    /// Создаёт подсветчик с заданной темой.
    pub const fn new(theme: ColorTheme) -> Self {
        Self { theme }
    }

    /// Возвращает активную тему подсветки.
    pub const fn theme(&self) -> &ColorTheme {
        &self.theme
    }

    /// Заменяет тему подсветки.
    pub fn set_theme(&mut self, theme: ColorTheme) {
        self.theme = theme;
    }

    /// Вычисляет спаны подсветки и накладывает находки `guard`, если он передан.
    pub fn highlight<F>(
        &self,
        input: &str,
        guard: Option<&GuardEngine>,
        is_prod: bool,
        mut is_known_command: F,
    ) -> Vec<HighlightSpan>
    where
        F: FnMut(&str) -> bool,
    {
        let tokens = tokenize_lossy(input);
        let mut spans = classify_tokens(&tokens, &mut is_known_command);
        if let Some(engine) = guard {
            apply_guard_spans(&mut spans, input, engine, is_prod);
        }
        spans
    }

    /// Рендерит исходную строку с ANSI-последовательностями согласно `spans`.
    pub fn render_ansi(&self, input: &str, spans: &[HighlightSpan]) -> String {
        let mut out = String::with_capacity(input.len() + spans.len() * 10);
        let mut pos = 0;
        for item in spans {
            let start = item.span.start.min(input.len());
            let end = item.span.end.min(input.len());
            if start < pos || end <= start {
                continue;
            }
            if start > pos {
                out.push_str(&input[pos..start]);
            }
            let code = self.theme.ansi_for(item.style);
            if code.is_empty() {
                out.push_str(&input[start..end]);
            } else {
                out.push_str(code);
                out.push_str(&input[start..end]);
                out.push_str("\x1b[0m");
            }
            pos = end;
        }
        if pos < input.len() {
            out.push_str(&input[pos..]);
        }
        out
    }
}

fn classify_tokens<F>(tokens: &[Token], is_known_command: &mut F) -> Vec<HighlightSpan>
where
    F: FnMut(&str) -> bool,
{
    let mut out = Vec::new();
    let mut expect_cmd = true;
    for tok in tokens {
        if matches!(tok.kind, TokenKind::Eof) {
            break;
        }
        let style = token_style(&tok.kind, expect_cmd, is_known_command);
        expect_cmd = tok.kind.is_command_terminator();
        out.push(HighlightSpan {
            span: tok.span,
            style,
        });
    }
    out
}

fn token_style<F>(kind: &TokenKind, expect_cmd: bool, is_known_command: &mut F) -> Style
where
    F: FnMut(&str) -> bool,
{
    match kind {
        TokenKind::Word(word) if expect_cmd => {
            if is_known_command(word) {
                Style::ValidCommand
            } else {
                Style::UnknownCommand
            }
        }
        TokenKind::SingleQuoted(_) | TokenKind::DoubleQuoted(_) | TokenKind::RawString(_) => {
            Style::String
        }
        TokenKind::Comment(_) => Style::Comment,
        TokenKind::Var(_) | TokenKind::Dollar | TokenKind::DollarLParen => Style::Variable,
        TokenKind::Pipe
        | TokenKind::Semicolon
        | TokenKind::AndAnd
        | TokenKind::OrOr
        | TokenKind::Amp
        | TokenKind::Gt
        | TokenKind::GtGt
        | TokenKind::Lt
        | TokenKind::TwoGt
        | TokenKind::TwoGtAmpOne
        | TokenKind::AmpGt => Style::Operator,
        _ if is_keyword(kind) => Style::Keyword,
        _ => Style::Plain,
    }
}

const fn is_keyword(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::If
            | TokenKind::Else
            | TokenKind::For
            | TokenKind::In
            | TokenKind::While
            | TokenKind::Match
            | TokenKind::Fn
            | TokenKind::Let
            | TokenKind::Export
            | TokenKind::Try
            | TokenKind::Catch
            | TokenKind::Or
            | TokenKind::And
            | TokenKind::Not
            | TokenKind::Return
            | TokenKind::Break
            | TokenKind::Continue
            | TokenKind::True
            | TokenKind::False
    )
}

fn apply_guard_spans(
    spans: &mut [HighlightSpan],
    input: &str,
    engine: &GuardEngine,
    is_prod: bool,
) {
    let findings = engine.check_source(input, is_prod);
    for finding in findings {
        for item in spans.iter_mut() {
            let overlaps = item.span.start < finding.span.end && item.span.end > finding.span.start;
            if overlaps {
                item.style = Style::GuardRisk;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_commands_strings_operators_comments_and_guard_risk() {
        let hl = Highlighter::default();
        let spans = hl.highlight("echo \"hi\" | badcmd # note", None, false, |cmd| {
            cmd == "echo"
        });
        let styles: Vec<Style> = spans.iter().map(|s| s.style).collect();
        assert!(styles.contains(&Style::ValidCommand));
        assert!(styles.contains(&Style::UnknownCommand));
        assert!(styles.contains(&Style::String));
        assert!(styles.contains(&Style::Operator));
        assert!(styles.contains(&Style::Comment));

        let guard = GuardEngine::default();
        let risky = hl.highlight("rm -rf /", Some(&guard), false, |_| true);
        assert!(risky.iter().any(|s| s.style == Style::GuardRisk));
    }
}
