# Документация `dimash`

Эта папка — единая точка правды об архитектуре, контрактах, правилах и границах модулей командного интерпретатора **`dimash`** (shell на Rust для Linux).
Она написана так, чтобы любой разработчик или ИИ-агент за 5 минут понял устройство workspace и мог безопасно вносить изменения без нарушения инвариантов.

---

## 1. Статус и карта документации

| Файл | Назначение | Статус |
| --- | --- | --- |
| [`README.md`](README.md) | Карта документации, быстрый старт, золотые правила, чек-листы изменений | Готов |
| [`architecture/overview.md`](architecture/overview.md) | Архитектура workspace, DAG крейтов, поток данных, линты, CI, рецепты | Готов |
| [`lua/api.md`](lua/api.md) | Архитектурный контракт полной Lua-кастомизации, trait-хуки, выбор движка | Готов |
| [`syntax/dimash-syntax.md`](syntax/dimash-syntax.md) | Грамматика (EBNF), токены, AST, правила раскрытия, коды диагностики, рецепты | Готов |
| [`architecture/uml.md`](architecture/uml.md) | Mermaid UML-диаграмма проекта (7 реализованных крейтов + статус будущих) | Готов |
| [`eval/dimash-eval.md`](eval/dimash-eval.md) | Вычислитель, области видимости, строгие ошибки (`E0201`–`E0214`), `CommandExecutor`, рецепты | Готов |
| [`runtime/dimash-runtime.md`](runtime/dimash-runtime.md) | Процессы, пайпы, редиректы, job control, сигналы, RAII `fd`, builtins, `SAFETY` | Готов |
| [`data/dimash-data.md`](data/dimash-data.md) | Гибридные пайплайны `Bytes`/`Value`, операторы, нативные JSON/JSONL/таблицы, `DataHooks` | Готов |
| [`context/dimash-context.md`](context/dimash-context.md) | Контексты, trust/allowlist (нативный SHA-256 FIPS 180-4), статический AST-guard (`E0501`–`E0508`) | Готов |
| [`history/dimash-history.md`](history/dimash-history.md) | JSONL-история (`0600`), поиск, снапшоты «чёрного ящика», маскирование секретов (`E0601`–`E0607`) | Готов |
| [`line/dimash-line.md`](line/dimash-line.md) | Line editor, raw mode RAII (`termios`), подсветка, комплишн, промпт, `emacs`/`vi` (`E0701`–`E0706`) | Готов |
| `cli.md` | Флаги запуска (`-c`, `--check`, `--no-config`), режимы и коды возврата | Запланирован (Этап `v0.1`–`v0.5`) |

> **Примечание:** файлы `TODO.md`, `TZ.md`, `AGENTS.md` находятся в корне репозитория и используются как источники требований и правил (см. `.gitignore` — часть из них локальна для разработки).

---

## 2. Быстрый старт

### Для разработчика

1. Прочитайте [`architecture/overview.md`](architecture/overview.md) — разберитесь в DAG крейтов и границах `unsafe`.
2. Если задача связана с расширяемостью, хуками или конфигами — прочитайте [`lua/api.md`](lua/api.md).
3. Проверьте текущий состав workspace в [`../Cargo.toml`](../Cargo.toml) и локальные проверки CI в [`../.github/workflows/ci.yml`](../.github/workflows/ci.yml).
4. Перед коммитом прогоните полный набор проверок:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

### Для ИИ-агента

1. **Изучи, потом пиши:** прочитай релевантные файлы в `docs/` и реальный код затрагиваемого крейта. Не додумывай несуществующие модули или API.
2. **Проверь развилки:** если задача нетривиальна или есть архитектурный выбор — задай короткие уточняющие вопросы и наметь план по пунктам до правок.
3. **Уважай границы крейтов:** не добавляй циклические зависимости, не тяни `std::process::Command` в `dimash-eval`, не клади бизнес-логику в `dimash-cli/src/main.rs`.
4. **Держи функции короткими (≤ 25 строк)** и раскладывай файлы по смысловым подпапкам внутри `src/`.
5. **Пиши тесты сразу:** unit-тесты, негативные тесты, регрессионные тесты на найденные баги (включая битый UTF-8, `EPIPE`, `EINTR`, утечки `fd`, превышение лимитов глубины).
6. **Обнови документацию:** перед коммитом обнови затронутый файл в `docs/`, а после значимого этапа — `CHANGELOG.md`, `README.md` / `README.ru.md`.
7. **Фиксируй атомарно:** разбивай изменения на коммиты по подсистемам в формате Conventional Commits.

---

## 3. Золотые правила репозитория

Эти правила действуют без исключений для всего workspace `dimash`:

| Правило | Требование | Как проверяется |
| --- | --- | --- |
| **Размер функции** | Максимум **25 строк**, строго **одна задача (SRP)** | Code review, декомпозиция на чистые хелперы |
| **Структура `src/`** | Только смысловые подпапки (`span/`, `lexer/`, `ast/`, ...), без плоских свалок | Структура крейтов и review |
| **Безопасность памяти** | `#![forbid(unsafe_code)]` везде, где нет FFI/syscalls/SCM_RIGHTS | Атрибут в `lib.rs` и review |
| **Запрет паник в prod** | **0** `unwrap()`, `expect()`, `panic!()`, `unimplemented!()`, `dbg!()` | Workspace Clippy (`deny`) |
| **0 внешних crate'ов** | Только Rust `std` (и минимальные `extern "C"` к системному `libc` в `dimash-runtime` / `dimash-line`; `dimash-lua` — нативная Lua VM на чистом Rust) | Проверка `Cargo.toml` |
| **Документирование** | `//!` и `///` на каждый модуль, структуру, enum, публичный метод; поясняй **зачем**, а не синтаксис | `missing_docs = "warn"` + `RUSTDOCFLAGS="-D warnings"` |
| **Lua-кастомизация** | Всё поведение кастомизируется через Lua и API `dimash` (без sandbox, с настраиваемыми таймаутами) | Архитектурные trait-хуки в каждом крейте |
| **Явная семантика** | Без неявного word splitting, неожиданного globbing и тихого fallback на `/bin/sh` | Тесты `dimash-syntax` и `dimash-eval` |
| **Git-коммиты** | Атомарные коммиты: `feat(...)`, `fix(...)`, `refactor(...)`, `docs(...)`, `test(...)`, `chore(...)` | История Git |

### Примеры: «как надо» и «как нельзя»

#### 1. Длина функции и SRP

**Как нельзя** (одна функция смешивает чтение, парсинг и форматирование):

```rust
// ❌ Плохо: нарушает SRP и быстро перерастает 25 строк
pub fn load_and_parse(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).unwrap();
    // 40+ строк лексинга, парсинга и ручного форматирования ошибок...
    Ok(text)
}
```

**Как надо** (декомпозиция на чистые короткие шаги и возврат явной ошибки):

```rust
/// Читает исходный файл и парсит его в AST с проверкой глубины вложенности.
pub fn parse_file(path: &Path) -> Result<ParseResult, IoParseError> {
    let content = std::fs::read_to_string(path).map_err(IoParseError::Io)?;
    Ok(parse_source(&content))
}
```

#### 2. Запрет `unwrap()` / `expect()` / `panic!()`

**Как нельзя:**

```rust
// ❌ Clippy завершится ошибкой (unwrap_used = "deny")
let first = tokens.first().unwrap();
let idx = text.find('|').expect("pipe must exist");
```

**Как надо:**

```rust
// ✅ Явная обработка отсутствия значения
let Some(first) = tokens.first() else {
    return Diagnostic::new(DiagnosticCode::UnexpectedEof, span);
};
```

#### 3. Политика `unsafe`

**Как нельзя:**

```rust
// ❌ В dimash-syntax / dimash-eval / dimash-data / dimash-context unsafe запрещён
// ❌ В dimash-runtime нельзя писать unsafe без обоснования инвариантов
let raw = unsafe { libc_dup(fd) };
```

**Как надо:**

- В чистых крейтах — `#![forbid(unsafe_code)]` в первой строке кода `src/lib.rs`.
- В `dimash-runtime` (и, при необходимости, `dimash-line`) — минимальная обёртка с комментарием `// SAFETY:`, объясняющим, какие системные предусловия гарантированы вызывающим кодом.

#### 4. Doc-комментарии

**Как нельзя:**

```rust
/// Структура Span.
pub struct Span {
    /// Начало.
    pub start: usize,
    /// Конец.
    pub end: usize,
}
```

**Как надо:**

```rust
/// Байтовый диапазон `[start, end)` внутри одного исходного файла.
///
/// Хранит смещения в байтах (UTF-8), чтобы не аллоцировать строки при каждом
/// токене и точно подсвечивать ошибочный фрагмент в диагностике.
pub struct Span {
    /// Включённое начальное байтовое смещение.
    pub start: usize,
    /// Исключённое конечное байтовое смещение.
    pub end: usize,
}
```

#### 5. Conventional Commits

- ❌ `update parser`, `fix stuff`, `wip`
- ✅ `feat(syntax): add recursive descent parser for pipelines`
- ✅ `fix(runtime): close unused write-end pipe fd after fork`
- ✅ `docs(architecture): document workspace DAG and CI gates`

---

## 4. Где что искать

| Что нужно узнать | Куда смотреть |
| --- | --- |
| Общая архитектура, DAG крейтов, границы `unsafe` | [`architecture/overview.md`](architecture/overview.md) |
| Поток данных от ввода строки до `exit code` | [`architecture.md#4-сквозной-поток-данных`](architecture/overview.md#4-сквозной-поток-данных) |
| Какие линты включены и что гоняет CI | [`architecture/overview.md#7-workspace-линты-и-ci`](architecture/overview.md#7-workspace-линты-и-ci) и [`../Cargo.toml`](../Cargo.toml) |
| Как расширять `dimash` через Lua и писать trait-хуки | [`lua/api.md`](lua/api.md) |
| Контракт хуков `EvalHooks` в `dimash-eval` | [`lua/api.md`](lua/api.md) |
| Архитектурное решение по бэкенду `dimash-lua` (нативная Rust Lua VM) | [`lua-api.md#5-принятое-архитектурное-решение-бэкенд-dimash-lua`](lua/api.md#5-принятое-архитектурное-решение-бэкенд-dimash-lua) |
| Настройки компиляции workspace и profile release | [`../Cargo.toml`](../Cargo.toml) |
| Конфигурация GitHub Actions CI | [`../.github/workflows/ci.yml`](../.github/workflows/ci.yml) |
| Текущий код синтаксического крейта | [`../crates/dimash-syntax/src/`](../crates/dimash-syntax/src/) |

---

## 5. Чек-лист: «если хочешь изменить X — меняй файлы Y и Z»

| Задача | Какие файлы менять | Что обязательно проверить |
| --- | --- | --- |
| **Добавить токен или ключевое слово** | `crates/dimash-syntax/src/token/`, `lexer/`, при необходимости `parser/` и `ast/` | Snapshot-тесты AST, подсветка, `docs/syntax/dimash-syntax.md` |
| **Изменить текст/логику ошибки парсера** | `crates/dimash-syntax/src/diagnostics/` (и `parser/`, если меняется место срабатывания) | Код диагностики стабилен, `HintProvider` сохраняет контракт, тест форматирования |
| **Добавить управляющую конструкцию языка** | `dimash-syntax` (`token`/`ast`/`parser`) → `dimash-eval` (`control/`) → `dimash-context` (`guard/analyzer.rs`) | Обход AST в guard, строгая модель ошибок, тесты `Incomplete` |
| **Добавить builtin-команду** | `crates/dimash-runtime/src/builtin/` + проброс порта в `dimash-cli/src/wiring/` (если нужен `history`/`guard`/`context`) | Работа внутри пайпа, восстановление `fd`, [`runtime/dimash-runtime.md`](runtime/dimash-runtime.md) |
| **Добавить оператор для `Value`-пайплайна** | `crates/dimash-data/src/ops/` (и `predicate/`, если нужна фильтрация) + регистрация в `dimash-cli/src/wiring/` | Пустые/смешанные таблицы, `EPIPE`, `docs/data.md` |
| **Добавить правило AST-guard** | `crates/dimash-context/src/guard/rules.rs` + тесты в `analyzer.rs` | Вложенные `$(...)`/`if`, режимы `off`/`warn`/`block`, `docs/context-guard.md` |
| **Добавить точку расширения Lua** | Trait-порт в целевом крейте (`hooks/`) → биндинг в `dimash-lua/src/api/` → связывание в `dimash-cli/src/wiring/` | Нет цикла зависимостей, настраиваемый таймаут, обновить [`lua/api.md`](lua/api.md) |
| **Добавить новый крейт в workspace** | `crates/<name>/Cargo.toml`, `crates/<name>/src/lib.rs`, корневой `Cargo.toml` (`members`) | `#![forbid(unsafe_code)]` (если возможно), `[lints] workspace = true`, обновить [`architecture/overview.md`](architecture/overview.md) |
| **Изменить линты или проверки CI** | `Cargo.toml` (`[workspace.lints.*]`), `.github/workflows/ci.yml` | Прогон всех 4 команд CI локально, обновить [`architecture/overview.md`](architecture/overview.md) |

- [Lua-движок и API `dimash-lua`](lua/dimash-lua.md)
