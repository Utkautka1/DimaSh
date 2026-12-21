# Changelog

Все заметные изменения в проекте `dimash` фиксируются в этом файле.
Формат основан на [Keep a Changelog](https://keepachangelog.com/ru/1.1.0/), коммиты следуют Conventional Commits.

## [Unreleased]

### Added
- **Блок 0 — Фундамент workspace и CI:**
  - Корневой `Cargo.toml` (`resolver = "2"`, `edition = "2024"`, `rust-version = "1.85"`).
  - Строгие workspace-линты: `missing_docs = "warn"`, `clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"`, `clippy::panic = "deny"`, `clippy::dbg_macro = "deny"`, `clippy::unimplemented = "deny"`.
  - GitHub Actions workflow `.github/workflows/ci.yml` (`cargo fmt --check`, `cargo clippy`, `cargo test`, `cargo doc`).
  - Каркас `README.md`, `README.ru.md`, `CHANGELOG.md` и подробная документация для разработчиков и ИИ-агентов в `docs/` (`README.md`, `architecture/overview.md`, `architecture/uml.md`, `syntax/dimash-syntax.md`, `lua/api.md`).
- **Блок 1 — `dimash-syntax` (`#![forbid(unsafe_code)]`, 0 внешних crate'ов, 0 паник):**
  - `span/`: `SourceId`, `Span`, `LineCol`, `SourceFile`, `SourceMap` с поддержкой LF/CRLF и UTF-8.
  - `token/`: `Token`, `TokenKind`, `DoubleQuotePart`, распознавание ключевых слов и терминаторов команд.
  - `lexer/`: безопасный UTF-8 курсор, строки `'...'`, `"..."` (с интерполяцией `$var`, `${var}`, `$(cmd)` и escape), raw-строки `r'...'`/`r#"..."#`, многосимвольные операторы, редиректы, glob-паттерны, режимы `Strict` и `Lossy` (для подсветки в `dimash-line`).
  - `ast/`: типизированное AST (`Program`, `Block`, `Stmt`, `Command`, `Pipeline`, `ListStmt`, `IfStmt`, `ForStmt`, `WhileStmt`, `MatchStmt`, `FnDef`, `LetStmt`, `ExportStmt`, `TryCatchStmt`, `Expr`, `WordExpr`, `WordPart`, `Redirect`).
  - `parser/`: рекурсивный спуск с Pratt-парсером выражений, лимитом `MAX_PARSE_DEPTH = 64`, `ParseStatus::Incomplete`, синхронизацией ошибок и сборкой `WordExpr` без неявного word splitting.
  - `diagnostics/`: коды `E0101`–`E0109`, `Severity`, `Diagnostic`, `DiagnosticLabel`, `format_diagnostic`, `HintProvider` и `DefaultHintProvider` (точка кастомизации из Lua).
  - Тесты: 30 unit-тестов и 8 интеграционных тестов (`syntax_integration`).
- **Архитектурное решение по `dimash-lua`:** зафиксирована **нативная Lua bytecode-VM с нуля на чистом Rust** (100% без внешних библиотек, `#![forbid(unsafe_code)]`).
