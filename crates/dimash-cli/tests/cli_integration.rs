//! Проверяет пользовательский контракт бинарника через реальные дочерние процессы.

#![allow(clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn run(args: &[&str]) -> Output {
    let home = test_home();
    Command::new(env!("CARGO_BIN_EXE_dimash"))
        .args(args)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env_remove("DIMASH_ENV")
        .output()
        .unwrap_or_else(|error| panic!("failed to run dimash: {error}"))
}

fn test_home() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("dimash-cli-test-{}-{id}", std::process::id()));
    let _ = fs::create_dir_all(&path);
    path
}

#[test]
fn command_modes_keep_status_and_run_native_pipeline() {
    assert!(run(&["-c", "true"]).status.success());
    assert_eq!(run(&["-c", "false"]).status.code(), Some(1));
    let output = run(&["-c", "printf 'x' | wc -c"]);
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "1");
    assert_eq!(
        run(&["-c", "dimash-command-that-does-not-exist"])
            .status
            .code(),
        Some(127)
    );
}

#[test]
fn builtin_state_persists_inside_one_command() {
    let output = run(&[
        "-c",
        "export DIMASH_CLI_TEST=ok; printf '%s' $DIMASH_CLI_TEST",
    ]);
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ok");
    assert_eq!(run(&["-c", "exit 7"]).status.code(), Some(7));
}

#[test]
fn script_paths_arguments_and_syntax_check_are_supported() {
    let home = test_home();
    let script = home.join("script with spaces.dsh");
    fs::write(&script, "printf '%s' $1").unwrap_or_else(|error| panic!("write script: {error}"));
    let output = Command::new(env!("CARGO_BIN_EXE_dimash"))
        .arg(&script)
        .arg("value with spaces;$(false)")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .output()
        .unwrap_or_else(|error| panic!("run script: {error}"));
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "value with spaces;$(false)"
    );
    let failed = home.join("failed script.dsh");
    fs::write(&failed, "false").unwrap_or_else(|error| panic!("write failed script: {error}"));
    assert_eq!(
        run(&[failed.to_string_lossy().as_ref()]).status.code(),
        Some(1)
    );
    assert!(
        run(&["--check", "-c", "if true { echo ok }"])
            .status
            .success()
    );
    assert_eq!(run(&["--check", "-c", "if true {"]).status.code(), Some(2));
    assert!(
        run(&["-n", script.to_string_lossy().as_ref()])
            .status
            .success()
    );
}

#[test]
fn redirects_quotes_and_no_config_follow_cli_contract() {
    let home = test_home();
    let output_path = home.join("quoted output.txt");
    let source = format!("printf '%s' 'a b' > '{}'", output_path.display());
    assert!(run(&["-c", &source]).status.success());
    assert_eq!(fs::read_to_string(output_path).ok().as_deref(), Some("a b"));
    assert!(run(&["--no-config", "--help"]).status.success());
    assert!(
        run(&["--no-config", "--check", "-c", "true"])
            .status
            .success()
    );
}

#[test]
fn cli_data_builtin_runs_structured_operator_and_json_codec() {
    let output = run(&["--no-config", "-c", "data take '[1,2,3]' 2"]);
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "[1,2]");
}

#[test]
fn non_executable_program_uses_posix_permission_status() {
    let home = test_home();
    let path = home.join("not-executable");
    fs::write(&path, "text").unwrap_or_else(|error| panic!("write fixture: {error}"));
    let command = path.display().to_string();
    assert_eq!(run(&["-c", &command]).status.code(), Some(126));
}

#[test]
fn child_signal_exit_uses_posix_128_plus_signal_mapping() {
    let output = run(&["--no-config", "-c", "/bin/sh -c 'kill -INT $$'"]);
    assert_eq!(output.status.code(), Some(130));
}

#[test]
fn background_job_is_listed_and_stopped_job_can_be_foregrounded() {
    let listed = run(&["--no-config", "-c", "sleep 0.2 &; jobs"]);
    assert!(listed.status.success());
    assert!(String::from_utf8_lossy(&listed.stdout).contains("Running"));

    let resumed = run(&[
        "--no-config",
        "-c",
        "/bin/sh -c 'kill -STOP $$' || true; fg %1",
    ]);
    assert!(resumed.status.success());
}

#[test]
fn malformed_utf8_script_returns_io_failure_without_panicking() {
    let home = test_home();
    let script = home.join("invalid-utf8.dsh");
    fs::write(&script, [0xff, 0xfe]).unwrap_or_else(|error| panic!("write script: {error}"));
    let output = Command::new(env!("CARGO_BIN_EXE_dimash"))
        .arg(&script)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .output()
        .unwrap_or_else(|error| panic!("run script: {error}"));
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("stream did not contain valid UTF-8"));
}
