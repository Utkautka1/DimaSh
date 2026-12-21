<p align="center">
  <img src="docs/assets/banner.svg" alt="dimash — быстрый, безопасный и предсказуемый shell на Rust для Linux" width="100%" />
</p>

<p align="center">
  <strong>Быстрый, безопасный и предсказуемый командный интерпретатор (shell) на Rust для Linux.</strong><br/>
  Ноль внешних зависимостей &bull; Строгая модель ошибок &bull; AST Guard &bull; Гибридные пайплайны &bull; Нативная Lua VM
</p>

<p align="center">
  <img alt="Rust 1.85+" src="https://img.shields.io/badge/Rust-1.85%2B-orange?style=for-the-badge&logo=rust" />
  <img alt="Linux" src="https://img.shields.io/badge/Platform-Linux-22c55e?style=for-the-badge&logo=linux&logoColor=white" />
  <img alt="Zero Deps" src="https://img.shields.io/badge/External_Crates-0-38bdf8?style=for-the-badge" />
  <img alt="License" src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-a855f7?style=for-the-badge" />
  <img alt="Lua VM" src="https://img.shields.io/badge/Config-Native%20Lua%20VM-6366f1?style=for-the-badge&logo=lua&logoColor=white" />
</p>

<p align="center">
  <a href="README.md">English</a> &nbsp;|&nbsp; <b>Русский</b> &nbsp;|&nbsp; <a href="docs/README.md">Документация</a> &nbsp;|&nbsp; <a href="docs/cli.md">Руководство CLI</a> &nbsp;|&nbsp; <a href="CHANGELOG.md">Changelog</a>
</p>

---

## Почему `dimash`?

Классические shell жертвуют безопасностью и предсказуемостью ради совместимости с историческими «магическими» правилами. **`dimash`** написан с нуля с чистой семантикой, скоростью нативного Rust и полной кастомизацией через встроенную Lua VM:

| Возможность | Что даёт |
| --- | --- |
| **Явная семантика** | Никакого неявного word splitting и случайного globbing, типизированные `WordExpr` |
| **Строгая модель ошибок** | Ненулевой статус прерывает блок, если ошибка не перехвачена явно (`try/catch`, `or`) |
| **AST Guard** | Статический анализ команд до запуска (`off` / `warn` / `block`) с правилами для `prod` |
| **Модель доверия** | Нативный SHA-256 (FIPS 180-4) allowlist (`0600`) для проектных `.dimash.lua` |
| **Гибридные пайплайны** | Потоки `Bytes` + структурированные `Value` (`where`, `select`, `sort`, `take`, JSON/JSONL/таблицы) |
| **«Чёрный ящик»** | JSONL-история (`0600`) и снапшоты падений с маскированием секретов |
| **Интерактивный редактор** | Raw mode, перемещение курсора, `emacs`/`vi`, bracketed paste, `Ctrl-R`, живая подсветка |
| **Ноль зависимостей** | Только `std` и минимальный изолированный слой POSIX — **0 crate'ов с crates.io** |

---

## Бенчмарки

<p align="center">
  <img src="docs/assets/benchmark.svg" alt="Сравнение dimash с sh, bash, zsh и fish" width="100%" />
</p>

Замеры на Linux (`--release`, `--no-config -c`, **50 прогонов**, меньше — лучше) через [`scripts/bench-shells.sh`](scripts/bench-shells.sh):

| Сценарий | `dimash` (med / p95) | `sh` | `bash` | `zsh` | `fish` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `cold_start` (`true`) | **1.27 / 1.41 мс** | 1.25 / 3.41 мс | 1.28 / 1.34 мс | 1.25 / 3.33 мс | 3.41 / 3.60 мс |
| `echo_pipeline` (`printf \| wc -c`) | **3.37 / 3.46 мс** | 3.45 / 3.93 мс | 3.40 / 3.85 мс | 3.42 / 3.61 мс | 3.38 / 3.49 мс |
| `branch_and_var` | **1.24 / 1.33 мс** | 1.23 / 1.33 мс | 1.24 / 1.33 мс | 1.27 / 3.40 мс | 3.44 / 3.52 мс |

- **Память в простое (`VmRSS`):** **3.54 MB** (бюджет NFR: &le; 10 MB)
- **Перерисовка + подсветка + AST guard (`p95`):** **3.4 мкс** в release (бюджет NFR: &le; 2000 мкс)

---

## Установка

### Одной командой

```bash
curl -fsSL https://raw.githubusercontent.com/<owner>/dimash/main/scripts/install.sh | bash
```

### Из исходников

```bash
git clone <url-вашего-репозитория> dimash && cd dimash && ./scripts/install.sh --from-source
```

Полезные флаги установщика:

```bash
./scripts/install.sh --prefix /usr/local --add-to-shells   # Системная установка (root)
./scripts/install.sh --dry-run --from-source                # Показать план без изменений
./scripts/install.sh --uninstall                            # Чистое удаление
```

---

## Быстрый старт

```bash
dimash                                        # Интерактивный REPL
dimash -c "let x = 42; if \$x == 42 { echo ok }"
dimash --check script.dsh                     # Проверка синтаксиса без запуска
dimash -c "data take '[1,2,3,4]' 2"           # Структурированный JSON-оператор
dimash -c "guard status"                      # Статус AST guard
dimash --no-config                            # Запуск без Lua-конфигов
```

---

## Полная кастомизация через Lua

Все подсистемы настраиваются через встроенную нативную Lua VM (`~/.config/dimash/init.lua`):

```lua
-- ~/.config/dimash/init.lua
dimash.line.set_prompt(function(ctx)
  local tag = ctx.is_prod and "[prod!]" or "[dev]"
  return tag .. " " .. ctx.cwd .. "> "
end)

dimash.context.set_guard_mode("warn")

dimash.runtime.register_builtin("hi", function(args)
  print("Привет из Lua!")
  return 0
end)
```

> Полное описание API и поддерживаемого подмножества Lua — в [`docs/lua/dimash-lua.md`](docs/lua/dimash-lua.md) и [`docs/lua/api.md`](docs/lua/api.md).

---

## Архитектура

Девять крейтов образуют ацикличный граф зависимостей; `unsafe` строго изолирован на границе ОС/TTY:

| Крейт | Безопасность | Назначение |
| --- | --- | --- |
| `dimash-syntax` | `#![forbid(unsafe_code)]` | Лексер, AST, рекурсивный парсер, диагностика (`E0101`–`E0109`) |
| `dimash-eval` | `#![forbid(unsafe_code)]` | Вычислитель, scope, строгие ошибки, алиасы, функции, мост `/bin/sh` |
| `dimash-runtime` | Минимальный `extern "C"` | Процессы, пайплайны `pgid`, RAII `OwnedFd`, job control, сигналы, builtins |
| `dimash-data` | `#![forbid(unsafe_code)]` | Потоки `Bytes`/`Value`, RFC 8259 JSON/JSONL, Unicode-таблицы, операторы |
| `dimash-context` | `#![forbid(unsafe_code)]` | Детект контекстов, SHA-256 `TrustStore`, статический AST `GuardEngine` |
| `dimash-history` | `#![forbid(unsafe_code)]` | JSONL-история `0600`, поиск, снапшоты инцидентов, маскирование секретов |
| `dimash-line` | Минимальный `termios` FFI | `RawModeGuard` (`restore`/`reenter`), `KeyDecoder`, `DiffRenderer`, подсветка, комплишн |
| `dimash-lua` | `#![forbid(unsafe_code)]` | Нативная Lua VM, watchdog, сборщик циклов, адаптеры `dimash.*` |
| `dimash-cli` | `#![forbid(unsafe_code)]` | Точка входа: CLI-флаги, REPL, запуск скриптов и сборка подсистем |

---

## CI и автоматические релизы

- **CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)):** при каждом push и PR в `main` запускает `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` и `cargo doc --workspace --no-deps`.
- **Release ([`.github/workflows/release.yml`](.github/workflows/release.yml)):** при push любого тега `v*` **сначала** проходят все проверки CI, затем собирается release-бинарник, упаковывается `dimash-x86_64-unknown-linux-gnu.tar.gz` + `.sha256` и автоматически публикуется GitHub Release.

```bash
git tag -a v0.1.0 -m "dimash v0.1.0"
git push origin main --tags
```

---

## Документация

Полная карта документации — в [`docs/README.md`](docs/README.md).

## Лицензия

Распространяется под лицензией MIT или Apache-2.0 на ваш выбор.
