//! Компиляция операторов Lua в стековый байткод.
//!
//! Реализует лексические блоки, множественное присваивание с предварительным
//! вычислением RHS, объявления локальных и глобальных функций (включая методы
//! с неявным `self`), ветвления и все виды циклов с поддержкой `break` и
//! корректного закрытия захваченных upvalue.

use crate::engine::ast::{AssignTarget, Expr, FuncExpr, FuncName, Stmt};
use crate::engine::bytecode::OpCode;
use crate::engine::value::LuaValue;
use crate::error::{LuaResult, SourcePos};

use super::state::{Compiler, LoopCtx};

impl Compiler {
    /// Компилирует последовательность операторов внутри текущей области.
    pub(crate) fn compile_block(&mut self, stmts: &[Stmt]) -> LuaResult<()> {
        for stmt in stmts {
            self.compile_stmt(stmt)?;
        }
        Ok(())
    }

    /// Компилирует один оператор AST.
    fn compile_stmt(&mut self, stmt: &Stmt) -> LuaResult<()> {
        match stmt {
            Stmt::Assign {
                targets,
                values,
                pos,
            } => self.compile_assign(targets, values, *pos),
            Stmt::Local { names, values, pos } => self.compile_local(names, values, *pos),
            Stmt::LocalFunc { name, func, pos } => self.compile_local_func(name, func, *pos),
            Stmt::FuncDecl { name, func, pos } => self.compile_func_decl(name, func, *pos),
            Stmt::ExprCall { expr, pos } => self.compile_expr_call(expr, *pos),
            Stmt::Do { body, pos } => self.compile_do(body, *pos),
            Stmt::If {
                branches,
                else_body,
                pos,
            } => self.compile_if(branches, else_body, *pos),
            Stmt::While { cond, body, pos } => self.compile_while(cond, body, *pos),
            Stmt::Repeat { body, cond, pos } => self.compile_repeat(body, cond, *pos),
            Stmt::NumericFor {
                var,
                start,
                stop,
                step,
                body,
                pos,
            } => self.compile_numeric_for(var, start, stop, step.as_ref(), body, *pos),
            Stmt::GenericFor {
                vars,
                iterators,
                body,
                pos,
            } => self.compile_generic_for(vars, iterators, body, *pos),
            Stmt::Return { values, pos } => self.compile_return(values, *pos),
            Stmt::Break { pos } => self.compile_break(*pos),
            Stmt::Empty => Ok(()),
        }
    }

    /// Компилирует множественное присваивание с предварительным вычислением всех RHS.
    fn compile_assign(
        &mut self,
        targets: &[AssignTarget],
        values: &[Expr],
        pos: SourcePos,
    ) -> LuaResult<()> {
        if targets.len() == 1 {
            return self.compile_single_assign(&targets[0], values, pos);
        }
        self.compile_expr_list(values, targets.len(), pos)?;
        let mut tmps = Vec::with_capacity(targets.len());
        for _ in 0..targets.len() {
            tmps.push(self.cur_mut()?.declare_local("", pos)?);
        }
        for &slot in tmps.iter().rev() {
            self.cur_mut()?.emit(OpCode::SetLocal(slot), pos);
        }
        for (target, &val_slot) in targets.iter().zip(tmps.iter()) {
            self.store_from_slot(target, val_slot, pos)?;
        }
        for _ in tmps {
            self.cur_mut()?.release_temp();
        }
        Ok(())
    }

    /// Быстрый путь одиночного присваивания без временных слотов.
    fn compile_single_assign(
        &mut self,
        target: &AssignTarget,
        values: &[Expr],
        pos: SourcePos,
    ) -> LuaResult<()> {
        match target {
            AssignTarget::Name(name) => {
                self.compile_expr_list(values, 1, pos)?;
                self.emit_store_var(name, pos)
            }
            AssignTarget::Field { table, field } => {
                self.push_table_field_key(table, field, pos)?;
                self.compile_expr_list(values, 1, pos)?;
                self.cur_mut()?.emit(OpCode::SetTable, pos);
                Ok(())
            }
            AssignTarget::Index { table, key } => {
                self.compile_expr(table, pos)?;
                self.compile_expr(key, pos)?;
                self.compile_expr_list(values, 1, pos)?;
                self.cur_mut()?.emit(OpCode::SetTable, pos);
                Ok(())
            }
        }
    }

    /// Записывает значение из временного слота `val_slot` в цель присваивания.
    fn store_from_slot(
        &mut self,
        target: &AssignTarget,
        val_slot: u16,
        pos: SourcePos,
    ) -> LuaResult<()> {
        match target {
            AssignTarget::Name(name) => {
                self.cur_mut()?.emit(OpCode::GetLocal(val_slot), pos);
                self.emit_store_var(name, pos)
            }
            AssignTarget::Field { table, field } => {
                self.push_table_field_key(table, field, pos)?;
                self.emit_set_table_from_slot(val_slot, pos)
            }
            AssignTarget::Index { table, key } => {
                self.compile_expr(table, pos)?;
                self.compile_expr(key, pos)?;
                self.emit_set_table_from_slot(val_slot, pos)
            }
        }
    }

    /// Кладёт на стек таблицу и строковый ключ поля.
    fn push_table_field_key(&mut self, table: &Expr, field: &str, pos: SourcePos) -> LuaResult<()> {
        self.compile_expr(table, pos)?;
        let key_idx = self.cur_mut()?.add_name_const(field);
        self.cur_mut()?.emit(OpCode::LoadConst(key_idx), pos);
        Ok(())
    }

    /// Читает значение из `val_slot` и выполняет `SetTable`.
    fn emit_set_table_from_slot(&mut self, val_slot: u16, pos: SourcePos) -> LuaResult<()> {
        let frame = self.cur_mut()?;
        frame.emit(OpCode::GetLocal(val_slot), pos);
        frame.emit(OpCode::SetTable, pos);
        Ok(())
    }

    /// Компилирует `local a, b = ...`, вычисляя RHS до объявления новых имён.
    fn compile_local(
        &mut self,
        names: &[String],
        values: &[Expr],
        pos: SourcePos,
    ) -> LuaResult<()> {
        self.compile_expr_list(values, names.len(), pos)?;
        let mut slots = Vec::with_capacity(names.len());
        for name in names {
            slots.push(self.cur_mut()?.declare_local(name, pos)?);
        }
        for &slot in slots.iter().rev() {
            self.cur_mut()?.emit(OpCode::SetLocal(slot), pos);
        }
        Ok(())
    }

    /// Компилирует `local function f(...)`, заранее объявляя `f` для рекурсии.
    fn compile_local_func(&mut self, name: &str, func: &FuncExpr, pos: SourcePos) -> LuaResult<()> {
        let slot = self.cur_mut()?.declare_local(name, pos)?;
        self.compile_func_expr(func, name, false)?;
        self.cur_mut()?.emit(OpCode::SetLocal(slot), pos);
        Ok(())
    }

    /// Компилирует `function a.b.c(...)` или метод `function a.b:m(...)`.
    fn compile_func_decl(
        &mut self,
        name: &FuncName,
        func: &FuncExpr,
        pos: SourcePos,
    ) -> LuaResult<()> {
        if name.fields.is_empty() && name.method.is_none() {
            self.compile_func_expr(func, &name.base, false)?;
            return self.emit_store_var(&name.base, pos);
        }
        let is_method = name.method.is_some();
        let (chain, leaf) = split_func_name(name);
        self.emit_load_var(&name.base, pos)?;
        for field in chain {
            let key_idx = self.cur_mut()?.add_name_const(field);
            let frame = self.cur_mut()?;
            frame.emit(OpCode::LoadConst(key_idx), pos);
            frame.emit(OpCode::GetTable, pos);
        }
        let leaf_idx = self.cur_mut()?.add_name_const(leaf);
        self.cur_mut()?.emit(OpCode::LoadConst(leaf_idx), pos);
        self.compile_func_expr(func, leaf, is_method)?;
        self.cur_mut()?.emit(OpCode::SetTable, pos);
        Ok(())
    }

    /// Компилирует вызов функции/метода как оператор (отбрасывая результаты).
    fn compile_expr_call(&mut self, expr: &Expr, pos: SourcePos) -> LuaResult<()> {
        if matches!(expr, Expr::Call { .. } | Expr::MethodCall { .. }) {
            return self.compile_expr_multi(expr, 0, pos);
        }
        self.compile_expr(expr, pos)?;
        self.cur_mut()?.emit(OpCode::Pop, pos);
        Ok(())
    }

    /// Компилирует блок `do ... end`.
    fn compile_do(&mut self, body: &[Stmt], pos: SourcePos) -> LuaResult<()> {
        self.cur_mut()?.begin_scope();
        self.compile_block(body)?;
        self.cur_mut()?.end_scope(pos);
        Ok(())
    }

    /// Компилирует цепочку `if / elseif / else / end`.
    fn compile_if(
        &mut self,
        branches: &[(Expr, Vec<Stmt>)],
        else_body: &Option<Vec<Stmt>>,
        pos: SourcePos,
    ) -> LuaResult<()> {
        let mut end_jumps = Vec::with_capacity(branches.len());
        for (cond, body) in branches {
            self.compile_expr(cond, pos)?;
            let skip_jmp = self.cur_mut()?.emit(OpCode::JumpIfFalse(0), pos);
            self.compile_do(body, pos)?;
            end_jumps.push(self.cur_mut()?.emit(OpCode::Jump(0), pos));
            let next_ip = self.cur()?.current_ip();
            self.cur_mut()?.patch_jump(skip_jmp, next_ip);
        }
        if let Some(else_stmts) = else_body {
            self.compile_do(else_stmts, pos)?;
        }
        let end_ip = self.cur()?.current_ip();
        for jmp in end_jumps {
            self.cur_mut()?.patch_jump(jmp, end_ip);
        }
        Ok(())
    }

    /// Компилирует цикл `while cond do ... end`.
    fn compile_while(&mut self, cond: &Expr, body: &[Stmt], pos: SourcePos) -> LuaResult<()> {
        let outer_depth = self.cur()?.scope_depth;
        let loop_start = self.cur()?.current_ip();
        self.cur_mut()?.loops.push(LoopCtx {
            scope_depth: outer_depth,
            break_jumps: Vec::new(),
        });
        self.compile_expr(cond, pos)?;
        let exit_jmp = self.cur_mut()?.emit(OpCode::JumpIfFalse(0), pos);
        self.compile_do(body, pos)?;
        self.cur_mut()?.emit(OpCode::Jump(loop_start), pos);
        let exit_ip = self.cur()?.current_ip();
        self.cur_mut()?.patch_jump(exit_jmp, exit_ip);
        self.patch_breaks(exit_ip)
    }

    /// Компилирует `repeat ... until cond` с видимостью локалов тела в `cond`.
    fn compile_repeat(&mut self, body: &[Stmt], cond: &Expr, pos: SourcePos) -> LuaResult<()> {
        let outer_depth = self.cur()?.scope_depth;
        let loop_start = self.cur()?.current_ip();
        self.cur_mut()?.begin_scope();
        self.cur_mut()?.loops.push(LoopCtx {
            scope_depth: outer_depth,
            break_jumps: Vec::new(),
        });
        self.compile_block(body)?;
        self.compile_expr(cond, pos)?;
        let cont_jmp = self.cur_mut()?.emit(OpCode::JumpIfFalse(0), pos);
        self.emit_close_above(outer_depth, pos)?;
        let exit_jmp = self.cur_mut()?.emit(OpCode::Jump(0), pos);
        let cont_ip = self.cur()?.current_ip();
        self.cur_mut()?.patch_jump(cont_jmp, cont_ip);
        self.emit_close_above(outer_depth, pos)?;
        self.cur_mut()?.emit(OpCode::Jump(loop_start), pos);
        let exit_ip = self.cur()?.current_ip();
        self.cur_mut()?.patch_jump(exit_jmp, exit_ip);
        self.finalize_repeat_scope(outer_depth, exit_ip)
    }

    /// Завершает область видимости и патчит `break` для `repeat/until`.
    fn finalize_repeat_scope(&mut self, outer_depth: u32, exit_ip: u32) -> LuaResult<()> {
        let frame = self.cur_mut()?;
        frame.pop_scope_locals(outer_depth + 1);
        frame.scope_depth = outer_depth;
        self.patch_breaks(exit_ip)
    }

    /// Компилирует числовой цикл `for var = start, stop [, step] do ... end`.
    fn compile_numeric_for(
        &mut self,
        var: &str,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        body: &[Stmt],
        pos: SourcePos,
    ) -> LuaResult<()> {
        let outer_depth = self.cur()?.scope_depth;
        self.cur_mut()?.begin_scope();
        let (var_slot, limit_slot, step_slot) =
            self.setup_numeric_for_slots(start, stop, step, pos)?;
        let prep_op = OpCode::ForPrep {
            var_slot,
            limit_slot,
            step_slot,
            exit_ip: 0,
        };
        let prep_ip = self.cur_mut()?.emit(prep_op, pos);
        let body_ip = self.cur()?.current_ip();
        self.push_loop(outer_depth + 1)?;
        self.compile_numeric_for_body(var, var_slot, body, pos)?;
        let loop_op = OpCode::ForLoop {
            var_slot,
            limit_slot,
            step_slot,
            body_ip,
        };
        self.cur_mut()?.emit(loop_op, pos);
        self.finish_for_loop(Some(prep_ip), pos)
    }

    /// Регистрирует новый контекст цикла на стеке активных циклов.
    fn push_loop(&mut self, scope_depth: u32) -> LuaResult<()> {
        self.cur_mut()?.loops.push(LoopCtx {
            scope_depth,
            break_jumps: Vec::new(),
        });
        Ok(())
    }

    /// Завершает цикл `for`, патча переход выхода, `break` и закрывая скрытую область.
    fn finish_for_loop(&mut self, exit_jmp: Option<u32>, pos: SourcePos) -> LuaResult<()> {
        let exit_ip = self.cur()?.current_ip();
        if let Some(jmp) = exit_jmp {
            self.cur_mut()?.patch_jump(jmp, exit_ip);
        }
        self.patch_breaks(exit_ip)?;
        self.cur_mut()?.end_scope(pos);
        Ok(())
    }

    /// Вычисляет `start/stop/step` и раскладывает их в скрытые слоты счётчика.
    fn setup_numeric_for_slots(
        &mut self,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        pos: SourcePos,
    ) -> LuaResult<(u16, u16, u16)> {
        self.compile_expr(start, pos)?;
        self.compile_expr(stop, pos)?;
        if let Some(step_expr) = step {
            self.compile_expr(step_expr, pos)?;
        } else {
            let one = self.cur_mut()?.add_const(LuaValue::Int(1));
            self.cur_mut()?.emit(OpCode::LoadConst(one), pos);
        }
        let var_slot = self.cur_mut()?.declare_local("", pos)?;
        let limit_slot = self.cur_mut()?.declare_local("", pos)?;
        let step_slot = self.cur_mut()?.declare_local("", pos)?;
        let frame = self.cur_mut()?;
        frame.emit(OpCode::SetLocal(step_slot), pos);
        frame.emit(OpCode::SetLocal(limit_slot), pos);
        frame.emit(OpCode::SetLocal(var_slot), pos);
        Ok((var_slot, limit_slot, step_slot))
    }

    /// Компилирует тело числового цикла с отдельной локальной копией счётчика `var`.
    fn compile_numeric_for_body(
        &mut self,
        var: &str,
        var_slot: u16,
        body: &[Stmt],
        pos: SourcePos,
    ) -> LuaResult<()> {
        self.cur_mut()?.begin_scope();
        let user_slot = self.cur_mut()?.declare_local(var, pos)?;
        let frame = self.cur_mut()?;
        frame.emit(OpCode::GetLocal(var_slot), pos);
        frame.emit(OpCode::SetLocal(user_slot), pos);
        self.compile_block(body)?;
        self.cur_mut()?.end_scope(pos);
        Ok(())
    }

    /// Компилирует универсальный цикл `for vars in iterators do ... end`.
    fn compile_generic_for(
        &mut self,
        vars: &[String],
        iterators: &[Expr],
        body: &[Stmt],
        pos: SourcePos,
    ) -> LuaResult<()> {
        let outer_depth = self.cur()?.scope_depth;
        self.cur_mut()?.begin_scope();
        let (gen_s, state_s, ctrl_s) = self.setup_generic_for_slots(iterators, pos)?;
        let loop_start = self.cur()?.current_ip();
        self.push_loop(outer_depth + 1)?;
        let retc = self.check_u16(vars.len(), "переменных цикла for", pos)?;
        self.emit_iterator_call(gen_s, state_s, ctrl_s, retc, pos)?;
        let exit_jmp = self.compile_generic_for_body(vars, ctrl_s, body, pos)?;
        self.cur_mut()?.emit(OpCode::Jump(loop_start), pos);
        self.finish_for_loop(exit_jmp, pos)
    }

    /// Эмитирует вызов функции-итератора `gen(state, ctrl)`.
    fn emit_iterator_call(
        &mut self,
        gen_s: u16,
        state_s: u16,
        ctrl_s: u16,
        retc: u16,
        pos: SourcePos,
    ) -> LuaResult<()> {
        let frame = self.cur_mut()?;
        frame.emit(OpCode::GetLocal(gen_s), pos);
        frame.emit(OpCode::GetLocal(state_s), pos);
        frame.emit(OpCode::GetLocal(ctrl_s), pos);
        frame.emit(OpCode::Call { argc: 2, retc }, pos);
        Ok(())
    }

    /// Вычисляет триаду итератора `(fn, state, ctrl)` в скрытые слоты.
    fn setup_generic_for_slots(
        &mut self,
        iterators: &[Expr],
        pos: SourcePos,
    ) -> LuaResult<(u16, u16, u16)> {
        self.compile_expr_list(iterators, 3, pos)?;
        let gen_s = self.cur_mut()?.declare_local("", pos)?;
        let state_s = self.cur_mut()?.declare_local("", pos)?;
        let ctrl_s = self.cur_mut()?.declare_local("", pos)?;
        let frame = self.cur_mut()?;
        frame.emit(OpCode::SetLocal(ctrl_s), pos);
        frame.emit(OpCode::SetLocal(state_s), pos);
        frame.emit(OpCode::SetLocal(gen_s), pos);
        Ok((gen_s, state_s, ctrl_s))
    }

    /// Раскладывает результаты итератора, проверяет выход по `nil` и компилирует тело.
    fn compile_generic_for_body(
        &mut self,
        vars: &[String],
        ctrl_s: u16,
        body: &[Stmt],
        pos: SourcePos,
    ) -> LuaResult<Option<u32>> {
        self.cur_mut()?.begin_scope();
        let mut slots = Vec::with_capacity(vars.len());
        for name in vars {
            slots.push(self.cur_mut()?.declare_local(name, pos)?);
        }
        for &slot in slots.iter().rev() {
            self.cur_mut()?.emit(OpCode::SetLocal(slot), pos);
        }
        let exit_jmp = match slots.first() {
            Some(&first_slot) => Some(self.emit_generic_for_guard(first_slot, ctrl_s, pos)?),
            None => None,
        };
        self.compile_block(body)?;
        self.cur_mut()?.end_scope(pos);
        Ok(exit_jmp)
    }

    /// Проверяет завершение generic-for по `first_var == nil` и обновляет `ctrl`.
    fn emit_generic_for_guard(
        &mut self,
        first_slot: u16,
        ctrl_s: u16,
        pos: SourcePos,
    ) -> LuaResult<u32> {
        let frame = self.cur_mut()?;
        frame.emit(OpCode::GetLocal(first_slot), pos);
        frame.emit(OpCode::LoadNil, pos);
        frame.emit(OpCode::Eq, pos);
        let cont = frame.emit(OpCode::JumpIfFalse(0), pos);
        let jmp = frame.emit(OpCode::Jump(0), pos);
        let cont_ip = frame.current_ip();
        frame.patch_jump(cont, cont_ip);
        frame.emit(OpCode::GetLocal(first_slot), pos);
        frame.emit(OpCode::SetLocal(ctrl_s), pos);
        Ok(jmp)
    }

    /// Компилирует `return [values...]`.
    fn compile_return(&mut self, values: &[Expr], pos: SourcePos) -> LuaResult<()> {
        let count = self.check_u16(values.len(), "возвращаемых значений", pos)?;
        for expr in values {
            self.compile_expr(expr, pos)?;
        }
        self.cur_mut()?.emit(OpCode::Return(count), pos);
        Ok(())
    }

    /// Компилирует `break`, закрывая upvalue вложенных блоков до выхода из цикла.
    fn compile_break(&mut self, pos: SourcePos) -> LuaResult<()> {
        let Some(target_depth) = self.cur()?.loops.last().map(|l| l.scope_depth) else {
            return Err(self.error_at(pos, "оператор 'break' вне цикла"));
        };
        self.emit_close_above(target_depth, pos)?;
        let frame = self.cur_mut()?;
        let jmp = frame.emit(OpCode::Jump(0), pos);
        if let Some(loop_ctx) = frame.loops.last_mut() {
            loop_ctx.break_jumps.push(jmp);
        }
        Ok(())
    }
}

/// Разбивает квалифицированное имя функции на промежуточные поля и конечный ключ.
fn split_func_name(name: &FuncName) -> (&[String], &str) {
    if let Some(method) = &name.method {
        return (&name.fields, method.as_str());
    }
    let last = name.fields.len().saturating_sub(1);
    let leaf = name.fields.get(last).map(String::as_str).unwrap_or("");
    (&name.fields[..last], leaf)
}
