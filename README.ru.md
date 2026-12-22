<p align="center">
  <img src="docs/assets/banner.svg" alt="dimash — быстрый, безопасный и предсказуемый shell на Rust для Linux" width="100%" />
</p>

<p align="center">
  <strong>Быстрый, безопасный и предсказуемый командный интерпретатор (shell) на Rust для Linux.</strong><br/>
  Ноль внешних crate-зависимостей &bull; Строгая модель ошибок &bull; AST Guard &bull; Гибридные пайплайны &bull; Нативная Lua VM &bull; Интеграция с DimaSter
</p>

<p align="center">
  <img alt="Rust 1.85+" src="https://img.shields.io/badge/Rust-1.85%2B-orange?style=for-the-badge&logo=rust" />
  <img alt="Linux" src="https://img.shields.io/badge/Platform-Linux-22c55e?style=for-the-badge&logo=linux&logoColor=white" />
  <img alt="Zero Deps" src="https://img.shields.io/badge/External_Crates-0-38bdf8?style=for-the-badge" />
  <img alt="Cold Start" src="https://img.shields.io/badge/Cold_Start-1.29_ms-818cf8?style=for-the-badge" />
  <img alt="VmRSS" src="https://img.shields.io/badge/Idle_RSS-3.71_MB-c084fc?style=for-the-badge" />
  <img alt="License" src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-64748b?style=for-the-badge" />
</p>

<p align="center">
  <a href="README.md">English</a> &nbsp;|&nbsp; <b>Русский</b>
  <br><br>
  <a href="#живое-демо">Демо</a> &nbsp;|&nbsp;
  <a href="#бенчмарки">Бенчмарки</a> &nbsp;|&nbsp;
  <a href="#установка">Установка</a> &nbsp;|&nbsp;
  <a href="#интерактивные-возможности-и-горячие-клавиши">Возможности</a> &nbsp;|&nbsp;
  <a href="docs/README.md">Документация</a> &nbsp;|&nbsp;
  <a href="CONTRIBUTING.ru.md">Участие</a> &nbsp;|&nbsp;
  <a href="ACCESSIBILITY.md">Доступность</a> &nbsp;|&nbsp;
  <a href="CODE_OF_CONDUCT.md">Кодекс поведения</a> &nbsp;|&nbsp;
  <a href="SECURITY.md">Безопасность</a>
</p>

---

## Живое демо

Записано в чистой изолированной временной сессии без личных данных:

<p align="center">
  <img src="docs/assets/demo.gif" alt="Реальная записанная демонстрация работы dimash" width="100%" />
</p>

## Скриншоты

Все материалы ниже сняты в чистой изолированной временной сессии **без личных данных**:

| Основная сессия (иконки `eza`, `data take`, подсветка синтаксиса) | `tree` (`eza`), `guard status`, `context status` |
| :---: | :---: |
| <img src="docs/assets/screenshot-main.png" alt="Основная интерактивная сессия dimash" width="100%" /> | <img src="docs/assets/screenshot-tree.png" alt="Дерево, guard и контекст в dimash" width="100%" /> |

<p align="center">
  <img src="docs/assets/screenshot-search.png" alt="Интерактивный поиск по истории Ctrl-R в dimash" width="85%" />
</p>

---

## Оглавление

- [Почему `dimash`?](#почему-dimash)
- [Сравнение с другими shell](#сравнение-с-другими-shell)
- [Бенчмарки](#бенчмарки)
- [Установка](#установка)
- [Интерактивные возможности и горячие клавиши](#интерактивные-возможности-и-горячие-клавиши)
- [Интеграция с DimaSter](#интеграция-с-dimaster)
- [Язык и скрипты](#язык-и-скрипты)
- [Полная кастомизация через Lua](#полная-кастомизация-через-lua)
- [Архитектура](#архитектура)
- [Безопасность и модель доверия](#безопасность-и-модель-доверия)
- [CI и автоматические релизы](#ci-и-автоматические-релизы)
- [Документация](#документация)

---

## Почему `dimash`?

Классические shell накопили десятилетия неявного word splitting, тихих ошибок, хрупких плагинов и медленного старта. **`dimash`** объединяет лучшие фишки **Fish**, **Zsh**, **Nushell**, **Zoxide** и **Atuin** в одном быстром Rust-бинарнике с **0 внешних crate'ов**.

- **Быстрый из коробки:** `1.29 мс` медианный холодный старт, `3.38 мс` выполнение пайплайна (**№1 самый быстрый** среди `sh`, `bash`, `zsh`, `fish`), `3.71 MB` RSS в простое.
- **Удобный без плагинов:** подсветка синтаксиса в реальном времени, подчёркивание путей, ghost-подсказки, аббревиатуры (`abbr`), встроенный `z` (frecency), интерактивный поиск `Ctrl-R` и `ls` с иконками.
- **Безопасный по умолчанию:** `#![forbid(unsafe_code)]` в 7 из 9 крейтов, `0` `unwrap()`/`expect()`/`panic!()` в prod, статический AST `GuardEngine` и FIPS 180-4 SHA-256 `TrustStore` для проектных конфигов.
- **100% кастомизация через Lua:** встроенная нативная Lua bytecode VM на чистом Rust с watchdog и сборщиком циклов — внешняя C-библиотека не нужна.

---

## Сравнение с другими shell

| Фишка | `dimash` | `fish` | `zsh` (OMZ) | `bash` | `nushell` |
| --- | :---: | :---: | :---: | :---: | :---: |
| Ноль внешних crate-зависимостей | ✅ | ❌ | ❌ | C | ❌ |
| Явная семантика (без word splitting) | ✅ | ✅ | ❌ | ❌ | ✅ |
| Строгая модель ошибок (`try/catch`, `or`) | ✅ | ❌ | ❌ | нюансы `set -e` | ✅ |
| Live-подсветка синтаксиса из коробки | ✅ | ✅ | плагин | ❌ | ✅ |
| Ghost-подсказки + `Alt-→` по слову | ✅ | ✅ | плагин | ❌ | ✅ |
| Подчёркивание существующих путей | ✅ | ✅ | плагин | ❌ | ❌ |
| Аббревиатуры (`abbr`) прямо в строке | ✅ | ✅ | плагин | ❌ | ❌ |
| Встроенный `z` (frecency) | ✅ | внешний | внешний | внешний | внешний |
| Интерактивный `Ctrl-R` (`exit_code` и `duration`) | ✅ | базовый | плагин | базовый | базовый |
| Статический AST guard (`off`/`warn`/`block`) | ✅ | ❌ | ❌ | ❌ | ❌ |
| Структурированные пайплайны `Value` | ✅ | ❌ | ❌ | ❌ | ✅ |
| SHA-256 allowlist для проектных конфигов | ✅ | ❌ | ❌ | ❌ | ❌ |
| Снапшоты падений с маскированием секретов | ✅ | ❌ | ❌ | ❌ | ❌ |
| Встроенная нативная Lua VM | ✅ | ❌ | ❌ | ❌ | ❌ |
| Нативный промпт DimaSter и OSC 133/633 | ✅ | скрипт | скрипт | скрипт | скрипт |

---

## Бенчмарки

<p align="center">
  <img src="docs/assets/benchmark.svg" alt="Сравнение dimash с sh, bash, zsh и fish" width="100%" />
</p>

Замеры на Linux (`--release`, `--no-config -c`, **25 прогонов**, меньше — лучше). Воспроизведение:

```bash
./scripts/bench-shells.sh 25
```

| Сценарий | `dimash` (med / p95) | `sh` | `bash` | `zsh` | `fish` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `cold_start` (`true`) | **1.29 / 1.41 мс** | 1.32 / 3.45 мс | 1.28 / 1.33 мс | 3.41 / 3.48 мс | 3.40 / 3.49 мс |
| `warm_start` (`true`) | **1.23 / 1.33 мс** 🏆 | 1.27 / 3.46 мс | 1.31 / 3.43 мс | 3.32 / 3.46 мс | 3.46 / 4.05 мс |
| `echo_pipeline` (`printf \| wc -c`) | **3.38 / 3.57 мс** 🏆 | 3.42 / 3.51 мс | 3.42 / 3.80 мс | 3.40 / 3.49 мс | 3.42 / 3.56 мс |
| `branch_and_var` | **1.22 / 1.33 мс** 🏆 | 1.22 / 1.25 мс | 1.26 / 1.32 мс | 1.29 / 3.38 мс | 3.40 / 3.45 мс |
| `heavy_pipeline` (`seq 50k \| grep -c`) | **3.38 / 3.52 мс** 🏆 | 3.39 / 3.51 мс | 3.39 / 3.58 мс | 3.41 / 7.49 мс | 7.57 / 7.71 мс |
| `heavy_script` (40 vars + `if`) | **3.43 / 3.50 мс** | 3.45 / 3.56 мс | 1.38 / 3.66 мс | 3.39 / 4.10 мс | 3.45 / 3.64 мс |

- **Память в простое (`VmRSS`):** **3.71 MB** (бюджет: &le; 10 MB)
- **Перерисовка + подсветка + AST guard (`p95`):** **3.4 мкс** в release (бюджет: &le; 2000 мкс)

---

## Установка

### Одной командой

```bash
curl -fsSL [https://raw.githubusercontent.com/Utkautka1/DimaSh/main/scripts/install.sh](https://raw.githubusercontent.com/Utkautka1/DimaSh/main/scripts/install.sh) | bash
```

### Сборка из исходников и установка по умолчанию (1 команда)

```bash
git clone [https://github.com/Utkautka1/DimaSh.git](https://github.com/Utkautka1/DimaSh.git) && cd DimaSh && ./scripts/install.sh --from-source --set-default
```

### Флаги установщика

| Флаг | Назначение |
| --- | --- |
| `--prefix <DIR>` | Каталог установки (по умолчанию `~/.local`, или `/usr/local` для root) |
| `--version <TAG>` | Конкретный тег GitHub Releases (например `v0.1.0`, по умолчанию `latest`) |
| `--repo <OWNER/REPO>` | Репозиторий GitHub для загрузки релиза |
| `--from-source` | Локальная сборка через `cargo build --release --locked` |
| `--add-to-shells` | Регистрация бинарника в `/etc/shells` (идемпотентно, через `sudo` при необходимости) |
| `--set-default` | Регистрация в `/etc/shells` и вызов `chsh -s <binary>` |
| `--dry-run` | Предпросмотр всех действий без изменения системы |
| `--uninstall` | Чистое удаление бинарника и записи из `/etc/shells` |

> [!TIP]
> Вернуть логин-шелл обратно можно в любой момент командой `chsh -s /usr/bin/zsh`.

---

## Интерактивные возможности и горячие клавиши

| Клавиша / команда | Действие |
| --- | --- |
| `→` / `End` / `Ctrl-E` | Курсор вправо или принять всю ghost-подсказку в конце строки |
| `Alt-→` / `Alt-F` | Слово вправо или принять следующее слово подсказки |
| `←` / `Alt-←` / `Alt-B` | Курсор влево / слово влево |
| `Ctrl-A` / `Home` | В начало строки |
| `Ctrl-W` / `Ctrl-U` / `Ctrl-K` | Удалить слово / до начала / до конца строки |
| `Ctrl-R` | Интерактивный поиск по истории с `exit_code` и `duration_ms` |
| `Ctrl-C` / `Ctrl-Z` | Прервать ввод / остановить или завершить foreground-задачу |
| `jobs` / `fg [%id]` / `bg [%id]` | POSIX job control с передачей TTY |
| `gs`, `ga`, `gc`, `gp`, `gl`, `gco`, `gd`, `ll`, `la` | Fish-аббревиатуры, раскрываемые по `Space` / `Enter` |
| `z [query]` | Встроенный `zoxide`-подобный прыжок поверх `history.jsonl` |
| `ls`, `tree`, `cat`, `less`, `man` | Авто `eza --icons=auto --hyperlink` (`--tree`), подсветка и номера строк в `bat`, цветной `MANPAGER` |
| `git`, `vim`, `nvim`, `hx`/`helix`, TUI | `git -c color.ui=auto`, `COLORTERM=truecolor` для `vim`/`nvim`/`hx`/`lazygit`/`lazydocker`/`k9s`/`btop`/`htop`/`yazi` |
| `df`, `free`, `grep`, `diff`, `dmesg`, `ip`, `jq`, `rg`, `fd`, `pytest` | Человекочитаемые размеры (`-h`) и авто-цвета в интерактивном REPL |
| `k`, `kgp`, `py`, `pt`, `lg`, `ld`, `bt`, `yz`, `h`, `cb`, `ct`, `dps`, `dcu` | 35+ Fish-аббревиатур, раскрываемых по `Space` / `Enter` |

---

## Интеграция с DimaSter

При запуске внутри **[DimaSter](https://github.com/Utkautka1/DimaSter)** (а также Ghostty / Kitty) автоматически работают:

- **Нативный pill-промпт:** вызывает `dimaster prompt --shell fish --status <code>` один раз на команду (сохраняя отступы и не мерцая при наборе).
- **OSC 133 / OSC 633:** отправляет `133;A` (начало промпта), `633;E;<cmd>` + `133;C` (preexec с санитизацией управляющих символов) и `133;D;<status>` (postexec).
- **`DIMASTER_STARTUP_FETCH`:** запускает `<bin> fetch` один раз при старте REPL с `SHELL`, указывающим на запущенный `dimash`.
- **`DIMASTER_COLOR_NANO`:** автоматически передаёт `nanorc` из DimaSter, если нет пользовательского `~/.nanorc`.

---

## Язык и скрипты

```bash
# Переменные, строгие сравнения и блоки (без неявного word splitting!)
let name = "world"
if $name == "world" {
  echo "hello $name"
}

# Строгая обработка ошибок: ненулевой код останавливает блок, если не перехвачен
try {
  false
} catch err {
  echo "ошибка перехвачена: $err"
}

# Классические пайпы и редиректы
printf 'alpha\nbeta\ngamma\n' | wc -l
echo "saved" > note.txt

# Структурированные операторы JSON/таблиц (в стиле Nushell)
data take '[{"id":1},{"id":2},{"id":3}]' 2
data where '[{"id":1,"ok":true},{"id":2,"ok":false}]' 'id == 2'
data select '[{"id":1,"name":"A"}]' id name
data sort '[{"id":2},{"id":1}]' id

# Контексты, AST guard, история и отчёты об инцидентах
context status
guard status
history
report
```

---

## Полная кастомизация через Lua

Настраивайте промпты, цвета, правила guard, хуки, операторы данных и кастомные builtins в `~/.config/dimash/init.lua`:

```lua
-- Кастомный промпт (переопределяет DimaSter и встроенный fallback)
dimash.line.set_prompt(function(ctx)
  local tag = ctx.is_prod and "[prod!]" or "[dev]"
  return tag .. " " .. ctx.cwd .. " ❯ "
end)

-- Политика AST guard
dimash.context.set_guard_mode("warn")

-- Регистрация кастомной встроенной команды
dimash.runtime.register_builtin("greet", function(args)
  print("Привет из Lua VM dimash!")
  return 0
end)
```

Полный справочник API: [`docs/lua/dimash-lua.md`](docs/lua/dimash-lua.md) и [`docs/lua/api.md`](docs/lua/api.md).

---

## Архитектура

```mermaid
flowchart TD
    SYN[dimash-syntax] --> EVAL[dimash-eval]
    SYN --> CTX[dimash-context]
    SYN --> DATA[dimash-data]
    EVAL --> RT[dimash-runtime]
    CTX --> RT
    DATA --> RT
    HIST[dimash-history] --> LINE[dimash-line]
    SYN --> LINE
    CTX --> LINE
    RT --> LUA[dimash-lua]
    LINE --> LUA
    LUA --> CLI[dimash-cli]
```

| Крейт | Безопасность | Назначение |
| --- | --- | --- |
| `dimash-syntax` | `#![forbid(unsafe_code)]` | Лексер, AST, рекурсивный парсер, диагностика (`E0101`–`E0109`) |
| `dimash-eval` | `#![forbid(unsafe_code)]` | Вычислитель, scope, строгие ошибки, алиасы, функции, мост `/bin/sh` |
| `dimash-runtime` | Минимальный `extern "C"` | Процессы, пайпы `pgid`, RAII `OwnedFd`, job control, сигналы, builtins |
| `dimash-data` | `#![forbid(unsafe_code)]` | Потоки `Bytes`/`Value`, RFC 8259 JSON/JSONL, Unicode-таблицы, операторы |
| `dimash-context` | `#![forbid(unsafe_code)]` | Детект контекстов, SHA-256 `TrustStore`, статический AST `GuardEngine` |
| `dimash-history` | `#![forbid(unsafe_code)]` | JSONL-история `0600`, поиск, снапшоты инцидентов, маскирование секретов, экспорт |
| `dimash-line` | Минимальный `termios` FFI | `RawModeGuard`, `KeyDecoder`, `DiffRenderer`, подсветка, комплишн, `Ctrl-R` |
| `dimash-lua` | `#![forbid(unsafe_code)]` | Нативная Lua VM, watchdog, сборщик циклов, адаптеры `dimash.*` |
| `dimash-cli` | `#![forbid(unsafe_code)]` | Бинарник: CLI-флаги, REPL, интеграция DimaSter, сборка подсистем |

---

## Безопасность и модель доверия

- **Статический AST Guard:** проверяет каждую команду до запуска (массовое удаление, редиректы в системные пути, `dd`, `prod`-контекст).
- **Allowlist проектных конфигов:** локальные `.dimash.lua` **никогда** не загружаются автоматически — только после явного подтверждения по нативному хэшу **FIPS 180-4 SHA-256** в хранилище `0600`.
- **Zero-Allocation `fork` → `execve`:** все аллокации `CString` и открытие редиректов происходят строго до `fork()`.
- **Приватная история и маскирование секретов:** `history.jsonl` создаётся с правами `0600`; снапшоты падений автоматически скрывают `*TOKEN*`, `*SECRET*`, `*PASSWORD*` и `*KEY*`.

---

## CI и автоматические релизы

- **CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)):** при каждом push и PR в `main` запускает `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` и `cargo doc --workspace --no-deps`.
- **Release ([`.github/workflows/release.yml`](.github/workflows/release.yml)):** при push тега `v*` сначала прогоняет весь CI, затем собирает релизный бинарник, упаковывает `dimash-x86_64-unknown-linux-gnu.tar.gz` + `.sha256` и автоматически публикует GitHub Release.

```bash
git tag -a v0.1.0 -m "dimash v0.1.0"
git push origin main --tags
```

---

## Документация

Карта документации: [`docs/README.md`](docs/README.md) &bull; Руководство по CLI: [`docs/cli.md`](docs/cli.md) &bull; Список изменений: [`CHANGELOG.md`](CHANGELOG.md)

## Лицензия

Двойная лицензия: [MIT](LICENSE) или Apache-2.0 на ваш выбор (если в репозитории лежат отдельные `LICENSE-MIT` и `LICENSE-APACHE`, обнови ссылки под них).
````[cite: 15, 16]