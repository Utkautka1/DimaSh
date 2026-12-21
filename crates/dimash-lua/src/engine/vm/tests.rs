//! Модульные тесты байткод-VM и стандартной библиотеки без зависимости от компилятора.
//!
//! Все тестовые прототипы собираются напрямую из [`OpCode`], чтобы проверять VM
//! и stdlib независимо от реализации парсера и компилятора.

#![allow(clippy::unwrap_used, clippy::expect_used)] // Тесты падают с причиной при нарушении предпосылок.
use std::sync::{Arc, Mutex};

use crate::engine::bytecode::{FunctionProto, OpCode, UpvalueDesc};
use crate::engine::value::{LuaValue, lock_table};
use crate::error::{LuaErrorCode, SourcePos};
use crate::timeout::TimeoutConfig;

use super::{LuaVm, MAX_CALL_DEPTH};

fn pos(line: u32) -> SourcePos {
    SourcePos::new(line, 1)
}

#[test]
fn vm_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<LuaVm>();
}

#[test]
fn arithmetic_concat_and_globals() {
    let mut proto = FunctionProto::new("main", "<test>");
    let c_two = proto.add_const(LuaValue::Int(2));
    let c_three = proto.add_const(LuaValue::Int(3));
    let c_name = proto.add_const(LuaValue::Str("result".into()));
    let c_prefix = proto.add_const(LuaValue::Str("v=".into()));
    proto.emit(OpCode::LoadConst(c_two), pos(1));
    proto.emit(OpCode::LoadConst(c_three), pos(1));
    proto.emit(OpCode::Add, pos(1));
    proto.emit(OpCode::SetGlobal(c_name), pos(1));
    proto.emit(OpCode::LoadConst(c_prefix), pos(2));
    proto.emit(OpCode::GetGlobal(c_name), pos(2));
    proto.emit(OpCode::Concat, pos(2));
    proto.emit(OpCode::Return(1), pos(2));

    let mut vm = LuaVm::new();
    let res = vm.exec_proto(Arc::new(proto), &[]).unwrap();
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].as_str(), Some("v=5"));
    assert_eq!(vm.get_global("result").as_i64(), Some(5));
}

#[test]
fn closures_share_and_mutate_upvalue_after_close() {
    // inner(): count = count + 1; return count
    let mut inner = FunctionProto::new("inc", "<test>");
    inner.upvalues.push(UpvalueDesc::new(true, 0));
    let c_one = inner.add_const(LuaValue::Int(1));
    inner.emit(OpCode::GetUpvalue(0), pos(3));
    inner.emit(OpCode::LoadConst(c_one), pos(3));
    inner.emit(OpCode::Add, pos(3));
    inner.emit(OpCode::Dup, pos(3));
    inner.emit(OpCode::SetUpvalue(0), pos(3));
    inner.emit(OpCode::Return(1), pos(4));

    // outer(): local count = 10; return inc, inc
    let mut outer = FunctionProto::new("make", "<test>");
    outer.local_count = 1;
    let c_ten = outer.add_const(LuaValue::Int(10));
    outer.protos.push(Arc::new(inner));
    outer.emit(OpCode::LoadConst(c_ten), pos(1));
    outer.emit(OpCode::SetLocal(0), pos(1));
    outer.emit(OpCode::Closure(0), pos(2));
    outer.emit(OpCode::Closure(0), pos(2));
    outer.emit(OpCode::CloseUpvalues(0), pos(5));
    outer.emit(OpCode::Return(2), pos(5));

    let mut vm = LuaVm::new();
    let fns = vm.exec_proto(Arc::new(outer), &[]).unwrap();
    assert_eq!(fns.len(), 2);
    assert_eq!(vm.call_value(&fns[0], &[]).unwrap()[0].as_i64(), Some(11));
    assert_eq!(vm.call_value(&fns[1], &[]).unwrap()[0].as_i64(), Some(12));
}

#[test]
fn for_loop_supports_positive_and_negative_step() {
    // sum = 0; for i = 5, 1, -2 do sum = sum + i end; return sum (5+3+1 = 9)
    let mut proto = FunctionProto::new("main", "<test>");
    proto.local_count = 4;
    let c_zero = proto.add_const(LuaValue::Int(0));
    let c_five = proto.add_const(LuaValue::Int(5));
    let c_one = proto.add_const(LuaValue::Int(1));
    let c_step = proto.add_const(LuaValue::Int(-2));
    proto.emit(OpCode::LoadConst(c_zero), pos(1));
    proto.emit(OpCode::SetLocal(0), pos(1));
    proto.emit(OpCode::LoadConst(c_five), pos(2));
    proto.emit(OpCode::SetLocal(1), pos(2));
    proto.emit(OpCode::LoadConst(c_one), pos(2));
    proto.emit(OpCode::SetLocal(2), pos(2));
    proto.emit(OpCode::LoadConst(c_step), pos(2));
    proto.emit(OpCode::SetLocal(3), pos(2));
    let prep = proto.emit(
        OpCode::ForPrep {
            var_slot: 1,
            limit_slot: 2,
            step_slot: 3,
            exit_ip: 0,
        },
        pos(2),
    );
    let body = proto.emit(OpCode::GetLocal(0), pos(3));
    proto.emit(OpCode::GetLocal(1), pos(3));
    proto.emit(OpCode::Add, pos(3));
    proto.emit(OpCode::SetLocal(0), pos(3));
    proto.emit(
        OpCode::ForLoop {
            var_slot: 1,
            limit_slot: 2,
            step_slot: 3,
            body_ip: body,
        },
        pos(4),
    );
    let exit_ip = proto.emit(OpCode::GetLocal(0), pos(5));
    proto.emit(OpCode::Return(1), pos(5));
    proto.patch_jump(prep, exit_ip);

    let mut vm = LuaVm::new();
    let res = vm.exec_proto(Arc::new(proto), &[]).unwrap();
    assert_eq!(res[0].as_i64(), Some(9));
}

#[test]
fn call_depth_limit_returns_stack_overflow_with_traceback() {
    let mut rec = FunctionProto::new("boom", "rec.lua");
    let c_self = rec.add_const(LuaValue::Str("boom".into()));
    rec.emit(OpCode::GetGlobal(c_self), pos(1));
    rec.emit(OpCode::Call { argc: 0, retc: 0 }, pos(1));
    rec.emit(OpCode::Return(0), pos(2));

    let mut vm = LuaVm::new();
    let func = LuaValue::Function(crate::engine::value::LuaClosure::new(
        Arc::new(rec),
        Vec::new(),
    ));
    vm.set_global("boom", func.clone());
    let err = vm.call_value(&func, &[]).expect_err("must overflow");
    assert_eq!(err.code, LuaErrorCode::StackOverflow);
    assert_eq!(err.traceback.len(), MAX_CALL_DEPTH);
}

#[test]
fn pcall_catches_runtime_error_but_propagates_timeout() {
    let mut vm = LuaVm::new();
    let pcall = vm.get_global("pcall");
    let err_fn = vm.get_global("error");

    let caught = vm
        .call_value(&pcall, &[err_fn, LuaValue::Str("oops".into())])
        .unwrap();
    assert_eq!(caught[0].as_bool(), Some(false));
    assert_eq!(caught[1].as_str(), Some("oops"));

    // Infinite loop: 0 -> Jump(0)
    let mut loop_proto = FunctionProto::new("spin", "<spin>");
    loop_proto.emit(OpCode::Jump(0), pos(1));
    let spin = LuaValue::Function(crate::engine::value::LuaClosure::new(
        Arc::new(loop_proto),
        Vec::new(),
    ));
    let err = vm
        .call_value_with_timeout(&pcall, &[spin], TimeoutConfig::with_max_instructions(25))
        .expect_err("timeout must bypass pcall");
    assert_eq!(err.code, LuaErrorCode::Timeout);
}

#[test]
fn xpcall_invokes_error_handler() {
    let mut handler = FunctionProto::new("h", "<test>");
    handler.params = 1;
    let c_prefix = handler.add_const(LuaValue::Str("caught:".into()));
    handler.emit(OpCode::LoadConst(c_prefix), pos(1));
    handler.emit(OpCode::GetLocal(0), pos(1));
    handler.emit(OpCode::Concat, pos(1));
    handler.emit(OpCode::Return(1), pos(1));

    let mut vm = LuaVm::new();
    let xpcall = vm.get_global("xpcall");
    let err_fn = vm.get_global("error");
    let handler_val = LuaValue::Function(crate::engine::value::LuaClosure::new(
        Arc::new(handler),
        Vec::new(),
    ));
    let res = vm
        .call_value(&xpcall, &[err_fn, handler_val, LuaValue::Str("bad".into())])
        .unwrap();
    assert_eq!(res[0].as_bool(), Some(false));
    assert_eq!(res[1].as_str(), Some("caught:bad"));
}

#[test]
fn stdlib_core_string_table_math_and_io_sink() {
    let mut vm = LuaVm::new();
    let buf = Arc::new(Mutex::new(Vec::new()));
    vm.set_output_sink(Some(Arc::clone(&buf)));

    let print = vm.get_global("print");
    vm.call_value(&print, &[LuaValue::Str("hi".into()), LuaValue::Int(42)])
        .unwrap();
    let io_tbl = vm.get_global("io");
    let io_write = lock_table(io_tbl.as_table().unwrap()).get_str("write");
    vm.call_value(&io_write, &[LuaValue::Str("!".into())])
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&buf.lock().unwrap()), "hi\t42\n!");

    let tonumber = vm.get_global("tonumber");
    assert_eq!(
        vm.call_value(&tonumber, &[LuaValue::Str("ff".into()), LuaValue::Int(16)])
            .unwrap()[0]
            .as_i64(),
        Some(255)
    );

    let str_tbl = vm.get_global("string");
    let str_sub = lock_table(str_tbl.as_table().unwrap()).get_str("sub");
    assert_eq!(
        vm.call_value(
            &str_sub,
            &[
                LuaValue::Str("hello".into()),
                LuaValue::Int(-3),
                LuaValue::Int(-1)
            ]
        )
        .unwrap()[0]
            .as_str(),
        Some("llo")
    );
    let str_fmt = lock_table(str_tbl.as_table().unwrap()).get_str("format");
    assert_eq!(
        vm.call_value(
            &str_fmt,
            &[
                LuaValue::Str("%s=%d %.2f %%".into()),
                LuaValue::Str("x".into()),
                LuaValue::Int(7),
                LuaValue::Float(1.5)
            ]
        )
        .unwrap()[0]
            .as_str(),
        Some("x=7 1.50 %")
    );

    let tbl = LuaValue::table_new();
    let table_mod = vm.get_global("table");
    let insert = lock_table(table_mod.as_table().unwrap()).get_str("insert");
    let concat = lock_table(table_mod.as_table().unwrap()).get_str("concat");
    vm.call_value(&insert, &[tbl.clone(), LuaValue::Str("a".into())])
        .unwrap();
    vm.call_value(&insert, &[tbl.clone(), LuaValue::Str("b".into())])
        .unwrap();
    assert_eq!(
        vm.call_value(&concat, &[tbl, LuaValue::Str("-".into())])
            .unwrap()[0]
            .as_str(),
        Some("a-b")
    );

    let math_mod = vm.get_global("math");
    let floor = lock_table(math_mod.as_table().unwrap()).get_str("floor");
    assert_eq!(
        vm.call_value(&floor, &[LuaValue::Float(3.9)]).unwrap()[0].as_i64(),
        Some(3)
    );
}
