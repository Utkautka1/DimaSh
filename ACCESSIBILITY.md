# Accessibility Statement for `dimash`

`dimash` aims to provide a predictable, responsive, and comfortable command-line experience for users with different visual, motor, and assistive-technology needs.

## Current Accessibility Support

- **Plain-text & Screen-Reader Friendly Output:** Core command execution, diagnostics (`E0101`–`E0109`), and non-interactive modes (`-c`, script execution, `--check`) emit clean UTF-8 text without relying on visual-only layout.
- **Structured Error Diagnostics:** Syntax and runtime errors include explicit codes, line/column coordinates, and actionable text hints rather than color-only indicators.
- **Keyboard-First Navigation:** Interactive editing in `dimash-line` supports standard `emacs`-style bindings and optional `vi`-mode, customizable via Lua.
- **Configurable Color Themes:** All highlighting and table colors can be customized or disabled through `dimash.theme` in Lua to support high-contrast or monochrome setups.
- **Predictable Input Timing:** Interactive prompt and completion providers run with configurable timeouts so slow hooks do not freeze keyboard navigation.
- **No Forced Animations:** The core shell does not rely on flashing text, spinners, or animations that can interfere with screen readers or cause discomfort.

## Limitations & Ongoing Improvements

- Complex live redraws in `dimash-line` (autosuggestions, interactive `Ctrl-R` search, and completion menus) depend on terminal emulator accessibility bridges.
- Built-in `NO_COLOR` and high-contrast presets are still being refined across all formatters.

## Reporting Accessibility Issues

If you encounter a barrier while using `dimash`, please open an issue with the `accessibility` label and include:

1. Your terminal emulator and operating system.
2. Any assistive technology in use (e.g., screen reader, braille display, magnifier).
3. Steps to reproduce the issue, expected behavior, and actual behavior.
