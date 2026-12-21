<p align="center">
  <img src="docs/assets/banner.svg" alt="dimash — fast, safe, predictable Linux shell written in Rust" width="100%" />
</p>

<p align="center">
  <strong>Fast, safe, and predictable command shell written from scratch in Rust for Linux.</strong><br/>
  Zero external crate dependencies &bull; Strict error model &bull; AST Guard &bull; Hybrid data pipelines &bull; Native Lua VM
</p>

<p align="center">
  <img alt="Rust 1.85+" src="https://img.shields.io/badge/Rust-1.85%2B-orange?style=for-the-badge&logo=rust" />
  <img alt="Linux" src="https://img.shields.io/badge/Platform-Linux-22c55e?style=for-the-badge&logo=linux&logoColor=white" />
  <img alt="Zero Deps" src="https://img.shields.io/badge/External_Crates-0-38bdf8?style=for-the-badge" />
  <img alt="License" src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-a855f7?style=for-the-badge" />
  <img alt="Lua VM" src="https://img.shields.io/badge/Config-Native%20Lua%20VM-6366f1?style=for-the-badge&logo=lua&logoColor=white" />
</p>

<p align="center">
  <b>English</b> &nbsp;|&nbsp; <a href="README.ru.md">Русский</a> &nbsp;|&nbsp; <a href="docs/README.md">Documentation</a> &nbsp;|&nbsp; <a href="docs/cli.md">CLI Guide</a> &nbsp;|&nbsp; <a href="CHANGELOG.md">Changelog</a>
</p>

---

## Why `dimash`?

Legacy shells trade safety and predictability for decades of quirks. **`dimash`** is built from the ground up with clean semantics, Rust-level speed, and full user control through an embedded native Lua VM:

| Feature | What you get |
| --- | --- |
| **Explicit Semantics** | No implicit word splitting, no accidental globbing, typed `WordExpr` segments |
| **Strict Error Model** | Non-zero exit codes stop execution unless explicitly handled with `try/catch` or `or` |
| **AST Guard** | Static analysis before execution (`off` / `warn` / `block`) with `prod` context rules |
| **Trust Model** | Native FIPS 180-4 SHA-256 allowlist (`0600`) for project `.dimash.lua` files |
| **Hybrid Pipelines** | Raw `Bytes` + structured `Value` (`where`, `select`, `sort`, `take`, JSON/JSONL/table) |
| **Incident Black Box** | `0600` JSONL history + automatic failure snapshots with secret masking |
| **Interactive Editor** | Raw-mode line editing, cursor navigation, `emacs`/`vi` keymaps, bracketed paste, `Ctrl-R` |
| **Zero Dependencies** | `std`-only core crates + minimal isolated POSIX layer — **0 crates from crates.io** |

---

## Performance Benchmarks

<p align="center">
  <img src="docs/assets/benchmark.svg" alt="dimash benchmarks vs sh, bash, zsh, and fish" width="100%" />
</p>

Measured on Linux (`--release`, `--no-config -c`, **50 runs**, lower is better) using [`scripts/bench-shells.sh`](scripts/bench-shells.sh):

| Scenario | `dimash` (med / p95) | `sh` | `bash` | `zsh` | `fish` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `cold_start` (`true`) | **1.27 / 1.41 ms** | 1.25 / 3.41 ms | 1.28 / 1.34 ms | 1.25 / 3.33 ms | 3.41 / 3.60 ms |
| `echo_pipeline` (`printf \| wc -c`) | **3.37 / 3.46 ms** | 3.45 / 3.93 ms | 3.40 / 3.85 ms | 3.42 / 3.61 ms | 3.38 / 3.49 ms |
| `branch_and_var` | **1.24 / 1.33 ms** | 1.23 / 1.33 ms | 1.24 / 1.33 ms | 1.27 / 3.40 ms | 3.44 / 3.52 ms |

- **Idle memory (`VmRSS`):** **3.54 MB** (NFR budget: &le; 10 MB)
- **Line editor render + guard + highlight (`p95`):** **3.4 &mu;s** in release (NFR budget: &le; 2000 &mu;s)

---

## Installation

### From source (recommended right now)

```bash
git clone <your-repo-url> dimash
cd dimash
./scripts/install.sh --from-source
```

### From GitHub Releases (with SHA-256 verification)

```bash
./scripts/install.sh --repo <owner>/dimash --version v0.1.0
```

Useful installer flags:

```bash
./scripts/install.sh --prefix /usr/local --add-to-shells   # System-wide install (root)
./scripts/install.sh --dry-run --from-source                # Preview actions safely
./scripts/install.sh --uninstall                            # Clean removal
```

---

## Quick Start

```bash
dimash                                        # Start interactive REPL
dimash -c "let x = 42; if \$x == 42 { echo ok }"
dimash --check script.dsh                     # Syntax check without executing
dimash -c "data take '[1,2,3,4]' 2"           # Structured JSON operator
dimash -c "guard status"                      # Inspect active AST guard mode
dimash --no-config                            # Bypass user and project Lua configs
```

---

## Full Lua Customization

Every configurable subsystem is exposed through the native Rust Lua VM (`~/.config/dimash/init.lua`):

```lua
-- ~/.config/dimash/init.lua
dimash.line.set_prompt(function(ctx)
  local tag = ctx.is_prod and "[prod!]" or "[dev]"
  return tag .. " " .. ctx.cwd .. "> "
end)

dimash.context.set_guard_mode("warn")

dimash.runtime.register_builtin("hi", function(args)
  print("Hello from Lua!")
  return 0
end)
```

> See [`docs/lua/dimash-lua.md`](docs/lua/dimash-lua.md) and [`docs/lua/api.md`](docs/lua/api.md) for the complete API and documented language subset.

---

## Architecture

Nine workspace crates form a clean acyclic dependency graph with `unsafe` strictly isolated to OS/TTY boundaries:

| Crate | Safety | Responsibility |
| --- | --- | --- |
| `dimash-syntax` | `#![forbid(unsafe_code)]` | Lexer, AST, recursive-descent parser, diagnostics (`E0101`–`E0109`) |
| `dimash-eval` | `#![forbid(unsafe_code)]` | Evaluator, lexical scopes, strict errors, aliases, functions, `/bin/sh` bridge |
| `dimash-runtime` | Minimal `extern "C"` | Processes, shared-`pgid` pipelines, RAII `OwnedFd`, job control, signals, builtins |
| `dimash-data` | `#![forbid(unsafe_code)]` | `Bytes`/`Value` streams, RFC 8259 JSON/JSONL codecs, Unicode tables, operators |
| `dimash-context` | `#![forbid(unsafe_code)]` | Context detection, FIPS 180-4 SHA-256 `TrustStore`, static AST `GuardEngine` |
| `dimash-history` | `#![forbid(unsafe_code)]` | `0600` JSONL history, search, incident snapshots, secret masking, JSON/Markdown export |
| `dimash-line` | Minimal `termios` FFI | `RawModeGuard` (`restore`/`reenter`), `KeyDecoder`, `DiffRenderer`, highlight, completion |
| `dimash-lua` | `#![forbid(unsafe_code)]` | Native bytecode Lua VM, watchdog, cycle collector, `dimash.*` subsystem adapters |
| `dimash-cli` | `#![forbid(unsafe_code)]` | Binary entrypoint: CLI flags, REPL, script runner, subsystem wiring |

---

## Automated CI & Releases

- **CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)):** runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo doc --workspace --no-deps` on every push and PR to `main`.
- **Release ([`.github/workflows/release.yml`](.github/workflows/release.yml)):** pushing any `v*` tag runs the **entire** CI check suite first, then builds the release binary, creates `dimash-x86_64-unknown-linux-gnu.tar.gz` + `.sha256`, and automatically publishes a GitHub Release with generated notes.

```bash
git tag -a v0.1.0 -m "dimash v0.1.0"
git push origin main --tags
```

---

## Documentation

Full documentation lives in [`docs/README.md`](docs/README.md).

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
