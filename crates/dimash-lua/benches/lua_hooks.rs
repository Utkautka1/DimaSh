//! Измеряет холодную инициализацию LuaVm и вызов подготовленного hook registry.

use std::hint::black_box;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use dimash_lua::{LuaVm, api::HookRegistry};

fn measure(label: &str, iterations: usize, mut operation: impl FnMut()) {
    let started = Instant::now();
    for _ in 0..iterations {
        operation();
    }
    let nanos = started.elapsed().as_nanos() / iterations as u128;
    println!("{label}: {nanos} ns/op ({iterations} iterations)");
}

fn main() {
    measure("cold LuaVm::new", 200, || {
        black_box(LuaVm::new());
    });
    let vm = Arc::new(Mutex::new(LuaVm::new()));
    let registry = HookRegistry::new(Arc::clone(&vm));
    registry.install_api();
    if let Ok(mut vm) = vm.lock() {
        let _ = vm.eval(
            "bench.lua",
            "dimash.hooks.on('noop', function(value) return value end)",
        );
    }
    measure("cached noop hook", 20_000, || {
        let _ = black_box(registry.call("noop", &[]));
    });
}
