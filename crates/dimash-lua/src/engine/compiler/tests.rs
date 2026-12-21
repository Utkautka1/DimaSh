//! Модульные тесты компилятора AST в байткод.

use crate::engine::ast::parse;
use crate::engine::bytecode::{OpCode, UpvalueDesc};
use crate::error::LuaErrorCode;

use super::compile;

fn compile_src(
    src: &str,
) -> crate::error::LuaResult<std::sync::Arc<crate::engine::bytecode::FunctionProto>> {
    let chunk = parse("<test>", src)?;
    compile(&chunk)
}

#[test]
fn compiles_literals_and_globals() {
    let proto = compile_src("x = 42; return nil, true, false, 3.5, 'hi', x");
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        assert!(proto.code.contains(&OpCode::LoadNil));
        assert!(proto.code.contains(&OpCode::LoadTrue));
        assert!(proto.code.contains(&OpCode::LoadFalse));
        assert!(
            proto
                .code
                .iter()
                .any(|op| matches!(op, OpCode::SetGlobal(_)))
        );
        assert!(
            proto
                .code
                .iter()
                .any(|op| matches!(op, OpCode::GetGlobal(_)))
        );
        assert!(proto.code.contains(&OpCode::Return(6)));
    }
}

#[test]
fn compiles_multi_assign_swap_using_temp_slots() {
    let proto = compile_src("local a, b = 1, 2; a, b = b, a; return a, b");
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        assert!(proto.local_count >= 4);
        assert!(proto.code.contains(&OpCode::Return(2)));
    }
}

#[test]
fn compiles_local_shadowing_evaluates_rhs_before_declare() {
    let proto = compile_src("local a = 1; do local a = a + 1; return a end");
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        let get_zero = proto
            .code
            .iter()
            .filter(|op| matches!(op, OpCode::GetLocal(0)))
            .count();
        assert!(get_zero >= 1);
    }
}

#[test]
fn compiles_multilevel_upvalues_and_closes_on_scope_exit() {
    let src = r#"
        do
            local x = 10
            local function outer()
                return function()
                    x = x + 1
                    return x
                end
            end
        end
    "#;
    let proto = compile_src(src);
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        assert!(
            proto
                .code
                .iter()
                .any(|op| matches!(op, OpCode::CloseUpvalues(0)))
        );
        let outer = &proto.protos[0];
        assert_eq!(outer.upvalues, vec![UpvalueDesc::new(true, 0)]);
        let inner = &outer.protos[0];
        assert_eq!(inner.upvalues, vec![UpvalueDesc::new(false, 0)]);
        assert!(
            inner
                .code
                .iter()
                .any(|op| matches!(op, OpCode::SetUpvalue(0)))
        );
    }
}

#[test]
fn compiles_local_recursive_function_captures_self_as_upvalue() {
    let src = "local function fact(n) if n <= 1 then return 1 end return n * fact(n - 1) end";
    let proto = compile_src(src);
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        let fact = &proto.protos[0];
        assert_eq!(fact.params, 1);
        assert_eq!(fact.upvalues, vec![UpvalueDesc::new(true, 0)]);
        assert!(
            fact.code
                .iter()
                .any(|op| matches!(op, OpCode::GetUpvalue(0)))
        );
    }
}

#[test]
fn compiles_method_declaration_and_call() {
    let src = "M = {}; function M:inc(x) return self.v + x end; return M:inc(5)";
    let proto = compile_src(src);
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        let method = &proto.protos[0];
        assert_eq!(method.params, 2);
        assert!(method.code.contains(&OpCode::GetLocal(0)));
        assert!(proto.code.contains(&OpCode::Call { argc: 2, retc: 1 }));
    }
}

#[test]
fn compiles_table_constructor_and_short_circuit() {
    let src = "local t = { 10, a = 20, [1 + 1] = 30 }; return t and t.a or 0";
    let proto = compile_src(src);
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        assert!(proto.code.contains(&OpCode::NewTable));
        assert!(proto.code.contains(&OpCode::SetArrayItem(1)));
        assert!(
            proto
                .code
                .iter()
                .any(|op| matches!(op, OpCode::JumpIfFalsePeek(_)))
        );
        assert!(
            proto
                .code
                .iter()
                .any(|op| matches!(op, OpCode::JumpIfTruePeek(_)))
        );
    }
}

#[test]
fn compiles_numeric_and_generic_for_loops() {
    let src = r#"
        for i = 1, 10 do
            if i == 5 then break end
        end
        for k, v in pairs({}) do
            print(k, v)
        end
    "#;
    let proto = compile_src(src);
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        assert!(
            proto
                .code
                .iter()
                .any(|op| matches!(op, OpCode::ForPrep { .. }))
        );
        assert!(
            proto
                .code
                .iter()
                .any(|op| matches!(op, OpCode::ForLoop { .. }))
        );
        assert!(proto.code.contains(&OpCode::Call { argc: 2, retc: 2 }));
    }
}

#[test]
fn compiles_repeat_until_sees_body_locals() {
    let src = "repeat local done = true until done";
    let proto = compile_src(src);
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        assert!(proto.code.contains(&OpCode::GetLocal(0)));
    }
}

#[test]
fn compiles_vararg_function() {
    let src = "local function f(...) local a, b = ...; return a, b end";
    let proto = compile_src(src);
    assert!(proto.is_ok());
    if let Ok(proto) = proto {
        let f = &proto.protos[0];
        assert!(f.vararg);
        assert!(f.code.contains(&OpCode::LoadVararg(2)));
    }
}

#[test]
fn rejects_break_outside_loop_with_e0803() {
    let err = compile_src("break");
    assert!(err.is_err());
    if let Err(err) = err {
        assert_eq!(err.code, LuaErrorCode::CompileError);
        assert_eq!(err.code.as_str(), "E0803");
    }
}
