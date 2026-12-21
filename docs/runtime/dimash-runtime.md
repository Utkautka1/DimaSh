# `dimash-runtime` — Процессы, пайплайны, дескрипторы, job control, сигналы и builtins

`dimash-runtime` — изолированный POSIX/Linux-слой исполнения командного интерпретатора **`dimash`**.
Он отвечает за запуск внешних процессов без промежуточного `/bin/sh`, сборку конвейеров, безопасную работу с файловыми дескрипторами, управление группами процессов и терминалом, обработку сигналов, кэш `PATH` и встроенные команды (`builtins`).

---

## 1. Инварианты и границы

| Инвариант | Реализация в коде |
| --- | --- |
| **0 внешних зависимостей** | `crates/dimash-runtime/Cargo.toml` пуст (`[dependencies]`), только `std` и прямые `extern "C"` привязки к системному `libc` в `src/sys/` |
| **Локализация `unsafe`** | Все системные вызовы сосредоточены в `sys/`, `fd/`, `signal/`, `job/tty.rs`, `process/`; каждый блок снабжён комментарием `// SAFETY:` |
| **0 паник в продакшн-коде** | `unwrap()`, `expect()`, `panic!()`, `dbg!()`, `unimplemented!()` запрещены workspace-линтами (`deny`) |
| **Отсутствие утечек `fd`** | Все pipe и файлы открываются с `O_CLOEXEC`; дескрипторы оборачиваются в RAII `OwnedFd`; редиректы builtins восстанавливаются через `FdRestoreGuard` |
| **Zero-alloc между `fork` и `execve`** | `PreparedExec::build` и `preopen_redirects` выполняются **до** `fork()`; дочерняя ветка вызывает только async-signal-safe сисколлы и `_exit` |
| **Обработка `EINTR` и `EPIPE`** | Автоматический retry при `EINTR` в `waitpid`/`read`/`dup2`; `write_all_epipe` возвращает `Ok(false)` при `EPIPE`; у дочерних процессов `SIGPIPE` сброшен в `SIG_DFL` |
| **Нет цикла с `dimash-lua` / `dimash-eval`** | Расширяемость через trait-порты `RuntimeHooks`, `BuiltinEnv`, `MetaPorts` с дефолтными no-op реализациями |
| **Размер функций и структура** | Все функции ≤ 25 строк, SRP; код разложен по смысловым подпапкам без плоских свалок |

---

## 2. Структура крейта

```text
crates/dimash-runtime/
├── Cargo.toml
├── src/
│   ├── lib.rs              # Публичные модули и реэкспорты
│   ├── sys/                # Минимальный extern "C" слой к системному libc (Linux x86_64)
│   │   ├── mod.rs          # Объявления сисколлов, last_errno(), signal_name()
│   │   ├── consts.rs       # O_*, F_*, errno, SIG*, WNOHANG/WUNTRACED/WCONTINUED
│   │   └── types.rs        # SigSet, SigAction, Termios, Winsize, wif* макросы
│   ├── error/
│   │   └── mod.rs          # RuntimeError, RuntimeErrorKind, POSIX exit codes (126/127/130/1)
│   ├── path_cache/
│   │   ├── mod.rs          # PathCache (+x проверка, инвалидация по PATH и mtime)
│   │   └── tests.rs
│   ├── fd/
│   │   ├── mod.rs          # count_open_fds(), set_nonblocking()
│   │   ├── owned.rs        # RAII OwnedFd, pipe_cloexec, open_cloexec, read_eintr, write_all_epipe
│   │   ├── redirect.rs     # Redirect, RedirectKind, RedirectTarget, FdRestoreGuard
│   │   └── tests.rs
│   ├── process/
│   │   ├── mod.rs          # wait_for_pid(), run_process(), drain_pipe_pair()
│   │   ├── spec.rs         # ProcessSpec, ExitStatus, ProcessOutput
│   │   └── exec.rs         # PreparedExec, preopen_redirects(), child_exec()
│   ├── pipeline/
│   │   └── mod.rs          # PipelineSpec, PipelineStage, PipelineResult, run_pipeline()
│   ├── job/
│   │   ├── mod.rs          # JobId, JobState, Job, JobTable (reap/resume_fg/resume_bg)
│   │   ├── tty.rs          # RAII TtyGuard (tcsetpgrp + termios)
│   │   └── tests.rs
│   ├── signal/
│   │   ├── mod.rs          # SignalFlags (AtomicBool), SignalController
│   │   └── tests.rs
│   ├── hooks/
│   │   ├── mod.rs          # RuntimeHooks, NoopRuntimeHooks, ExecContext, PostExecContext
│   │   └── tests.rs
│   └── builtin/
│       ├── mod.rs          # BuiltinEnv, InMemoryEnv, MetaPorts, BuiltinContext, BuiltinRegistry
│       ├── nav.rs          # cd, pwd
│       ├── env.rs          # export, unset, alias, unalias
│       ├── jobs.rs         # jobs, fg, bg
│       ├── status.rs       # exit, true, false
│       ├── meta.rs         # history, guard, report, context
│       └── tests.rs
└── tests/
    └── runtime_integration.rs  # Реальные процессы, пайплайны, EPIPE, редиректы, утечки fd
```

---

## 3. Жизненный цикл запуска процесса и конвейера

```mermaid
sequenceDiagram
    participant Caller as Caller / dimash-cli
    participant Hooks as RuntimeHooks (Lua)
    participant Cache as PathCache
    participant Prep as PreparedExec & preopen
    participant OS as Linux (fork / execve)
    participant Pipe as drain_pipe_pair

    Caller->>Hooks: preexec(&ExecContext)
    Hooks-->>Caller: Ok(()) или Err(Cancelled)
    Caller->>Cache: resolve(program, PATH)
    Cache-->>Caller: PathBuf (или 126 / 127)
    Caller->>Prep: build CString argv/envp/cwd + open redirects
    Caller->>OS: fork()
    Note over OS: Child: setpgid -> restore_child_defaults<br/>-> chdir -> dup2 -> execve / _exit(126|127|1)
    Note over Caller: Parent: setpgid (устранение гонки)<br/>-> drop write-end pipes & OpenedRedirect
    Caller->>Pipe: non-blocking чтение stdout/stderr (с лимитом байт)
    Caller->>OS: waitpid (retry при EINTR)
    OS-->>Caller: ExitStatus (Exited / Signaled / Stopped)
    Caller->>Hooks: postexec(&PostExecContext)
```

---

## 4. Жизненный цикл задачи (`JobState`)

```mermaid
stateDiagram-v2
    [*] --> Running : запуск команды / &
    Running --> Stopped : SIGTSTP / WIFSTOPPED
    Stopped --> Running : fg / bg (SIGCONT -> -pgid)
    Running --> Done : WIFEXITED / WIFSIGNALED
    Done --> [*] : JobTable::prune_done()
```

---

## 5. `SAFETY`-инварианты `unsafe`-слоя

| Модуль | Сисколлы | Гарантируемые инварианты |
| --- | --- | --- |
| `sys/` | `__errno_location`, `extern "C"` объявления | Thread-local указатель `errno` всегда валиден на glibc Linux; размеры `SigSet` (128), `SigAction` (152), `Termios` (60), `Winsize` (8) проверяются unit-тестом |
| `fd/owned.rs` | `pipe2`, `open`, `dup`, `dup2`, `read`, `write`, `fcntl`, `close` | Дескриптор владеется ровно одним `OwnedFd` (отрицательные отвергаются в `from_raw`), буферы и `CString` валидны на время вызова |
| `signal/` | `sigaction`, `kill`, `ioctl(TIOCGWINSZ)` | Обработчики сигналов делают **только** `AtomicBool::store(true, Ordering::Release)` — 100% async-signal-safe |
| `job/tty.rs` | `isatty`, `tcsetpgrp`, `tcgetattr`, `tcsetattr` | При не-TTY дескрипторе `TtyGuard` становится неактивным no-op и не трогает терминал |
| `process/exec.rs` | `fork`, `setpgid`, `chdir`, `dup2`, `execve`, `_exit` | Все `CString`, `argv`/`envp` указатели и файлы редиректов подготовлены **до** `fork()`; между `fork` и `execve` нет аллокаций и паник |
| `process/mod.rs` | `waitpid`, `read` | Локальный `&mut raw_status` и буфер `chunk[..READ_CHUNK_SIZE]` валидны; `EINTR` повторяется |

---

## 6. Встроенные команды (`builtin/`)

| Файл | Команды | Особенности |
| --- | --- | --- |
| `nav.rs` | `cd`, `pwd` | `cd` поддерживает отсутствие аргументов (`$HOME`), `-` (`$OLDPWD` + печать), `~` / `~/...`, обновляет `PWD`/`OLDPWD`, вызывает `hooks.on_cd` |
| `env.rs` | `export`, `unset`, `alias`, `unalias` | Проверка POSIX-идентификаторов; сброс `PathCache` при изменении/удалении `PATH` |
| `jobs.rs` | `jobs`, `fg`, `bg` | Поддержка `%id`, `id` и задачи по умолчанию (`latest_id()`); `SIGCONT` группе `-pgid` |
| `status.rs` | `exit`, `true`, `false` | `exit` без аргумента возвращает `last_exit_code`; некорректный аргумент даёт `Exit(2)` |
| `meta.rs` | `history`, `guard`, `report`, `context` | Делегируются через trait-порт `MetaPorts` (подключается в `dimash-cli/src/wiring/`) |

Все встроенные команды пишут в `ctx.stdout` / `ctx.stderr` (`&mut dyn Write`), поэтому прозрачно работают внутри пайпов, с редиректами и тестируются без подмены `fd 1/2`.

---

## 7. Точки расширения Lua (`hooks/`)

`RuntimeHooks` (с реализацией `NoopRuntimeHooks` по умолчанию):

- `preexec(&mut self, ctx: &ExecContext<'_>) -> Result<(), RuntimeError>` — перехват или отмена запуска (`RuntimeErrorKind::Cancelled` → код `130`).
- `postexec(&mut self, ctx: &PostExecContext<'_>)` — уведомление с `exit_code` и `duration_ms`.
- `on_cd(&mut self, old_cwd: &str, new_cwd: &str)` — реакция на смену каталога.
- `has_custom_builtin(&self, name: &str) -> bool` и `call_custom_builtin(&mut self, name: &str, args: &[String])` — регистрация новых команд и переопределение стандартных builtins из Lua.

---

## 8. Коды ошибок `RuntimeError`

| `RuntimeErrorKind` | Код выхода (`exit_code()`) | Когда возникает |
| --- | --- | --- |
| `CommandNotFound` | `127` | `ENOENT`, команда не найдена в `PATH` |
| `PermissionDenied` | `126` | `EACCES` / `EISDIR`, нет `+x` или указан каталог |
| `Cancelled` | `130` | Отмена в `preexec`-хуке |
| `FdError`, `ProcessError`, `JobControl`, `SignalError`, `BuiltinError`, `Io` | `1` | Ошибка сисколла, неверные аргументы, отсутствие задачи |

---

## 9. Рецепты: «как изменить X»

### Добавить новую встроенную команду

1. Добавить чистую функцию `run_<name>(args: &[String], ctx: &mut BuiltinContext<'_>) -> Result<BuiltinOutcome, RuntimeError>` (≤ 25 строк) в подходящий файл `crates/dimash-runtime/src/builtin/{nav,env,jobs,status,meta}.rs`.
2. Зарегистрировать её в `BuiltinRegistry::new()` в `crates/dimash-runtime/src/builtin/mod.rs`.
3. Добавить unit-тест в `crates/dimash-runtime/src/builtin/tests.rs` (успех + ошибочные аргументы).
4. Обновить таблицу builtins в этом файле.

### Добавить новый тип перенаправления ввода-вывода

1. Расширить `RedirectKind` в `crates/dimash-runtime/src/fd/redirect.rs`.
2. Обновить `apply_redirects` / `apply_redirects_in_child` и `preopen_redirects` / `redirect_flags` / `redirect_target_fd` в `crates/dimash-runtime/src/process/exec.rs`.
3. Добавить unit-тест в `fd/tests.rs` и интеграционный тест в `tests/runtime_integration.rs`.

### Добавить новый системный вызов

1. Сверить константы и размеры структур с glibc Linux x86_64.
2. Объявить `extern "C"` сигнатуру **только** в `crates/dimash-runtime/src/sys/mod.rs`.
3. Обернуть вызов в безопасный API с `// SAFETY:` комментарием и обработкой `EINTR`/`errno`.
4. Покрыть тестом в соответствующем модуле.
