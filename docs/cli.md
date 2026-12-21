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

The REPL uses raw terminal mode, bracketed paste, multiline syntax detection, the configured Lua prompt/keymap/completion provider, the AST guard and persistent evaluator state. When stdin is redirected, the program reads it as one script source and does not print prompts.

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
