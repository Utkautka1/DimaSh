# Changelog

Все заметные изменения в проекте `dimash` фиксируются в этом файле.
Формат основан на [Keep a Changelog](https://keepachangelog.com/ru/1.1.0/), коммиты следуют Conventional Commits.

## [Unreleased]

## [0.6.2] - 2026-12-30

### Fixed
- **Раскрытие `~/` в пути команды (`path_cache`):** при запуске команд вида `~/.local/bin/dimaster` ведущая тильда корректно раскрывается в `$HOME` (`35b42fd`).
- **Перерисовка вставленной команды (`editor`):** перед выполнением команды редактор строки всегда перерисовывает введённый текст (`state.buffer.move_end(); redraw(...)`), чтобы строка после `→` не оставалась пустой при вставке с переносом строки (`ffc8627`).

## [0.6.1] - 2026-12-30

### Added
- **Живая перекраска от `theme.json`:** `EcosystemTheme::to_color_theme()` подключён к `Highlighter` и встроенному fallback-промпту `format_colored_default_prompt` (цвета обновляются при смене скина в `DimaSter`).
- **Общая палитра CLI-утилит:** автоматический экспорт `FZF_DEFAULT_OPTS` из `theme.json` в интерактивных сессиях (если переменная не задана пользователем).
- **Алиас `dimash doctor [--json]`:** делегирует диагностику в `dimaster doctor`.
- **CI и релизы:** добавлены `perf-smoke` (`cold_start` и `max_rss`) в `.github/workflows/ci.yml`, скрипт проверки перед тегом [`scripts/release.sh`](scripts/release.sh) и опциональное авто-зеркалирование релизов на Gitea.
- **Витрина:** добавлена аватарка проекта [`docs/assets/avatar.png`](docs/assets/avatar.png) в `README.md` и `README.ru.md`.

### Performance
- Свежие замеры (`--release`, `lto = "fat"`, `target-cpu=native`): `cold_start` **`0.848 ms`** (p95 `0.969 ms`), `printf | wc -l` **`1.908 ms`**, `seq 50k | grep -c 42` **`2.414 ms`**, idle REPL **`RSS 4.11 MB / PSS 1.93 MB / Private_Dirty 0.47 MB`** (#1 среди `sh`, `bash`, `zsh`, `fish`).

## [0.6.0] - 2026-12-30

### Added
- Чтение единой темы `~/.local/state/dimas/theme.json` (схема `version: 1`, 0 внешних крейтов, кэш по `mtime`) и модуль `theme` в `DIMASTER_CAPS`.
- Подкоманда `dimash guard check [--json] "<команда>"` для статического анализа AST-guard без запуска команды.
- Обновлена документация контракта экосистемы [`docs/ecosystem.md`](docs/ecosystem.md).

### Fixed
- Убрана лишняя markdown-разметка ссылок внутри bash-блоков установки в `README.ru.md`.

### Added
- **Экосистема `dimash` ↔ `dimaster` (`dimash-cli` / `dimash-lua`):**
  - Единый слабосвязанный слой обнаружения возможностей [`crates/dimash-cli/src/ecosystem/`](crates/dimash-cli/src/ecosystem/) (`EcosystemCaps`): однократный поиск `dimaster` только в интерактивном REPL (нулевой overhead в `-c`, скриптах и `--no-config`), экспорт `DIMASTER_SHELL=dimash` и `DIMASTER_CAPS`.
  - Lua API `dimash.ecosystem` (`enabled`, `dimaster_bin`, `trash_policy`, `modules.*`, `fallbacks.*`) в [`crates/dimash-lua/src/api/ecosystem.rs`](crates/dimash-lua/src/api/ecosystem.rs).
  - Интеграция подкоманд `dimaster`: `jump` для `z` (с fallback на `resolve_z_target`), `view` для интерактивного вывода `data`, подсказки `trash` при опасном `rm`, обёртки `find`/`search`/`tree`/`list`/`show`/`changes`/`pack`/`unpack`/`docker`/`top`/`icat`, а также `OSC 8` (`hyperlink_seq`).
  - Контракт взаимодействия зафиксирован в [`docs/ecosystem.md`](docs/ecosystem.md).
- **Interactive UX (`dimash-cli` / `dimash-line`):**
  - Подсветка синтаксиса в реальном времени (`Highlighter`), подчёркивание существующих путей, ghost-подсказки из истории (`→` целиком, `Alt-→` / `Alt-F` по слову), интерактивный поиск `Ctrl-R` (`IncrementalSearch`) и встроенный `z` (frecency) поверх `history.jsonl`.
  - Авто-украшение CLI-команд в интерактивном REPL ([`wiring/pretty.rs`](crates/dimash-cli/src/wiring/pretty.rs)): `ls`/`tree` (`eza --icons=auto --group-directories-first --hyperlink`), `cat`/`less`/`man` (`bat`), `git -c color.ui=auto`, `vim`/`nvim`/`hx`/`helix`/`lazygit`/`lazydocker`/`k9s`/`btop`/`htop`/`yazi` (`COLORTERM=truecolor`, fallback `vim→nvim`, `hx↔helix`), `python→python3`, `pytest`/`rg`/`fd`/`grep`/`diff`/`dmesg`/`ip`/`jq`, `df -h`/`free -h`, `nano` (`DIMASTER_COLOR_NANO`).
  - 35+ Fish-аббревиатур (`abbr`) для Git, Docker, Cargo, Kubernetes, Python, Helix и TUI-инструментов.
  - Интеграция с DimaSter: нативный pill-промпт (`dimaster prompt --shell fish --status --duration`), `OSC 7` (cwd с percent-encoding), `OSC 8` (`file://`), `OSC 133/633`, `DIMASTER_STARTUP_FETCH` (с `SHELL=<dimash>`).
  - Поддержка стандартных флагов IDE/редакторов: `-l`, `--login`, `-i`, `--interactive`, `--norc`, `-f`, `--`, `-lc`, `-ilc`, `-ic`, `-il`, `-li`, `-flc`.
  - Профессиональный установщик [`scripts/install.sh`](scripts/install.sh) с `--set-default`, `--from-source`, SHA-256 и `--uninstall`, а также авторелиз [`.github/workflows/release.yml`](.github/workflows/release.yml) по тегу `v*`.
  - Расширенный бенчмарк [`scripts/bench-shells.sh`](scripts/bench-shells.sh): добавлены `warm_start`, `heavy_pipeline` (50k строк) и `heavy_script` (40 переменных + `if`).
  - Чистые изолированные скриншоты (`docs/assets/screenshot-main.png`, `screenshot-tree.png`, `screenshot-search.png`) и реальный `docs/assets/demo.gif` без личных данных.

### Fixed
- **REPL (`dimash-cli` / `dimash-line`):**
  - `open_dimaster_history` и `record_dimaster_history` теперь получают путь к `dimaster` из `EcosystemCaps` вместо жёсткого `Command::new("dimaster")` — нативный TUI истории (`dimaster history`, аналог Atuin) снова открывается и записывает команды даже без `~/.local/bin` в `$PATH`.
  - `visible_ansi_width` корректно пропускает `OSC`-последовательности (`\x1b]...\x07` и `\x1b]...\x1b\\`) и `CSI` с любым завершающим символом `@..=~`, чтобы ширина промпта не сбивала расчёт переноса строк.
  - Перед отправкой многострочной или перенесённой команды курсор автоматически переводится в конец буфера с перерисовкой, чтобы вывод команды не затирал нижние строки введённой команды.
  - Перерисовка строки `format_redraw_frame_with_cols` учитывает soft-wrap по реальной ширине терминала (`window_size().ws_col`) через `visual_pos`: устранено вертикальное дублирование строк промпта при вводе длинных команд, переносящихся на следующую строку.
  - `run_dimaster_prompt` использует путь из `EcosystemCaps` (с проверкой `EcosystemModule::Prompt`), а `find_dimaster_bin` дополнительно проверяет `~/.local/bin/dimaster`, если каталог не добавлен в `$PATH`: нативный промпт `dimaster prompt` снова отображается в `dimash`.
  - Временно восстанавливается cooked mode терминала (`BRACKETED_PASTE_DISABLE` + `RawModeGuard::restore`) на время выполнения команды, с повторным входом через `RawModeGuard::reenter()` перед следующим промптом: устранены «лесенка»/склейка вывода команд (`OPOST`) и перехват `Ctrl-C`/`Ctrl-Z`.
  - После нажатия `Enter` выводится `\r\n` (а на `Ctrl-C` — `^C\r\n`, на EOF — `\r\n`), благодаря чему `cd` и другие тихие команды остаются в истории экрана над новым промптом.
  - **DimaSter History (аналог Atuin):** при нажатии `Up` или `Ctrl-R` в REPL открывается нативный TUI `dimaster history search` (с возвратом выбора `__DIMASTER_RUN__:` / `__DIMASTER_EDIT__:`, записью команд через `dimaster history record` и автоматическим fallback на встроенную историю, если `dimaster` не установлен).
  - Ghost-подсказки (`autosuggest_suffix` и `format_redraw_frame`) игнорируют многострочные записи истории (`\n`/`\r`), чтобы при вводе префикса (`ls`) серая подсказка не переносила вторую строку без `\r` и не оставляла «хвосты» выше нового промпта.
  - Перерисовка строки `format_redraw_frame` отслеживает строку курсора при многострочном вводе/вставке, поднимается к началу блока (`\x1b[NA`) и очищает его (`\r\x1b[J`) вместо `\r\x1b[2K` — устранено дублирование строк и смещение курсора при bracketed paste нескольких команд.
  - Перерисовка строки `format_redraw_frame` возвращает курсор терминала на реальную позицию в буфере (`\x1b[{back}D`) и поддерживает `MoveWordLeft`/`MoveWordRight` (`Alt-B`/`Alt-F`).
  - Исправлено завершение REPL по builtin `exit`: `ProcessExecutor` хранит отдельный `session_exit_status`, чтобы `dimash-eval` не «съедал» запрос на выход раньше `ShellSession`.
  - `default_prompt` показывает полный путь с сокращением `$HOME` до `~` вместо только имени последней папки.
- **Runtime (`dimash-runtime`):**
  - `TtyGuard::acquire` корректно возвращает неактивный охранник на `ENOTTY`, а `enable_job_control` переиспользует `saved_termios` и пропускает `tcsetattr`, если `ICANON | ECHO | ISIG` уже включены (устраняет `EIO (errno=5)` и лишние сисколлы).
  - `drain_process` использует блокирующий `waitpid(WUNTRACED)` при отсутствии captured pipe и спин-бэкофф вместо постоянной задержки `200 мкс`.
- **Производительность (`dimash-cli` / `dimash-eval` / `dimash-runtime`):**
  - Добавлена встроенная команда `printf` ([`builtin/printf.rs`](crates/dimash-runtime/src/builtin/printf.rs)) с поддержкой `%s`, `%d`, `%i`, `%x`, `%X`, `%c`, `%%` и `\n`/`\r`/`\t`/`\0`/`\\`/`\xHH`, а также inline-путь для первой стадии конвейера (`PipelineSpec::inline_stdin`, без лишнего `fork`+`execve`).
  - Добавлен честный стресс-тест [`scripts/bench-stress.sh`](scripts/bench-stress.sh) (100 `printf`, 400/1000 переменных, `seq 200k | grep -c`, 3-ступенчатый конвейер): на `printf_100` `dimash` **1.26 ms** (в **2.7×** быстрее `sh`/`bash`/`zsh`), на `script_1000_vars` — **7.45 ms** (#1), на `pipe_200k` — **7.35 ms** (#1).
  - В `[profile.release]` включён `lto = "fat"` вместо `lto = "thin"`.
  - Добавлен zero-alloc fast path `fast_stateless_builtin` для `true`/`false` и пропуск `state_diff` (`before_env`/`after_env`) для read-only builtin-команд (`builtin_mutates_state`).
  - Добавлен метод `CommandExecutor::needs_env`, позволяющий не собирать `env_snapshot` на каждый вызов `true`/`false` при отсутствии `env_overrides` и пользовательских Lua-переопределений.
  - На `heavy400` (400 переменных + `if`): **`17.81 ms` → `2.15 ms`** (**8.27× быстрее**; обгоняет `zsh` `2.99 ms`, `sh` `3.00 ms`, `bash` `3.20 ms` и `fish` `4.63 ms`). На `heavy40`: **`2.78 ms` → `1.09 ms`**.
  - В неинтерактивных режимах (`-c`, скрипт) отключена запись `history.jsonl` на диск (история пишется только в REPL).
  - При `--no-config` не читается `trusted-projects.json` и не обходятся 32 родительские директории в поисках маркеров проекта.
  - На release-бенчмарках (50 прогонов): `cold_start` `1.27 ms` (p95 `1.41 ms`), `echo_pipeline` `3.37 ms` (p95 `3.46 ms`, быстрее `sh`/`bash`/`zsh`/`fish`), `branch_and_var` `1.24 ms` (p95 `1.33 ms`), `VmRSS` `3.54 MB`.

### Added
- **Бенчмарки сравнения shell:** добавлен скрипт [`scripts/bench-shells.sh`](scripts/bench-shells.sh) и таблица замеров против `sh`, `bash`, `zsh`, `fish` и `VmRSS` в [`docs/cli.md`](docs/cli.md).

### Added
- **Блок 9 — `dimash-cli`:** добавлены режимы `-c`, скрипт с позиционными аргументами, `--check`, `--no-config`, `--help` и `--version`; REPL подключает evaluator, guard, историю, Lua prompt/keymap/completion и runtime. Добавлена команда `data` с JSON-кодеком, операторами `where`/`select`/`sort`/`take` и Lua custom operator. Реализованы POSIX-статусы, foreground/background job control (`Ctrl-Z`, `jobs`, `fg`, `bg`) и E2E-проверки кавычек, пайпов, редиректов, скриптов, сигналов и битого UTF-8. Подробности — [`docs/cli.md`](docs/cli.md).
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
- **Блок 5 — `dimash-context` (`#![forbid(unsafe_code)]`, 0 внешних crate'ов, 0 паник в prod):**
  - `error/`: коды `E0501`–`E0508`, `ContextErrorKind`, `ContextError`, `ContextResult`.
  - `detect/`: восходящий поиск маркеров проекта с защитой от циклов симлинков (`canonicalize` + `HashSet`) и лимитом `max_depth`, детект по `DIMASH_ENV`/`KUBECONFIG` и SSH-сессии.
  - `profile/`: `ContextProfile`, `ProfileSource` (`Global < UserLua < TrustedProject < SessionOverride`), `merge_profiles`, `ContextManager` и `format_context_summary`.
  - `trust/`: нативный SHA-256 по FIPS 180-4 (`sha256_bytes`, `sha256_hex`), fail-safe `TrustStore` (`allow`/`revoke`/`list`/`check`/`require_trusted`), length-prefixed формат, строгий парсинг, проверка `is_file()` + лимит 16 МиБ, атомарная запись с правами `0600` и RAII-очисткой временного файла.
  - `guard/`: `GuardMode` (`Off`/`Warn`/`Block`), `ConfirmPrompter`, статический обход всего AST (включая `Pipeline`, `List`, `If`, `For`, `While`, `Match`, `TryCatch`, рекурсивный `CmdSubst` с лимитами глубины `MAX_GUARD_DEPTH = 32` и числа находок `MAX_GUARD_FINDINGS = 256`), нормализация POSIX-путей, правила `guard.mass_delete`, `guard.critical_path`, `guard.dd_device`, `guard.redirect_critical_path` (включая `2>`), `guard.prod_destructive` (включая `/bin/rm` и `mkfs.*`).
  - `hooks/`: `ContextDetector`, `GuardRule`, `ContextHooks`, `NoopContextHooks`.
  - Документация `docs/context/dimash-context.md`; тесты: 5 unit + 10 интеграционных тестов (`context_integration`), включая векторы NIST FIPS 180-4 и цикл симлинков.
- **Блок 6 — `dimash-history` (`#![forbid(unsafe_code)]`, 0 внешних crate'ов, переиспользует JSON/JSONL-кодек `dimash-data`):**
  - `error/`: коды `E0601`–`E0607`, `HistoryErrorKind`, `HistoryError`, `HistoryResult`.
  - `model/`: `HistoryEntry`, проверяемое преобразование `u64 -> i64` (`try_to_data_value`), сериализация JSONL через `dimash-data`.
  - `store/`: append-only JSONL с правами `0600` при создании (`OpenOptionsExt::mode`), `create_new` + `sync_all` + `TempCleanupGuard`, потоковый `load()` с лимитом длины строки `MAX_LINE_BYTES = 1 МиБ`, восстановление после повреждённых строк и битого UTF-8, ленивая ротация по `cached_count`.
  - `search/`: `StatusFilter`, `SearchQuery`, Unicode-безопасный префиксный/подстрочный поиск и комбинированные фильтры.
  - `snapshot/`: `IncidentSnapshot`, `EnvDiff` с маскированием секретов (`MASKED_VALUE`, `*TOKEN*`, `*SECRET*`, `*PASSWORD*`, `*KEY*` + кастомные паттерны), `TailRingBuffer` с обрезкой строго по границам UTF-8, `SnapshotStore` с лимитом размера файла и ротацией по `max_count`/`max_total_bytes`.
  - `export/`: экспорт инцидента в pretty JSON и Markdown с однопроходным рендером шаблонов.
  - `hooks/`: `HistoryFilter`, `SnapshotPolicy`, `HistoryHooks`, `NoopHistoryHooks`.
  - Документация `docs/history/dimash-history.md`; тесты: 18 unit + 9 интеграционных тестов (`history_integration`).
- **Блок 7 — `dimash-line` (0 внешних crate'ов, изолированный слой `termios`/`winsize` с `// SAFETY:`):**
  - `error/`: коды `E0701`–`E0706`, `LineError`, `LineResult`.
  - `terminal/`: `sys.rs` (изолированный `extern "C"` для `termios`/`ioctl(TIOCGWINSZ)`/`read`/`isatty`), mockable `TerminalBackend`, RAII `RawModeGuard`, `KeyDecoder` (escape-последовательности, Ctrl/Alt, UTF-8, bracketed paste, `EINTR` retry), `DiffRenderer`.
  - `buffer/`: `LineBuffer` (курсор на границах UTF-8, движение/удаление по словам и строкам, многострочность по `ParseStatus::Incomplete`, безопасный `insert_paste` без автозапуска).
  - `keymap/`: полная `emacs`-раскладка (`Ctrl-A/E/W/U/K/L/C/D/R`, `Alt-B/F`) и переключаемый `vi`-режим (`Normal`/`Insert`).
  - `highlight/`: подсветка через `dimash_syntax::tokenize_lossy` + AST-риски `dimash_context::GuardEngine` (`Style::GuardRisk`), настраиваемая `ColorTheme`.
  - `completion/`: пути, исполняемые файлы, декларативные флаги/подкоманды, `CompletionMenu`, жёсткий таймаут через `mpsc::recv_timeout` с fallback.
  - `prompt/`: встроенный промпт и `PromptEngine` с жёстким таймаутом и fallback.
  - `search_ui/`: `HistoryNavigator` (Up/Down) и `IncrementalSearch` (`Ctrl-R` + фильтры `context`/`StatusFilter`).
  - `hooks/`: `PromptProvider`, `CompletionProvider`, `HighlightTheme`, `KeymapHook`, `LineHooks`, `NoopLineHooks`.
  - Документация `docs/line/dimash-line.md`; тесты: 13 unit + 4 интеграционных теста (`line_integration`) + бенчмарк `bench_render_highlight` (1000 итераций `highlight` + `GuardEngine` + `DiffRenderer`: `p95 = 29.4 мкс` в debug и `p95 = 3.4 мкс` в release, при бюджете ≤ 2 мс).

### Fixed
- **`dimash-syntax`:** исправлена реконструкция пробелов внутри `$(...)` (`collect_cmd_subst` теперь ставит пробел только при байтовом зазоре между токенами вместо ошибочной эвристики перед `Minus`) и добавлен `parse_arg_word` для ключевых слов в позиции аргумента команды (например, `dd if=/dev/zero of=/dev/sda`).

### Added
- Добавлен crate `dimash-lua` с нативной bytecode-VM, watchdog, cycle collector, bridge, соседним `require` и TrustStore-проверкой project modules. Реализованы `dimash.*` namespaces и адаптеры syntax/eval/runtime/data/context/history/line.
- Добавлены unit и интеграционные тесты Lua VM, всех групп callback, циклов GC/bridge, TrustStore, `require` и watchdog; добавлен microbenchmark холодного VM и кэшированного hook.

### Fixed
- Парсер Lua пропускает разделительные `;` в блоках.
- Загрузчик сверяет SHA-256 тех же байтов проектного Lua, которые затем исполняет.
