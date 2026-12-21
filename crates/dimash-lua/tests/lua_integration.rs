//! Интеграционные сценарии публичной Lua-VM и загрузчика конфигурации.

use dimash_context::trust::TrustStore;
use dimash_lua::{LuaVm, engine::value::LuaValue, loader::LuaLoader};
use std::fs;

#[test]
fn evaluates_functions_tables_and_loops() {
    let mut vm = LuaVm::new();
    let result = vm.eval(
        "integration.lua",
        "local function make(x) return function(y) return x + y end end\nlocal t = {2, 3, 5}\nlocal sum = 0\nfor _, v in ipairs(t) do sum = sum + v end\nreturn make(sum)(4)",
    );
    assert!(matches!(result, Ok(values) if values.first().and_then(LuaValue::as_i64) == Some(14)));
}

#[test]
fn protected_error_does_not_break_vm() {
    let mut vm = LuaVm::new();
    let result = vm.eval(
        "pcall.lua",
        "local ok, err = pcall(error, 'failure'); return ok, err",
    );
    assert!(
        matches!(result, Ok(values) if values.first().and_then(LuaValue::as_bool) == Some(false))
    );
    assert!(vm.eval("recovery.lua", "return 2 + 3").is_ok());
}

#[test]
fn project_config_requires_matching_trust_hash() {
    let root = std::env::temp_dir().join(format!("dimash-lua-trust-{}", std::process::id()));
    let _ = fs::create_dir_all(&root);
    let project = root.join(".dimash.lua");
    let trust_path = root.join("trust.db");
    assert!(fs::write(&project, "answer = 42").is_ok());
    let mut trust = TrustStore::new(&trust_path);
    let mut loader = LuaLoader::new(root.join("init.lua"));
    assert!(loader.load_project(&project, &trust).is_err());
    assert!(trust.allow(&project).is_ok());
    assert!(loader.load_project(&project, &trust).is_ok());
    assert!(fs::write(&project, "answer = 43").is_ok());
    assert!(loader.load_project(&project, &trust).is_err());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn watchdog_stops_infinite_lua_loop() {
    use dimash_lua::timeout::TimeoutConfig;
    let mut vm = LuaVm::new();
    let result = vm.eval_with_timeout(
        "timeout.lua",
        "while true do end",
        TimeoutConfig::with_max_instructions(100),
    );
    assert!(matches!(result, Err(error) if error.code == dimash_lua::LuaErrorCode::Timeout));
}

#[test]
fn init_error_can_be_fixed_and_retried() {
    let root = std::env::temp_dir().join(format!("dimash-lua-init-{}", std::process::id()));
    let _ = fs::create_dir_all(&root);
    let init = root.join("init.lua");
    assert!(fs::write(&init, "local = broken").is_ok());
    let mut loader = LuaLoader::new(&init);
    assert!(loader.load_init().is_err());
    assert!(fs::write(&init, "ready = true").is_ok());
    assert!(loader.load_init().is_ok());
    assert!(matches!(
        loader.vm().get_global("ready"),
        LuaValue::Bool(true)
    ));
    let _ = fs::remove_dir_all(root);
}
