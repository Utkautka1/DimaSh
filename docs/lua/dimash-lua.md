# `dimash-lua`: нативная Lua-VM и расширения

`dimash-lua` компилирует поддерживаемый Lua-синтаксис в байткод и исполняет его безопасной Rust-VM. Крейт не использует внешние зависимости и запрещает `unsafe`. Пользовательский `init.lua` загружается по запросу; проектный `.dimash.lua` исполняется только после проверки записи `TrustStore`.

## Архитектура

```mermaid
flowchart LR
    Source[Lua source] --> Lexer[lexer]
    Lexer --> Parser[ast parser]
    Parser --> Compiler[bytecode compiler]
    Compiler --> Proto[FunctionProto]
    Proto --> VM[LuaVm + Watchdog]
    VM --> Stdlib[stdlib]
    VM --> Hooks[HookRegistry]
    VM --> Bridge[bridge]
    Loader[LuaLoader] --> VM
    Trust[TrustStore path + SHA-256] --> Loader
```

- `engine/lexer` распознаёт ключевые слова, числа, строки, escape-последовательности, длинные строки и комментарии.
- `engine/ast` и `engine/compiler` поддерживают локальные и глобальные переменные, функции и замыкания, таблицы, ветвления, циклы, varargs и короткое замыкание `and`/`or`.
- `engine/bytecode` хранит инструкции, позиции исходника, константы и прототипы вложенных функций.
- `engine/vm` исполняет инструкции, ограничивает глубину вызова и добавляет traceback к ошибкам.

## Опкоды

Байткод включает загрузку констант и переменных (`LoadConst`, `GetLocal`, `GetGlobal`), таблицы (`NewTable`, `GetTable`, `SetTable`), арифметику и сравнения, переходы, `Closure`, `Call`, varargs, numeric `for`, `Return` и закрытие upvalues. Инструкция хранит позицию `line:col`; абсолютные адреса переходов позволяют компилятору патчить ветви после генерации тела.

## Ошибки и таймаут

`LuaErrorCode` стабильно отображает `E0801`–`E0808`: лексер, парсер, компилятор, runtime, глубина вызовов, watchdog, bridge-конвертация и запрет доверия. `LuaError` содержит исходник, позицию и кадры traceback.

`TimeoutConfig` поддерживает предел инструкций и длительность. Нулевой лимит инструкций и `None` для длительности отключают соответствующее ограничение. Watchdog проверяется VM между инструкциями; timeout распространяется наружу даже через `pcall`.

## Мост значений

`bridge` поддерживает `EvalValue` и `DataValue` в обоих направлениях и read-only таблицы для `GuardFinding`, `ContextProfile` и `HistoryEntry`. Импорт Lua-таблиц ограничен `MAX_CONVERSION_DEPTH`; циклы отклоняются ошибкой вместо бесконечного обхода.

## Доступный Rust API

| API | Реализованное назначение |
| --- | --- |
| `LuaVm::eval` / `eval_with_timeout` | Компиляция и исполнение чанка |
| `LuaVm::compile_source` / `exec_proto` | Повторное исполнение скомпилированного прототипа |
| `HookRegistry` | Регистрация, замена, удаление и вызов именованных Lua callbacks; namespaces `dimash.config`, `hooks`, `diagnostics`, `prompt`, `completion`, `theme`, `keymap`, `guard`, `builtin`, `history`, `context`, `data` |
| `LuaHookAdapter` | Реализации `EvalHooks` и `RuntimeHooks` |
| `LuaDataHooks` / `LuaHistoryHooks` | Реализации операторов/форматирования данных и политик истории |
| `LuaContextHooks` / `LuaLineHooks` | Реализации контекстных правил/детекторов и промпта, комплишна, темы, keymap |
| `LuaHintProvider` | Реализация `dimash-syntax::HintProvider` |
| `LuaLoader::load_init` | Однократная загрузка пользовательского init-файла, ошибка не завершает процесс |
| `LuaLoader::load_project` | Проверка доверия и SHA-256 тех же байтов, которые исполняются |
| `bridge::*` | Конвертация значений и представление контекстных объектов |

## Пример вызова

```rust
use dimash_lua::{LuaVm, engine::value::LuaValue};

let mut vm = LuaVm::new();
let values = vm.eval("plugin.lua", "return math.floor(3.8)")?;
assert!(matches!(values.first(), Some(LuaValue::Int(3))));
# Ok::<(), dimash_lua::LuaError>(())
```

Пользовательский файл может регистрировать callbacks через `dimash.hooks.on("preexec", fn)`, `dimash.prompt.left(fn)`, `dimash.completion.provider(fn)`, `dimash.guard.rule("id", fn)`, `dimash.context.detector("name", fn)`, `dimash.data.operator("name", fn)` и `dimash.builtin.register("name", fn)`. Для горячего пути стандартный лимит — 50 мс; измените его через `dimash.config.provider_timeout_ms = 0` (отключить) или `dimash.config.set_provider_timeout_ms(ms)`. Адаптеры возвращают fallback вызывающему ядру при отсутствии хука или ошибке.

## Ограничения текущей версии

VM поддерживает описанное в разделе синтаксиса подмножество Lua, а не полную совместимость со спецификацией Lua 5.4. `require` загружает и кэширует соседние `.lua` модули; для проектного конфига каждый модуль должен быть отдельно разрешён в `TrustStore`. `collectgarbage()` и `LuaVm::collect_cycles()` разрывают недостижимые циклы таблиц на границах вызовов. Стандартная библиотека пока реализует востребованное базовое подмножество; метатаблицы и полный набор string/math/table API не реализованы.
