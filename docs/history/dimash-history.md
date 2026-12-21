# Крейт `dimash-history` — журнал команд, поиск и снимки сбоев

Крейт `dimash-history` реализует append-only историю команд в формате JSONL, Unicode-безопасный поиск, снимки сбоев (`IncidentSnapshot`) с кольцевым буфером хвоста вывода и маскированием секретов, экспорт в JSON/Markdown и контракты расширения для Lua — **поверх нативного кодека `dimash-data` без внешних зависимостей**.

- **Расположение:** `crates/dimash-history/`
- **Безопасность:** `#![forbid(unsafe_code)]`, `0` `unwrap()` / `expect()` / `panic!()` в продакшн-коде.
- **Функции:** все функции ≤ 25 строк, строгий SRP.
- **Зависимости:** только `dimash-data` (0 внешних crate'ов).

---

## 1. Архитектура и структура `src/`

```text
crates/dimash-history/
├── Cargo.toml
├── src/
│   ├── lib.rs                  # #![forbid(unsafe_code)], публичные реэкспорты
│   ├── error/
│   │   └── mod.rs              # HistoryErrorCode (E0601–E0607), HistoryErrorKind, HistoryError
│   ├── model/
│   │   └── mod.rs              # HistoryEntry и конвертация в/из DataValue и JSONL
│   ├── store/
│   │   ├── mod.rs              # StoreConfig, LoadReport, HistoryStore
│   │   └── fs_perms.rs         # Права 0600 на Unix и атомарная перезапись через tmp + rename
│   ├── search/
│   │   └── mod.rs              # StatusFilter, SearchQuery, search_entries, matches_query
│   ├── snapshot/
│   │   ├── mod.rs              # IncidentSnapshot, SnapshotConfig, SnapshotStore
│   │   ├── env_diff.rs         # EnvDiff, EnvChange, compute_env_diff, маскирование секретов
│   │   └── tail_buffer.rs      # TailRingBuffer с безопасной границей UTF-8
│   ├── export/
│   │   └── mod.rs              # export_snapshot_json, export_snapshot_markdown
│   └── hooks/
│       └── mod.rs              # HistoryFilter, SnapshotPolicy, HistoryHooks, NoopHistoryHooks
└── tests/
    └── history_integration.rs  # Сквозные интеграционные тесты
```

---

## 2. Поток данных

```mermaid
flowchart LR
    Exec["Результат команды<br/>(cmd, cwd, exit_code, stdout/stderr)"]
    Filter["HistoryFilter::should_record"]
    Store["HistoryStore (JSONL, 0600)<br/>Атомарная ротация"]
    Search["search_entries<br/>(Unicode prefix/substring/status)"]
    Ring["TailRingBuffer<br/>(безопасный UTF-8 хвост)"]
    Env["compute_env_diff<br/>(маскирование секретов)"]
    Snap["SnapshotStore<br/>(IncidentSnapshot, 0600)"]
    Export["export_snapshot_json /<br/>export_snapshot_markdown"]
    Hooks["HistoryHooks<br/>(Lua / NoopHistoryHooks)"]

    Exec --> Filter --> Store --> Search
    Exec --> Ring --> Snap
    Exec --> Env --> Snap
    Snap --> Export
    Hooks -. "фильтр / политика / шаблоны" .-> Filter
    Hooks -.-> Snap
    Hooks -.-> Export
```

---

## 3. Коды ошибок (`E0601`–`E0607`)

| Код | Вариант `HistoryErrorCode` | Категория | Когда возникает |
| --- | --- | --- | --- |
| `E0601` | `Io` | `Io` | Ошибка чтения, записи, создания каталога или переименования файла |
| `E0602` | `CorruptJsonl` | `Format` | Повреждённая строка JSON/JSONL (с номером строки) |
| `E0603` | `InvalidUtf8` | `Codec` | Некорректная последовательность байтов UTF-8 |
| `E0604` | `InvalidEntry` | `Format` | Отсутствует обязательное поле или неверный тип поля в записи/снимке |
| `E0605` | `Codec` | `Codec` | Ошибка кодирования/декодирования `dimash-data` |
| `E0606` | `Storage` | `Storage` | Ошибка прав доступа или ротации хранилища |
| `E0607` | `Hook` | `Hook` | Ошибка пользовательского хука или политики |

---

## 4. Формат JSONL (`HistoryEntry`)

Каждая строка файла истории — компактный JSON-объект с фиксированным порядком полей, сериализуемый через `dimash_data::encode_json_compact`:

```json
{"id":42,"ts":1700000000,"cmd":"echo Привет","cwd":"/home/user/проект","exit_code":0,"duration_ms":17,"context":"dev","host":"dev-box"}
```

- **Восстановление при сбоях:** при чтении `HistoryStore::load` сырой файл делится по байту `\n`. Битый UTF-8 или повреждённый JSON на одной строке не ломают загрузку остальных: строка пропускается, счётчик `skipped_lines` увеличивается, а описание добавляется в `LoadReport::warnings`.
- **Права и атомарность:** на Unix-платформах файлы создаются и перезаписываются с режимом `0600`. Ротация при превышении `StoreConfig::max_entries` пишет новый файл во временный соседний файл `.name.<pid>.tmp`, выставляет `0600` и атомарно выполняет `rename`.

---

## 5. Безопасность `TailRingBuffer` и маскирование секретов

### `TailRingBuffer`
Хранит последние `max_bytes` байтов `stdout` или `stderr` в `VecDeque<u8>`. При извлечении строки (`to_utf8_string`) функция `find_valid_utf8_start` пропускает лидирующие байты-продолжения UTF-8 (`10xxxxxx`), если усечение прошло посреди многобайтового символа (кириллица, emoji).

### Маскирование секретов (`EnvDiff`)
Функция `compute_env_diff` сравнивает окружение до и после команды и заменяет значения на `***MASKED***` для всех ключей, совпадающих без учёта регистра с базовыми шаблонами:
- `*TOKEN*`
- `*SECRET*`
- `*PASSWORD*`
- `*KEY*`

Дополнительные шаблоны передаются через `SnapshotPolicy::secret_patterns`.

---

## 6. Контракты `HistoryHooks` (интеграция с Lua)

| Трейт | Метод | Назначение |
| --- | --- | --- |
| `HistoryFilter` | `should_record(&HistoryEntry) -> bool` | Решает, записывать ли команду (по умолчанию `NoopHistoryHooks` пропускает пустые и начинающиеся с пробела) |
| `SnapshotPolicy` | `should_snapshot(exit_code, cmd, manual) -> bool` | Когда сохранять снимок сбоя (по умолчанию: `manual \|\| exit_code != 0`) |
| `SnapshotPolicy` | `max_tail_bytes() -> usize` | Размер хвоста `stdout`/`stderr` (по умолчанию 16 КиБ) |
| `SnapshotPolicy` | `secret_patterns() -> &[String]` | Дополнительные glob-маски секретных переменных |
| `SnapshotPolicy` | `markdown_template() -> Option<&str>` | Пользовательский шаблон Markdown с плейсхолдерами `{id}`, `{command}`, `{env_diff}`, ... |
| `SnapshotPolicy` | `transform_snapshot(IncidentSnapshot)` | Позволяет доработать или очистить снимок перед сохранением |

---

## 7. Как изменить поведение

- **Добавить новый фильтр поиска:** расширить `SearchQuery` и добавить функцию-предикат в `src/search/mod.rs`.
- **Изменить лимиты ротации снимков:** настроить `SnapshotConfig::with_max_count(...)` и `with_max_total_bytes(...)`.
- **Добавить новую маску секрета глобально:** дополнить `DEFAULT_SECRET_PATTERNS` в `src/snapshot/env_diff.rs` или вернуть паттерн из Lua-политики.
- **Кастомизировать формат bug-report:** передать шаблон через `SnapshotPolicy::markdown_template()` или вызвать `render_markdown_template`.
