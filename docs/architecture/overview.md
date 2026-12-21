# Архитектура workspace `dimash`

Документ описывает целевую архитектуру командного интерпретатора **`dimash`**, границы между крейтами, поток данных, политику безопасности (`unsafe` и лимиты), правила линтинга, CI и пошаговые рецепты расширения.

> **Текущее состояние репозитория:** в корневом [`../../Cargo.toml`](../../Cargo.toml) подключены крейты `crates/dimash-syntax` (Блок 1), `crates/dimash-eval` (Блок 2), `crates/dimash-runtime` (Блок 3), `crates/dimash-data` (Блок 4), `crates/dimash-context` (Блок 5), `crates/dimash-history` (Блок 6) и `crates/dimash-line` (Блок 7). `dimash-lua` подключён как нативная Rust bytecode-VM; подробности реализации и текущие ограничения см. в [`../lua/dimash-lua.md`](../lua/dimash-lua.md). `dimash-cli` остаётся целевой архитектурой.

---

## 1. Цели, принципы и не-цели (v1.0)

### Цели

- **Быстрый и самостоятельный бинарник для Linux:** пригодный для интерактивной работы (REPL) и исполнения скриптов.
- **Явная семантика языка:** отказ от исторических «магических» правил `bash`/`zsh` — никакого неявного word splitting и неожиданного globbing.
- **Строгая модель ошибок:** ненулевой код возврата по умолчанию прерывает выполнение блока/скрипта, если сбой не перехвачен явно (`try/catch`, `or`, проверка статуса).
- **Изоляция состояния:** лексические/блочные области видимости; локальные переменные не утекают без явного `export`.
- **Предсказуемые процессы, сигналы и `fd`:** явные группы процессов (`pgid`), корректная передача foreground TTY, закрытие лишних pipe-дескрипторов.
- **Гибридные пайплайны:** классический поток байт (`Bytes`) и структурированные данные (`Value`).
- **Контексты и безопасность:** trust/allowlist для локальных проектных конфигов + статический AST-guard до запуска команд.
- **Наблюдаемость и восстановление:** история с метаданными и снапшоты падений («чёрный ящик») с жёсткими лимитами размера.
- **Полная кастомизация через Lua:** поведение всех подсистем настраивается и расширяется через Lua API без искусственной песочницы.

### Не-цели (v1.0)

- 100% эмуляция legacy-quirks `bash`, `zsh`, `fish` (для совместимости предусмотрен **явный** мост к внешнему `/bin/sh`).
- Встроенный GUI/рендерер или внешние экосистемные протоколы.
- Зависимость от сторонних crate'ов из `crates.io` (только `std` и минимальные прямые `extern "C"` привязки там, где без них невозможна работа с ОС).

### Нефункциональные цели (NFR)

| Метрика | Целевой порог | Как измеряется |
| --- | --- | --- |
| Холодный старт (`dimash -c 'true'`) | ≤ 5–10 мс *(≤ 10 мс по `TZ.md`, жёсткий ориентир ≤ 5 мс в `TODO.md`)* | `hyperfine` / интеграционный тест |
| Отклик ввода (интерактивный режим) | ≤ 2 мс (p95) | Бенчмарк рендера/подсветки `dimash-line` |
| Память в простое | ≤ 10–15 МБ RSS *(≤ 15 МБ по `TZ.md`, ориентир ≤ 10 МБ в `TODO.md`)* | `/proc/<pid>/status` (`VmRSS`) |
| Устойчивость | 0 паник на битом UTF-8, `EPIPE`, `EINTR`, глубокой рекурсии | Unit/integration/regression тесты |

---

## 2. DAG зависимостей крейтов

Архитектура разбита на **8 функциональных крейтов + `dimash-lua`** (всего 9 крейтов в целевом workspace). Зависимости образуют строгий ациклический граф (DAG): нижние слои ничего не знают о верхних, а циклы запрещены.

```mermaid
graph TD
    syntax["dimash-syntax (forbid unsafe)"]
    eval["dimash-eval (forbid unsafe)"]
    context["dimash-context (forbid unsafe)"]
    data["dimash-data (forbid unsafe)"]
    runtime["dimash-runtime (isolated unsafe/FFI)"]
    history["dimash-history (forbid unsafe*)"]
    line["dimash-line (minimal termios FFI)"]
    lua["dimash-lua (backend TBD)"]
    cli["dimash-cli (binary entrypoint)"]

    syntax --> eval
    syntax --> context
    syntax --> data
    syntax --> line

    eval --> runtime
    context --> runtime
    data --> runtime

    context --> line
    history --> line

    syntax --> lua
    eval --> lua
    context --> lua
    data --> lua
    runtime --> lua
    history --> lua
    line --> lua

    syntax --> cli
    eval --> cli
    context --> cli
    data --> cli
    runtime --> cli
    history --> cli
    line --> cli
    lua --> cli
```

> **Правило разрыва зависимостей:** `dimash-eval` **не** запускает процессы напрямую, а `dimash-runtime` **не** знает внутренних структур `dimash-history` или `dimash-line`. Связывание через trait-порты выполняется в `dimash-cli/src/wiring/` (и при подключении скриптов — в `dimash-lua/src/api/`).

---

## 3. Таблица крейтов workspace

| Крейт | Этап | Статус | Ответственность | `unsafe`-политика | Внутренние зависимости | Точка расширения Lua |
| --- | --- | --- | --- | --- | --- | --- |
| `dimash-syntax` | `v0.1`→`v0.2` | Реализован | Лексер, парсер, AST с `Span`, диагностика ошибок (`E0101`–`E0109`), `Incomplete` для многострочного ввода | `#![forbid(unsafe_code)]` | Нет (только `std`) | `HintProvider`, read-only доступ к AST и диагностике |
| `dimash-eval` | `v0.2` | Реализован | Вычислитель выражений, `ScopeStack`, явное раскрытие `$var`/`$(cmd)`/glob, control flow, строгие ошибки (`E0201`–`E0214`), лимиты рекурсии и алиасов, мост к `/bin/sh` | `#![forbid(unsafe_code)]` | `dimash-syntax` | `EvalHooks` (`on_eval_start`, `on_eval_error`, `on_var_missing`, `strict_errors_override`, `call_external_fn`) |
| `dimash-runtime` | `v0.1` | Реализован | `PATH`-кэш, RAII `OwnedFd`, `fork`/`execve`, `waitpid`, пайплайны, job control (`pgid`/TTY), сигналы, builtins | Изолированный минимум `extern "C"` с `// SAFETY:` | Нет (общается с `eval`/`context`/`data` через порты) | `RuntimeHooks` (`preexec`, `postexec`, `on_cd`, пользовательские Lua-builtins) |
| `dimash-data` | `v0.5` | Реализован | `DataStream::{Bytes, Value}`, `DataValue`, операторы `where`/`select`/`sort`/`take`, нативные JSON/JSONL/таблицы | `#![forbid(unsafe_code)]` | Нет (только `std`) | `DataHooks` (`on_custom_operator`, `custom_comparator`, `table_formatter`, `default_bridge_format`), `DataOperator`, `TableFormatter` |
| `dimash-context` | `v0.4` | Реализован | Детектор контекстов (директория/env/SSH), профили `dev`/`prod`, trust/allowlist с нативным SHA-256 (FIPS 180-4), статический AST-guard (`off`/`warn`/`block`) | `#![forbid(unsafe_code)]` | `dimash-syntax` | `ContextDetector`, `GuardRule`, `ContextHooks` |
| `dimash-history` | `v0.3` | Реализован | JSONL-хранилище истории (`0600`), ротация, поиск, снапшоты «чёрного ящика», `env_diff` с маскированием секретов, экспорт JSON/Markdown | `#![forbid(unsafe_code)]` | `dimash-data` (нативный JSON/JSONL-кодек) | `HistoryFilter`, `SnapshotPolicy`, `HistoryHooks` |
| `dimash-line` | `v0.3` | Реализован | Raw mode RAII (`termios`), буфер UTF-8, `emacs`/`vi` keymap, подсветка (в т.ч. guard-риска), комплишн и промпт с таймаутами, `Ctrl-R` поиск | Минимальный слой `termios`/`winsize` с `// SAFETY:` | `dimash-syntax`, `dimash-context`, `dimash-history` | `PromptProvider`, `CompletionProvider`, `HighlightTheme`, `KeymapHook`, `LineHooks` |
| `dimash-lua` | `v0.1`→`v0.5` | Запланирован | Нативная Lua bytecode-VM на чистом Rust, мост типов `EvalValue`/`DataValue`/`AST` ↔ Lua, API `dimash.*`, ленивая загрузка `init.lua` и доверенных `.dimash.lua`, watchdog | `#![forbid(unsafe_code)]` (100% без внешних библиотек) | Все библиотечные крейты выше | Сам является слоем исполнения Lua |
| `dimash-cli` | `v0.1`→`v0.5` | Запланирован | Тонкая точка входа `main.rs`, парсер флагов (`-c`, скрипт, `--check`, `--no-config`), композиция (`wiring`), стабильные exit codes | `#![forbid(unsafe_code)]` | Все крейты workspace | Передаёт флаги `--no-config` и связывает Lua с подсистемами |

### Стандартная внутренняя структура крейта

Внутри `src/` запрещены «плоские свалки». Каждый модуль выделяется в смысловую подпапку:

```text
crates/<crate-name>/
├── Cargo.toml           # С [lints] workspace = true
└── src/
    ├── lib.rs           # Docstring крейта, #![forbid(unsafe_code)] (где применимо), pub mod / pub use
    ├── <subsystem_a>/   # Например: span/, token/, lexer/, parser/, ast/, diagnostics/
    │   └── mod.rs
    ├── <subsystem_b>/
    └── hooks/           # Trait-порты для расширения через Lua (где применимо)
```

---

## 4. Сквозной поток данных

Путь команды от ввода пользователя до кода выхода `exit code`:

```mermaid
flowchart LR
    Input["Ввод: dimash-line / -c / файл"]
    Syntax["dimash-syntax: Lexer -> Parser -> AST"]
    Incomplete{"ParseStatus::Incomplete?"}
    Context["dimash-context: профиль + trust/allowlist"]
    Guard["AST-Guard: off / warn / block"]
    Eval["dimash-eval: ScopeStack, expand, expr, control"]
    Data["dimash-data: Bytes / Value, JSONL/table bridge"]
    Runtime["dimash-runtime: fd, fork/exec, pipeline, pgid, signals"]
    History["dimash-history: запись + snapshot при сбое"]
    Exit["dimash-cli: стабильный exit code"]

    Input --> Syntax
    Syntax --> Incomplete
    Incomplete -- "Да (в REPL)" --> Input
    Incomplete -- "Нет" --> Context
    Context --> Guard
    Guard -- "block / отмена" --> History
    Guard -- "ok / подтверждено" --> Eval
    Eval --> Data
    Eval --> Runtime
    Data --> Runtime
    Runtime --> History
    History --> Exit
```

### Пошаговое описание этапов

1. **Ввод (`dimash-line` или `dimash-cli/runner`):**
   - В REPL `dimash-line` читает клавиши в raw mode (с RAII-восстановлением `termios`), подсвечивает ввод через восстанавливаемый лексер и проверяет незавершённость ввода (`if true {`, незакрытая кавычка).
   - В режимах `-c` и `--check` интерактивный редактор и тяжёлый конфиг **не инициализируются** (экономия холодного старта и RSS).
2. **Синтаксический разбор (`dimash-syntax`):**
   - Текст разбивается на `Token` с точными байтовыми `Span`, затем рекурсивный спуск строит `Program` / `Stmt` / `Command` / `WordExpr`.
   - При ошибках возвращается `Diagnostic` с кодом, строкой, `line:col`, подчёркиванием `^^^` и подсказкой от `HintProvider`.
3. **Контекст и статический guard (`dimash-context`):**
   - Определяется активный `ContextProfile` (по маркерам проекта, `env`, SSH).
   - Локальный конфиг проекта проверяется по allowlist (путь + SHA-256). Недоверенный файл **никогда** не исполняется.
   - AST обходится целиком (включая вложенные `if`, `for`, `$(...)`). В режиме `block` или при отказе пользователя в `warn` выполнение прерывается до запуска процессов.
4. **Вычисление (`dimash-eval`):**
   - Разворачиваются `$var`, `${var}`, явные `GlobPattern` и `$(cmd)` **без неявного word splitting**.
   - Соблюдаются лимиты `MAX_CALL_DEPTH` и `MAX_ALIAS_DEPTH`.
   - Ненулевой статус прерывает блок, если не обработан через `try/catch`, `or`, `&&`/`||`.
5. **Потоки данных (`dimash-data`):**
   - Встроенные операторы (`where`, `select`, `sort`, `take`) работают с `DataStream::Value`.
   - На границе с внешним бинарником `Value` автоматически сериализуется в `jsonl` или `table` с обработкой `EPIPE`.
6. **Исполнение (`dimash-runtime`):**
   - Builtins выполняются в процессе shell с `FdRestoreGuard`.
   - Внешние команды запускаются напрямую (`argv`/`env`, без промежуточного `/bin/sh`) в общей группе процессов `pgid`.
   - Лишние концы pipe `fd` закрываются немедленно; `SIGINT`/`SIGTSTP`/`SIGCHLD`/`SIGWINCH` обрабатываются штатно, TTY возвращается shell.
7. **Наблюдаемость (`dimash-history`):**
   - В историю (JSONL, права `0600`) дописывается `HistoryEntry`.
   - При падении (или по запросу `report`) создаётся компактный `IncidentSnapshot` с `env_diff` (секреты маскируются) и ограниченными хвостами `stdout`/`stderr`.
8. **Код выхода (`dimash-cli/exit`):**
   - `0` — успех; `1` — общая/runtime ошибка; `2` — синтаксис/аргументы; `126` — нет прав; `127` — команда не найдена; `128 + sig` — завершение по сигналу; ненулевой явный код при `guard block`.

---

## 5. Ключевые инварианты и границы

### Примеры: «как надо» и «как нельзя»

#### Граница `dimash-eval` ↔ `dimash-runtime`

- **Как нельзя:** вызывать `std::process::Command` напрямую внутри `dimash-eval`. Это связывает вычислитель с ОС, ломает модульное тестирование и обходит `guard`/`fd`/job control.
- **Как надо:** объявлять trait-порт (например, `CommandExecutor`) в `dimash-eval` и тестировать вычислитель на mock-реализации. Реальную реализацию подставляет `dimash-cli/src/wiring/`.

#### Безопасность дескрипторов в `dimash-runtime`

- **Как нельзя:** хранить сырые `i32` дескрипторы без RAII — любая ветка с ранним `return?` утечёт `fd`.
- **Как надо:** создавать pipe с `O_CLOEXEC`, оборачивать дескрипторы в `OwnedFd`, а для редиректов builtins использовать `FdRestoreGuard`.

#### Точка входа `dimash-cli/src/main.rs`

- **Как нельзя:** разбирать флаги, грузить Lua и крутить REPL прямо в `main()`.
- **Как надо:** `main.rs` ≤ 25 строк: парсит аргументы (`args/`), вызывает нужный `runner/` и маппит результат в `ExitCode` (`exit/`).

---

## 6. Пошаговые рецепты изменений

### 6.1. Как добавить новый крейт в workspace

1. Создать каталог `crates/dimash-<name>/src/`.
2. Добавить `crates/dimash-<name>/Cargo.toml`:
   - `version.workspace = true`, `edition.workspace = true`, `rust-version.workspace = true`, `license.workspace = true`, `repository.workspace = true`, `authors.workspace = true`.
   - Секция `[lints]` с `workspace = true`.
   - Без сторонних зависимостей (только внутренние крейты без циклов в DAG).
3. Создать `crates/dimash-<name>/src/lib.rs` с `//!` doc-комментарием и `#![forbid(unsafe_code)]` (если нет FFI/syscalls).
4. Разбить внутреннюю логику на смысловые подпапки (`src/<module>/mod.rs`).
5. Зарегистрировать крейт в `members` корневого [`../../Cargo.toml`](../../Cargo.toml).
6. Обновить таблицу и Mermaid-диаграмму в [`overview.md`](overview.md) и добавить `docs/<name>/overview.md`.
7. Прогнать все 4 команды CI.

### 6.2. Как добавить новый модуль в существующий крейт

1. Создать подпапку `crates/<crate>/src/<module>/mod.rs` (не класть одиночный крупный файл в корень `src/`).
2. Начать файл с `//!`, объясняющего **зачем** существует модуль и какие инварианты он держит.
3. Объявить `pub mod <module>;` и при необходимости реэкспорты `pub use` в `src/lib.rs`.
4. Декомпозировать каждую функцию так, чтобы она была **≤ 25 строк** и решала 1 задачу.
5. Добавить doc-комментарии `///` ко всем `pub` структурам, enum и методам.
6. Добавить unit-тесты (позитивные + граничные/негативные случаи).
7. Обновить профильный файл в `docs/`.

### 6.3. Как добавить новый встроенный оператор (`dimash-data`)

1. Определить входной/выходной контракт в `crates/dimash-data/src/ops/` (например, `ops/<op_name>.rs`).
2. Если оператор принимает условие или ключ — вынести разбор в `crates/dimash-data/src/predicate/`.
3. Учесть пустой вход, отсутствующие поля в записях, смешанные типы, `null` и лимиты памяти (не допускать OOM).
4. Экспортировать оператор через `ops/mod.rs` и `lib.rs`.
5. Подключить оператор в диспетчеризацию конвейеров (`dimash-cli/src/wiring/`) и предусмотреть hook-переопределение в `dimash-lua` (`dimash.data`).
6. Написать тесты: пустая таблица, 1 строка, смешанные колонки, `EPIPE` при передаче во внешний бинарник.
7. Обновить `docs/data.md`.

### 6.4. Как добавить новое правило AST-guard (`dimash-context`)

1. Сформулировать риск и ожидаемое поведение в режимах `off`, `warn` (с предпросмотром целей), `block`.
2. Добавить чистую функцию-правило (≤ 25 строк) в `crates/dimash-context/src/guard/rules.rs`, возвращающую `Option<GuardFinding>` со `Span`.
3. Подключить вызов правила в `analyzer.rs`, чтобы оно проверялось и для команд верхнего уровня, и внутри вложенных узлов (`Pipeline`, `If`, `For`, `While`, `CmdSubst`).
4. Убедиться, что правило не ломается на кавыченных аргументах и может быть отключено/переопределено через Lua (`dimash.guard`).
5. Добавить тесты: прямое срабатывание, вложенный `echo $(...)`, ложноположительный кейс, все 3 режима (`off`/`warn`/`block`).
6. Обновить `docs/context-guard.md`.

---

## 7. Workspace-линты и CI

### Линты в [`../../Cargo.toml`](../../Cargo.toml)

Каждый крейт наследует их через `[lints] workspace = true`.

| Линт | Уровень | Зачем включён |
| --- | --- | --- |
| `rust.missing_docs` | `warn` | В CI становится ошибкой (`-D warnings`): гарантирует doc-комментарии на каждом публичном API |
| `rust.rust_2018_idioms` | `warn` | Единый идиоматичный стиль современного Rust (в сочетании с `edition = "2024"`, `rust-version = "1.85"`) |
| `clippy.unwrap_used` | `deny` | Запрет скрытых паник при отсутствии значения или ошибке |
| `clippy.expect_used` | `deny` | Запрет скрытых паник с сообщением в продакшн-коде |
| `clippy.panic` | `deny` | Запрет прямых `panic!()` — любые сбои обязаны возвращаться через `Result` / диагностику |
| `clippy.unimplemented` | `deny` | Защита от недописанных веток в рабочей ветке |
| `clippy.dbg_macro` | `deny` | Защита от случайного отладочного вывода |
| `clippy.todo` | `warn` | Видимый маркер незавершённых мест (блокируется CI при `-D warnings`) |

Профиль `release` оптимизирован под минимальный размер и скорость старта: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`.

### Проверки CI в [`../../.github/workflows/ci.yml`](../../.github/workflows/ci.yml)

CI запускается на `push` в `main` и на `pull_request` в `main` с `RUSTFLAGS="-D warnings"`:

| Шаг CI | Команда | Что проверяет |
| --- | --- | --- |
| Форматирование | `cargo fmt --all -- --check` | Единый стиль кода во всём workspace |
| Статический анализ | `cargo clippy --workspace --all-targets -- -D warnings` | Отсутствие предупреждений, паник, `unwrap`/`expect`/`dbg`/`todo` |
| Тестирование | `cargo test --workspace` | Все unit/integration/regression тесты всех крейтов |
| Документация | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | Валидность `//!`/`///` комментариев и внутренних ссылок |

> **Перед каждым коммитом** выполняйте эти 4 команды локально — любые предупреждения ломают CI.
