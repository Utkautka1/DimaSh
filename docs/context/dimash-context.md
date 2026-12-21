# Крейт `dimash-context`

Подсистема контекстов проекта/SSH, fail-safe проверки доверия к локальным конфигам (нативный SHA-256 по FIPS 180-4) и статического анализатора безопасности AST-guard для интерпретатора `dimash`.

---

## 1. Назначение и гарантии

- `#![forbid(unsafe_code)]` — ни одной небезопасной операции.
- `0` внешних зависимостей: только `std` и `dimash-syntax`.
- `0` `unwrap()` / `expect()` / `panic!()` / `todo!()` / `dbg!()` в продакшн-коде.
- Строгие doc-комментарии (`missing_docs = "warn"`) и декомпозиция по смысловым подпапкам.
- Полная кастомизация через trait-контракты `ContextHooks`, `ContextDetector`, `GuardRule` и `ConfirmPrompter` без циклической зависимости от `dimash-lua`.

---

## 2. Архитектура и поток данных

```mermaid
flowchart TD
    CWD["Текущий каталог + Env"] --> Detect["detect (walker + env)"]
    Detect --> Profile["profile (ContextManager)"]
    LocalCfg["Локальный конфиг (.dimash.lua)"] --> Trust["trust (TrustStore + SHA-256)"]
    Trust -->|Trusted| Profile
    Trust -->|Untrusted / HashMismatch| Deny["Отказ E0503"]
    Profile --> Guard["guard (GuardEngine)"]
    AST["AST из dimash-syntax"] --> Guard
    Hooks["hooks (ContextHooks / GuardRule)"] -.-> Detect
    Hooks -.-> Guard
    Guard -->|Allow / AllowWithWarning| Exec["Выполнение команды"]
    Guard -->|Blocked| Err["Ошибка E0506"]
```

---

## 3. Структура модулей

| Подпапка | Файлы | Ответственность |
|---|---|---|
| `src/error/` | `mod.rs` | Типизированные ошибки `ContextError`, коды `E0501`–`E0508`, категории `ContextErrorKind`, псевдоним `ContextResult<T>` |
| `src/detect/` | `mod.rs`, `walker.rs` | Поиск проектных маркеров вверх по дереву с защитой от symlink-циклов и лимитом `max_depth`; анализ `DIMASH_ENV`, `KUBECONFIG`, SSH-переменных |
| `src/profile/` | `mod.rs`, `format.rs` | `ContextProfile`, `ProfileSource`, слияние слоёв `merge_profiles`, фасад `ContextManager` и форматирование сводки |
| `src/trust/` | `mod.rs`, `sha256.rs`, `persist.rs` | Нативный SHA-256 (FIPS 180-4), `TrustStore` (`allow`/`revoke`/`list`/`check`/`require_trusted`), атомарная запись через temp+rename с правами `0600` на Unix |
| `src/guard/` | `mod.rs`, `mode.rs`, `confirm.rs`, `rules.rs`, `analyzer.rs` | Режимы `GuardMode`, контракт `ConfirmPrompter`, встроенные правила безопасности, полный рекурсивный обход AST и движок `GuardEngine` |
| `src/hooks/` | `mod.rs` | Точки расширения `ContextDetector`, `GuardRule`, `ContextHooks`, `NoopContextHooks` |

---

## 4. Коды ошибок (`E0501`–`E0508`)

| Код | Вариант `ContextErrorCode` | Категория | Когда возникает |
|---|---|---|---|
| `E0501` | `InvalidGuardMode` | `Guard` | Передан неизвестный режим вместо `off`, `warn` или `block` |
| `E0502` | `ConfigNotFound` | `Trust` | Указанный локальный конфиг не существует |
| `E0503` | `UntrustedConfig` | `Trust` | Файл отсутствует в `TrustStore` или его SHA-256 изменился |
| `E0504` | `InvalidTrustStore` | `Trust` | Повреждён формат файла списка доверенных |
| `E0505` | `Io` | `Io` | Ошибка чтения/записи ФС или хранилища доверенных |
| `E0506` | `GuardBlocked` | `Guard` | Выполнение команды заблокировано AST-guard |
| `E0507` | `DepthLimitExceeded` | `Detect` | Превышен лимит глубины обхода каталогов или рекурсии |
| `E0508` | `HookError` | `Hook` | Сбой пользовательского хука контекста или правила |

---

## 5. Модель доверия и нативный SHA-256

1. Реализация `src/trust/sha256.rs` строго следует **NIST FIPS 180-4** (проверяется векторами `""`, `"abc"` и `"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"`).
2. `TrustStore` работает по принципу **fail-safe**: любой новый файл конфигурации возвращает `TrustDecision::Untrusted`.
3. `allow(&path)` канонизирует путь (`fs::canonicalize`), вычисляет SHA-256 байтового содержимого и сохраняет запись в карте.
4. Изменение **даже одного байта** файла при следующей проверке даёт `TrustDecision::HashMismatch`, а `require_trusted()` возвращает `E0503`.
5. Формат файла на диске: `<64-hex-sha256> <byte_len>:<utf8_path>\n`. Префикс длины исключает неоднозначность для путей с пробелами, табами и переносами строк.
6. Запись выполняется атомарно: временный файл в той же директории с правами `0600` (на Unix), `sync_all()` и `rename()`.

---

## 6. Профили и приоритет наложения слоёв

`ProfileSource` задаёт строгий порядок приоритетов (от низкого к высокому):

1. `Global` — базовые настройки по умолчанию или результат автодетекта.
2. `UserLua` — пользовательский доверенный Lua-профиль.
3. `TrustedProject` — локальный проектный профиль, прошедший проверку `TrustStore`.
4. `SessionOverride` — временное переопределение в текущей сессии.

При слиянии (`merge_profiles`):
- `id`, `name`, `guard_mode` и `source` берутся из самого приоритетного слоя;
- `root` переопределяется, если в более приоритетном слое он `Some(...)`;
- `is_prod` является монотонным (`target.is_prod || layer.is_prod`) — более слабый слой не снимает флаг prod;
- `env_tags` объединяются с сохранением порядка и без дубликатов.

---

## 7. Статический AST-guard

### Режимы (`GuardMode`)

| Режим | Поведение при опасных находках |
|---|---|
| `off` | Проверка пропускается, возвращается `GuardDecision::Allow` |
| `warn` | Вызывается `ConfirmPrompter::confirm`; при отказе — `Blocked`, при согласии — `AllowWithWarning` |
| `block` | Немедленная блокировка (`GuardDecision::Blocked`, `into_result()` даёт `E0506`) |

### Встроенные правила (`src/guard/rules.rs`)

- `guard.mass_delete` — `rm -rf` / `rm -r -f` / `--recursive --force` с целями `/`, `/*`, `~`, `~/`, `~/*`, `*`, `$HOME`, `$HOME/`.
- `guard.critical_path` — удаление критических системных путей (`/etc`, `/boot`, `/dev/*`, кроме `/dev/null`).
- `guard.dd_device` — команда `dd` с `of=/dev/...` (кроме `/dev/null`).
- `guard.redirect_critical_path` — перенаправления `>`, `>>`, `&>` в критические системные пути (кроме `/dev/null`).
- `guard.prod_destructive` — запуск разрушительных команд (`rm`, `rmdir`, `dd`, `mkfs`, `fdisk`, `shutdown`, `reboot`, `kill`, `pkill`, `dropdb`, `truncate`) при `is_prod == true`.

### Полный обход AST (`src/guard/analyzer.rs`)

Анализатор рекурсивно проходит: `Pipeline`, `List`, `If` (включая `else if` и `else`), `For`, `While`, `Match` (включая guard-выражения), `FnDef`, `Let`, `Export`, `TryCatch`, `Background`, `Return`, `Expr`, `Command` (имя, аргументы, перенаправления, `env_overrides`), а также `WordPart::CmdSubst` и `Expr::CmdSubst` (`$(...)`) через повторный вызов `dimash_syntax::parse_source` с лимитом глубины `MAX_GUARD_DEPTH = 32`.

---

## 8. Контракты расширения (`src/hooks/mod.rs`)

- `ContextDetector` — пользовательский детектор профиля по `cwd` и переменным окружения.
- `GuardRule` — дополнительное правило анализа команд для регистрации в `GuardEngine::register_rule`.
- `ContextHooks` — уведомления `on_profile_changed`, `on_guard_findings`, доступ к пользовательским детекторам и правилам.
- `NoopContextHooks` — реализация по умолчанию с нулевой стоимостью.

---

## 9. Рецепты «как изменить X»

- **Добавить новое встроенное правило guard**: добавьте проверку в `src/guard/rules.rs` (вызов внутри `check_builtin_command`), присвойте стабильный `rule_id` и добавьте тест в `tests/context_integration.rs`.
- **Добавить новый маркер проекта**: допишите имя файла/каталога в `DEFAULT_PROJECT_MARKERS` в `src/detect/walker.rs`.
- **Подключить Lua-правило без правки крейта**: реализуйте trait `GuardRule` в `dimash-lua` и передайте экземпляр в `GuardEngine::register_rule`.
- **Изменить формат вывода `context`**: правьте только `format_context_summary` в `src/profile/format.rs`.
- **Добавить новый env-маркер prod**: обновите `check_is_prod` в `src/detect/mod.rs` и добавьте интеграционный тест.
