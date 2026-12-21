# Security Policy

## Supported Versions

Security fixes are currently provided for the `main` branch and the latest release of `dimash`:

| Version                   | Supported |
| ------------------------- | --------- |
| `main` / latest release | ✅        |
| Older snapshots           | ❌        |

## Security Model Overview

Because a command shell executes arbitrary user commands and manages processes, `dimash` focuses on the following defensive boundaries:

- **No untrusted auto-execution:** Project-local configs (e.g., `.dimash.toml` / `.dimash.lua`) are gated by the SHA-256 (FIPS 180-4) trust allowlist in `dimash-context`. Any content change invalidates prior trust.
- **Static AST Guard:** `GuardEngine` inspects parsed commands before execution (`off` / `warn` / `block`) to catch destructive patterns and unsafe actions in protected contexts.
- **Restricted file permissions:** History and allowlist files are written atomically with `0600` permissions on Unix.
- **Secret masking:** Incident snapshots apply masking rules to sensitive environment variables during `env_diff` capture.
- **Minimal `unsafe` surface:** Only `dimash-runtime` and `dimash-line` contain minimal OS/FFI bindings; the remaining 7 crates enforce `#![forbid(unsafe_code)]`.

Note: User-owned Lua configuration (`init.lua`) runs **without a sandbox** by design to provide full user control.

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues, pull requests, or discussions.

Instead, report them privately via:

- GitHub Security Advisories (Private Vulnerability Reporting) on `<owner>/<repo>`, or
- Email: `<your-security-email@example.com>`.

Please include:

1. A clear description of the vulnerability and potential impact.
2. Steps to reproduce or a minimal proof of concept.
3. The affected commit hash or release version and environment details (Linux distro, kernel, terminal).

## Response Timeline

- **Initial acknowledgment:** within 72 hours.
- **Triage & assessment:** within 7 days.
- **Fix & disclosure:** coordinated privately once a patch is verified and ready for release.

We appreciate responsible disclosure and will credit reporters in the release notes if requested.
