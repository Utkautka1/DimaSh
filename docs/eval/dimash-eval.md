# `dimash-eval`: Вычислитель, области видимости и строгая модель ошибок

Крейт `crates/dimash-eval` исполняет абстрактное синтаксическое дерево [`dimash-syntax`](../syntax/dimash-syntax.md) с предсказуемой семантикой: явным раскрытием, лексическими областями видимости, строгим прерыванием на ошибках и нулём прямых вызовов ОС.

## 1. Гарантии и инварианты

| Инвариант | Реализация |
| --- | --- |
| `#![forbid(unsafe_code)]` | Первая строка кода `src/lib.rs`, ни одной небезопасной операции |
| **0** внешних crate'ов | Только `std` и внутренний `dimash-syntax` |
| **0** паник в продакшн-коде | Workspace-линты `unwrap_used`, `expect_used`, `panic` = `deny` (разрешены только в `#[cfg(test)]`) |
| Изоляция от ОС | Все внешние команды, пайплайны и `/bin/sh -c` проходят через trait `CommandExecutor` |
| Нет word splitting | `expand_word_to_args` возвращает ровно 1 аргумент для любых кавычек и подстановок `$var` |
| Явный globbing | `glob::expand_glob` запускается только для некавыченного одиночного `WordPart::GlobPattern` |
| Защита от переполнений и OOM | `checked_*` арифметика, `MAX_CALL_DEPTH = 64`, `MAX_ALIAS_DEPTH = 16`, `MAX_SUBST_BYTES = 16 МиБ` |
| Lua-расширяемость | Trait `EvalHooks` с бесплатной дефолтной реализацией `NoopEvalHooks` |

## 2. Поток выполнения и структура `src/`

```mermaid
flowchart LR
    ast["dimash-syntax::Program"]
    eval["Evaluator&lt;E, H&gt; (control/)"]
    hooks["EvalHooks (hooks/)"]
    scope["ScopeStack (scope/)"]
    alias["AliasTable (alias/)"]
    func["FunctionTable + CallDepthGuard (func/)"]
    expand["expand/ + glob.rs"]
    expr["expr/ + binary.rs"]
    val["EvalValue + ops.rs (value/)"]
    exec["CommandExecutor (executor/)"]
    legacy["run_legacy_sh (legacy/)"]
    err["EvalError + format_eval_error (error/)"]

    ast --> eval
    eval --> hooks
    eval --> scope
    eval --> alias
    eval --> func
    eval --> expand
    eval --> expr
    expr --> val
    expand --> exec
    eval --> exec
    legacy --> exec
    eval --> err
    expr --> err
    expand --> err
```

| Подмодуль | Назначение | Ключевые публичные типы и функции |
| --- | --- | --- |
| `value/` | Runtime-значения и строгие операции | `EvalValue`, `ops::eval_{add,sub,mul,div,mod,neg,not,eq,ne,lt,le,gt,ge}` |
| `error/` | Стабильные коды, стек вызовов и форматирование | `EvalErrorCode`, `EvalErrorKind`, `StackFrame`, `EvalError`, `format_eval_error` |
| `hooks/` | Точки расширения для Lua (без циклов в DAG) | `EvalHooks`, `NoopEvalHooks` |
| `scope/` | Лексические кадры, `export`/`unset`, `env_diff` | `ScopeFrame`, `ScopeStack`, `EnvDiff` |
| `alias/` | Раскрытие алиасов с защитой от циклов | `AliasTable`, `MAX_ALIAS_DEPTH` |
| `func/` | Реестр функций и защита глубины рекурсии | `FunctionDef`, `FunctionTable`, `CallDepthGuard`, `MAX_CALL_DEPTH` |
| `executor/` | Порт запуска команд, пайплайнов и legacy `sh` | `CommandExecutor`, `CommandRequest`, `CommandOutput`, `RedirectSpec` |
| `expand/` | Раскрытие слов, `$var`, `$(cmd)` и чистый Rust glob | `ExpandContext`, `expand_word`, `expand_word_to_args`, `glob::{matches_glob, expand_glob}`, `MAX_SUBST_BYTES` |
| `expr/` | Выражения с коротким замыканием `and`/`or` | `ExprContext`, `eval_expr` |
| `control/` | Управляющие конструкции, `match`, `try/catch`, строгие ошибки | `ControlFlow`, `EvalConfig`, `Evaluator`, `evaluate_program` |
| `legacy/` | Явный мост к `/bin/sh -c` | `LEGACY_SHELL_PATH`, `run_legacy_sh` |

## 3. Строгая модель ошибок

По умолчанию `EvalConfig::default().strict_errors == true`: **любая** команда с ненулевым `exit_code` возвращает `Err(EvalError::command_failed(...))` и немедленно останавливает текущий блок/скрипт.

```mermaid
flowchart TD
    cmd["Выполнение команды"]
    zero{"exit_code == 0?"}
    strict{"strict_errors?"}
    ok["ControlFlow::Normal(Int(exit_code))"]
    err["Err(EvalError E0201)"]
    list{"Внутри && / || / try?"}
    caught["Обработано явно: блок продолжается"]
    abort["Раскрутка стека + on_eval_error"]

    cmd --> zero
    zero -- Да --> ok
    zero -- Нет --> strict
    strict -- Нет --> ok
    strict -- Да --> err
    err --> list
    list -- Да --> caught
    list -- Нет --> abort
```

- **`;` (`ListOp::Seq`):** строгая последовательность — сбой первой команды прерывает список.
- **`&&` (`ListOp::And`):** ошибка левой части считается явно обработанной — правая часть пропускается, внешний блок продолжается (`last_exit_code` сохраняет код сбоя).
- **`||` (`ListOp::Or`):** ошибка левой части считается явно обработанной — выполняется правая часть (fallback), внешний блок продолжается.
- **`try { ... } catch err { ... }`:** перехватывает любую `EvalError`, привязывая `err.to_value()` (`EvalValue::Map` с ключами `code`, `message`, `exit_code`, `span_start`, `span_end`) в изолированном кадре `catch`.

### Коды ошибок `E0201`–`E0214`

| Код | Вариант `EvalErrorCode` | Категория | Когда возникает |
| --- | --- | --- | --- |
| `E0201` | `CommandFailed` | `Command` | Команда или `$(...)` завершилась с ненулевым кодом |
| `E0202` | `UndefinedVariable` | `Variable` | Обращение к несуществующей переменной при `unset_var_is_error = true` |
| `E0203` | `TypeMismatch` | `Type` | Несовместимые типы в операции или индексации |
| `E0204` | `DivisionByZero` | `Arithmetic` | Деление или остаток от деления на `0` / `0.0` |
| `E0205` | `IntegerOverflow` | `Arithmetic` | Переполнение `i64` в `checked_add`/`sub`/`mul`/`neg` |
| `E0206` | `IndexOutOfBounds` | `Runtime` | Индекс за пределами списка или строки |
| `E0207` | `MaxCallDepthExceeded` | `Recursion` | Превышен лимит `MAX_CALL_DEPTH` при рекурсии |
| `E0208` | `MaxAliasDepthExceeded` | `Alias` | Превышен лимит `MAX_ALIAS_DEPTH` при цепочке алиасов |
| `E0209` | `AliasCycleDetected` | `Alias` | Циклическая ссылка (`alias a='b'; alias b='a'`) |
| `E0210` | `ArityMismatch` | `Runtime` | Неверное число аргументов пользовательской функции |
| `E0211` | `UndefinedFunction` | `Runtime` | Вызов несуществующей функции (не найдена ни в `FunctionTable`, ни в `EvalHooks`) |
| `E0212` | `SubstLimitExceeded` | `Runtime` | Вывод `$(...)` превысил `max_subst_bytes` |
| `E0213` | `HookAborted` | `Hook` | `EvalHooks::on_eval_start` вернул `Err(reason)` |
| `E0214` | `InvalidControlFlow` | `ControlFlow` | `break` / `continue` вне цикла |

## 4. Области видимости, значения и расширение

### `ScopeStack`

- Глобальный кадр всегда существует и **никогда** не снимается (`pop_frame()` возвращает `false`).
- `let x = ...` вызывает `define_local` — пишет строго в верхний кадр (`if`, `for`, `while`, `match`, `try/catch`, вызов `fn`). Переменная **не утекает** наружу.
- `export X = ...` добавляет переменную в `global_exports`. В дочерние процессы и `run_legacy_sh` передаётся **только** `exported_pairs()`.
- `ScopeStack::env_diff(before, after)` возвращает `EnvDiff { added, changed, removed }` для журнала инцидентов `dimash-history`.

### Строгая типизация `EvalValue`

- **Нет неявной shell-магии:** `"" == 0` и `false == 0` возвращают `false`.
- Численные сравнения и арифметика допускают пару `(Int, Float)`.
- `to_exit_code()`: `Bool(true) => 0`, `Bool(false) => 1`, `Int(n) => n.clamp(0, 255) as i32`.

### Нюансы интеграции с `dimash-syntax`

- В текущей грамматике `dimash-syntax` лексер классифицирует токен вида `err["exit_code"]` как glob-класс; в тестах `try/catch` словарь ошибки возвращается напрямую из блока и проверяется на уровне `EvalValue::Map`.
- Вызов пользовательской функции в позиции инструкции (`Stmt::Command`) сначала проверяет `FunctionTable` (передавая аргументы как `EvalValue::Str`), а вызов в позиции выражения (`return f(x)`) — `FunctionTable`, затем `EvalHooks::call_external_fn`.
- Мост `run_legacy_sh` **никогда** не вызывается автоматически при ошибках парсера или `dimash-eval`.

## 5. Рецепты: «как изменить X»

| Задача | Куда идти | Что проверить |
| --- | --- | --- |
| **Добавить новый тип `EvalValue`** | `src/value/mod.rs`, `src/value/ops.rs` | `type_name`, `is_truthy`, `to_arg_string`, `Display`, тесты равенства |
| **Добавить новый код ошибки** | `src/error/codes.rs` | Стабильный номер `E02XX`, `default_hint`, тест уникальности в `error/tests.rs` |
| **Добавить новый Lua-хук** | `src/hooks/mod.rs` + точка вызова в `control/` или `expr/` | Бесплатный no-op дефолт, обновление `docs/lua/api.md` |
| **Изменить лимиты рекурсии/алиасов/подстановки** | `EvalConfig` в `src/control/mod.rs` и константы `MAX_*` | Тесты превышения лимитов и сохранения стектрейса |
| **Подключить реальный OS-исполнитель** | Реализовать `CommandExecutor` в `dimash-cli/src/wiring/` поверх `dimash-runtime` | Передача `env`, `redirects`, `background`, `capture_stdout` |
