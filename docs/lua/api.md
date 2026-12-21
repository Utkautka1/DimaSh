# Архитектурный контракт Lua-кастомизации (`dimash-lua`)

В `dimash` действует требование полной расширяемости: **все подсистемы должны кастомизироваться через Lua и API `dimash`**.
Этот документ фиксирует архитектурные принципы, точки расширения во всех крейтах, текущий контракт `HintProvider`, принятое решение по движку Lua и правила проектирования новых trait-хуков.

---

## 1. Главный принцип

> **Полная свобода пользователя без sandbox, максимальная скорость, настраиваемые таймауты.**

1. **Без песочницы (no sandbox):** пользовательский конфиг (`~/.config/dimash/init.lua`) имеет полный доступ к стандартной библиотеке Lua, файловой системе, процессам, окружению и внутреннему API `dimash.*`. Искусственные ограничения функциональности для самого владельца shell не вводятся.
2. **Разграничение доверия (trust model):** *чужие локальные проектные конфиги* (`.dimash.lua`) **не** равны конфигу пользователя. Они загружаются **строго** через allowlist/trust model из `dimash-context` (путь + нативный SHA-256). Изменение файла на 1 байт сбрасывает доверие и требует повторного подтверждения.
3. **Защита интерактивного цикла (таймауты):** провайдеры, вызываемые на горячем пути (промпт, комплишн, подсветка), работают с жёстким настраиваемым таймаутом/watchdog и fallback на встроенную реализацию. При необходимости пользователь может изменить порог или отключить таймаут из Lua.
4. **Ленивая инициализация:** в неинтерактивных вызовах (`dimash -c 'true'`, `--check`, `--no-config`) Lua-движок не обязан загружаться, чтобы сохранять холодный старт ≤ 5–10 мс.

---

## 2. Таблица точек расширения по всем крейтам

| Крейт | Что можно кастомизировать из Lua | Целевые trait-хуки / порты | Пространство имён в `dimash.*` |
| --- | --- | --- | --- |
| `dimash-syntax` | Подсказки к кодам диагностики, анализ AST внешними линтерами/подсветкой | `HintProvider` (объявлен в `dimash-syntax::diagnostics`) | `dimash.diagnostics` / read-only AST |
| `dimash-eval` | Реакция на старт/ошибку вычисления, отсутствующие переменные, строгий режим (`fail_fast`), вызов Lua-функций из выражений | `EvalHooks` + `NoopEvalHooks` (реализованы в `dimash-eval::hooks`) | `dimash.hooks`, `dimash.config` |
| `dimash-runtime` | Перехват до/после запуска процесса, смена каталога, пользовательские встроенные команды (builtins) и переопределение стандартных | `RuntimeHooks` + `NoopRuntimeHooks` (реализованы в `dimash-runtime::hooks`), `BuiltinRegistry` (в `dimash-runtime::builtin`) | `dimash.hooks`, `dimash.builtin` |
| `dimash-data` | Собственные операторы пайплайна, пользовательские предикаты/компараторы, формат и тема таблиц (`to-table`) | `DataHooks` + `NoopDataHooks`, `DataOperator`, `TableFormatter` (реализованы в `dimash-data::hooks`) | `dimash.data`, `dimash.theme` |
| `dimash-context` | Собственные детекторы контекстов (маркеры, env, SSH), профили, правила AST-guard и шаблоны подтверждения | `ContextDetector`, `GuardRule`, `ContextHooks`, `NoopContextHooks` (реализованы в `dimash-context::hooks`) | `dimash.context`, `dimash.guard` |
| `dimash-history` | Фильтр записи `should_record`, список маскируемых секретов в `env_diff`, лимиты хвостов, шаблон Markdown-отчёта | `HistoryFilter`, `SnapshotPolicy`, `HistoryHooks`, `NoopHistoryHooks` (реализованы в `dimash-history::hooks`) | `dimash.history` |
| `dimash-line` | Левый/правый/многострочный промпт, цветовая тема подсветки, провайдеры комплишна, кейбиндинги (`emacs`/`vi`) | `PromptProvider`, `CompletionProvider`, `HighlightTheme`, `KeymapHook`, `LineHooks`, `NoopLineHooks` (реализованы в `dimash-line::hooks`) | `dimash.prompt`, `dimash.completion`, `dimash.theme` |
| `dimash-cli` | Управление загрузкой конфига (`--no-config`), связывание портов и режимов запуска | `wiring` (адаптеры между `dimash-lua` и остальными крейтами) | `dimash.config` |

Callback `dimash.keymap.map(fn)` получает строковое имя клавиши, режим редактора и режим Vi. Он может вернуть стандартное имя действия (`move_left`, `submit`, `vi_insert` и т. п.), `insert_char:<символ>` для одного Unicode scalar value или `insert_paste:<текст>` для безопасной вставки буфера. Возврат `nil` или неизвестного действия оставляет стандартную раскладку.

---

## 3. Реализованный контракт `HintProvider` в `dimash-syntax`

В [`../../crates/dimash-syntax/src/lib.rs`](../../crates/dimash-syntax/src/lib.rs) крейт `dimash-syntax` уже фиксирует точку расширения для переопределения и локализации диагностических подсказок:

- **Модуль:** `dimash_syntax::diagnostics`
- **Реэкспорт на уровне крейта:** `pub use diagnostics::{Diagnostic, DiagnosticCode, HintProvider, Severity, format_diagnostic};`

> **Статус на диске:** модуль `crates/dimash-syntax/src/diagnostics/` (`mod.rs`, `codes.rs`, `format.rs`, `tests.rs`) полностью реализован и покрыт unit- и интеграционными тестами (`custom_hint_provider_and_explicit_hint_precedence`, `formats_diagnostic_with_default_and_custom_hints`), включая `HintProvider` и `DefaultHintProvider`. Подробности см. в [`../syntax/dimash-syntax.md`](../syntax/dimash-syntax.md).

### Зачем нужен `HintProvider`

- Отделяет **код ошибки** (`DiagnosticCode`, например `E0101`) от **человекочитаемой подсказки** (`hint`).
- Позволяет `dimash-syntax` оставаться чистым крейтом с `#![forbid(unsafe_code)]` и без зависимости от `dimash-lua`.
- Даёт пользователю возможность через Lua:
  - переводить подсказки на любой язык;
  - подставлять командные рецепты и корпоративные гайдлайны;
  - полностью отключать подсказки или делать их короче.

### Как проектируется подключение `HintProvider`

```text
dimash-syntax::diagnostics::HintProvider (trait)
        ▲                         ▲
        │                         │
DefaultHintProvider      LuaHintProvider
(встроенные подсказки)   (живёт в dimash-lua, вызывает Lua-таблицу с fallback)
```

**Инвариант:** если пользовательский `LuaHintProvider` не зарегистрирован, вернул `None` или превысил таймаут — форматтер `format_diagnostic` безопасно откатывается на встроенную подсказку по умолчанию. Ошибка в Lua **никогда** не должна скрывать исходную синтаксическую ошибку.

---

## 4. Концептуальный API `dimash.*` в `dimash-lua`

> **Исполнение CLI:** `dimash-cli` теперь выбирает no-op или Lua-адаптеры для evaluator/runtime, подключает метапорты истории, guard, отчётов и контекста, а REPL использует Lua prompt, keymap и completion hooks. Проверка синтаксиса остаётся без Lua VM. Текущие режимы запуска описаны в [`../cli.md`](../cli.md).

Референсная схема пользовательского конфига в `~/.config/dimash/init.lua`:

```lua
-- Пример целевого API dimash-lua (контракт для проектирования)
dimash.config.strict_errors = true
dimash.config.provider_timeout_ms = 50 -- 0 или nil отключает таймаут

dimash.hooks.on("preexec", function(ctx)
  -- ctx: { cmd, args, cwd, context }
end)

dimash.prompt.left(function(ctx)
  -- быстрый возврат строки; при превышении timeout сработает fallback
  return ctx.cwd .. " > "
end)

dimash.guard.add_rule({
  id = "no-prod-force-push",
  mode = "warn",
  match = function(ast_cmd, ctx)
    return ctx.is_prod and ast_cmd.name == "git"
  end,
  message = "Force-операция в prod-контексте",
})
```

### Ошибки в `init.lua`

- Синтаксическая или runtime-ошибка в `init.lua` **не** должна ронять `dimash`.
- Загрузчик `dimash-lua/src/loader/` перехватывает ошибку, печатает понятный стектрейс и продолжает запуск shell со значениями по умолчанию.

---

## 5. Принятое архитектурное решение: бэкенд `dimash-lua`

> **Зафиксировано (2026-12-21):** в качестве бэкенда `dimash-lua` выбрана **нативная Lua bytecode-VM с нуля на чистом Rust** (100% без внешних crate'ов и без системной зависимости от `libluajit`).

| Критерий | Принятый вариант: Нативная Lua VM на чистом Rust | Отклонённый вариант: FFI к `libluajit` |
| --- | --- | --- |
| **Внешние зависимости** | 100% соблюдает «0 внешних библиотек» (ни crate'ов, ни C-библиотек) | Зависит от системной C-библиотеки `libluajit` |
| **Безопасность памяти** | `#![forbid(unsafe_code)]` на всём крейте `dimash-lua` | Требовался бы изолированный `unsafe`-слой FFI |
| **Холодный старт** | Очень быстрый, полный контроль над инициализацией и ленивой загрузкой | Быстрый, но с внешней инициализацией |
| **Скорость выполнения** | Оптимизируемая байткод-VM с регистрами (и возможным кэшем байткода) | Выше за счёт JIT |
| **Портативность** | Полная, единый самодостаточный статический бинарник Linux | Требует установленного `libluajit` в системе |

### Изоляция движка

Публичный API `dimash-lua` изолирован от реализации VM:

```text
dimash-lua/src/
├── engine/    # Нативная Lua bytecode-VM на чистом Rust (лексер, компилятор, VM, GC, stdlib)
├── bridge/    # Конвертация EvalValue / DataValue / GuardFinding / HistoryEntry ↔ LuaValue
├── api/       # Стабильные биндинги dimash.* поверх engine/ и bridge/
├── loader/    # Поиск и ленивая загрузка init.lua и доверенных .dimash.lua
└── timeout/   # Настраиваемый watchdog для интерактивных провайдеров
```

Ни один другой крейт (`dimash-syntax`, `dimash-eval`, `dimash-runtime`, `dimash-data`, `dimash-context`, `dimash-history`, `dimash-line`) **не должен** знать, какой движок скрывается внутри `dimash-lua/src/engine/`.

---

## 6. Руководство для разработчиков и ИИ: как проектировать trait-хуки

### Правило №1: крейт определяет порт, `dimash-lua` его реализует

Никогда не добавляйте зависимость от `dimash-lua` в библиотечный крейт — это создаст цикл в DAG.

- **Как нельзя:** `dimash-eval` зависит от `dimash-lua` и вызывает `lua_state.call("on_eval_error")`.
- **Как надо:** `dimash-eval` объявляет маленький trait в `src/hooks/mod.rs` с дефолтной no-op реализацией. `dimash-lua` реализует этот trait, а `dimash-cli/src/wiring/` соединяет их при запуске.

### Правило №2: дефолтная реализация без накладных расходов

Когда Lua-конфиг не загружен или хук не зарегистрирован, провайдер должен стоить ~0 и работать полностью без аллокаций:

```rust
/// Наблюдатель событий вычисления выражений и команд.
///
/// Выделен в trait, чтобы `dimash-eval` не зависел от `dimash-lua` и
/// мог тестироваться с простыми заглушками без запуска скриптов.
pub trait EvalHooks {
    /// Вызывается перед вычислением оператора; может вернуть причину отмены.
    fn on_eval_start(&mut self, cmd_text: &str) -> Result<(), String> {
        let _ = cmd_text;
        Ok(())
    }
}

/// Заглушка по умолчанию для режимов без Lua-конфига (`--no-config`, быстрый `-c`).
pub struct NoopEvalHooks;

impl EvalHooks for NoopEvalHooks {}
```

### Правило №3: провайдеры горячего пути обязаны иметь fallback и таймаут

Если хук вызывается из `dimash-line` (промпт, подсветка, комплишн) или `dimash-syntax` (подсказки):

1. Передавайте **иммутабельный компактный контекст** (без клонирования всей истории или дерева файлов).
2. Оборачивайте вызов Lua в watchdog из `dimash-lua/src/timeout/`.
3. При ошибке, падении скрипта или таймауте — логируйте диагностику (без спама на каждом нажатии клавиши) и возвращайте встроенный fallback.

### Правило №4: не передавайте сырые внутренние структуры без контракта

Для `bridge/` используйте стабильные view-типы (например, `GuardCommandView`, `HistoryEntry`), а не внутренние мутабельные таблицы компилятора/рантайма. Это позволит менять внутреннюю реализацию крейтов, не ломая пользовательские `init.lua`.

### Чек-лист при добавлении нового trait-хука

- [ ] Trait лежит в `crates/<crate>/src/hooks/` (или профильном модуле, как `diagnostics::HintProvider`).
- [ ] Есть `///` doc-комментарий на trait и каждый метод (поясняет **зачем** и контракт fallback).
- [ ] Есть no-op или default-реализация, не требующая `dimash-lua`.
- [ ] Все функции и методы **≤ 25 строк**, без `unwrap()`/`expect()`/`panic!()`.
- [ ] Для горячего пути (ввод/промпт/подсветка) предусмотрен настраиваемый таймаут и fallback.
- [ ] Нет циклической зависимости в DAG (проверить схему в [`../architecture/overview.md`](../architecture/overview.md)).
- [ ] Написан unit-тест на вызов хука и на корректный fallback при ошибке.
- [ ] Обновлена таблица точек расширения в этом файле ([`api.md`](api.md)).


## Реализация на текущем HEAD

Реальный набор реализованных типов и ограничений описан в [`dimash-lua.md`](dimash-lua.md). Доступны bytecode-VM, `require` с кэшем и TrustStore для проектных модулей, `HookRegistry`, bridge и адаптеры syntax/eval/runtime/data/context/history/line. Текущий движок покрывает подмножество Lua, не полный Lua 5.4; stdlib реализована частично.
