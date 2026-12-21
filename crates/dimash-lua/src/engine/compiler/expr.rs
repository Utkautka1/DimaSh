//! Компиляция выражений Lua в стековый байткод.
//!
//! Обрабатывает литералы, переменные, конструкторы таблиц, унарные и бинарные
//! операторы, короткое замыкание `and`/`or`, вызовы функций/методов, vararg
//! и создание замыканий через [`FuncCompiler`](super::state::FuncCompiler).

use crate::engine::ast::{BinOp, Expr, FuncExpr, TableField, UnOp};
use crate::engine::bytecode::OpCode;
use crate::engine::value::LuaValue;
use crate::error::{LuaResult, SourcePos};

use super::state::{Compiler, FuncCompiler};

impl Compiler {
    /// Компилирует выражение, оставляя ровно 1 значение на вершине стека.
    pub(crate) fn compile_expr(&mut self, expr: &Expr, pos: SourcePos) -> LuaResult<()> {
        self.compile_expr_multi(expr, 1, pos)
    }

    /// Компилирует выражение с ожидаемым числом результатов `retc`.
    pub(crate) fn compile_expr_multi(
        &mut self,
        expr: &Expr,
        retc: u16,
        pos: SourcePos,
    ) -> LuaResult<()> {
        match expr {
            Expr::Nil | Expr::Bool(_) | Expr::Int(_) | Expr::Float(_) | Expr::Str(_) => {
                self.compile_literal(expr, pos)
            }
            Expr::Vararg => self.emit_vararg(retc, pos),
            Expr::Var(name) => self.emit_load_var(name, pos),
            Expr::Function(func) => self.compile_func_expr(func, "<anon>", false),
            Expr::Table(fields) => self.compile_table(fields, pos),
            Expr::Unary { op, expr, pos } => self.compile_unary(*op, expr, *pos),
            Expr::Binary {
                op,
                left,
                right,
                pos,
            } => self.compile_binary(*op, left, right, *pos),
            Expr::Index { table, key, pos } => self.compile_index(table, key, *pos),
            Expr::Field { table, name, pos } => self.compile_field(table, name, *pos),
            Expr::Call { callee, args, pos } => self.compile_call(callee, args, retc, *pos),
            Expr::MethodCall {
                object,
                method,
                args,
                pos,
            } => self.compile_method_call(object, method, args, retc, *pos),
        }
    }

    /// Эмитирует загрузку `retc` значений vararg (`...`).
    fn emit_vararg(&mut self, retc: u16, pos: SourcePos) -> LuaResult<()> {
        self.cur_mut()?.emit(OpCode::LoadVararg(retc), pos);
        Ok(())
    }

    /// Компилирует список выражений, выравнивая стек ровно до `expected` значений.
    pub(crate) fn compile_expr_list(
        &mut self,
        values: &[Expr],
        expected: usize,
        pos: SourcePos,
    ) -> LuaResult<()> {
        if values.is_empty() {
            return self.emit_nils(expected, pos);
        }
        let last_idx = values.len() - 1;
        for (i, expr) in values.iter().enumerate() {
            let retc = list_item_retc(i, last_idx, expected, expr)?;
            self.compile_expr_multi(expr, retc, pos)?;
            if i >= expected {
                self.cur_mut()?.emit(OpCode::Pop, pos);
            }
        }
        if values.len() < expected && !is_multi_expr(&values[last_idx]) {
            self.emit_nils(expected - values.len(), pos)?;
        }
        Ok(())
    }

    /// Кладёт на стек `count` значений `nil`.
    fn emit_nils(&mut self, count: usize, pos: SourcePos) -> LuaResult<()> {
        let frame = self.cur_mut()?;
        for _ in 0..count {
            frame.emit(OpCode::LoadNil, pos);
        }
        Ok(())
    }

    /// Компилирует скалярный литерал.
    fn compile_literal(&mut self, expr: &Expr, pos: SourcePos) -> LuaResult<()> {
        let frame = self.cur_mut()?;
        let op = match expr {
            Expr::Nil => OpCode::LoadNil,
            Expr::Bool(true) => OpCode::LoadTrue,
            Expr::Bool(false) => OpCode::LoadFalse,
            Expr::Int(v) => OpCode::LoadConst(frame.add_const(LuaValue::Int(*v))),
            Expr::Float(v) => OpCode::LoadConst(frame.add_const(LuaValue::Float(*v))),
            Expr::Str(s) => OpCode::LoadConst(frame.add_const(LuaValue::Str(s.clone()))),
            _ => return Ok(()),
        };
        frame.emit(op, pos);
        Ok(())
    }

    /// Компилирует унарный оператор.
    fn compile_unary(&mut self, op: UnOp, expr: &Expr, pos: SourcePos) -> LuaResult<()> {
        self.compile_expr(expr, pos)?;
        let code = match op {
            UnOp::Neg => OpCode::Neg,
            UnOp::Not => OpCode::Not,
            UnOp::Len => OpCode::Len,
        };
        self.cur_mut()?.emit(code, pos);
        Ok(())
    }

    /// Компилирует бинарный оператор, выделяя `and`/`or` в короткое замыкание.
    fn compile_binary(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        pos: SourcePos,
    ) -> LuaResult<()> {
        if matches!(op, BinOp::And | BinOp::Or) {
            return self.compile_short_circuit(op, left, right, pos);
        }
        self.compile_expr(left, pos)?;
        self.compile_expr(right, pos)?;
        self.cur_mut()?.emit(map_binop(op), pos);
        Ok(())
    }

    /// Компилирует короткое замыкание `and` и `or` с сохранением исходного значения.
    fn compile_short_circuit(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        pos: SourcePos,
    ) -> LuaResult<()> {
        self.compile_expr(left, pos)?;
        let jump_op = match op {
            BinOp::And => OpCode::JumpIfFalsePeek(0),
            _ => OpCode::JumpIfTruePeek(0),
        };
        let end_jmp = self.cur_mut()?.emit(jump_op, pos);
        self.cur_mut()?.emit(OpCode::Pop, pos);
        self.compile_expr(right, pos)?;
        let end_ip = self.cur()?.current_ip();
        self.cur_mut()?.patch_jump(end_jmp, end_ip);
        Ok(())
    }

    /// Компилирует конструктор таблицы `{ ... }`.
    fn compile_table(&mut self, fields: &[TableField], pos: SourcePos) -> LuaResult<()> {
        self.cur_mut()?.emit(OpCode::NewTable, pos);
        let mut array_idx: u32 = 1;
        for field in fields {
            match field {
                TableField::Array(val) => {
                    self.compile_expr(val, pos)?;
                    self.cur_mut()?.emit(OpCode::SetArrayItem(array_idx), pos);
                    array_idx = array_idx.saturating_add(1);
                }
                TableField::Named { key, value } => {
                    self.compile_table_kv(key, value, pos)?;
                }
                TableField::Keyed { key, value } => {
                    self.cur_mut()?.emit(OpCode::Dup, pos);
                    self.compile_expr(key, pos)?;
                    self.compile_expr(value, pos)?;
                    self.cur_mut()?.emit(OpCode::SetTable, pos);
                }
            }
        }
        Ok(())
    }

    /// Записывает именованное поле таблицы `key = value`, сохраняя таблицу на стеке.
    fn compile_table_kv(&mut self, key: &str, value: &Expr, pos: SourcePos) -> LuaResult<()> {
        let frame = self.cur_mut()?;
        frame.emit(OpCode::Dup, pos);
        let key_idx = frame.add_name_const(key);
        frame.emit(OpCode::LoadConst(key_idx), pos);
        self.compile_expr(value, pos)?;
        self.cur_mut()?.emit(OpCode::SetTable, pos);
        Ok(())
    }

    /// Компилирует индексацию `table[key]`.
    fn compile_index(&mut self, table: &Expr, key: &Expr, pos: SourcePos) -> LuaResult<()> {
        self.compile_expr(table, pos)?;
        self.compile_expr(key, pos)?;
        self.cur_mut()?.emit(OpCode::GetTable, pos);
        Ok(())
    }

    /// Компилирует обращение к полю `table.name`.
    fn compile_field(&mut self, table: &Expr, name: &str, pos: SourcePos) -> LuaResult<()> {
        self.compile_expr(table, pos)?;
        let frame = self.cur_mut()?;
        let key_idx = frame.add_name_const(name);
        frame.emit(OpCode::LoadConst(key_idx), pos);
        frame.emit(OpCode::GetTable, pos);
        Ok(())
    }

    /// Компилирует обычный вызов `callee(args...)`.
    fn compile_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        retc: u16,
        pos: SourcePos,
    ) -> LuaResult<()> {
        let argc = self.check_u16(args.len(), "аргументов вызова", pos)?;
        self.compile_expr(callee, pos)?;
        for arg in args {
            self.compile_expr(arg, pos)?;
        }
        self.cur_mut()?.emit(OpCode::Call { argc, retc }, pos);
        Ok(())
    }

    /// Компилирует вызов метода `object:method(args...)` с однократным вычислением `object`.
    fn compile_method_call(
        &mut self,
        object: &Expr,
        method: &str,
        args: &[Expr],
        retc: u16,
        pos: SourcePos,
    ) -> LuaResult<()> {
        let argc = self.check_u16(args.len() + 1, "аргументов метода", pos)?;
        self.compile_expr(object, pos)?;
        let obj_slot = self.cur_mut()?.declare_local("", pos)?;
        let frame = self.cur_mut()?;
        frame.emit(OpCode::SetLocal(obj_slot), pos);
        frame.emit(OpCode::GetLocal(obj_slot), pos);
        let key_idx = frame.add_name_const(method);
        frame.emit(OpCode::LoadConst(key_idx), pos);
        frame.emit(OpCode::GetTable, pos);
        frame.emit(OpCode::GetLocal(obj_slot), pos);
        frame.release_temp();
        for arg in args {
            self.compile_expr(arg, pos)?;
        }
        self.cur_mut()?.emit(OpCode::Call { argc, retc }, pos);
        Ok(())
    }

    /// Компилирует тело функции в новый прототип и эмитирует `Closure`.
    pub(crate) fn compile_func_expr(
        &mut self,
        func: &FuncExpr,
        name: &str,
        implicit_self: bool,
    ) -> LuaResult<()> {
        let mut child = FuncCompiler::new(name, &self.source);
        child.proto.vararg = func.vararg;
        self.declare_func_params(&mut child, func, implicit_self)?;
        self.frames.push(child);
        self.compile_block(&func.body)?;
        let Some(finished) = self.frames.pop() else {
            return Err(self.error_at(func.pos, "потерян кадр компилируемой функции"));
        };
        let proto = finished.finish(func.pos);
        let parent = self.cur_mut()?;
        let proto_idx = parent.proto.protos.len() as u32;
        parent.proto.protos.push(proto);
        parent.emit(OpCode::Closure(proto_idx), func.pos);
        Ok(())
    }

    /// Регистрирует параметры функции (и неявный `self` для метода) как локалы слота 0..N.
    fn declare_func_params(
        &self,
        child: &mut FuncCompiler,
        func: &FuncExpr,
        implicit_self: bool,
    ) -> LuaResult<()> {
        let total = func.params.len() + usize::from(implicit_self);
        child.proto.params = self.check_u16(total, "параметров функции", func.pos)?;
        if implicit_self {
            child.declare_local("self", func.pos)?;
        }
        for param in &func.params {
            child.declare_local(param, func.pos)?;
        }
        Ok(())
    }
}

/// Определяет, может ли выражение возвращать переменное число значений.
fn is_multi_expr(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { .. } | Expr::MethodCall { .. } | Expr::Vararg
    )
}

/// Вычисляет ожидаемый `retc` для элемента списка RHS-выражений.
fn list_item_retc(idx: usize, last_idx: usize, expected: usize, expr: &Expr) -> LuaResult<u16> {
    if idx == last_idx && idx < expected && is_multi_expr(expr) {
        let want = expected - idx;
        return u16::try_from(want).map_err(|_| {
            crate::error::LuaError::new(
                crate::error::LuaErrorCode::CompileError,
                "слишком много ожидаемых возвращаемых значений",
            )
        });
    }
    Ok(1)
}

/// Преобразует арифметический/строковый/сравнительный `BinOp` в `OpCode`.
const fn map_binop(op: BinOp) -> OpCode {
    match op {
        BinOp::Add => OpCode::Add,
        BinOp::Sub => OpCode::Sub,
        BinOp::Mul => OpCode::Mul,
        BinOp::Div => OpCode::Div,
        BinOp::IDiv => OpCode::IDiv,
        BinOp::Mod => OpCode::Mod,
        BinOp::Pow => OpCode::Pow,
        BinOp::Concat => OpCode::Concat,
        BinOp::Eq => OpCode::Eq,
        BinOp::Ne => OpCode::Ne,
        BinOp::Lt => OpCode::Lt,
        BinOp::Le => OpCode::Le,
        BinOp::Gt => OpCode::Gt,
        BinOp::Ge => OpCode::Ge,
        BinOp::And | BinOp::Or => OpCode::Pop,
    }
}
