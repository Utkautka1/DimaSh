//! Сквозные интеграционные тесты крейта `dimash-history`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use dimash_history::{
    HistoryEntry, HistoryFilter, HistoryStore, IncidentSnapshot, MASKED_VALUE, NoopHistoryHooks,
    SearchQuery, SnapshotConfig, SnapshotPolicy, SnapshotStore, StatusFilter, StoreConfig,
    TailRingBuffer, compute_env_diff, export_snapshot_json, export_snapshot_markdown,
    search_entries,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_temp_path(prefix: &str, ext: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    std::env::temp_dir().join(format!("dimash_hist_it_{pid}_{id}_{prefix}.{ext}"))
}

fn entry(id: u64, cmd: &str, cwd: &str, code: i32, ctx: &str) -> HistoryEntry {
    HistoryEntry {
        id,
        ts: 1_700_000_000 + id,
        cmd: cmd.to_string(),
        cwd: cwd.to_string(),
        exit_code: code,
        duration_ms: 25,
        context: ctx.to_string(),
        host: "test-host".to_string(),
    }
}

struct CustomPolicy {
    patterns: Vec<String>,
    template: String,
    skip_prefix: String,
}

impl HistoryFilter for CustomPolicy {
    fn should_record(&self, e: &HistoryEntry) -> bool {
        !e.cmd.starts_with(&self.skip_prefix)
    }
}

impl SnapshotPolicy for CustomPolicy {
    fn should_snapshot(&self, exit_code: i32, command: &str, manual_report: bool) -> bool {
        manual_report || (exit_code != 0 && command != "ignored")
    }

    fn secret_patterns(&self) -> &[String] {
        &self.patterns
    }

    fn markdown_template(&self) -> Option<&str> {
        Some(&self.template)
    }
}

#[test]
fn append_reload_unicode_and_rotation() {
    let path = unique_temp_path("hist", "jsonl");
    let _ = fs::remove_file(&path);
    let store = HistoryStore::new(StoreConfig::new(&path).with_max_entries(3));
    let hooks = NoopHistoryHooks;

    for (id, cmd) in [
        (1, "echo один"),
        (2, "echo два 🚀"),
        (3, " secret_cmd"),
        (4, "echo три"),
        (5, "echo четыре"),
    ] {
        let _ = store
            .append(&entry(id, cmd, "/проект", 0, "dev"), &hooks)
            .unwrap();
    }

    let report = store.load().unwrap();
    assert_eq!(report.skipped_lines, 0);
    let ids: Vec<u64> = report.entries.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![2, 4, 5]);
    assert_eq!(report.entries[0].cmd, "echo два 🚀");
    let _ = fs::remove_file(&path);
}

#[cfg(unix)]
#[test]
fn enforces_0600_permissions_on_history_and_snapshot_files() {
    use std::os::unix::fs::PermissionsExt;

    let hist_path = unique_temp_path("perms", "jsonl");
    let snap_dir = unique_temp_path("snaps", "dir");
    let _ = fs::remove_file(&hist_path);
    let _ = fs::remove_dir_all(&snap_dir);

    let store = HistoryStore::new(StoreConfig::new(&hist_path));
    store
        .append(&entry(1, "ls", "/", 0, "ctx"), &NoopHistoryHooks)
        .unwrap();
    let mode = fs::metadata(&hist_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let snaps = SnapshotStore::new(SnapshotConfig::new(&snap_dir));
    let snap = IncidentSnapshot {
        id: 1,
        ts: 1,
        command: "fail".into(),
        args: vec![],
        cwd: "/".into(),
        exit_code: 1,
        duration_ms: 1,
        context: "ctx".into(),
        host: "h".into(),
        env_diff: compute_env_diff(&[], &[], &[]),
        stdout_tail: String::new(),
        stderr_tail: "boom".into(),
    };
    let saved = snaps
        .save_if_allowed(snap, false, &NoopHistoryHooks)
        .unwrap()
        .unwrap();
    let snap_mode = fs::metadata(&saved).unwrap().permissions().mode() & 0o777;
    assert_eq!(snap_mode, 0o600);

    let _ = fs::remove_file(&hist_path);
    let _ = fs::remove_dir_all(&snap_dir);
}

#[test]
fn recovers_from_corrupt_jsonl_and_invalid_utf8_bytes() {
    let path = unique_temp_path("corrupt", "jsonl");
    let mut raw = Vec::new();
    raw.extend_from_slice(
        entry(1, "ok-1", "/", 0, "c")
            .to_jsonl_line()
            .unwrap()
            .as_bytes(),
    );
    raw.extend_from_slice(b"\n{not valid json\n");
    raw.extend_from_slice(b"{\"id\":99,\"bad\":");
    raw.extend_from_slice(&[0xc3, 0x28, b'\n']);
    raw.extend_from_slice(
        entry(2, "ok-2", "/", 0, "c")
            .to_jsonl_line()
            .unwrap()
            .as_bytes(),
    );
    raw.push(b'\n');
    fs::write(&path, raw).unwrap();

    let report = HistoryStore::new(StoreConfig::new(&path)).load().unwrap();
    assert_eq!(report.entries.len(), 2);
    assert_eq!(report.skipped_lines, 2);
    assert_eq!(report.warnings.len(), 2);
    let _ = fs::remove_file(&path);
}

#[test]
fn search_filters_unicode_status_code_context_and_cwd() {
    let entries = vec![
        entry(1, "запуск теста", "/repo/api", 0, "dev"),
        entry(2, "запуск Сборки 🔥", "/repo/cli", 2, "prod"),
        entry(3, "запуск миграции", "/other", 2, "prod"),
    ];
    let q = SearchQuery::new()
        .with_prefix("запуск")
        .with_substring("сборки")
        .with_status(StatusFilter::Failure)
        .with_exit_code(2)
        .with_context("prod")
        .with_cwd("/repo");
    let res = search_entries(&entries, &q);
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].id, 2);
}

#[test]
fn tail_ring_buffer_never_splits_multibyte_utf8() {
    let mut buf = TailRingBuffer::new(11);
    buf.push_str("АБВГД🚀");
    assert!(buf.len() <= 11);
    let s = buf.to_utf8_string();
    assert!(!s.contains('\u{FFFD}'));
    assert!(s.ends_with('🚀'));
}

#[test]
fn snapshot_env_masking_export_and_custom_hooks() {
    let policy = CustomPolicy {
        patterns: vec!["*SESSION_ID*".to_string()],
        template: "INCIDENT {id}: {command} exit={exit_code}".to_string(),
        skip_prefix: "PRIVATE:".to_string(),
    };
    let path = unique_temp_path("hook", "jsonl");
    let store = HistoryStore::new(StoreConfig::new(&path));
    assert!(
        !store
            .append(&entry(1, "PRIVATE: token", "/", 0, "c"), &policy)
            .unwrap()
    );
    assert!(
        store
            .append(&entry(2, "cargo test", "/", 1, "c"), &policy)
            .unwrap()
    );
    let _ = fs::remove_file(&path);

    let diff = compute_env_diff(
        &[("DB_PASSWORD".into(), "123".into())],
        &[
            ("API_TOKEN".into(), "t".into()),
            ("APP_SECRET".into(), "s".into()),
            ("SSH_KEY".into(), "k".into()),
            ("MY_SESSION_ID".into(), "xyz".into()),
            ("LANG".into(), "ru_RU.UTF-8".into()),
        ],
        policy.secret_patterns(),
    );
    assert!(
        diff.added
            .iter()
            .any(|(k, v)| k == "API_TOKEN" && v == MASKED_VALUE)
    );
    assert!(
        diff.added
            .iter()
            .any(|(k, v)| k == "APP_SECRET" && v == MASKED_VALUE)
    );
    assert!(
        diff.added
            .iter()
            .any(|(k, v)| k == "SSH_KEY" && v == MASKED_VALUE)
    );
    assert!(
        diff.added
            .iter()
            .any(|(k, v)| k == "MY_SESSION_ID" && v == MASKED_VALUE)
    );
    assert!(
        diff.added
            .iter()
            .any(|(k, v)| k == "LANG" && v == "ru_RU.UTF-8")
    );
    assert_eq!(
        diff.removed,
        vec![("DB_PASSWORD".into(), MASKED_VALUE.into())]
    );

    let snap = IncidentSnapshot {
        id: 5,
        ts: 42,
        command: "cargo".into(),
        args: vec!["check".into()],
        cwd: "/repo".into(),
        exit_code: 101,
        duration_ms: 99,
        context: "dev".into(),
        host: "box".into(),
        env_diff: diff,
        stdout_tail: "ok".into(),
        stderr_tail: "err".into(),
    };
    let json = export_snapshot_json(&snap).unwrap();
    assert_eq!(IncidentSnapshot::from_json(&json).unwrap(), snap);
    assert_eq!(
        export_snapshot_markdown(&snap, &policy),
        "INCIDENT 5: cargo exit=101"
    );
}

fn sample_snap(id: u64, stderr: &str) -> IncidentSnapshot {
    IncidentSnapshot {
        id,
        ts: 1_700_000_000 + id,
        command: "cmd".into(),
        args: vec![],
        cwd: "/".into(),
        exit_code: 1,
        duration_ms: 10,
        context: "ctx".into(),
        host: "h".into(),
        env_diff: compute_env_diff(&[], &[], &[]),
        stdout_tail: String::new(),
        stderr_tail: stderr.into(),
    }
}

#[test]
fn snapshot_store_rotates_by_max_count_and_max_total_bytes() {
    let dir = unique_temp_path("snap_rot_cnt", "dir");
    let _ = fs::remove_dir_all(&dir);
    let store = SnapshotStore::new(SnapshotConfig::new(&dir).with_max_count(2));
    for id in 1..=4 {
        let _ = store
            .save_if_allowed(sample_snap(id, "err"), false, &NoopHistoryHooks)
            .unwrap();
    }
    let loaded = store.load_all().unwrap();
    let ids: Vec<u64> = loaded.snapshots.iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![3, 4]);
    let _ = fs::remove_dir_all(&dir);

    let dir_bytes = unique_temp_path("snap_rot_bytes", "dir");
    let _ = fs::remove_dir_all(&dir_bytes);
    let one = sample_snap(1, &"x".repeat(64))
        .to_json_compact()
        .unwrap()
        .len() as u64;
    let byte_store = SnapshotStore::new(
        SnapshotConfig::new(&dir_bytes)
            .with_max_count(0)
            .with_max_total_bytes(one + 10),
    );
    for id in 1..=3 {
        let _ = byte_store
            .save_if_allowed(sample_snap(id, &"x".repeat(64)), false, &NoopHistoryHooks)
            .unwrap();
    }
    let loaded_bytes = byte_store.load_all().unwrap();
    let byte_ids: Vec<u64> = loaded_bytes.snapshots.iter().map(|s| s.id).collect();
    assert_eq!(byte_ids, vec![3]);
    let _ = fs::remove_dir_all(&dir_bytes);
}

#[test]
fn snapshot_store_load_all_skips_malformed_json_with_warning() {
    let dir = unique_temp_path("snap_bad", "dir");
    let _ = fs::remove_dir_all(&dir);
    let store = SnapshotStore::new(SnapshotConfig::new(&dir));
    let _ = store
        .save_if_allowed(sample_snap(1, "ok"), false, &NoopHistoryHooks)
        .unwrap();
    fs::write(
        dir.join("incident_00000000000000000002.json"),
        "{broken json",
    )
    .unwrap();

    let report = store.load_all().unwrap();
    assert_eq!(report.snapshots.len(), 1);
    assert_eq!(report.snapshots[0].id, 1);
    assert_eq!(report.warnings.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn incident_snapshot_rejects_malformed_env_diff() {
    let raw = r#"{"id":1,"ts":1,"command":"ls","args":[],"cwd":"/","exit_code":1,"duration_ms":1,"context":"c","host":"h","env_diff":{"added":"not-a-list","changed":[],"removed":[]},"stdout_tail":"","stderr_tail":""}"#;
    let err = IncidentSnapshot::from_json(raw).unwrap_err();
    assert_eq!(err.code, dimash_history::HistoryErrorCode::InvalidEntry);
}
