# dimash

Fast, safe, and predictable command shell written from scratch in Rust for Linux — with zero external crate dependencies and full Lua customizability.

> **Language:** English | [Русский](README.ru.md)

## Status

- **Block 0 (Workspace & CI):** ready (`Cargo.toml`, strict workspace lints, GitHub Actions CI, documentation skeleton).
- **Block 1 (`dimash-syntax`):** completed with `#![forbid(unsafe_code)]`, zero panics, lexer, AST, recursive-descent parser, diagnostics (`E0101`–`E0109`) with `line:col` spans and Lua-overridable `HintProvider` (30 unit tests + 8 integration tests passing).
- **Block 2 (`dimash-eval`):** completed with `#![forbid(unsafe_code)]`, zero external deps, strict error model (`E0201`–`E0214`), lexical `ScopeStack`, explicit expansion (no word splitting, pure-Rust glob), `AliasTable`, `FunctionTable` + `CallDepthGuard`, mockable `CommandExecutor`, `EvalHooks`, and explicit `/bin/sh` bridge (41 unit tests + 11 integration tests passing).
- **Block 3 (`dimash-runtime`):** completed with zero external crate deps, isolated `extern "C"` POSIX layer (`sys/`), `PathCache`, RAII `OwnedFd`/`FdRestoreGuard` (`O_CLOEXEC`), zero-alloc post-`fork` `process/`, shared-`pgid` `pipeline/` with `pipefail` and `EPIPE` safety, `job/` (`JobTable`, `TtyGuard`), async-signal-safe `signal/`, `RuntimeHooks`, and 16 `builtin/` commands (41 unit tests + 9 integration tests passing).
- **Block 4 (`dimash-data`):** completed with `#![forbid(unsafe_code)]`, zero external crate deps, `DataValue`/`TableData` (ordered `Record`, safe `a.b.c` lookup), native RFC 8259 JSON/JSONL codecs (no `serde`/`serde_json`), Unicode-width `to-table` formatter, `predicate/` + `ops/` (`where`, `select`, `sort`, `take`), `DataStream` with buffer limits and `EPIPE`-safe `Value -> Bytes` bridge, and `DataHooks`/`DataOperator`/`TableFormatter` (47 unit tests + 8 integration tests passing).
- **Block 5 (`dimash-context`):** completed with `#![forbid(unsafe_code)]`, zero external deps (depends only on `dimash-syntax`), error codes `E0501`–`E0508`, project/env/SSH context detection with symlink cycle protection, layered `ContextProfile`, native FIPS 180-4 SHA-256 + fail-safe `TrustStore` (`0600`, atomic writes), static AST `GuardEngine` (`off`/`warn`/`block`, normalized paths, `CmdSubst` recursion cap), and `ContextHooks` (5 unit + 10 integration tests passing).
- **Block 6 (`dimash-history`):** completed with `#![forbid(unsafe_code)]`, zero external deps (reuses `dimash-data` JSON/JSONL codec), error codes `E0601`–`E0607`, append-only `0600` JSONL store with corrupt-line/UTF-8 recovery and lazy rotation, Unicode-safe search/filters, `IncidentSnapshot` with `env_diff` secret masking and UTF-8-safe `TailRingBuffer`, JSON/Markdown export, and `HistoryHooks` (18 unit + 9 integration tests passing).
- **Block 7 (`dimash-line`):** completed with zero external deps and minimal isolated `termios`/`winsize` FFI (`// SAFETY:`), error codes `E0701`–`E0706`, RAII `RawModeGuard`, `KeyDecoder` (escape sequences, UTF-8, bracketed paste, `EINTR` retry), `DiffRenderer`, UTF-8/multiline `LineBuffer`, `emacs`/`vi` keymap, real-time `Highlighter` (with `GuardEngine` risk highlighting), timeout-bounded `CompletionEngine`/`PromptEngine`, `search_ui` (Up/Down & `Ctrl-R`), and `LineHooks` (13 unit + 4 integration tests passing).
- **Block 8 (`dimash-lua`):** completed with the native Rust Lua VM, `dimash.*` APIs, trait adapters, trusted project config loading, adjacent-file `require`, watchdog and cycle collection.
- **Block 9 (`dimash-cli`):** command, script, syntax-check and REPL modes; all eight library crates are workspace dependencies, with POSIX exit mapping and E2E coverage. See [CLI guide](docs/cli.md).

## Key Design Principles

- **Explicit semantics:** no implicit word splitting and no unexpected globbing.
- **Strict error model:** non-zero exit codes stop execution unless explicitly handled (`try/catch`, `or`).
- **Zero external dependencies:** standard library (`std`) only for core crates.
- **Lua-first customization:** every configurable subsystem exposes clean hooks and data views for Lua.

## Repository Layout

```text
dimash/
├── Cargo.toml                 # Workspace config and strict lints
├── .github/workflows/ci.yml   # fmt, clippy, test, doc checks
├── docs/                      # Detailed guides for humans and AI agents
└── crates/
    ├── dimash-syntax/         # Lexer, AST, parser, diagnostics (#![forbid(unsafe_code)])
    ├── dimash-eval/           # Evaluator, scopes, strict errors, hooks (#![forbid(unsafe_code)])
    ├── dimash-runtime/        # Processes, pipelines, RAII fds, jobs, signals, builtins (0 external deps)
    ├── dimash-data/           # Hybrid Bytes/Value pipelines, operators, JSON/JSONL/table codecs (#![forbid(unsafe_code)])
    ├── dimash-context/        # Context detection, SHA-256 trust allowlist, AST guard (#![forbid(unsafe_code)])
    ├── dimash-history/        # 0600 JSONL history, search, incident snapshots, secret masking (#![forbid(unsafe_code)])
    ├── dimash-line/           # Line editor, RAII termios, highlight, completion, prompt, Ctrl-R (0 external deps)
    ├── dimash-lua/            # Native Lua VM and subsystem adapters (#![forbid(unsafe_code)])
    └── dimash-cli/            # dimash binary: args, runner, editor, subsystem wiring
```

## Verification Commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps
```

## Documentation

See [`docs/README.md`](docs/README.md) for the full documentation map.


> The native Lua VM, `dimash.*` namespaces, subsystem hook adapters, adjacent-file `require`, and cycle collection are implemented. The language and standard library remain a documented Lua subset; see [the `dimash-lua` API and limits](docs/lua/dimash-lua.md).
