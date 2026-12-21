# dimash

Fast, safe, and predictable command shell written from scratch in Rust for Linux — with zero external crate dependencies and full Lua customizability.

> **Language:** English | [Русский](README.ru.md)

## Status

- **Block 0 (Workspace & CI):** ready (`Cargo.toml`, strict workspace lints, GitHub Actions CI, documentation skeleton).
- **Block 1 (`dimash-syntax`):** completed with `#![forbid(unsafe_code)]`, zero panics, lexer, AST, recursive-descent parser, diagnostics (`E0101`–`E0109`) with `line:col` spans and Lua-overridable `HintProvider` (30 unit tests + 8 integration tests passing).
- **Block 2 (`dimash-eval`):** completed with `#![forbid(unsafe_code)]`, zero external deps, strict error model (`E0201`–`E0214`), lexical `ScopeStack`, explicit expansion (no word splitting, pure-Rust glob), `AliasTable`, `FunctionTable` + `CallDepthGuard`, mockable `CommandExecutor`, `EvalHooks`, and explicit `/bin/sh` bridge (41 unit tests + 11 integration tests passing).
- **Block 3 (`dimash-runtime`):** completed with zero external crate deps, isolated `extern "C"` POSIX layer (`sys/`), `PathCache`, RAII `OwnedFd`/`FdRestoreGuard` (`O_CLOEXEC`), zero-alloc post-`fork` `process/`, shared-`pgid` `pipeline/` with `pipefail` and `EPIPE` safety, `job/` (`JobTable`, `TtyGuard`), async-signal-safe `signal/`, `RuntimeHooks`, and 16 `builtin/` commands (41 unit tests + 9 integration tests passing).
- **Block 4 (`dimash-data`):** completed with `#![forbid(unsafe_code)]`, zero external crate deps, `DataValue`/`TableData` (ordered `Record`, safe `a.b.c` lookup), native RFC 8259 JSON/JSONL codecs (no `serde`/`serde_json`), Unicode-width `to-table` formatter, `predicate/` + `ops/` (`where`, `select`, `sort`, `take`), `DataStream` with buffer limits and `EPIPE`-safe `Value -> Bytes` bridge, and `DataHooks`/`DataOperator`/`TableFormatter` (47 unit tests + 8 integration tests passing).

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
    └── dimash-data/           # Hybrid Bytes/Value pipelines, operators, JSON/JSONL/table codecs (#![forbid(unsafe_code)])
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
