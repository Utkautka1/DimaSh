//! Модульные тесты для [`PathCache`].

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;
use crate::error::RuntimeErrorKind;

fn make_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_script(dir: &Path, name: &str, mode: u32) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    path
}

#[test]
fn resolves_executable_and_caches_entry() {
    let dir = make_temp_dir("dimash_pc_ok");
    let expected = write_script(&dir, "hello", 0o755);
    let path_var = dir.to_string_lossy().to_string();
    let mut cache = PathCache::new();
    let resolved = cache.resolve("hello", &path_var).unwrap();
    assert_eq!(resolved, expected);
    assert!(cache.contains("hello"));
    assert_eq!(cache.len(), 1);
    assert!(!cache.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rejects_directory_and_non_executable_with_126() {
    let dir = make_temp_dir("dimash_pc_denied");
    let subdir = dir.join("sub");
    fs::create_dir(&subdir).unwrap();
    let non_exec = write_script(&dir, "plain", 0o644);
    let mut cache = PathCache::new();
    let err_dir = cache.resolve(&subdir.to_string_lossy(), "").unwrap_err();
    assert_eq!(err_dir.kind, RuntimeErrorKind::PermissionDenied);
    assert_eq!(err_dir.exit_code(), 126);
    let err_file = cache.resolve(&non_exec.to_string_lossy(), "").unwrap_err();
    assert_eq!(err_file.kind, RuntimeErrorKind::PermissionDenied);
    assert_eq!(err_file.exit_code(), 126);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn skips_caching_direct_paths_with_slash() {
    let dir = make_temp_dir("dimash_pc_slash");
    let script = write_script(&dir, "tool", 0o755);
    let direct = script.to_string_lossy().to_string();
    let mut cache = PathCache::new();
    assert_eq!(cache.resolve(&direct, "").unwrap(), script);
    assert!(cache.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalidates_on_path_var_change_and_clear() {
    let dir1 = make_temp_dir("dimash_pc_p1");
    let dir2 = make_temp_dir("dimash_pc_p2");
    let p1 = write_script(&dir1, "cmd", 0o755);
    let p2 = write_script(&dir2, "cmd", 0o755);
    let mut cache = PathCache::with_path(dir1.to_string_lossy());
    assert_eq!(cache.resolve("cmd", &dir1.to_string_lossy()).unwrap(), p1);
    assert_eq!(cache.resolve("cmd", &dir2.to_string_lossy()).unwrap(), p2);
    cache.clear();
    assert!(cache.is_empty());
    let _ = fs::remove_dir_all(&dir1);
    let _ = fs::remove_dir_all(&dir2);
}

#[test]
fn invalidates_when_directory_mtime_changes() {
    let dir1 = make_temp_dir("dimash_pc_mt1");
    let dir2 = make_temp_dir("dimash_pc_mt2");
    let p1 = write_script(&dir1, "swap", 0o755);
    let p2 = write_script(&dir2, "swap", 0o755);
    let path_var = format!("{}:{}", dir1.to_string_lossy(), dir2.to_string_lossy());
    let mut cache = PathCache::new();
    assert_eq!(cache.resolve("swap", &path_var).unwrap(), p1);
    thread::sleep(Duration::from_millis(20));
    fs::remove_file(&p1).unwrap();
    // На файловых системах с грубым разрешением mtime гарантируем смену,
    // добавляя временный файл, если удаление попало в тот же тик.
    let _ = fs::write(dir1.join("touch_marker"), b"x");
    let resolved = cache.resolve("swap", &path_var).unwrap();
    assert_eq!(resolved, p2);
    let _ = fs::remove_dir_all(&dir1);
    let _ = fs::remove_dir_all(&dir2);
}
