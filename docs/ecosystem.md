# Контракт экосистемы `dimash` ↔ `dimaster`

Документ фиксирует стабильный слабосвязанный протокол (loose coupling) между
командным интерпретатором `dimash` и терминалом/набором утилит `dimaster`.

Оба проекта обязаны **на 100% работать друг без друга**:
- при отсутствии `dimaster` `dimash` использует встроенные реализации (`resolve_z_target`, встроенная история, вывод JSON, `pretty.rs`, системные утилиты);
- при отсутствии `dimash` `dimaster` запускает любой пользовательский shell (`zsh`, `bash`, `fish` и т.д.).

Никаких compile-time зависимостей между репозиториями нет.

## 1. Обнаружение возможностей (Capability Layer)

Реализация: `crates/dimash-cli/src/ecosystem/caps.rs`.

- Обнаружение выполняется **один раз** при старте интерактивного REPL (`repl_loop`).
- В неинтерактивных режимах (`-c`, скрипт, `--no-config`) поиск `dimaster` и `spawn` **не выполняются**.
- Порядок поиска бинарника:
  1. `dimash.ecosystem.dimaster_bin` (из Lua-конфига),
  2. переменная окружения `DIMASTER_BIN`,
  3. `dimaster` в `PATH`.

> Начиная с `0.6.2`, `dimash` корректно раскрывает ведущий `~/` при запуске
> бинарников по пути (например, `~/.local/bin/dimaster`). Чтобы вызывать
> `dimaster` и `dimash` без полного пути в любой сессии, добавьте
> `PATH=$HOME/.local/bin:$PATH` в `~/.config/environment.d/10-local-bin.conf`.

## 2. Протокол переменных окружения

| Переменная | Кто ставит | Значение | Назначение |
| --- | --- | --- | --- |
| `DIMASTER_SHELL` | `dimash` (REPL) | `dimash` | Идентификация shell для `dimaster` и дочерних инструментов |
| `DIMASTER_CAPS` | `dimash` (REPL) | `history,jump,osc,pretty,prompt,theme,trash,tui,view` (отсортировано, через `,`) | Активные модули экосистемы в текущей сессии |
| `DIMASTER_BIN` | `dimaster` / пользователь | `/path/to/dimaster` | Переопределение пути к бинарнику `dimaster` |
| `TERM_PROGRAM` | `dimaster` | `dimaster` | Признак запуска внутри терминала DimaSter (требуется для `icat`) |
| `DIMASTER_STARTUP_FETCH` | `dimaster` | любое непустое | Однократный запуск `dimaster fetch` при старте REPL |

## 3. CLI-контракты подкоманд `dimaster`

| Модуль | Вызов из `dimash` | Fallback при отсутствии/сбое |
| --- | --- | --- |
| `jump` | `dimaster jump <parts...>` → путь каталога в `stdout` | `resolve_z_target` поверх `history.jsonl` |
| `history` | `dimaster history search --query <q> --session <id>` | Встроенный `SearchOverlay` (`Ctrl-R`) и навигация |
| `history` | `dimaster history record --cmd ... --cwd ... --exit ... --duration ... --session ... --shell dimash` | Локальный `history.jsonl` |
| `view` | `dimaster view -f <json\|csv\|tsv>` (данные в `stdin`) | Стандартный вывод в `stdout` |
| `trash` | Подсказка `dimaster trash -- <targets...>` для опасного `rm` | Прямой запуск `rm` с текущими guard-правилами |
| `pretty` | `dimaster <find\|search\|tree\|list\|show\|changes\|pack\|unpack> ...` | `wiring/pretty.rs` или системные утилиты |
| `tui` | `dimaster docker`, `dimaster top`, `dimaster icat <files...>` | Системные утилиты / пропуск (`icat` только при `TERM_PROGRAM=dimaster`) |

Все интерактивные обёртки (`pretty`, `tui`, `view`) отключаются при `capture_stdout == true`, чтобы не ломать пайпы, скрипты и `$(...)`.

## 4. Stdout-маркеры `dimaster history search`

`dimaster history search` рисует TUI в `stderr` и возвращает выбор в `stdout`:

- `__DIMASTER_RUN__:<команда>` — немедленно выполнить команду.
- `__DIMASTER_EDIT__:<команда>` — поместить команду в строку редактирования.
- пустой вывод / иной текст — отмена без изменений.

## 5. OSC-последовательности

Реализация: `crates/dimash-cli/src/editor/osc.rs` (управляется модулем `osc`).

| Код | Последовательность | Когда отправляется |
| --- | --- | --- |
| `OSC 7` | `\x1b]7;file://localhost<percent-encoded-cwd>\x07` | Перед каждым промптом |
| `OSC 8` | `\x1b]8;;<url>\x1b\\<label>\x1b]8;;\x1b\\` | Гиперссылки в выводе |
| `OSC 133;A` | `\x1b]133;A\x07` | Начало промпта |
| `OSC 633;E` | `\x1b]633;E;<sanitized-cmd>\x07` | Перед запуском команды |
| `OSC 133;C` | `\x1b]133;C\x07` | Начало вывода команды |
| `OSC 133;D` | `\x1b]133;D;<exit_status>\x07` | Завершение команды с кодом возврата |

## 6. Настройка через Lua (`dimash.ecosystem`)

```lua
dimash.ecosystem.enabled = true
dimash.ecosystem.dimaster_bin = nil -- или "/home/u/.local/bin/dimaster"
dimash.ecosystem.trash_policy = "hint" -- "hint" | "confirm" | "off"

dimash.ecosystem.modules.jump = true
dimash.ecosystem.modules.history = true
dimash.ecosystem.modules.view = true
dimash.ecosystem.modules.prompt = true
dimash.ecosystem.modules.osc = true
dimash.ecosystem.modules.trash = true
dimash.ecosystem.modules.pretty = true
dimash.ecosystem.modules.tui = true
dimash.ecosystem.modules.theme = true

dimash.ecosystem.fallbacks.tree = "ls -R"
```

## 7. Синхронизация темы (`theme.json`)

- Путь: `$XDG_STATE_HOME/dimas/theme.json` (fallback `~/.local/state/dimas/theme.json`).
- Записывается атомарно со стороны `DimaSter` при старте, смене скина и hot-reload конфига (отключается через `ecosystem = { export_theme = false }`).
- Читается `dimash` через `crates/dimash-cli/src/ecosystem/theme.rs` (0 внешних крейтов, кэш по `mtime`).
- Формат схемы `version: 1`:
  `version`, `background`, `foreground`, `accent`, `success`, `warning`, `error`, `muted`, `ansi` (16 hex-цветов).

## 8. Проверка безопасности и диагностика

- `dimash guard check [--json] "<команда>"`: статический анализ AST-guard без выполнения команды. Код выхода `0` (безопасно) или `1` (найдены нарушения).
- `dimaster doctor [--json]`: проверка бинарников, версий, `theme.json`, конфига и истории `dimash` (`0600`), переменных `DIMASTER_SHELL`/`DIMASTER_CAPS`.
- `DimaSter` → `Edit config` (`Ctrl+Shift+P`) автоматически включает все `.lua` файлы из `~/.config/dimash/`.
- При запуске `dimash` терминал `DimaSter` не инжектит дублирующие `DIMASTER_ALIASES`.

## 9. Быстрый старт за 3 команды

```sh
dimaster --setup          # создаст конфиги, theme.json и стартовый ~/.config/dimash/init.lua
dimaster doctor           # проверит связку DimaSter + DimaSh
dimash guard check --json "rm -rf /"
```
