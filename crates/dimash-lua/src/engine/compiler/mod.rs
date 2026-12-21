//! Компилятор AST Lua в стековый байткод (`FunctionProto`).
//!
//! Преобразует разобранный [`Chunk`] в потокобезопасный [`Arc<FunctionProto>`]
//! с разрешением лексических локалов, многоуровневых upvalue, замыканий, циклов
//! и точных позиций `line:col` для каждой инструкции VM.

mod expr;
mod state;
mod stmt;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use crate::engine::ast::Chunk;
use crate::engine::bytecode::FunctionProto;
use crate::error::{LuaResult, SourcePos};

use state::Compiler;

/// Компилирует разобранный AST-чанк Lua в прототип функции верхнего уровня.
pub fn compile(chunk: &Chunk) -> LuaResult<Arc<FunctionProto>> {
    let mut compiler = Compiler::new(&chunk.source);
    compiler.compile_block(&chunk.body)?;
    let main = compiler
        .frames
        .pop()
        .ok_or_else(|| compiler.error_at(SourcePos::default(), "потерян корневой кадр"))?;
    Ok(main.finish(SourcePos::default()))
}
