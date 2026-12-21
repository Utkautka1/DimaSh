//! Модульные тесты для лексических областей видимости, экспорта и `EnvDiff`.

use std::collections::BTreeMap;

use super::{EnvDiff, ScopeStack};
use crate::value::EvalValue;

#[test]
fn local_definitions_do_not_leak_out_of_frame() {
    let mut scopes = ScopeStack::new();
    scopes.define_local("outer", EvalValue::Int(1));
    scopes.push_frame();
    scopes.define_local("inner", EvalValue::Str("secret".into()));
    scopes.define_local("outer", EvalValue::Int(99));

    assert_eq!(scopes.depth(), 2);
    assert_eq!(scopes.get("inner"), Some(&EvalValue::Str("secret".into())));
    assert_eq!(scopes.get("outer"), Some(&EvalValue::Int(99)));
    assert!(scopes.pop_frame());
    assert_eq!(scopes.depth(), 1);
    assert_eq!(scopes.get("inner"), None);
    assert_eq!(scopes.get("outer"), Some(&EvalValue::Int(1)));
}

#[test]
fn global_frame_is_never_popped() {
    let mut scopes = ScopeStack::new();
    assert!(!scopes.pop_frame());
    assert_eq!(scopes.depth(), 1);
    scopes.push_frame();
    assert!(scopes.pop_frame());
    assert!(!scopes.pop_frame());
    assert_eq!(scopes.depth(), 1);
}

#[test]
fn set_existing_or_local_updates_nearest_binding() {
    let mut scopes = ScopeStack::new();
    scopes.define_local("x", EvalValue::Int(10));
    scopes.push_frame();
    scopes.set_existing_or_local("x", EvalValue::Int(20));
    scopes.set_existing_or_local("y", EvalValue::Bool(true));

    assert_eq!(scopes.get("x"), Some(&EvalValue::Int(20)));
    assert_eq!(scopes.get("y"), Some(&EvalValue::Bool(true)));
    scopes.pop_frame();
    assert_eq!(scopes.get("x"), Some(&EvalValue::Int(20)));
    assert_eq!(scopes.get("y"), None);
}

#[test]
fn export_and_unset_control_environment_snapshot() {
    let mut scopes = ScopeStack::from_env([("PATH".into(), "/bin".into())]);
    scopes.define_local("LOCAL_ONLY", EvalValue::Str("hidden".into()));
    scopes.export("API_MODE", Some(EvalValue::Str("strict".into())));
    scopes.export("LOCAL_ONLY", None);

    let snap = scopes.env_snapshot();
    assert_eq!(snap.get("PATH").map(String::as_str), Some("/bin"));
    assert_eq!(snap.get("API_MODE").map(String::as_str), Some("strict"));
    assert_eq!(snap.get("LOCAL_ONLY").map(String::as_str), Some("hidden"));
    assert_eq!(scopes.exported_pairs().len(), 3);

    assert!(scopes.unset("API_MODE"));
    assert!(!scopes.unset("MISSING"));
    assert!(!scopes.env_snapshot().contains_key("API_MODE"));
}

#[test]
fn updating_exported_variable_syncs_global_exports() {
    let mut scopes = ScopeStack::new();
    scopes.export("LEVEL", Some(EvalValue::Int(1)));
    scopes.push_frame();
    scopes.set_existing_or_local("LEVEL", EvalValue::Int(2));
    assert_eq!(
        scopes.env_snapshot().get("LEVEL").map(String::as_str),
        Some("2")
    );
}

#[test]
fn env_diff_reports_added_changed_and_removed() {
    let before = BTreeMap::from([
        ("KEEP".into(), "same".into()),
        ("CHANGE".into(), "old".into()),
        ("DROP".into(), "gone".into()),
    ]);
    let after = BTreeMap::from([
        ("KEEP".into(), "same".into()),
        ("CHANGE".into(), "new".into()),
        ("ADD".into(), "fresh".into()),
    ]);

    let diff = ScopeStack::env_diff(&before, &after);
    assert_eq!(
        diff,
        EnvDiff {
            added: BTreeMap::from([("ADD".into(), "fresh".into())]),
            changed: BTreeMap::from([("CHANGE".into(), ("old".into(), "new".into()))]),
            removed: vec!["DROP".into()],
        }
    );
}
