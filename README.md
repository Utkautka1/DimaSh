<p align="center">
  <img src="docs/assets/avatar.png" alt="dimash logo" width="112" />
</p>

<p align="center">
  <img src="docs/assets/banner.svg" alt="dimash — fast, safe, predictable Linux shell written in Rust" width="100%" />
</p>

<p align="center">
  <strong>A blazing-fast, safe, and predictable command shell written from scratch in Rust for Linux.</strong><br/>
  Zero external crate dependencies &bull; Strict error model &bull; AST Guard &bull; Hybrid pipelines &bull; Native Lua VM &bull; DimaSter integration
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
  <b>English</b> &nbsp;|&nbsp; <a href="README.ru.md">Русский</a>
  <br><br>
  <a href="#live-demo">Demo</a> &nbsp;|&nbsp;
  <a href="#benchmarks">Benchmarks</a> &nbsp;|&nbsp;
  <a href="#installation">Install</a> &nbsp;|&nbsp;
  <a href="#interactive-features">Features</a> &nbsp;|&nbsp;
  <a href="docs/README.md">Docs</a> &nbsp;|&nbsp;
  <a href="CONTRIBUTING.md">Contributing</a> &nbsp;|&nbsp;
  <a href="ACCESSIBILITY.md">Accessibility</a> &nbsp;|&nbsp;
  <a href="CODE_OF_CONDUCT.md">Code of Conduct</a> &nbsp;|&nbsp;
  <a href="SECURITY.md">Security</a>
</p>

---

## Live Demo

Recorded in a clean, isolated temporary session with zero personal data:

<p align="center">
  <img src="docs/assets/demo.gif" alt="dimash real recorded interactive demo" width="100%" />
</p>

## Screenshots

All media below is recorded in a clean, isolated temporary session with **zero personal data**:

| Main Session (`eza` icons, `data take`, syntax highlight) | `tree` (`eza`), `guard status`, `context status` |
| :---: | :---: |
| <img src="docs/assets/screenshot-main.png" alt="dimash main interactive session" width="100%" /> | <img src="docs/assets/screenshot-tree.png" alt="dimash tree, guard and context" width="100%" /> |

<p align="center">
  <img src="docs/assets/screenshot-search.png" alt="dimash Ctrl-R interactive reverse history search" width="85%" />
</p>

---

## Table of Contents

- [Why `dimash`?](#why-dimash)
- [Comparison with Other Shells](#comparison-with-other-shells)
- [Benchmarks](#benchmarks)
- [Installation](#installation)
- [Interactive Features & Shortcuts](#interactive-features--shortcuts)
- [DimaSter Integration](#dimaster-integration)
- [Language & Scripting Tour](#language--scripting-tour)
- [Full Lua Customization](#full-lua-customization)
- [Architecture](#architecture)
- [Security & Trust Model](#security--trust-model)
- [Automated CI & Releases](#automated-ci--releases)
- [Documentation](#documentation)

---

## Why `dimash`?

Traditional shells accumulate decades of implicit word splitting, silent failures, fragile plugin managers, and slow startup scripts. **`dimash`** starts clean — combining the best ergonomics of **Fish**, **Zsh**, **Nushell**, **Zoxide**, and **Atuin** in one self-contained Rust binary with **0 crates from crates.io**.

- **Fast out of the box:** `1.29 ms` median cold start, `3.38 ms` pipeline execution (**#1 fastest** among `sh`, `bash`, `zsh`, `fish`), `3.71 MB` idle RSS.
- **Zero-config ergonomics:** live syntax highlighting, path underline, ghost-text autosuggestions, Fish abbreviations (`abbr`), built-in `z` frecency jumper, interactive `Ctrl-R` history search, and icon-enabled `ls`.
- **Safe by construction:** `#![forbid(unsafe_code)]` across 7 of 9 crates, `0` `unwrap()`/`expect()`/`panic!()` in production code, static AST `GuardEngine`, and FIPS 180-4 SHA-256 `TrustStore` for project configs.
- **100% Lua-customizable:** embedded native Rust Lua bytecode VM with watchdog and cycle collector — no external C library required.

---

## Comparison with Other Shells

| Feature | `dimash` | `fish` | `zsh` (OMZ) | `bash` | `nushell` |
| --- | :---: | :---: | :---: | :---: | :---: |
| Zero external crate deps | ✅ | ❌ | ❌ | C | ❌ |
| Explicit semantics (no word splitting) | ✅ | ✅ | ❌ | ❌ | ✅ |
| Strict error model (`try/catch`, `or`) | ✅ | ❌ | ❌ | `set -e` quirks | ✅ |
| Live syntax highlighting (out of box) | ✅ | ✅ | plugin | ❌ | ✅ |
| Ghost-text autosuggestions + `Alt-→` word accept | ✅ | ✅ | plugin | ❌ | ✅ |
| Path existence underline | ✅ | ✅ | plugin | ❌ | ❌ |
| In-place abbreviations (`abbr`) | ✅ | ✅ | plugin | ❌ | ❌ |
| Built-in `z` frecency jump | ✅ | external | external | external | external |
| Interactive `Ctrl-R` with `exit_code` & `duration` | ✅ | basic | plugin | basic | basic |
| Static AST danger guard (`off`/`warn`/`block`) | ✅ | ❌ | ❌ | ❌ | ❌ |
| Structured `Value` data pipelines | ✅ | ❌ | ❌ | ❌ | ✅ |
| SHA-256 project config trust allowlist | ✅ | ❌ | ❌ | ❌ | ❌ |
| Incident snapshots with secret masking | ✅ | ❌ | ❌ | ❌ | ❌ |
| Native Lua customization VM | ✅ | ❌ | ❌ | ❌ | ❌ |
| Native DimaSter prompt & OSC 133/633 | ✅ | script | script | script | script |

---

## Benchmarks

<p align="center">
  <img src="docs/assets/benchmark.svg" alt="dimash benchmarks vs sh, bash, zsh, and fish" width="100%" />
</p>

Measured on Linux (`--release`, `--no-config -c`, **25 runs**, lower is better). Reproduce anytime with:

```bash
./scripts/bench-shells.sh 25
```

| Scenario | `dimash` (med / p95) | `sh` | `bash` | `zsh` | `fish` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `cold_start` (`true`) | **1.29 / 1.41 ms** | 1.32 / 3.45 ms | 1.28 / 1.33 ms | 3.41 / 3.48 ms | 3.40 / 3.49 ms |
| `warm_start` (`true`) | **1.23 / 1.33 ms** 🏆 | 1.27 / 3.46 ms | 1.31 / 3.43 ms | 3.32 / 3.46 ms | 3.46 / 4.05 ms |
| `echo_pipeline` (`printf \| wc -c`) | **3.38 / 3.57 ms** 🏆 | 3.42 / 3.51 ms | 3.42 / 3.80 ms | 3.40 / 3.49 ms | 3.42 / 3.56 ms |
| `branch_and_var` | **1.22 / 1.33 ms** 🏆 | 1.22 / 1.25 ms | 1.26 / 1.32 ms | 1.29 / 3.38 ms | 3.40 / 3.45 ms |
| `heavy_pipeline` (`seq 50k \| grep -c`) | **3.38 / 3.52 ms** 🏆 | 3.39 / 3.51 ms | 3.39 / 3.58 ms | 3.41 / 7.49 ms | 7.57 / 7.71 ms |
| `heavy_script` (40 vars + `if`) | **3.43 / 3.50 ms** | 3.45 / 3.56 ms | 1.38 / 3.66 ms | 3.39 / 4.10 ms | 3.45 / 3.64 ms |

- **Idle memory (`VmRSS`):** **3.71 MB** (budget: &le; 10 MB)
- **Line editor render + highlight + AST guard (`p95`):** **3.4 &mu;s** in release (budget: &le; 2000 &mu;s)

---

## Installation

### One-line install

```bash
curl -fsSL https://raw.githubusercontent.com/Utkautka1/DimaSh/main/scripts/install.sh | bash
```

### Build from source and set as default shell (1 command)

```bash
git clone https://github.com/Utkautka1/DimaSh.git && cd DimaSh && ./scripts/install.sh --from-source --set-default
```

### All installer options

| Flag | Description |
| --- | --- |
| `--prefix <DIR>` | Install prefix (default: `~/.local`, or `/usr/local` for root) |
| `--version <TAG>` | Specific GitHub Release tag (e.g. `v0.1.0`, default: `latest`) |
| `--repo <OWNER/REPO>` | Custom GitHub repository for release downloads |
| `--from-source` | Compile locally with `cargo build --release --locked` |
| `--add-to-shells` | Register binary in `/etc/shells` (idempotent, uses `sudo` if needed) |
| `--set-default` | Register in `/etc/shells` and run `chsh -s <binary>` |
| `--dry-run` | Preview all actions without modifying the system |
| `--uninstall` | Cleanly remove binary and `/etc/shells` entry |

> [!TIP]
> You can revert your login shell anytime with `chsh -s /usr/bin/zsh`.

---

## Interactive Features & Shortcuts

| Shortcut / Command | Action |
| --- | --- |
| `→` / `End` / `Ctrl-E` | Move cursor or accept full ghost autosuggestion at end of line |
| `Alt-→` / `Alt-F` | Move word right or accept next word of ghost autosuggestion |
| `←` / `Alt-←` / `Alt-B` | Move cursor left / word left |
| `Ctrl-A` / `Home` | Jump to start of line |
| `Ctrl-W` / `Ctrl-U` / `Ctrl-K` | Delete word left / kill to start / kill to end |
| `Ctrl-R` | Interactive reverse history search with `exit_code` & `duration_ms` |
| `Ctrl-C` / `Ctrl-Z` | Interrupt editing / suspend or interrupt foreground job |
| `jobs` / `fg [%id]` / `bg [%id]` | POSIX job control with TTY ownership handoff |
| `gs`, `ga`, `gc`, `gp`, `gl`, `gco`, `gd`, `ll`, `la` | Fish-style abbreviations expanding in-place on `Space` / `Enter` |
| `z [query]` | Built-in Zoxide-style frecency jump over `history.jsonl` |
| `ls`, `tree`, `cat`, `less`, `man` | Auto `eza --icons=auto --hyperlink` (`--tree`), `bat` syntax highlight + line numbers, colored `MANPAGER` |
| `git`, `vim`, `nvim`, `hx`/`helix`, TUI | `git -c color.ui=auto`, `COLORTERM=truecolor` for `vim`/`nvim`/`hx`/`lazygit`/`lazydocker`/`k9s`/`btop`/`htop`/`yazi` |
| `df`, `free`, `grep`, `diff`, `dmesg`, `ip`, `jq`, `rg`, `fd`, `pytest` | Human sizes (`-h`) and automatic color flags in interactive REPL |
| `k`, `kgp`, `py`, `pt`, `lg`, `ld`, `bt`, `yz`, `h`, `cb`, `ct`, `dps`, `dcu` | 35+ Fish-style abbreviations expanding in-place on `Space` / `Enter` |

---

## DimaSter Integration

When running inside **[DimaSter](https://github.com/Utkautka1/DimaSter)** (or Ghostty / Kitty), `dimash` automatically activates:

- **Native pill prompt:** calls `dimaster prompt --shell fish --status <code>` once per command (preserving spacing and rendering above the editing line so keystrokes never flicker).
- **OSC 133 / OSC 633 markers:** emits `133;A` (prompt start), `633;E;<cmd>` + `133;C` (preexec, control-sanitized), and `133;D;<status>` (postexec).
- **`DIMASTER_STARTUP_FETCH`:** runs `<bin> fetch` once on REPL startup with `SHELL` set to the running `dimash` binary.
- **`DIMASTER_COLOR_NANO`:** automatically attaches DimaSter's `nanorc` when you don't have a personal `~/.nanorc`.

---

## Language & Scripting Tour

```bash
# Variables, strict comparisons, and blocks (no implicit word splitting!)
let name = "world"
if $name == "world" {
  echo "hello $name"
}

# Strict error handling: non-zero exit stops the block unless caught
try {
  false
} catch err {
  echo "caught error: $err"
}

# Classic pipelines & redirects
printf 'alpha\nbeta\ngamma\n' | wc -l
echo "saved" > note.txt

# Structured JSON / table operators (Nushell-style)
data take '[{"id":1},{"id":2},{"id":3}]' 2
data where '[{"id":1,"ok":true},{"id":2,"ok":false}]' 'id == 2'
data select '[{"id":1,"name":"A"}]' id name
data sort '[{"id":2},{"id":1}]' id

# Contexts, AST guard, history, and incident reports
context status
guard status
history
report
```

---

## Full Lua Customization

Customize prompts, colors, guard rules, hooks, data operators, and custom builtins in `~/.config/dimash/init.lua`:

```lua
-- Custom prompt (overrides DimaSter & built-in fallback)
dimash.line.set_prompt(function(ctx)
  local tag = ctx.is_prod and "[prod!]" or "[dev]"
  return tag .. " " .. ctx.cwd .. " ❯ "
end)

-- Enforce AST guard policy
dimash.context.set_guard_mode("warn")

-- Register custom builtin command
dimash.runtime.register_builtin("greet", function(args)
  print("Hello from dimash Lua VM!")
  return 0
end)
```

See [`docs/lua/dimash-lua.md`](docs/lua/dimash-lua.md) and [`docs/lua/api.md`](docs/lua/api.md) for the complete API reference.

---

## Architecture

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

| Crate | Safety | Responsibility |
| --- | --- | --- |
| `dimash-syntax` | `#![forbid(unsafe_code)]` | Lexer, AST, recursive-descent parser, diagnostics (`E0101`–`E0109`) |
| `dimash-eval` | `#![forbid(unsafe_code)]` | Evaluator, lexical scopes, strict errors, aliases, functions, `/bin/sh` bridge |
| `dimash-runtime` | Minimal `extern "C"` | Processes, shared-`pgid` pipelines, RAII `OwnedFd`, job control, signals, builtins |
| `dimash-data` | `#![forbid(unsafe_code)]` | `Bytes`/`Value` streams, RFC 8259 JSON/JSONL codecs, Unicode tables, operators |
| `dimash-context` | `#![forbid(unsafe_code)]` | Context detection, FIPS 180-4 SHA-256 `TrustStore`, static AST `GuardEngine` |
| `dimash-history` | `#![forbid(unsafe_code)]` | `0600` JSONL history, search, incident snapshots, secret masking, export |
| `dimash-line` | Minimal `termios` FFI | `RawModeGuard`, `KeyDecoder`, `DiffRenderer`, highlight, completion, `Ctrl-R` |
| `dimash-lua` | `#![forbid(unsafe_code)]` | Native bytecode Lua VM, watchdog, cycle collector, `dimash.*` adapters |
| `dimash-cli` | `#![forbid(unsafe_code)]` | Binary entrypoint: CLI flags, REPL, DimaSter integration, wiring |

---

## Security & Trust Model

- **Static AST Guard:** parses every command before execution and catches mass deletions, critical path redirects, `dd` to raw devices, and destructive operations in `prod` contexts.
- **Project Config Allowlist:** local `.dimash.lua` files are **never** loaded automatically — only after explicit approval pinned by a native **FIPS 180-4 SHA-256** hash in a `0600` trust store.
- **Zero-Allocation `fork` → `execve`:** all `CString` allocations and redirect `open()` calls happen strictly before `fork()`.
- **Private History & Secret Masking:** `history.jsonl` is created with mode `0600`; incident snapshots automatically mask `*TOKEN*`, `*SECRET*`, `*PASSWORD*`, and `*KEY*` environment values.

---

## Automated CI & Releases

- **CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)):** runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo doc --workspace --no-deps` on every push and PR to `main`.
- **Release ([`.github/workflows/release.yml`](.github/workflows/release.yml)):** pushing any `v*` tag runs the **entire** CI suite first, then builds the release binary, packages `dimash-x86_64-unknown-linux-gnu.tar.gz` + `.sha256`, and publishes a GitHub Release automatically.

```bash
git tag -a v0.1.0 -m "dimash v0.1.0"
git push origin main --tags
```

---

## Documentation

Full documentation map: [`docs/README.md`](docs/README.md) &bull; CLI guide: [`docs/cli.md`](docs/cli.md) &bull; Changelog: [`CHANGELOG.md`](CHANGELOG.md)

## License

Dual-licensed under MIT or Apache-2.0 at your option. See [LICENSE](LICENSE) for details.