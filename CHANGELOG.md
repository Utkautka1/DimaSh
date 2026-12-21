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
- **Блок 2 — `dimash-eval` (`#![forbid(unsafe_code)]`, 0 внешних crate'ов, 0 паник в prod):**
  - `value/`: `EvalValue` (`Null`, `Bool`, `Int`, `Float`, `Str`, `List`, `Map`), строгие `is_truthy` и равенство без shell-магии (`"" != 0`), checked-арифметика (`DivisionByZero`, `IntegerOverflow`).
  - `error/`: коды `E0201`–`E0214`, `EvalErrorKind`, `StackFrame`, `EvalError` (`to_value` для `catch err`), `format_eval_error` поверх `dimash_syntax::SourceFile`.
  - `hooks/`: trait `EvalHooks` (`on_eval_start`, `on_eval_error`, `on_var_missing`, `strict_errors_override`, `call_external_fn`) и `NoopEvalHooks`.
  - `scope/`: `ScopeStack` (изоляция `let` по кадрам, защита глобального кадра, явный `export`/`unset`, `env_snapshot`, `env_diff`).
  - `alias/`: `AliasTable` с раскрытием только имени команды, защитой от циклов (`AliasCycleDetected`) и лимитом `MAX_ALIAS_DEPTH = 16`.
  - `func/`: `FunctionDef`, `FunctionTable`, `CallDepthGuard` с лимитом `MAX_CALL_DEPTH = 64`.
  - `executor/`: порт `CommandExecutor` (`execute`, `execute_pipeline`, `execute_legacy_sh`), `CommandRequest`, `CommandOutput`, `RedirectSpec`.
  - `expand/`: явное раскрытие без word splitting, чистый Rust glob-матчер (`*`, `?`, `[...]`) только для `WordPart::GlobPattern`, `$(cmd)` с обрезкой `\r\n` и лимитом `MAX_SUBST_BYTES = 16 МиБ`.
  - `expr/`: вычисление выражений с коротким замыканием `and`/`or`, индексацией, списками, записями и внешними вызовами через хуки.
  - `control/`: `Evaluator<E, H>`, `EvalConfig`, `ControlFlow`, строгая модель ошибок, `if/else if/else`, `for`, `while`, `match` с guard, `try/catch`, `&&`/`||` как явная обработка статуса, `Pipeline`, `Background`.
  - `legacy/`: явный мост `run_legacy_sh` к `/bin/sh -c` с пробросом только экспортированных переменных.
  - Документация `docs/eval/dimash-eval.md`, обновление `docs/architecture/{overview,uml}.md`, `docs/lua/api.md`, `docs/README.md`.
  - Тесты: 41 unit-тест и 11 интеграционных тестов (`eval_integration`).
- **Блок 3 — `dimash-runtime` (0 внешних crate'ов, изолированный `extern "C"` слой `sys/`, 0 паник в prod):**
  - `sys/`: минимальные прямые `extern "C"` привязки к системному `libc` (Linux x86_64), константы POSIX, `SigSet`/`SigAction`/`Termios`/`Winsize`, макросы `wif*`, `last_errno()`.
  - `error/`: `RuntimeError`, `RuntimeErrorKind`, стабильные POSIX-коды (`127`, `126`, `130`, `1`).
  - `path_cache/`: `PathCache` с проверкой `+x` и типа файла, пропуском прямых путей с `/`, инвалидацией по `PATH`, `mtime` каталога и `clear()`.
  - `fd/`: RAII `OwnedFd`, `pipe_cloexec()` (`pipe2` + `O_CLOEXEC`), `open_cloexec()`, `read_eintr()`, `write_all_epipe()`, `Redirect`, `FdRestoreGuard`, `count_open_fds()` (`/proc/self/fd`).
  - `process/`: `ProcessSpec`, `ExitStatus`, `ProcessOutput`, `PreparedExec` + `preopen_redirects` (0 аллокаций и паник между `fork` и `execve`), `wait_for_pid()` с retry на `EINTR`, неблокирующий `drain_pipe_pair()`.
  - `pipeline/`: `PipelineSpec`, `PipelineStage`, `PipelineResult`, `run_pipeline()` в общей группе `pgid`, закрытие лишних концов pipe в родителе, `pipefail`-агрегация и устойчивость к `EPIPE`.
  - `job/`: `Job`, `JobState`, `JobTable` (`reap_background`, `resume_fg`, `resume_bg`, `prune_done`, `parse_job_spec`), RAII `TtyGuard` (`tcsetpgrp` + `termios`).
  - `signal/`: `SignalFlags` (`AtomicBool`), `SignalController` (`SIG_IGN` для `SIGTTOU`/`SIGTTIN`/`SIGTSTP`/`SIGQUIT`/`SIGPIPE`, async-signal-safe обработчики `SIGINT`/`SIGCHLD`/`SIGWINCH`, `restore_child_defaults()`, `query_winsize()`).
  - `hooks/`: `RuntimeHooks` (`preexec`, `postexec`, `on_cd`, `has_custom_builtin`, `call_custom_builtin`), `NoopRuntimeHooks`, `ExecContext`, `PostExecContext`.
  - `builtin/`: `BuiltinRegistry`, `BuiltinEnv`/`InMemoryEnv`, `MetaPorts`/`NoopMetaPorts`, `nav.rs` (`cd`, `pwd`), `env.rs` (`export`, `unset`, `alias`, `unalias`), `jobs.rs` (`jobs`, `fg`, `bg`), `status.rs` (`exit`, `true`, `false`), `meta.rs` (`history`, `guard`, `report`, `context`).
  - Документация `docs/runtime/dimash-runtime.md`, обновление `docs/architecture/{overview,uml}.md`, `docs/lua/api.md`, `docs/README.md`.
  - Тесты: 41 unit-тест и 9 интеграционных тестов (`runtime_integration`), включая реальные 3-стадийные пайплайны, `EPIPE` (`yes | head -n 1`), редиректы и регрессионный тест отсутствия утечек `fd`.
- **Блок 4 — `dimash-data` (`#![forbid(unsafe_code)]`, 0 внешних crate'ов, 0 паник в prod):**
  - `error/`: коды `E0401`–`E0410`, `DataErrorKind`, `DataError`, `DataResult`.
  - `value/`: `DataValue` (`Null`, `Bool`, `Int`, `Float`, `String`, `Bytes`, `List`, `Record` с сохранением порядка ключей, `Table` со схемой колонок), `TableData`, безопасный доступ `a.b.c` (`get_nested_path`), детерминированное сравнение смешанных типов и `NaN` (`compare_values`).
  - `codec/`: нативный RFC 8259 JSON/JSONL парсер и сериализатор без `serde`/`serde_json` (`MAX_JSON_DEPTH = 64`, суррогатные пары UTF-16, проверка конечных float), `bytes_to_string_strict` / `bytes_to_string_lossy`, расчёт ширины Unicode/кириллицы (`display_width`, `truncate_to_width`, `pad_to_width`), `TableStyle` и `DefaultTableFormatter`.
  - `predicate/`: токенизатор, рекурсивный парсер (`or`/`and`/`not`, скобки, `==`/`!=`/`<`/`<=`/`>`/`>=`/`contains`/`starts-with`/`ends-with`, `exists`/`is-null`/`not-null`) и безопасный вычислитель без паник на `null`/смешанных типах.
  - `ops/`: встроенные операторы `op_where`, `op_select` (включая вложенные пути `a.b.c`), `op_sort` (`--desc`, детерминированный порядок), `op_take` (валидация `n >= 0`).
  - `stream/`: `DataStream::{Bytes, Value}`, `StreamLimits` (16 МиБ / 100k элементов), `read_bytes_limited` (retry на `EINTR`), `write_value_bridge` (`jsonl`/`table`, штатная обработка `EPIPE` → `BridgeWriteStatus::BrokenPipe`).
  - `hooks/`: `BridgeFormat`, `DataOperator`, `TableFormatter`, `DataHooks`, `NoopDataHooks`.
  - Документация `docs/data/dimash-data.md`, обновление `docs/architecture/{overview,uml}.md`, `docs/lua/api.md`, `docs/README.md`.
  - Тесты: 47 unit-тестов и 8 интеграционных тестов (`data_integration`).
