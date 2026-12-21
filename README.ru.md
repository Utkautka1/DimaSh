# dimash

Быстрый, безопасный и предсказуемый командный интерпретатор (shell) на Rust для Linux с нулём внешних crate-зависимостей и полной кастомизацией через Lua.

> **Язык:** [English](README.md) | Русский

## Текущий статус

- **Блок 0 (Workspace и CI):** готов (`Cargo.toml`, строгие workspace-линты, GitHub Actions CI, каркас документации).
- **Блок 1 (`dimash-syntax`):** завершён — `#![forbid(unsafe_code)]`, без `unwrap`/`expect`/`panic!`, модули `span`, `token`, `lexer`, `ast`, `parser` и `diagnostics` (`E0101`–`E0109`) с точными `line:col` и переопределяемыми через Lua подсказками `HintProvider` (30 unit-тестов + 8 интеграционных тестов).
- **Блок 2 (`dimash-eval`):** завершён — `#![forbid(unsafe_code)]`, 0 внешних зависимостей, строгая модель ошибок (`E0201`–`E0214`), лексические области видимости (`ScopeStack`), явное раскрытие (без word splitting, чистый Rust glob), `AliasTable`, `FunctionTable` + `CallDepthGuard`, порт `CommandExecutor` для моков, `EvalHooks` и явный мост к `/bin/sh` (41 unit-тест + 11 интеграционных тестов).
- **Блок 3 (`dimash-runtime`):** завершён — 0 внешних crate-зависимостей, изолированный `extern "C"` слой `sys/`, `PathCache`, RAII `OwnedFd`/`FdRestoreGuard` (`O_CLOEXEC`), zero-alloc `process/` после `fork`, `pipeline/` в общем `pgid` с `pipefail` и устойчивостью к `EPIPE`, `job/` (`JobTable`, `TtyGuard`), async-signal-safe `signal/`, `RuntimeHooks` и 16 встроенных команд `builtin/` (41 unit-тест + 9 интеграционных тестов).
- **Блок 4 (`dimash-data`):** завершён — `#![forbid(unsafe_code)]`, 0 внешних crate-зависимостей, `DataValue`/`TableData` (упорядоченный `Record`, безопасный доступ `a.b.c`), нативные RFC 8259 JSON/JSONL кодеки (без `serde`/`serde_json`), табличный рендер `to-table` с шириной Unicode/кириллицы, `predicate/` + `ops/` (`where`, `select`, `sort`, `take`), `DataStream` с лимитами буфера и `EPIPE`-безопасным мостом `Value -> Bytes`, а также `DataHooks`/`DataOperator`/`TableFormatter` (47 unit-тестов + 8 интеграционных тестов).

## Ключевые принципы

- **Явная семантика:** никакого неявного word splitting и неожиданного globbing.
- **Строгая модель ошибок:** ненулевой код возврата по умолчанию прерывает выполнение блока, если ошибка не перехвачена явно (`try/catch`, `or`).
- **Ноль внешних зависимостей:** в ядре используется только `std`.
- **Полная кастомизация через Lua:** каждый крейт предоставляет чистые структуры данных и точки расширения.

## Структура репозитория

```text
dimash/
├── Cargo.toml                 # Workspace и строгие линты
├── .github/workflows/ci.yml   # Проверки fmt, clippy, test, doc
├── docs/                      # Подробная документация для разработчиков и ИИ
└── crates/
    ├── dimash-syntax/         # Лексер, AST, парсер, диагностика (#![forbid(unsafe_code)])
    ├── dimash-eval/           # Вычислитель, scope, строгие ошибки, хуки (#![forbid(unsafe_code)])
    ├── dimash-runtime/        # Процессы, пайпы, RAII fd, job control, сигналы, builtins (0 внешних crate'ов)
    └── dimash-data/           # Гибридные пайплайны Bytes/Value, операторы, JSON/JSONL/таблицы (#![forbid(unsafe_code)])
```

## Локальные проверки

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps
```

## Документация

Карта документации находится в [`docs/README.md`](docs/README.md).
