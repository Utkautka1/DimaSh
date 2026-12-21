//! Цикл диспетчеризации инструкций, управление кадрами, upvalue и `pcall`/`xpcall`.
//!
//! Открытые upvalue хранятся в отсортированном по слоту стека списке и
//! синхронизируются при чтении/записи локальных переменных, чтобы замыкания
//! и внешняя функция всегда наблюдали одно и то же мутабельное значение.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::engine::bytecode::{FunctionProto, OpCode};
use crate::engine::value::{LuaClosure, LuaValue, lock_table};
use crate::error::{LuaError, LuaErrorCode, LuaResult};
use dimash_context::trust::{TrustDecision, sha256_hex};

use super::frame::CallFrame;
use super::ops::{
    coerce_for_num, eval_binary_op, eval_unary_op, for_should_enter, for_step_next, table_get,
    table_set,
};
use super::{LuaVm, MAX_CALL_DEPTH};

impl LuaVm {
    /// Помещает новый кадр Lua-функции на стек вызовов с проверкой глубины.
    pub(crate) fn push_frame(
        &mut self,
        closure: LuaClosure,
        args: &[LuaValue],
        expected_retc: usize,
        is_entry: bool,
    ) -> LuaResult<()> {
        if self.frames.len() >= MAX_CALL_DEPTH {
            return Err(self.error_with_trace(
                LuaErrorCode::StackOverflow,
                format!("stack overflow (call depth exceeded {MAX_CALL_DEPTH})"),
            ));
        }
        let base = self.stack.len();
        let params = closure.proto.params as usize;
        let locals = (closure.proto.local_count as usize).max(params);
        self.stack.resize(base + locals, LuaValue::Nil);
        let varargs = self.fill_frame_args(base, params, args);
        self.frames.push(CallFrame::new(
            closure,
            base,
            varargs,
            expected_retc,
            is_entry,
        ));
        Ok(())
    }

    /// Заполняет слоты именованных параметров и возвращает лишние аргументы как vararg.
    fn fill_frame_args(&mut self, base: usize, params: usize, args: &[LuaValue]) -> Vec<LuaValue> {
        for (i, arg) in args.iter().take(params).enumerate() {
            self.stack[base + i] = arg.clone();
        }
        if args.len() > params {
            args[params..].to_vec()
        } else {
            Vec::new()
        }
    }

    /// Выполняет байткод до возврата из кадра на глубине `target_depth`.
    pub(crate) fn run_until_depth(&mut self, target_depth: usize) -> LuaResult<Vec<LuaValue>> {
        while self.frames.len() > target_depth {
            self.watchdog.tick().map_err(|e| self.attach_trace(e))?;
            let Some(op) = self.fetch_current_op() else {
                if let Some(res) = self.handle_return(0)? {
                    return Ok(res);
                }
                continue;
            };
            if let Some(res) = self
                .exec_instruction(op)
                .map_err(|e| self.attach_trace(e))?
            {
                return Ok(res);
            }
        }
        Ok(Vec::new())
    }

    /// Считывает очередную инструкцию активного кадра.
    fn fetch_current_op(&mut self) -> Option<OpCode> {
        self.frames.last_mut()?.fetch_op()
    }

    /// Диспетчеризирует одну инструкцию байткода.
    fn exec_instruction(&mut self, op: OpCode) -> LuaResult<Option<Vec<LuaValue>>> {
        match op {
            OpCode::LoadConst(idx) => self.op_load_const(idx),
            OpCode::LoadNil => self.stack.push(LuaValue::Nil),
            OpCode::LoadTrue => self.stack.push(LuaValue::Bool(true)),
            OpCode::LoadFalse => self.stack.push(LuaValue::Bool(false)),
            OpCode::Pop => drop(self.stack.pop()),
            OpCode::Dup => self.op_dup(),
            OpCode::GetLocal(slot) => self.op_get_local(slot),
            OpCode::SetLocal(slot) => self.op_set_local(slot),
            OpCode::GetUpvalue(idx) => self.op_get_upvalue(idx)?,
            OpCode::SetUpvalue(idx) => self.op_set_upvalue(idx)?,
            OpCode::GetGlobal(idx) => self.op_get_global(idx)?,
            OpCode::SetGlobal(idx) => self.op_set_global(idx)?,
            OpCode::NewTable => self.stack.push(LuaValue::table_new()),
            OpCode::GetTable => self.op_get_table()?,
            OpCode::SetTable => self.op_set_table()?,
            OpCode::SetArrayItem(idx) => self.op_set_array_item(idx)?,
            other => return self.exec_ext_instruction(other),
        }
        Ok(None)
    }

    /// Диспетчеризирует операции над значениями, переходы, вызовы и циклы.
    fn exec_ext_instruction(&mut self, op: OpCode) -> LuaResult<Option<Vec<LuaValue>>> {
        match op {
            OpCode::Neg | OpCode::Not | OpCode::Len => self.op_unary(op)?,
            OpCode::Jump(ip) => self.set_ip(ip),
            OpCode::JumpIfFalse(ip) => self.op_jump_if_false(ip),
            OpCode::JumpIfFalsePeek(ip) => self.op_jump_if_false_peek(ip),
            OpCode::JumpIfTruePeek(ip) => self.op_jump_if_true_peek(ip),
            OpCode::Closure(idx) => self.op_closure(idx)?,
            OpCode::Call { argc, retc } => self.op_call(argc, retc)?,
            OpCode::LoadVararg(count) => self.op_load_vararg(count),
            OpCode::ForPrep {
                var_slot,
                limit_slot,
                step_slot,
                exit_ip,
            } => {
                self.op_for_prep(var_slot, limit_slot, step_slot, exit_ip)?;
            }
            OpCode::ForLoop {
                var_slot,
                limit_slot,
                step_slot,
                body_ip,
            } => {
                self.op_for_loop(var_slot, limit_slot, step_slot, body_ip);
            }
            OpCode::Return(count) => return self.handle_return(count),
            OpCode::CloseUpvalues(slot) => self.op_close_upvalues(slot),
            bin => self.op_binary(bin)?,
        }
        Ok(None)
    }

    /// Возвращает базовое смещение локалов текущего кадра.
    fn current_base(&self) -> usize {
        self.frames.last().map(|f| f.base).unwrap_or(0)
    }

    /// Возвращает прототип активного кадра.
    fn current_proto(&self) -> LuaResult<Arc<FunctionProto>> {
        self.frames
            .last()
            .map(|f| Arc::clone(&f.closure.proto))
            .ok_or_else(|| LuaError::new(LuaErrorCode::RuntimeError, "no active call frame"))
    }

    /// Помещает константу текущего прототипа на стек.
    fn op_load_const(&mut self, idx: u32) {
        let val = self
            .frames
            .last()
            .and_then(|f| f.closure.proto.constants.get(idx as usize))
            .cloned()
            .unwrap_or(LuaValue::Nil);
        self.stack.push(val);
    }

    /// Дублирует вершину стека (`nil`, если стек пуст).
    fn op_dup(&mut self) {
        let top = self.stack.last().cloned().unwrap_or(LuaValue::Nil);
        self.stack.push(top);
    }

    /// Читает локальную переменную (из открытой upvalue-ячейки, если она захвачена).
    pub(crate) fn read_local(&self, abs_slot: usize) -> LuaValue {
        if let Some(cell) = self.find_open_upvalue(abs_slot) {
            return cell.lock().unwrap_or_else(|p| p.into_inner()).clone();
        }
        self.stack.get(abs_slot).cloned().unwrap_or(LuaValue::Nil)
    }

    /// Записывает локальную переменную (синхронно с открытой upvalue-ячейкой).
    pub(crate) fn write_local(&mut self, abs_slot: usize, val: LuaValue) {
        if let Some(cell) = self.find_open_upvalue(abs_slot) {
            *cell.lock().unwrap_or_else(|p| p.into_inner()) = val.clone();
        }
        if let Some(slot) = self.stack.get_mut(abs_slot) {
            *slot = val;
        }
    }

    /// Копирует значение локального слота на стек.
    fn op_get_local(&mut self, slot: u16) {
        let abs = self.current_base() + slot as usize;
        let val = self.read_local(abs);
        self.stack.push(val);
    }

    /// Снимает значение со стека и записывает в локальный слот.
    fn op_set_local(&mut self, slot: u16) {
        let abs = self.current_base() + slot as usize;
        let val = self.stack.pop().unwrap_or(LuaValue::Nil);
        self.write_local(abs, val);
    }

    /// Читает значение захваченной переменной из текущего замыкания.
    fn op_get_upvalue(&mut self, idx: u16) -> LuaResult<()> {
        let cell = self.current_upvalue(idx)?;
        let val = cell.lock().unwrap_or_else(|p| p.into_inner()).clone();
        self.stack.push(val);
        Ok(())
    }

    /// Записывает значение со стека в захваченную переменную текущего замыкания.
    fn op_set_upvalue(&mut self, idx: u16) -> LuaResult<()> {
        let cell = self.current_upvalue(idx)?;
        let val = self.stack.pop().unwrap_or(LuaValue::Nil);
        *cell.lock().unwrap_or_else(|p| p.into_inner()) = val;
        Ok(())
    }

    /// Возвращает ячейку upvalue активного замыкания.
    fn current_upvalue(&self, idx: u16) -> LuaResult<Arc<Mutex<LuaValue>>> {
        self.frames
            .last()
            .and_then(|f| f.closure.upvalues.get(idx as usize))
            .cloned()
            .ok_or_else(|| LuaError::new(LuaErrorCode::RuntimeError, "invalid upvalue index"))
    }

    /// Извлекает имя глобальной переменной из пула строковых констант.
    fn global_name(&self, idx: u32) -> LuaResult<String> {
        let proto = self.current_proto()?;
        proto
            .constants
            .get(idx as usize)
            .and_then(LuaValue::as_str)
            .map(ToOwned::to_owned)
            .ok_or_else(|| {
                LuaError::new(LuaErrorCode::RuntimeError, "invalid global name constant")
            })
    }

    /// Читает глобальную переменную и помещает её на стек.
    fn op_get_global(&mut self, idx: u32) -> LuaResult<()> {
        let name = self.global_name(idx)?;
        let val = lock_table(&self.globals).get_str(&name);
        self.stack.push(val);
        Ok(())
    }

    /// Снимает значение со стека и записывает в таблицу глобалов.
    fn op_set_global(&mut self, idx: u32) -> LuaResult<()> {
        let name = self.global_name(idx)?;
        let val = self.stack.pop().unwrap_or(LuaValue::Nil);
        lock_table(&self.globals).set_str(name, val);
        Ok(())
    }

    /// Индексация таблицы: снимает `key`, `table` и кладёт `table[key]`.
    fn op_get_table(&mut self) -> LuaResult<()> {
        let key = self.stack.pop().unwrap_or(LuaValue::Nil);
        let tbl = self.stack.pop().unwrap_or(LuaValue::Nil);
        self.stack.push(table_get(&tbl, &key)?);
        Ok(())
    }

    /// Присваивание в таблицу: снимает `val`, `key`, `table`.
    fn op_set_table(&mut self) -> LuaResult<()> {
        let val = self.stack.pop().unwrap_or(LuaValue::Nil);
        let key = self.stack.pop().unwrap_or(LuaValue::Nil);
        let tbl = self.stack.pop().unwrap_or(LuaValue::Nil);
        table_set(&tbl, key, val)
    }

    /// Запись элемента массива `table[idx] = val` без снятия `table`.
    fn op_set_array_item(&mut self, idx: u32) -> LuaResult<()> {
        let val = self.stack.pop().unwrap_or(LuaValue::Nil);
        let tbl = self.stack.last().cloned().unwrap_or(LuaValue::Nil);
        table_set(&tbl, LuaValue::Int(idx as i64), val)
    }

    /// Выполняет бинарную операцию над двумя верхними значениями стека.
    fn op_binary(&mut self, op: OpCode) -> LuaResult<()> {
        let rhs = self.stack.pop().unwrap_or(LuaValue::Nil);
        let lhs = self.stack.pop().unwrap_or(LuaValue::Nil);
        self.stack.push(eval_binary_op(op, &lhs, &rhs)?);
        Ok(())
    }

    /// Выполняет унарную операцию над вершиной стека.
    fn op_unary(&mut self, op: OpCode) -> LuaResult<()> {
        let val = self.stack.pop().unwrap_or(LuaValue::Nil);
        self.stack.push(eval_unary_op(op, &val)?);
        Ok(())
    }

    /// Переставляет `ip` активного кадра.
    fn set_ip(&mut self, ip: u32) {
        if let Some(frame) = self.frames.last_mut() {
            frame.ip = ip as usize;
        }
    }

    /// Снимает условие и переходит на `ip`, если оно ложно.
    fn op_jump_if_false(&mut self, ip: u32) {
        let cond = self.stack.pop().unwrap_or(LuaValue::Nil);
        if !cond.is_truthy() {
            self.set_ip(ip);
        }
    }

    /// Переходит на `ip`, если вершина стека ложна (без снятия, для `and`).
    fn op_jump_if_false_peek(&mut self, ip: u32) {
        let cond = self.stack.last().unwrap_or(&LuaValue::Nil);
        if !cond.is_truthy() {
            self.set_ip(ip);
        }
    }

    /// Переходит на `ip`, если вершина стека истинна (без снятия, для `or`).
    fn op_jump_if_true_peek(&mut self, ip: u32) {
        let cond = self.stack.last().unwrap_or(&LuaValue::Nil);
        if cond.is_truthy() {
            self.set_ip(ip);
        }
    }

    /// Создаёт замыкание из вложенного прототипа с разделяемыми upvalue.
    fn op_closure(&mut self, idx: u32) -> LuaResult<()> {
        let parent_proto = self.current_proto()?;
        let child = parent_proto
            .protos
            .get(idx as usize)
            .cloned()
            .ok_or_else(|| LuaError::new(LuaErrorCode::RuntimeError, "invalid proto index"))?;
        let base = self.current_base();
        let mut upvalues = Vec::with_capacity(child.upvalues.len());
        for desc in &child.upvalues {
            let cell = if desc.is_local {
                self.capture_upvalue(base + desc.index as usize)
            } else {
                self.current_upvalue(desc.index)?
            };
            upvalues.push(cell);
        }
        self.stack
            .push(LuaValue::Function(LuaClosure::new(child, upvalues)));
        Ok(())
    }

    /// Ищет открытый upvalue для абсолютного слота стека.
    fn find_open_upvalue(&self, abs_slot: usize) -> Option<&Arc<Mutex<LuaValue>>> {
        let pos = self
            .open_upvalues
            .binary_search_by_key(&abs_slot, |(slot, _)| *slot)
            .ok()?;
        Some(&self.open_upvalues[pos].1)
    }

    /// Возвращает существующий или создаёт новый открытый upvalue для слота стека.
    fn capture_upvalue(&mut self, abs_slot: usize) -> Arc<Mutex<LuaValue>> {
        match self
            .open_upvalues
            .binary_search_by_key(&abs_slot, |(slot, _)| *slot)
        {
            Ok(pos) => Arc::clone(&self.open_upvalues[pos].1),
            Err(pos) => {
                let init = self.stack.get(abs_slot).cloned().unwrap_or(LuaValue::Nil);
                let cell = Arc::new(Mutex::new(init));
                self.open_upvalues
                    .insert(pos, (abs_slot, Arc::clone(&cell)));
                cell
            }
        }
    }

    /// Закрывает открытые upvalue на слотах `>= from_slot`.
    pub(crate) fn close_upvalues(&mut self, from_slot: usize) {
        while let Some((slot, _)) = self.open_upvalues.last() {
            if *slot < from_slot {
                break;
            }
            if let Some((s, cell)) = self.open_upvalues.pop() {
                if let Some(val) = self.stack.get(s) {
                    *cell.lock().unwrap_or_else(|p| p.into_inner()) = val.clone();
                }
            }
        }
    }

    /// Обрабатывает инструкцию `CloseUpvalues(slot)` относительно текущего кадра.
    fn op_close_upvalues(&mut self, slot: u16) {
        let abs = self.current_base() + slot as usize;
        self.close_upvalues(abs);
    }

    /// Кладёт `count` значений vararg (`...`) текущего кадра на стек.
    fn op_load_vararg(&mut self, count: u16) {
        let args = self
            .frames
            .last()
            .map(|f| f.varargs.clone())
            .unwrap_or_default();
        for idx in 0..count as usize {
            self.stack
                .push(args.get(idx).cloned().unwrap_or(LuaValue::Nil));
        }
    }

    /// Инициализирует числовой цикл `for` и прыгает на `exit_ip`, если диапазон пуст.
    fn op_for_prep(
        &mut self,
        var_slot: u16,
        limit_slot: u16,
        step_slot: u16,
        exit_ip: u32,
    ) -> LuaResult<()> {
        let base = self.current_base();
        let var = coerce_for_num(&self.read_local(base + var_slot as usize), "initial value")?;
        let limit = coerce_for_num(&self.read_local(base + limit_slot as usize), "limit")?;
        let step = coerce_for_num(&self.read_local(base + step_slot as usize), "step")?;
        self.write_local(base + var_slot as usize, var.clone());
        self.write_local(base + limit_slot as usize, limit.clone());
        self.write_local(base + step_slot as usize, step.clone());
        if !for_should_enter(&var, &limit, &step)? {
            self.set_ip(exit_ip);
        }
        Ok(())
    }

    /// Выполняет шаг числового цикла `for` и при продолжении переходит на `body_ip`.
    fn op_for_loop(&mut self, var_slot: u16, limit_slot: u16, step_slot: u16, body_ip: u32) {
        let base = self.current_base();
        let var = self.read_local(base + var_slot as usize);
        let limit = self.read_local(base + limit_slot as usize);
        let step = self.read_local(base + step_slot as usize);
        if let Some(next) = for_step_next(&var, &limit, &step) {
            self.write_local(base + var_slot as usize, next);
            self.set_ip(body_ip);
        }
    }

    /// Снимает `argc` аргументов и вызываемое значение, выполняя вызов функции.
    fn op_call(&mut self, argc: u16, retc: u16) -> LuaResult<()> {
        let args = self.pop_values(argc as usize);
        let callee = self.stack.pop().unwrap_or(LuaValue::Nil);
        match callee {
            LuaValue::Function(closure) => {
                self.push_frame(closure, &args, retc as usize, false)?;
            }
            LuaValue::NativeFn(nf) => {
                let results = self.invoke_native(&nf, &args)?;
                self.push_exact_results(results, retc as usize);
            }
            other => {
                return Err(LuaError::new(
                    LuaErrorCode::RuntimeError,
                    format!("attempt to call a {} value", other.type_name()),
                ));
            }
        }
        Ok(())
    }

    /// Вызывает нативную функцию с перехватом специальных маркеров `pcall`/`xpcall`.
    pub(crate) fn invoke_native(
        &mut self,
        nf: &crate::engine::value::NativeFunc,
        args: &[LuaValue],
    ) -> LuaResult<Vec<LuaValue>> {
        if Arc::ptr_eq(&nf.func, &self.pcall_marker) {
            return self.exec_pcall(args);
        }
        if Arc::ptr_eq(&nf.func, &self.xpcall_marker) {
            return self.exec_xpcall(args);
        }
        if Arc::ptr_eq(&nf.func, &self.require_marker) {
            return self.require_module(args);
        }
        if Arc::ptr_eq(&nf.func, &self.collect_marker) {
            return Ok(vec![LuaValue::Int(self.collect_cycles() as i64)]);
        }
        nf.call(args)
    }

    /// Загружает и кэширует модуль рядом с пользовательским конфигом.
    fn require_module(&mut self, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
        let Some(LuaValue::Str(name)) = args.first() else {
            return Err(LuaError::new(
                LuaErrorCode::RuntimeError,
                "require expects module name",
            ));
        };
        let cache_key = self.require_cache_key(name);
        if let Some(value) = self.module_cache.get(&cache_key) {
            return Ok(vec![value.clone()]);
        }
        let value = self.load_module(name)?;
        self.module_cache.insert(cache_key, value.clone());
        Ok(vec![value])
    }

    /// Разделяет кеш модулей по каталогу, исключая переиспользование чужого root.
    fn require_cache_key(&self, name: &str) -> String {
        let root = self
            .require_root
            .as_ref()
            .map_or_else(String::new, |path| path.display().to_string());
        format!("{root}::{name}")
    }

    /// Проверяет проектный модуль по TrustStore и хэшу прочитанных байтов.
    fn verify_required_module(&self, path: &std::path::Path, bytes: &[u8]) -> LuaResult<()> {
        let Some(trust) = &self.require_trust else {
            return Ok(());
        };
        let decision = trust
            .check(path)
            .map_err(|error| LuaError::new(LuaErrorCode::TrustError, error.to_string()))?;
        let TrustDecision::Trusted { sha256, .. } = decision else {
            return Err(LuaError::new(
                LuaErrorCode::TrustError,
                "required project module is not trusted",
            ));
        };
        if sha256_hex(bytes) != sha256 {
            return Err(LuaError::new(
                LuaErrorCode::TrustError,
                "required module hash changed while loading",
            ));
        };
        Ok(())
    }

    /// Читает, компилирует и исполняет один модуль внутри текущего watchdog.
    fn load_module(&mut self, name: &str) -> LuaResult<LuaValue> {
        let root = self.require_root.as_ref().ok_or_else(|| {
            LuaError::new(LuaErrorCode::RuntimeError, "require path is not configured")
        })?;
        let path = module_path(root, name)?;
        let bytes = std::fs::read(&path)
            .map_err(|error| LuaError::new(LuaErrorCode::RuntimeError, error.to_string()))?;
        self.verify_required_module(&path, &bytes)?;
        let source = String::from_utf8(bytes)
            .map_err(|error| LuaError::new(LuaErrorCode::RuntimeError, error.to_string()))?;
        let proto = self.compile_source(&path.display().to_string(), &source)?;
        let values =
            self.call_value_inner(&LuaValue::Function(LuaClosure::new(proto, Vec::new())), &[])?;
        Ok(values.into_iter().next().unwrap_or(LuaValue::Bool(true)))
    }

    /// Выполняет защищённый вызов `pcall(f, ...)`, пропуская `Timeout` наружу.
    fn exec_pcall(&mut self, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
        let Some(target) = args.first() else {
            return Err(LuaError::new(
                LuaErrorCode::RuntimeError,
                "bad argument #1 to 'pcall' (value expected)",
            ));
        };
        let rest = &args[1..];
        match self.call_protected(target, rest) {
            Ok(vals) => {
                let mut out = Vec::with_capacity(vals.len() + 1);
                out.push(LuaValue::Bool(true));
                out.extend(vals);
                Ok(out)
            }
            Err(err) if err.code == LuaErrorCode::Timeout => Err(err),
            Err(err) => Ok(vec![LuaValue::Bool(false), LuaValue::Str(err.message)]),
        }
    }

    /// Выполняет `xpcall(f, handler, ...)`, пропуская `Timeout` наружу.
    fn exec_xpcall(&mut self, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
        let Some(target) = args.first() else {
            return Err(LuaError::new(
                LuaErrorCode::RuntimeError,
                "bad argument #1 to 'xpcall' (value expected)",
            ));
        };
        let Some(handler) = args.get(1) else {
            return Err(LuaError::new(
                LuaErrorCode::RuntimeError,
                "bad argument #2 to 'xpcall' (function expected)",
            ));
        };
        let rest = if args.len() > 2 { &args[2..] } else { &[] };
        match self.call_protected(target, rest) {
            Ok(vals) => {
                let mut out = Vec::with_capacity(vals.len() + 1);
                out.push(LuaValue::Bool(true));
                out.extend(vals);
                Ok(out)
            }
            Err(err) if err.code == LuaErrorCode::Timeout => Err(err),
            Err(err) => self.handle_xpcall_error(handler, err),
        }
    }

    /// Вызывает обработчик ошибки `xpcall` и возвращает `(false, msg)`.
    fn handle_xpcall_error(
        &mut self,
        handler: &LuaValue,
        err: LuaError,
    ) -> LuaResult<Vec<LuaValue>> {
        let msg = LuaValue::Str(err.message);
        match self.call_protected(handler, &[msg]) {
            Ok(vals) => {
                let out = vals.into_iter().next().unwrap_or(LuaValue::Nil);
                Ok(vec![LuaValue::Bool(false), out])
            }
            Err(herr) if herr.code == LuaErrorCode::Timeout => Err(herr),
            Err(_) => Ok(vec![
                LuaValue::Bool(false),
                LuaValue::Str("error in error handling".to_string()),
            ]),
        }
    }

    /// Вызывает значение с откатом стека и кадров при ошибке.
    fn call_protected(&mut self, callee: &LuaValue, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
        let saved_frames = self.frames.len();
        let saved_stack = self.stack.len();
        let result = self.call_value_inner(callee, args);
        if result.is_err() {
            self.unwind_to(saved_frames, saved_stack);
        }
        result
    }

    /// Откатывает кадры вызовов и закрывает upvalue после перехваченной ошибки.
    pub(crate) fn unwind_to(&mut self, frame_depth: usize, stack_len: usize) {
        self.frames.truncate(frame_depth);
        self.close_upvalues(stack_len);
        self.stack.truncate(stack_len);
    }

    /// Обрабатывает возврат из текущего кадра, закрывая его открытые upvalue.
    fn handle_return(&mut self, count: u16) -> LuaResult<Option<Vec<LuaValue>>> {
        let results = self.pop_values(count as usize);
        let Some(frame) = self.frames.pop() else {
            return Ok(Some(results));
        };
        self.close_upvalues(frame.base);
        self.stack.truncate(frame.base);
        if frame.is_entry {
            return Ok(Some(results));
        }
        self.push_exact_results(results, frame.expected_retc);
        Ok(None)
    }

    /// Снимает `count` значений со стека с сохранением порядка от дна к вершине.
    fn pop_values(&mut self, count: usize) -> Vec<LuaValue> {
        let split = self.stack.len().saturating_sub(count);
        self.stack.split_off(split)
    }

    /// Кладёт ровно `expected` значений на стек (дополняя `nil` или обрезая).
    fn push_exact_results(&mut self, results: Vec<LuaValue>, expected: usize) {
        for idx in 0..expected {
            self.stack
                .push(results.get(idx).cloned().unwrap_or(LuaValue::Nil));
        }
    }
}

/// Resolves dotted module names beneath the configured module root.
fn module_path(root: &std::path::Path, name: &str) -> LuaResult<PathBuf> {
    let relative = format!("{}.lua", name.replace('.', "/"));
    let base = root
        .canonicalize()
        .map_err(|error| LuaError::new(LuaErrorCode::RuntimeError, error.to_string()))?;
    let path = base
        .join(relative)
        .canonicalize()
        .map_err(|error| LuaError::new(LuaErrorCode::RuntimeError, error.to_string()))?;
    if !path.starts_with(&base) {
        return Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            "module path escapes require root",
        ));
    }
    Ok(path)
}
