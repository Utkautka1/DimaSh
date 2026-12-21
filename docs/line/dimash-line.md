# `dimash-line` — интерактивный редактор строки терминала

Крейт `crates/dimash-line` реализует интерактивный редактор командной строки `dimash` без внешних зависимостей поверх:

- `dimash-syntax` (`tokenize_lossy`, `parse_source`, `ParseStatus`, `TokenKind`);
- `dimash-context` (`GuardEngine` для подсветки опасных команд в реальном времени);
- `dimash-history` (`HistoryEntry`, `SearchQuery`, `StatusFilter`, `search_entries`).

## Архитектура

```mermaid
flowchart LR
    T[terminal::sys / RawModeGuard] --> K[KeyDecoder]
    K --> M[Keymap Emacs/Vi + KeymapHook]
    M --> B[LineBuffer UTF-8]
    B --> H[Highlighter + GuardEngine]
    B --> C[CompletionEngine + Timeout]
    B --> P[PromptEngine + Timeout]
    B --> S[HistoryNavigator / IncrementalSearch]
    H --> R[DiffRenderer]
    P --> R
```

## Модули

| Модуль | Назначение |
| --- | --- |
| `src/error/` | Коды ошибок `E0701`–`E0706`, `LineError`, `LineResult`. |
| `src/terminal/sys.rs` | Изолированный `extern "C"` слой (`termios`, `tcgetattr`, `tcsetattr`, `ioctl(TIOCGWINSZ)`, `read` с `EINTR`, `isatty`) и mock-совместимый трейт `TerminalBackend`. |
| `src/terminal/raw_guard.rs` | RAII-охранник `RawModeGuard`, восстанавливающий `termios` при любом выходе (`Drop`, ошибка, отмена) и поддерживающий `reenter()` для временной передачи терминала дочерним процессам. |
| `src/terminal/key.rs` | Потоковый декодер `KeyDecoder`: стрелки, `Home`/`End`/`Delete`, `Ctrl`/`Alt`, многобайтовый UTF-8 и bracketed paste `\x1b[200~...\x1b[201~`. |
| `src/terminal/render.rs` | `WinSize`, константы `BRACKETED_PASTE_ENABLE`/`DISABLE` и дифференциальный рендерер `DiffRenderer` (минимальный ANSI-патч для ≤ 2 мс p95). |
| `src/buffer/` | `LineBuffer`: курсор строго на границах UTF-8, перемещение по символам/словам/строкам, проверка `ParseStatus::Incomplete`, безопасная вставка `insert_paste` без автозапуска. |
| `src/keymap/` | `KeymapMode::Emacs` и переключаемый `KeymapMode::Vi` (`Insert` ↔ `Normal`) с приоритетным вызовом `KeymapHook`. |
| `src/highlight/` | `Highlighter` и `ColorTheme`: команды, неизвестные команды, строки, операторы, ключевые слова, комментарии, переменные и `Style::GuardRisk` от `GuardEngine`. |
| `src/completion/` | `CompletionEngine`, `CompletionRule`, `CompletionMenu`, `complete_paths`, `complete_executables`, `complete_rules` с жёстким таймаутом через `mpsc::recv_timeout`. |
| `src/prompt/` | `PromptContext`, `default_prompt` (полный путь с сокращением `$HOME` до `~`), `PromptEngine` с жёстким таймаутом и откатом к `default_prompt`. |
| `src/search_ui/` | `HistoryNavigator` (Up/Down по префиксу) и `IncrementalSearch` (`Ctrl-R` по подстроке + фильтр `context`/`StatusFilter`). |
| `src/hooks/` | `PromptProvider`, `CompletionProvider`, `HighlightTheme`, `KeymapHook`, `LineHooks`, `NoopLineHooks`. |

## Коды ошибок (`E0701`–`E0706`)

| Код | Вариант | Причина |
| --- | --- | --- |
| `E0701` | `NotATerminal` | Входной дескриптор не является TTY. |
| `E0702` | `TermiosFailed` | Ошибка `tcgetattr` / `tcsetattr`. |
| `E0703` | `WinSizeFailed` | Ошибка `ioctl(TIOCGWINSZ)`. |
| `E0704` | `ReadFailed` | Ошибка `read` (кроме повторяемого `EINTR`). |
| `E0705` | `ProviderTimeout` | Провайдер промпта или автодополнения превысил таймаут. |
| `E0706` | `ProviderFailed` | Внешний провайдер завершился с ошибкой. |

## Безопасность `termios` и bracketed paste

1. `RawModeGuard::enter` проверяет `is_tty()`, сохраняет исходный `Termios`, переводит терминал в raw-режим (`~ECHO`, `~ICANON`, `~ISIG`, `~OPOST`, `VMIN=1`, `VTIME=0`) и восстанавливает его в `Drop` и `restore()`.
2. `KeyDecoder` выделяет текст между `\x1b[200~` и `\x1b[201~` в одно событие `Key::Paste(String)`. Оно преобразуется в `EditorAction::InsertPaste`, а `LineBuffer::insert_paste` нормализует переводы строк и удаляет управляющие символы (`ESC`, `NUL`), **никогда** не запуская команду автоматически.

## Карта клавиш (`Emacs` и `Vi`)

| Клавиша | Режим | Действие |
| --- | --- | --- |
| `Ctrl-A` / `Home` / `0` | Emacs / Vi Normal | В начало строки |
| `Ctrl-E` / `End` / `$` | Emacs / Vi Normal | В конец строки |
| `Ctrl-W` | Общий | Удалить слово слева |
| `Ctrl-U` | Общий | Удалить до начала строки |
| `Ctrl-K` | Общий | Удалить до конца строки |
| `Ctrl-L` | Общий | Очистить экран |
| `Ctrl-C` / `Ctrl-D` | Общий | Прервать строку / EOF |
| `Ctrl-R` | Общий | Обратный поиск по истории |
| `Alt-B` / `b`, `Alt-F` / `w` | Emacs / Vi Normal | Слово влево / вправо |
| `Esc` / `i` / `a` / `A` / `I` | Vi | Переключение `Insert` ↔ `Normal` |
| `h` / `j` / `k` / `l` / `x` | Vi Normal | Навигация и удаление символа |

## Контракт таймаутов (`CompletionEngine` и `PromptEngine`)

Внешние провайдеры (`PromptProvider`, `CompletionProvider`) исполняются в отдельном потоке с ожиданием через `mpsc::recv_timeout`. При превышении лимита (`DEFAULT_PROMPT_TIMEOUT = 80ms`, `DEFAULT_COMPLETION_TIMEOUT = 120ms`):

- ввод **не блокируется**;
- `PromptEngine` возвращает `default_prompt(ctx)` и `used_fallback = true`;
- `CompletionEngine` возвращает встроенных кандидатов (`builtins`, `PATH`, пути, правила) и `used_fallback = true`;
- в поле `warning` записывается `LineError` с кодом `E0705` (`ProviderTimeout`).

## Как изменить X

- **Добавить новую цветовую тему**: реализуйте `HighlightTheme` и передайте `ColorTheme` в `Highlighter::new`.
- **Переопределить клавиши**: реализуйте `KeymapHook::map_key`, возвращая `Some(EditorAction::...)`.
- **Добавить правила автодополнения флагов**: передайте список `CompletionRule` в `CompletionEngine::new`.
- **Подключить кастомный промпт**: реализуйте `PromptProvider` и передайте в `PromptEngine::render`.

## Бенчмарк p95 подсветки и перерисовки

Интеграционный бенчмарк [`bench_render_highlight.rs`](../../crates/dimash-line/tests/bench_render_highlight.rs) измеряет полный кадр интерактивного ввода: `Highlighter::highlight` (с проверкой `GuardEngine`) → `Highlighter::render_ansi` → `DiffRenderer::render_diff` на 1000 итерациях (кириллица, пайпы, кавычки, `dd if=/dev/zero of=/dev/sda`, `echo $(rm -rf /)`).

```bash
cargo test --release -p dimash-line --test bench_render_highlight -- --nocapture
```

| Профиль | `min` | `p50` | `p95` | `p99` | `max` | Бюджет NFR |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `debug` | `18.9 мкс` | `24.1 мкс` | **`29.4 мкс`** | `37.9 мкс` | `73.0 мкс` | ≤ `2000 мкс` |
| `release` | `2.0 мкс` | `2.4 мкс` | **`3.4 мкс`** | `4.5 мкс` | `36.4 мкс` | ≤ `2000 мкс` |
