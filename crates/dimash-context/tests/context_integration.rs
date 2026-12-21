#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Интеграционные тесты крейта `dimash-context`.
//!
//! Проверяют сквозные сценарии: нативный SHA-256 (NIST FIPS 180-4), fail-safe
//! allowlist и права `0600`, рекурсивный AST-guard на вложенных конструкциях,
//! режимы `off`/`warn`/`block`, обнаружение prod/SSH и приоритеты профилей.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use dimash_context::{
    AlwaysAllowPrompter, AlwaysDenyPrompter, ContextErrorCode, ContextManager, ContextProfile,
    DEFAULT_PROJECT_MARKERS, GuardDecision, GuardEngine, GuardMode, MAX_GUARD_DEPTH, ProfileSource,
    TrustDecision, TrustStore, detect_context, detect_env, find_project_markers, is_ssh_session,
    merge_profiles, sha256_hex,
};

fn make_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn sha256_matches_nist_fips_180_4_test_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn trust_store_lifecycle_and_single_byte_invalidation() {
    let dir = make_temp_dir("dimash_trust_test");
    let cfg = dir.join(".dimash.lua");
    let store_path = dir.join("trusted.store");
    fs::write(&cfg, b"return { env = 'dev' }").unwrap();

    let mut store = TrustStore::load(&store_path).unwrap();
    assert!(matches!(
        store.check(&cfg).unwrap(),
        TrustDecision::Untrusted { .. }
    ));

    let entry = store.allow(&cfg).unwrap();
    store.save().unwrap();
    assert!(store.check(&cfg).unwrap().is_trusted());
    assert_eq!(store.list().len(), 1);
    assert_eq!(store.list()[0], entry);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&store_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let reloaded = TrustStore::load(&store_path).unwrap();
    assert!(reloaded.check(&cfg).unwrap().is_trusted());

    // Изменяем ровно 1 байт конфигурации: доверие должно мгновенно сброситься.
    fs::write(&cfg, b"return { env = 'dEv' }").unwrap();
    assert!(matches!(
        reloaded.check(&cfg).unwrap(),
        TrustDecision::HashMismatch { .. }
    ));

    assert!(store.revoke(&cfg));
    assert!(store.list().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ast_guard_catches_nested_and_direct_dangers() {
    let engine = GuardEngine::new(GuardMode::Block);
    let cases = [
        ("echo $(rm -rf /)", "guard.mass_delete"),
        ("if true { rm -rf / }", "guard.mass_delete"),
        ("for x in [\"a\"] { rm -rf ~ }", "guard.mass_delete"),
        ("dd if=/dev/zero of=/dev/sda", "guard.dd_device"),
        ("echo x > /etc/passwd", "guard.redirect_critical_path"),
    ];
    for (cmd, expected_rule) in cases {
        let findings = engine.check_source(cmd, false);
        assert!(
            findings.iter().any(|f| f.rule_id == expected_rule),
            "ожидалось правило {expected_rule} для команды `{cmd}`, получено: {findings:?}"
        );
    }
}

#[test]
fn ast_guard_triggers_prod_rule_and_avoids_false_positives() {
    let engine = GuardEngine::new(GuardMode::Warn);
    let prod_findings = engine.check_source("rm ./tmp_file", true);
    assert!(
        prod_findings
            .iter()
            .any(|f| f.rule_id == "guard.prod_destructive")
    );

    let safe_cmds = [
        "ls -la /etc",
        "echo hello > /dev/null",
        "cat README.md",
        "rm ./tmp_file",
    ];
    for cmd in safe_cmds {
        assert!(
            engine.check_source(cmd, false).is_empty(),
            "неожиданное ложное срабатывание для `{cmd}`"
        );
    }
}

#[test]
fn guard_modes_respect_prompter() {
    let mut engine = GuardEngine::new(GuardMode::Off);
    let mut deny = AlwaysDenyPrompter;
    let mut allow = AlwaysAllowPrompter;

    let off = engine.evaluate_source("rm -rf /", false, &mut deny);
    assert_eq!(off.decision, GuardDecision::Allow);

    engine.set_mode(GuardMode::Warn);
    let warn_deny = engine.evaluate_source("rm -rf /", false, &mut deny);
    assert_eq!(warn_deny.decision, GuardDecision::Blocked);
    let warn_allow = engine.evaluate_source("rm -rf /", false, &mut allow);
    assert_eq!(warn_allow.decision, GuardDecision::AllowWithWarning);

    engine.set_mode(GuardMode::Block);
    let blocked = engine.evaluate_source("rm -rf /", false, &mut allow);
    assert_eq!(blocked.decision, GuardDecision::Blocked);
    assert!(blocked.into_result().is_err());
}

#[test]
fn detects_prod_env_ssh_and_project_markers_with_depth_limit() {
    let dir = make_temp_dir("dimash_detect_test");
    let nested = dir.join("a").join("b").join("c");
    fs::create_dir_all(&nested).unwrap();
    fs::write(dir.join("Cargo.toml"), b"[package]\nname='x'\n").unwrap();

    let mut env = BTreeMap::new();
    env.insert("DIMASH_ENV".to_string(), "production".to_string());
    env.insert("KUBECONFIG".to_string(), "/etc/k8s/prod.yaml".to_string());
    env.insert(
        "SSH_CONNECTION".to_string(),
        "1.2.3.4 22 5.6.7.8 22".to_string(),
    );

    assert!(is_ssh_session(&env));
    let env_info = detect_env(&env);
    assert!(env_info.is_prod);
    assert!(env_info.is_ssh);
    assert!(env_info.tags.contains(&"k8s".to_string()));

    let detected = detect_context(&nested, &env, DEFAULT_PROJECT_MARKERS, 10);
    assert_eq!(detected.project_root.as_deref(), Some(dir.as_path()));
    assert!(detected.markers.contains(&"Cargo.toml".to_string()));

    let limited = find_project_markers(&nested, DEFAULT_PROJECT_MARKERS, 2);
    assert!(limited.depth_limited);
    assert!(limited.root.is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn detects_symlink_cycle_without_infinite_loop() {
    use std::os::unix::fs::symlink;

    let dir = make_temp_dir("dimash_symlink_cycle");
    let link_path = dir.join("loop");
    symlink(&dir, &link_path).unwrap();

    let walked = find_project_markers(&link_path, &["nonexistent.marker"], 16);
    assert!(walked.cycle_detected);
    assert!(walked.root.is_none());
    assert!(walked.depth_visited <= 16);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn profile_layering_follows_strict_priority() {
    let layers = vec![
        ContextProfile {
            id: "session".to_string(),
            name: "Session".to_string(),
            root: None,
            is_prod: false,
            env_tags: vec!["tmp".to_string()],
            guard_mode: GuardMode::Warn,
            source: ProfileSource::SessionOverride,
        },
        ContextProfile {
            id: "global".to_string(),
            name: "Global".to_string(),
            root: Some(PathBuf::from("/workspace")),
            is_prod: false,
            env_tags: vec!["base".to_string()],
            guard_mode: GuardMode::Off,
            source: ProfileSource::Global,
        },
        ContextProfile {
            id: "project".to_string(),
            name: "Project".to_string(),
            root: Some(PathBuf::from("/workspace/app")),
            is_prod: true,
            env_tags: vec!["prod".to_string()],
            guard_mode: GuardMode::Block,
            source: ProfileSource::TrustedProject,
        },
        ContextProfile {
            id: "user".to_string(),
            name: "UserLua".to_string(),
            root: None,
            is_prod: false,
            env_tags: vec!["lua".to_string()],
            guard_mode: GuardMode::Warn,
            source: ProfileSource::UserLua,
        },
    ];

    let merged = merge_profiles(&layers);
    assert_eq!(merged.id, "session");
    assert_eq!(merged.source, ProfileSource::SessionOverride);
    assert_eq!(merged.root, Some(PathBuf::from("/workspace/app")));
    assert!(merged.is_prod);
    assert_eq!(merged.guard_mode, GuardMode::Warn);
    assert_eq!(merged.env_tags, vec!["base", "lua", "prod", "tmp"]);

    let mut manager = ContextManager::new();
    for layer in layers {
        manager.set_layer(layer);
    }
    assert_eq!(manager.active().id, "session");
    assert!(manager.summary().contains("Session"));
}

#[test]
fn ast_guard_catches_evasion_variants_and_depth_limit() {
    let engine = GuardEngine::new(GuardMode::Block);
    let cases = [
        (
            "echo x 2> /etc/passwd",
            false,
            "guard.redirect_critical_path",
        ),
        (
            "echo x > //etc/passwd",
            false,
            "guard.redirect_critical_path",
        ),
        (
            "echo x > /tmp/../etc/passwd",
            false,
            "guard.redirect_critical_path",
        ),
        ("/bin/rm -rf /", false, "guard.mass_delete"),
        ("rm -r -f /", false, "guard.mass_delete"),
        ("rm --recursive --force /", false, "guard.mass_delete"),
        ("mkfs.ext4 /dev/sda", true, "guard.prod_destructive"),
    ];
    for (cmd, is_prod, expected_rule) in cases {
        let findings = engine.check_source(cmd, is_prod);
        assert!(
            findings.iter().any(|f| f.rule_id == expected_rule),
            "ожидалось правило {expected_rule} для `{cmd}`, получено: {findings:?}"
        );
    }

    let mut nested = "echo ok".to_string();
    for _ in 0..=MAX_GUARD_DEPTH {
        nested = format!("echo $({nested})");
    }
    let depth_findings = engine.check_source(&nested, false);
    assert!(
        depth_findings
            .iter()
            .any(|f| f.rule_id == "guard.depth_limit"),
        "ожидалось guard.depth_limit для глубоко вложенного $(), получено: {depth_findings:?}"
    );
}

#[test]
fn trust_store_round_trips_spaces_and_rejects_corrupt_file() {
    let dir = make_temp_dir("dimash_trust_spaces");
    let nested = dir.join("dir with spaces");
    fs::create_dir_all(&nested).unwrap();
    let cfg = nested.join("my config.lua");
    let store_path = dir.join("trusted.store");
    fs::write(&cfg, b"return { safe = true }").unwrap();

    let mut store = TrustStore::load(&store_path).unwrap();
    store.allow(&cfg).unwrap();
    store.save().unwrap();

    let reloaded = TrustStore::load(&store_path).unwrap();
    assert!(reloaded.check(&cfg).unwrap().is_trusted());

    fs::write(&store_path, b"not_a_hash 10:/tmp/a.lua\n").unwrap();
    let err = TrustStore::load(&store_path).unwrap_err();
    assert_eq!(err.code, ContextErrorCode::InvalidTrustStore);

    let _ = fs::remove_dir_all(&dir);
}
