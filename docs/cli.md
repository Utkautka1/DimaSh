# CLI `dimash`

`dimash-cli` is the executable boundary for all workspace subsystems. Its small `main` parses arguments and forwards to a selected runner; Lua, terminal mode and persistent stores are initialized only by modes that need them.

## Invocation

```text
dimash [--no-config] -c <command> [args...]
dimash [--no-config] <script.dsh> [args...]
dimash [--no-config] --check <script.dsh>
dimash [--no-config] --check -c <source>
dimash [--no-config]
dimash --help | --version
```

`-c` runs one parsed program. Script arguments are exposed as `$0`, `$1`, and so on. The parser does not split arguments supplied by the operating system. Script input must be valid UTF-8; read errors produce status `1` and a path-specific diagnostic. `--check` only parses and formats diagnostics; it does not load Lua or execute commands. `--no-config` disables both user and trusted project Lua files.

The REPL uses raw terminal mode while editing, bracketed paste, multiline syntax detection, the configured Lua prompt/keymap/completion provider, the AST guard and persistent evaluator state. When a command is submitted, the REPL emits `\r\n` so the command remains in scrollback, disables bracketed paste, temporarily restores cooked terminal mode so `OPOST` (`\n` -> `\r\n`) and `Ctrl-C`/`Ctrl-Z` signals work natively for child processes, and re-enters raw mode for the next prompt. `format_redraw_frame` tracks the previous cursor row for multiline input/paste, moves back up and clears with `\r\x1b[J`, and repositions the cursor accurately on both single-line and multiline buffers (ignoring ANSI escapes in the prompt when computing horizontal offset). Ghost autosuggestions ignore multiline history entries so they never shift the cursor down across rows. Pressing `Up` or `Ctrl-R` opens DimaSter's native history TUI (`dimaster history search`) when available, recording executed commands via `dimaster history record`, and falls back to the built-in history/search otherwise. When stdin is redirected, the program reads it as one script source and does not print prompts.

External commands run in their own process groups. In an interactive session, `Ctrl-Z` suspends the foreground command and returns to the prompt; `jobs` lists jobs, `bg [%id]` resumes one in the background, and `fg [%id]` returns it to the terminal and waits for completion. `Ctrl-C` is delivered to the foreground job while the shell remains available.

## Exit statuses

| Code | Meaning |
| ---: | --- |
| `0` | Success |
| `1` | Runtime, I/O or guard-block failure |
| `2` | CLI argument or syntax error |
| `126` | Command exists but cannot be executed |
| `127` | Command not found |
| `130` | Interrupted by `SIGINT` |
| other `0..255` | Explicit `exit N` or child process status, normalized to one byte |

`history`, `guard`, `report` and `context` builtins use the session’s real history, guard, incident store and context/trust manager through runtime meta ports. The structured data builtin accepts JSON as one argument and runs the native operators:

```text
data take '[{"id":1},{"id":2}]' 1
data where '[{"id":1},{"id":2}]' 'id == 2'
data select '[{"id":1,"name":"A"}]' id name
data sort '[{"id":2},{"id":1}]' id
```

`data custom '<json>' <operator> [args...]` calls the registered `dimash.data` Lua operator.

## Build and smoke test

```bash
cargo run --release -p dimash-cli -- --no-config -c 'printf "dimash OK\\n"'
```

The normal verification suite is `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`. Startup and RSS limits should be measured from the release binary on the target machine; debug-build measurements are not representative.

## Shell comparison benchmarks

Run `scripts/bench-shells.sh [runs]` (builds `--release` if missing) to compare `dimash --no-config -c` against installed `sh`, `bash`, `zsh`, and `fish`.

Measured on this Linux host (50 runs each, lower is better):

| Scenario | `dimash` median / p95 | `sh` | `bash` | `zsh` | `fish` |
| --- | ---: | ---: | ---: | ---: | ---: |
| `cold_start` (`true`) | **1.27 / 1.41 ms** | 1.25 / 3.41 ms | 1.28 / 1.34 ms | 1.25 / 3.33 ms | 3.41 / 3.60 ms |
| `echo_pipeline` (`printf \| wc -c`) | **3.37 / 3.46 ms** | 3.45 / 3.93 ms | 3.40 / 3.85 ms | 3.42 / 3.61 ms | 3.38 / 3.49 ms |
| `branch_and_var` | **1.24 / 1.33 ms** | 1.23 / 1.33 ms | 1.24 / 1.33 ms | 1.27 / 3.40 ms | 3.44 / 3.52 ms |

Idle `VmRSS` measured via `/proc/<pid>/status`: **3.54 MB (3624 kB)** (NFR budget: ≤ 10 MB).
