# Крейт `dimash-data` — гибридные пайплайны `Bytes`/`Value`

Крейт `dimash-data` реализует структурированные потоки данных командного интерпретатора `dimash`, встроенные операторы (`where`, `select`, `sort`, `take`), нативные кодеки JSON/JSONL/таблиц и точки расширения для Lua — **на чистом Rust `std` с нулём внешних зависимостей** (без `serde` и `serde_json`).

- **Расположение:** `crates/dimash-data/`
- **Безопасность:** `#![forbid(unsafe_code)]`, `0` `unwrap()` / `expect()` / `panic!()` в продакшн-коде.
- **Функции:** все функции ≤ 25 строк, строгий SRP.
- **Зависимости:** только `std` (0 внешних crate'ов).

---

## 1. Архитектура и структура `src/`

```text
crates/dimash-data/
├── Cargo.toml
├── src/
│   ├── lib.rs              # #![forbid(unsafe_code)], публичные реэкспорты
│   ├── error/
│   │   └── mod.rs          # DataErrorCode (E0401–E0410), DataErrorKind, DataError, DataResult
│   ├── value/
│   │   ├── mod.rs          # DataValue, TableData (схема колонок + строки)
│   │   ├── path.rs         # Безопасный доступ к вложенным полям a.b.c
│   │   └── compare.rs      # Детерминированное сравнение смешанных типов и NaN
│   ├── codec/
│   │   ├── mod.rs          # Публичный API кодеков
│   │   ├── utf8.rs         # bytes_to_string_strict / bytes_to_string_lossy
│   │   ├── unicode_width.rs# display_width, truncate_to_width, pad_to_width
│   │   ├── json_encode.rs  # RFC 8259 компактный и pretty JSON-кодировщик
│   │   ├── json_decode.rs  # RFC 8259 парсер с лимитом глубины и суррогатами UTF-16
│   │   ├── jsonl.rs        # Построчный JSONL кодек с обработкой BrokenPipe
│   │   └── table.rs        # TableStyle и DefaultTableFormatter
│   ├── predicate/
│   │   ├── mod.rs          # CompareOp, Predicate, SortKey
│   │   ├── parse.rs        # Токенизатор и рекурсивный парсер предикатов
│   │   └── eval.rs         # Безопасное вычисление предикатов (null/missing/mixed)
│   ├── ops/
│   │   ├── mod.rs          # Реэкспорт операторов
│   │   ├── filter.rs       # op_where
│   │   ├── select.rs       # op_select
│   │   ├── sort.rs         # op_sort
│   │   └── take.rs         # op_take
│   ├── stream/
│   │   └── mod.rs          # DataStream, StreamLimits, BridgeWriteStatus, write_value_bridge
│   └── hooks/
│       └── mod.rs          # BridgeFormat, DataOperator, TableFormatter, DataHooks, NoopDataHooks
└── tests/
    └── data_integration.rs # 8 сквозных интеграционных тестов
```

---

## 2. Поток данных в гибридном пайплайне

```mermaid
flowchart LR
    Src["Источник: DataValue / JSON / JSONL / Bytes"]
    Stream["DataStream::{Bytes, Value}<br/>StreamLimits (16 MiB / 100k items)"]
    Where["op_where (predicate/)"]
    Sort["op_sort (compare_values / custom_comparator)"]
    Select["op_select (a.b.c -> Table/List/Record)"]
    Take["op_take (n >= 0)"]
    Bridge{"write_value_bridge"}
    Jsonl["codec::jsonl<br/>(EPIPE -> BrokenPipe)"]
    Table["TableFormatter<br/>(Unicode width + truncation)"]
    Hooks["DataHooks (Lua / NoopDataHooks)"]

    Src --> Stream
    Stream --> Where --> Sort --> Select --> Take --> Bridge
    Bridge -- "BridgeFormat::Jsonl" --> Jsonl
    Bridge -- "BridgeFormat::Table" --> Table
    Hooks -. "custom_operator / comparator / formatter" .-> Sort
    Hooks -.-> Table
```

---

## 3. Коды ошибок (`E0401`–`E0410`)

| Код | Вариант `DataErrorCode` | Категория | Когда возникает |
| --- | --- | --- | --- |
| `E0401` | `InvalidJson` | `Codec` | Синтаксическая ошибка JSON или JSONL (со смещением/номером строки) |
| `E0402` | `JsonDepthExceeded` | `Limit` | Вложенность JSON превышает `MAX_JSON_DEPTH` (64) |
| `E0403` | `InvalidUtf8` | `Codec` | Битый UTF-8 при строгом декодировании (`strict_utf8 = true`) |
| `E0404` | `NonFiniteFloat` | `Codec` | Попытка кодировать `NaN` или `Infinity` в JSON |
| `E0405` | `InvalidPredicate` | `Predicate` | Пустой или некорректный предикат / лишние токены |
| `E0406` | `TypeMismatch` | `Operator` | Оператор вызван на неподходящем типе (например, `where` на `Int`) |
| `E0407` | `InvalidArgument` | `Operator` | Недопустимый аргумент оператора (например, `take -1`) |
| `E0408` | `LimitExceeded` | `Limit` | Превышен лимит байтов или элементов `StreamLimits` |
| `E0409` | `Io` | `Io` | Ошибка чтения/записи потока (кроме штатного `EPIPE`) |
| `E0410` | `HookError` | `Hook` | Ошибка пользовательского оператора или форматтера |

---

## 4. Форматы JSON, JSONL и таблиц

### JSON (RFC 8259)
- `encode_json_compact(&value)` — однострочный компактный JSON.
- `encode_json_pretty(&value)` — форматированный JSON с отступами в 2 пробела.
- `decode_json(input)` / `decode_json_bytes(bytes, strict_utf8)` — рекурсивный парсер с поддержкой `\uXXXX`, суррогатных пар UTF-16, сохранением порядка ключей в `DataValue::Record` и жёстким лимитом `MAX_JSON_DEPTH = 64`.
- `NaN`/`Infinity` отклоняются с кодом `E0404`.
- `DataValue::Bytes` при сериализации в JSON декодируется через lossy UTF-8 (`U+FFFD`), а `DataValue::Table` кодируется как JSON-массив объектов.

### JSONL (построчный JSON)
- `encode_jsonl(&value)` — одна запись на строку (`Table` → строки как объекты, `List` → элементы по строкам, скаляр/запись → одна строка).
- `decode_jsonl(input)` / `decode_jsonl_bytes(bytes, strict_utf8)` — пропускает пустые строки, при ошибке прикрепляет номер строки (1-indexed) в `DataError::offset`.
- `encode_jsonl_to_writer(&value, &mut writer)` — возвращает `Ok(false)` при `ErrorKind::BrokenPipe` (`EPIPE`), не роняя пайплайн.

### Таблицы (`to-table`)
- `DefaultTableFormatter` реализует `TableFormatter` и использует `TableStyle`:
  - `max_col_width` — ограничение ширины ячейки (при усечении добавляется `…`);
  - `null_text` — строка для `null` и отсутствующих ячеек (по умолчанию `"null"`);
  - `show_header` — скрытый заголовок не расширяет ширину колонок;
  - `col_separator` и `header_separator` — настраиваемые разделители.
- `unicode_width` корректно считает ширину ASCII (1), кириллицы (1), комбинируемых знаков (0), CJK/wide/эмодзи (2).

---

## 5. Предикаты и операторы

### Синтаксис предикатов (`parse_predicate`)
- Приоритет: `or` (низший) < `and` < `not` (высший), поддерживаются скобки `(...)`.
- Сравнения: `==`, `!=`, `<`, `<=`, `>`, `>=`, `contains`, `starts-with`, `ends-with`.
- Унарные проверки: `exists <field>`, `is-null <field>`, `not-null <field>`.
- Литералы: `null`, `true`, `false`, целые, `f64`, строки в `'...'` и `"..."` с экранированием, bare words.
- На отсутствующих полях, `null` и несовместимых типах `eval_predicate` никогда не паникует.

### Встроенные операторы (`ops/`)
- `op_where(input, predicate)` — фильтрация `List` и `Table` с сохранением схемы колонок (включая пустой результат).
- `op_select(input, fields)` — проекция колонок и вложенных путей `a.b.c` на `Record`, `List`, `Table`; отсутствующие поля заполняются `DataValue::Null`.
- `op_sort(input, &SortKey { field, desc })` — детерминированная устойчивая сортировка через `compare_values` (`Null < Bool < Int/Float < String < Bytes < List < Record < Table`, `NaN` безопасен).
- `op_take(input, count)` — валидирует `count >= 0` (`E0407` при отрицательном), сохраняет схему таблицы при `0`.

---

## 6. Потоки и мост `Value -> Bytes` (`stream/`)

- `DataStream::{Bytes(Box<dyn Read + Send>), Value(DataValue)}` — единый контракт гибридного пайплайна.
- `StreamLimits` (`DEFAULT_MAX_STREAM_BYTES = 16 MiB`, `DEFAULT_MAX_STREAM_ITEMS = 100_000`) защищает от OOM.
- `read_bytes_limited(reader, max_bytes)` читает чанками по 8 КиБ, повторяет чтение при `EINTR` и немедленно завершается с `E0408` при превышении `max_bytes`.
- `write_value_bridge(value, format, writer, formatter)` прозрачно сериализует `DataValue` в `jsonl` или `table` и возвращает `BridgeWriteStatus::BrokenPipe` при `EPIPE`.

---

## 7. Кастомизация через Lua (`hooks/`)

```mermaid
classDiagram
    class DataHooks {
        <<trait>>
        +on_custom_operator(name, input, args) Option~DataResult~DataValue~~
        +custom_comparator(left, right) Option~Ordering~
        +table_formatter() Option~&dyn TableFormatter~
        +default_bridge_format() BridgeFormat
    }
    class DataOperator {
        <<trait>>
        +name() &str
        +apply(input, args) DataResult~DataValue~
    }
    class TableFormatter {
        <<trait>>
        +format_table(value) DataResult~String~
    }
    class NoopDataHooks
    class DefaultTableFormatter

    DataHooks <|.. NoopDataHooks
    TableFormatter <|.. DefaultTableFormatter
    DataHooks ..> DataOperator
    DataHooks ..> TableFormatter
```

---

## 8. Рецепты «как изменить X»

| Задача | Какие файлы менять | Что проверить |
| --- | --- | --- |
| **Добавить новый оператор** | `src/ops/<op>.rs` → реэкспорт в `src/ops/mod.rs` и `src/lib.rs` | Пустая/одноэлементная/смешанная таблица, `TypeMismatch` |
| **Добавить оператор сравнения в `where`** | `CompareOp` в `src/predicate/mod.rs`, парсер в `parse.rs`, вычисление в `eval.rs` | Поведение на `null`, отсутствующих полях и смешанных типах |
| **Добавить стиль `to-table`** | `TableStyle` / `DefaultTableFormatter` в `src/codec/table.rs` | Выравнивание кириллицы, `show_header = false`, усечение |
| **Подключить Lua-оператор / тему** | Реализовать `DataHooks` / `DataOperator` / `TableFormatter` в `dimash-lua` | Нет цикла зависимостей, обновить `docs/lua/api.md` |
| **Изменить лимит буфера/глубины** | `MAX_JSON_DEPTH` в `codec/json_decode.rs` или `StreamLimits` в `stream/mod.rs` | Тест превышения лимита возвращает `E0402` / `E0408` |
