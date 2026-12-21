//! Автоматическое украшение вывода популярных CLI-команд в интерактивном REPL.
//!
//! Активируется только при прямом выводе в терминал (`capture_stdout == false`),
//! не ломает пайпы и скрипты (`-c`), и всегда откатывается к стандартной команде,
//! если современная утилита (`eza`, `bat`, `lsd`) не установлена.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Подбирает красивую замену или флаги цвета для интерактивного запуска команды.
pub(crate) fn resolve_interactive_command(
    name: &str,
    args: &[String],
    capture_stdout: bool,
    enabled: bool,
) -> (String, Vec<String>, Vec<(String, String)>) {
    if !enabled || capture_stdout {
        return (name.to_owned(), args.to_vec(), Vec::new());
    }
    match name {
        "ls" => with_no_env(resolve_ls(args)),
        "tree" => with_no_env(resolve_tree(args)),
        "cat" => with_no_env(resolve_bat("cat", args, "--paging=never")),
        "less" => with_no_env(resolve_bat("less", args, "--paging=always")),
        "nano" => with_no_env(resolve_nano(args)),
        "man" => resolve_man(args),
        "git" => with_no_env(resolve_git(args)),
        "vim" => resolve_editor("vim", args),
        "nvim" => resolve_editor("nvim", args),
        "hx" | "helix" => resolve_helix(name, args),
        "lazygit" | "lazydocker" | "k9s" | "btop" | "htop" | "yazi" => resolve_tui(name, args),
        "python" => with_no_env(resolve_python(args)),
        "pytest" => with_no_env((
            "pytest".to_owned(),
            prepend_if_missing(args, "--color=auto", "--color"),
        )),
        "df" | "free" => with_no_env(prepend_human_flag(name, args)),
        "ip" => with_no_env((
            "ip".to_owned(),
            prepend_if_missing(args, "-color=auto", "-c"),
        )),
        "jq" => with_no_env(("jq".to_owned(), prepend_if_missing(args, "-C", "-M"))),
        _ => with_no_env((name.to_owned(), with_color_flag(name, args))),
    }
}

fn resolve_git(args: &[String]) -> (String, Vec<String>) {
    if args.is_empty() || args.iter().any(|arg| arg == "-c") {
        return ("git".to_owned(), args.to_vec());
    }
    let mut out = Vec::with_capacity(args.len() + 2);
    out.push("-c".to_owned());
    out.push("color.ui=auto".to_owned());
    out.extend_from_slice(args);
    ("git".to_owned(), out)
}

fn resolve_editor(name: &str, args: &[String]) -> (String, Vec<String>, Vec<(String, String)>) {
    let bin = if command_in_path(name) {
        name
    } else if name == "vim" && command_in_path("nvim") {
        "nvim"
    } else {
        name
    };
    resolve_tui(bin, args)
}

fn resolve_helix(name: &str, args: &[String]) -> (String, Vec<String>, Vec<(String, String)>) {
    let bin = if command_in_path(name) {
        name
    } else if name == "hx" && command_in_path("helix") {
        "helix"
    } else if name == "helix" && command_in_path("hx") {
        "hx"
    } else {
        name
    };
    resolve_tui(bin, args)
}

fn resolve_tui(bin: &str, args: &[String]) -> (String, Vec<String>, Vec<(String, String)>) {
    let env = vec![("COLORTERM".to_owned(), "truecolor".to_owned())];
    (bin.to_owned(), args.to_vec(), env)
}

fn resolve_python(args: &[String]) -> (String, Vec<String>) {
    let bin = if command_in_path("python") {
        "python"
    } else if command_in_path("python3") {
        "python3"
    } else {
        "python"
    };
    (bin.to_owned(), args.to_vec())
}

fn prepend_human_flag(name: &str, args: &[String]) -> (String, Vec<String>) {
    if args.iter().any(|arg| arg.starts_with('-')) {
        return (name.to_owned(), args.to_vec());
    }
    let mut out = Vec::with_capacity(args.len() + 1);
    out.push("-h".to_owned());
    out.extend_from_slice(args);
    (name.to_owned(), out)
}

fn with_no_env(pair: (String, Vec<String>)) -> (String, Vec<String>, Vec<(String, String)>) {
    (pair.0, pair.1, Vec::new())
}

fn resolve_ls(args: &[String]) -> (String, Vec<String>) {
    if !has_color_flag(args) && supports_eza_flags(args) {
        if command_in_path("eza") {
            return ("eza".to_owned(), eza_args(args, false));
        }
        if command_in_path("lsd") {
            let mut out = vec!["--icon=auto".to_owned(), "--group-dirs=first".to_owned()];
            out.extend_from_slice(args);
            return ("lsd".to_owned(), out);
        }
    }
    ("ls".to_owned(), with_color_flag("ls", args))
}

fn resolve_tree(args: &[String]) -> (String, Vec<String>) {
    if command_in_path("eza") && !args.iter().any(|arg| arg.starts_with('-')) {
        return ("eza".to_owned(), eza_args(args, true));
    }
    ("tree".to_owned(), args.to_vec())
}

fn eza_args(args: &[String], tree: bool) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len() + 4);
    if tree {
        out.push("--tree".to_owned());
    }
    out.extend([
        "--icons=auto".to_owned(),
        "--group-directories-first".to_owned(),
        "--hyperlink".to_owned(),
    ]);
    out.extend_from_slice(args);
    out
}

fn resolve_bat(fallback: &str, args: &[String], paging: &str) -> (String, Vec<String>) {
    let has_flags = args.iter().any(|arg| arg.starts_with('-') && arg != "-");
    if args.is_empty() || has_flags || !command_in_path("bat") {
        return (fallback.to_owned(), args.to_vec());
    }
    let mut out = vec![
        paging.to_owned(),
        "--style=numbers,changes,header".to_owned(),
    ];
    out.extend_from_slice(args);
    ("bat".to_owned(), out)
}

fn resolve_man(args: &[String]) -> (String, Vec<String>, Vec<(String, String)>) {
    if !command_in_path("bat") {
        return ("man".to_owned(), args.to_vec(), Vec::new());
    }
    let env = vec![(
        "MANPAGER".to_owned(),
        "sh -c 'col -bx | bat -l man -p'".to_owned(),
    )];
    ("man".to_owned(), args.to_vec(), env)
}

fn resolve_nano(args: &[String]) -> (String, Vec<String>) {
    let has_rc = args
        .iter()
        .any(|arg| arg == "--rcfile" || arg.starts_with("--rcfile=") || arg == "-f");
    if has_rc || std::env::var_os("DIMASTER_COLOR_NANO").is_none() {
        return ("nano".to_owned(), args.to_vec());
    }
    let Some(nanorc) = dimaster_nanorc_path() else {
        return ("nano".to_owned(), args.to_vec());
    };
    let mut out = vec!["--rcfile".to_owned(), nanorc.display().to_string()];
    out.extend_from_slice(args);
    ("nano".to_owned(), out)
}

fn dimaster_nanorc_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    if home.join(".nanorc").exists() || home.join(".config/nano/nanorc").exists() {
        return None;
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let path = data.join("dimaster/shell/nanorc");
    path.is_file().then_some(path)
}

fn supports_eza_flags(args: &[String]) -> bool {
    args.iter().all(|arg| {
        !arg.starts_with('-')
            || arg == "-"
            || matches!(
                arg.as_str(),
                "-l" | "-a"
                    | "-A"
                    | "-h"
                    | "-d"
                    | "-1"
                    | "-R"
                    | "-la"
                    | "-al"
                    | "-lh"
                    | "-lah"
                    | "-lha"
            )
    })
}

fn has_color_flag(args: &[String]) -> bool {
    args.iter()
        .any(|arg| arg == "--color" || arg.starts_with("--color="))
}

fn with_color_flag(name: &str, args: &[String]) -> Vec<String> {
    let supports_color = matches!(name, "ls" | "grep" | "diff" | "dmesg" | "rg" | "fd");
    if !supports_color || has_color_flag(args) {
        return args.to_vec();
    }
    let mut out = Vec::with_capacity(args.len() + 1);
    out.push("--color=auto".to_owned());
    out.extend_from_slice(args);
    out
}

fn prepend_if_missing(args: &[String], flag: &str, conflict: &str) -> Vec<String> {
    let has_any = args
        .iter()
        .any(|arg| arg == flag || arg.starts_with(conflict) || arg.starts_with("--color"));
    if has_any {
        return args.to_vec();
    }
    let mut out = Vec::with_capacity(args.len() + 1);
    out.push(flag.to_owned());
    out.extend_from_slice(args);
    out
}

fn command_in_path(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| is_executable(&dir.join(name)))
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_pretty_rewrite_when_capturing_stdout_or_disabled() {
        let args = vec!["Cargo.toml".to_owned()];
        let (cmd, out, env) = resolve_interactive_command("cat", &args, true, true);
        assert_eq!(cmd, "cat");
        assert_eq!(out, args);
        assert!(env.is_empty());
    }

    #[test]
    fn adds_color_flags_for_grep_diff_ip_dmesg_and_jq() {
        let (g, ga, _) = resolve_interactive_command("grep", &["hi".into()], false, true);
        assert_eq!((g.as_str(), ga[0].as_str()), ("grep", "--color=auto"));
        let (d, da, _) = resolve_interactive_command("dmesg", &[], false, true);
        assert_eq!((d.as_str(), da[0].as_str()), ("dmesg", "--color=auto"));
        let (i, ia, _) = resolve_interactive_command("ip", &["a".into()], false, true);
        assert_eq!((i.as_str(), ia[0].as_str()), ("ip", "-color=auto"));
        let (j, ja, _) = resolve_interactive_command("jq", &[".".into()], false, true);
        assert_eq!((j.as_str(), ja[0].as_str()), ("jq", "-C"));
        let (gt, gta, _) = resolve_interactive_command("git", &["status".into()], false, true);
        assert_eq!(
            (gt.as_str(), gta[0].as_str(), gta[1].as_str()),
            ("git", "-c", "color.ui=auto")
        );
        let (df, dfa, _) = resolve_interactive_command("df", &[], false, true);
        assert_eq!((df.as_str(), dfa[0].as_str()), ("df", "-h"));
        let (_, _, ne) = resolve_interactive_command("nvim", &[], false, true);
        assert_eq!(ne, vec![("COLORTERM".to_owned(), "truecolor".to_owned())]);
    }
}
