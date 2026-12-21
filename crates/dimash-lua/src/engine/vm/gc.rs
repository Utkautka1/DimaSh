//! Mark/sweep сборщик Arc-циклов Lua-таблиц для одной виртуальной машины.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use crate::engine::value::{LuaTable, LuaValue, lock_table, registered_tables, table_ptr_id};

use super::LuaVm;

static GC_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

impl LuaVm {
    /// Разрывает недостижимые циклы таблиц и возвращает число очищенных таблиц.
    pub fn collect_cycles(&mut self) -> usize {
        let lock = GC_LOCK.get_or_init(|| Mutex::new(()));
        let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
        let tables = registered_tables();
        let incoming = count_incoming(&tables);
        let mut marked = HashSet::new();
        self.mark_vm_roots(&mut marked);
        mark_external_roots(&tables, &incoming, &mut marked);
        sweep_unmarked(&tables, &incoming, &marked)
    }

    fn mark_vm_roots(&self, marked: &mut HashSet<usize>) {
        mark_value(&LuaValue::Table(Arc::clone(&self.globals)), marked);
        for value in &self.stack {
            mark_value(value, marked);
        }
        for frame in &self.frames {
            for value in &frame.varargs {
                mark_value(value, marked);
            }
            for cell in &frame.closure.upvalues {
                let value = cell.lock().unwrap_or_else(|e| e.into_inner()).clone();
                mark_value(&value, marked);
            }
        }
        for (_, cell) in &self.open_upvalues {
            let value = cell.lock().unwrap_or_else(|e| e.into_inner()).clone();
            mark_value(&value, marked);
        }
        for value in self.module_cache.values() {
            mark_value(value, marked);
        }
    }
}

fn mark_value(value: &LuaValue, marked: &mut HashSet<usize>) {
    let LuaValue::Table(table) = value else {
        return;
    };
    if !marked.insert(table_ptr_id(table)) {
        return;
    }
    let entries = lock_table(table).entries().to_vec();
    for (_, child) in entries {
        mark_value(&child, marked);
    }
}

fn count_incoming(tables: &[Arc<Mutex<LuaTable>>]) -> HashMap<usize, usize> {
    let mut incoming = HashMap::new();
    for table in tables {
        for (_, value) in lock_table(table).entries() {
            if let LuaValue::Table(child) = value {
                *incoming.entry(table_ptr_id(child)).or_insert(0) += 1;
            }
        }
    }
    incoming
}

fn mark_external_roots(
    tables: &[Arc<Mutex<LuaTable>>],
    incoming: &HashMap<usize, usize>,
    marked: &mut HashSet<usize>,
) {
    let roots = tables
        .iter()
        .filter(|table| {
            let id = table_ptr_id(table);
            Arc::strong_count(table) > incoming.get(&id).copied().unwrap_or(0) + 1
        })
        .cloned()
        .collect::<Vec<_>>();
    for root in roots {
        mark_value(&LuaValue::Table(root), marked);
    }
}

fn sweep_unmarked(
    tables: &[Arc<Mutex<LuaTable>>],
    incoming: &HashMap<usize, usize>,
    marked: &HashSet<usize>,
) -> usize {
    let mut swept = 0;
    for table in tables {
        let id = table_ptr_id(table);
        if !marked.contains(&id)
            && Arc::strong_count(table) <= incoming.get(&id).copied().unwrap_or(0) + 1
        {
            lock_table(table).clear();
            swept += 1;
        }
    }
    swept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_preserves_vm_root_then_breaks_cycle_after_root_drop() {
        let mut vm = LuaVm::new();
        let table = LuaTable::new().shared();
        let weak = Arc::downgrade(&table);
        if let Ok(mut guard) = table.lock() {
            let _ = guard.set(
                LuaValue::Str("self".into()),
                LuaValue::Table(Arc::clone(&table)),
            );
        }
        vm.set_global("rooted", LuaValue::Table(Arc::clone(&table)));
        drop(table);
        let _ = vm.collect_cycles();
        assert!(weak.upgrade().is_some());
        vm.set_global("rooted", LuaValue::Nil);
        let _ = vm.collect_cycles();
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn collection_preserves_external_table_reference() {
        let mut vm = LuaVm::new();
        let table = LuaTable::new().shared();
        let weak = Arc::downgrade(&table);
        if let Ok(mut guard) = table.lock() {
            let _ = guard.set(
                LuaValue::Str("self".into()),
                LuaValue::Table(Arc::clone(&table)),
            );
        }
        let _ = vm.collect_cycles();
        assert!(weak.upgrade().is_some());
        drop(table);
        let _ = vm.collect_cycles();
        assert!(weak.upgrade().is_none());
    }
}
