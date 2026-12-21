# Contributing to `dimash`

**English** · [Русский](CONTRIBUTING.ru.md)

Thank you for your interest in contributing to `dimash`! This guide explains how to set up the repository, follow our engineering standards, and submit pull requests.

## Project Philosophy & Hard Constraints

`dimash` is a Linux shell written from scratch in Rust with strict architectural discipline:

1. **Zero external crate dependencies:** Use only Rust `std` (and minimal direct `extern "C"` POSIX/Linux bindings strictly inside `dimash-runtime` and `dimash-line`). Do not add third-party crates from crates.io.
2. **Safety boundaries:**
   - Keep `#![forbid(unsafe_code)]` in `dimash-syntax`, `dimash-eval`, `dimash-data`, `dimash-context`, `dimash-history`, `dimash-lua`, and `dimash-cli`.
   - Any `unsafe` in `dimash-runtime` or `dimash-line` must be minimal, isolated, and documented with `// SAFETY:` comments.
3. **No panics in production code:** Avoid `unwrap()`, `expect()`, and `panic!()` outside tests. Return structured errors instead.
4. **Small, focused functions:** Keep functions concise (target **≤ 25 lines**) with a single responsibility. Organize `src/` into semantic subdirectories rather than flat dumps.
5. **Documentation:** Add `//!` / `///` doc comments explaining *why* a module, type, or public method exists. Keep `docs/` and `CHANGELOG.md` updated for meaningful changes.

## Workspace Layout

- `dimash-syntax` — Lexer, AST, recursive-descent parser, diagnostics (`E0101`–`E0109`).
- `dimash-eval` — Evaluator, lexical scopes, strict error model, aliases, functions, `/bin/sh` bridge.
- `dimash-runtime` — Processes, pipelines, RAII `OwnedFd`, job control, signals, builtins.
- `dimash-data` — Hybrid `Bytes` / `Value` streams, native JSON/JSONL codecs, operators.
- `dimash-context` — Context detection, FIPS 180-4 SHA-256 trust allowlist, static AST guard.
- `dimash-history` — `0600` JSONL history store, search, incident snapshots, secret masking.
- `dimash-line` — `RawModeGuard`, `KeyDecoder`, `DiffRenderer`, highlighting, completion, `Ctrl-R`.
- `dimash-lua` — Native Rust Lua bytecode VM, watchdog, `dimash.*` API adapters.
- `dimash-cli` — Binary entrypoint, CLI flags, REPL wiring.

## Development Setup

Requirements:

- Linux
- Rust `1.85+`

```bash
git clone [https://github.com/](https://github.com/)<owner>/<repo>.git
cd <repo>
cargo check --workspace
cargo test --workspace
```
