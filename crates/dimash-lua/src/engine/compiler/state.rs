//! Внутреннее состояние компилятора байткода и управление областями видимости.
//!
//! Модуль хранит стек [`FuncCompiler`] для вложенных функций, таблицу активных
//! локальных переменных, контексты циклов для патчинга `break` и разрешение
//! многоуровневых upvalue по лексической области видимости.

use std::sync::Arc;

use crate::engine::bytecode::{FunctionProto, OpCode, UpvalueDesc};
use crate::engine::value::LuaValue;
use crate::error::{LuaError, LuaErrorCode, LuaResult, SourcePos};

/// Активная локальная переменная в текущем кадре компиляции.
#[derive(Debug, Clone)]
pub(crate) struct Local {
    /// Имя переменной (`""` для скрытых временных слотов).
    pub(crate) name: String,
    /// Глубина блока, в котором объявлена переменная.
    pub(crate) depth: u32,
    /// Индекс слота во фрейме VM.
    pub(crate) slot: u16,
    /// `true`, если переменная была захвачена вложенным замыканием.
    pub(crate) captured: bool,
}

/// Контекст активного цикла для патчинга `break` и закрытия upvalue.
#[derive(Debug, Clone)]
pub(crate) struct LoopCtx {
    /// Глубина области видимости непосредственно снаружи тела цикла.
    pub(crate) scope_depth: u32,
    /// Индексы инструкций `Jump`, подлежащих патчингу на выход из цикла.
    pub(crate) break_jumps: Vec<u32>,
}

/// Состояние компиляции одной функции или верхнеуровневого чанка.
#[derive(Debug)]
pub(crate) struct FuncCompiler {
    /// Собираемый прототип байткода.
    pub(crate) proto: FunctionProto,
    /// Активные локальные переменные (включая скрытые временные слоты).
    pub(crate) locals: Vec<Local>,
    /// Текущая глубина лексической области видимости.
    pub(crate) scope_depth: u32,
    /// Стек активных циклов.
    pub(crate) loops: Vec<LoopCtx>,
}

impl FuncCompiler {
    /// Создаёт компилятор новой функции с заданным именем и источником.
    pub(crate) fn new(name: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            proto: FunctionProto::new(name, source),
            locals: Vec::new(),
            scope_depth: 0,
            loops: Vec::new(),
        }
    }

    /// Возвращает индекс следующей инструкции байткода.
    pub(crate) fn current_ip(&self) -> u32 {
        self.proto.code.len() as u32
    }

    /// Добавляет инструкцию в текущий прототип и возвращает её `ip`.
    pub(crate) fn emit(&mut self, op: OpCode, pos: SourcePos) -> u32 {
        self.proto.emit(op, pos)
    }

    /// Проставляет целевой `ip` в ранее выпущенном переходе.
    pub(crate) fn patch_jump(&mut self, idx: u32, target: u32) {
        self.proto.patch_jump(idx, target);
    }

    /// Добавляет константу в пул текущей функции.
    pub(crate) fn add_const(&mut self, val: LuaValue) -> u32 {
        self.proto.add_const(val)
    }

    /// Добавляет строковую константу имени и возвращает её индекс.
    pub(crate) fn add_name_const(&mut self, name: &str) -> u32 {
        self.proto.add_const(LuaValue::Str(name.to_owned()))
    }

    /// Проверяет, содержит ли текущая функция захваченные локалы глубже `depth`.
    pub(crate) fn first_captured_above(&self, depth: u32) -> Option<u16> {
        self.locals
            .iter()
            .find(|loc| loc.depth > depth && loc.captured)
            .map(|loc| loc.slot)
    }

    /// Ищет локальную переменную по имени с конца (с учётом затенения).
    pub(crate) fn resolve_local(&self, name: &str) -> Option<u16> {
        if name.is_empty() {
            return None;
        }
        self.locals
            .iter()
            .rev()
            .find(|loc| loc.name == name)
            .map(|loc| loc.slot)
    }

    /// Помечает локальный слот как захваченный замыканием.
    pub(crate) fn mark_captured(&mut self, slot: u16) {
        if let Some(loc) = self.locals.iter_mut().rev().find(|l| l.slot == slot) {
            loc.captured = true;
        }
    }

    /// Добавляет описание upvalue с дедупликацией и проверкой лимита `u16`.
    pub(crate) fn add_upvalue(
        &mut self,
        is_local: bool,
        index: u16,
        pos: SourcePos,
    ) -> LuaResult<u16> {
        let desc = UpvalueDesc::new(is_local, index);
        if let Some(pos_idx) = self.proto.upvalues.iter().position(|u| *u == desc) {
            return Ok(pos_idx as u16);
        }
        let next = self.proto.upvalues.len();
        if next >= u16::MAX as usize {
            return Err(self.error_at(pos, "превышен лимит upvalue (65535)"));
        }
        self.proto.upvalues.push(desc);
        Ok(next as u16)
    }

    /// Открывает новую лексическую область видимости.
    pub(crate) fn begin_scope(&mut self) {
        self.scope_depth += 1;
    }

    /// Закрывает текущую область видимости, закрывая открытые upvalue при необходимости.
    pub(crate) fn end_scope(&mut self, pos: SourcePos) {
        if self.scope_depth == 0 {
            return;
        }
        let closing_depth = self.scope_depth;
        if let Some(min_slot) = self.first_captured_above(closing_depth - 1) {
            self.emit(OpCode::CloseUpvalues(min_slot), pos);
        }
        self.pop_scope_locals(closing_depth);
        self.scope_depth -= 1;
    }

    /// Снимает локалы глубины `closing_depth` без выпуска `CloseUpvalues`.
    pub(crate) fn pop_scope_locals(&mut self, closing_depth: u32) {
        while let Some(last) = self.locals.last() {
            if last.depth < closing_depth {
                break;
            }
            self.locals.pop();
        }
    }

    /// Объявляет локальную переменную и возвращает выделенный слот.
    pub(crate) fn declare_local(&mut self, name: &str, pos: SourcePos) -> LuaResult<u16> {
        let raw_slot = self.locals.len();
        if raw_slot >= u16::MAX as usize {
            return Err(self.error_at(pos, "превышен лимит локальных переменных (65535)"));
        }
        let slot = raw_slot as u16;
        let count = slot + 1;
        if count > self.proto.local_count {
            self.proto.local_count = count;
        }
        self.locals.push(Local {
            name: name.to_owned(),
            depth: self.scope_depth,
            slot,
            captured: false,
        });
        Ok(slot)
    }

    /// Освобождает последний выделенный временный локальный слот.
    pub(crate) fn release_temp(&mut self) {
        if let Some(last) = self.locals.last() {
            if last.name.is_empty() {
                self.locals.pop();
            }
        }
    }

    /// Завершает компиляцию функции, гарантируя завершающий `Return(0)`.
    pub(crate) fn finish(mut self, pos: SourcePos) -> Arc<FunctionProto> {
        self.emit(OpCode::Return(0), pos);
        Arc::new(self.proto)
    }

    /// Формирует ошибку компиляции `E0803` с текущим источником и позицией.
    pub(crate) fn error_at(&self, pos: SourcePos, message: impl Into<String>) -> LuaError {
        LuaError::at(LuaErrorCode::CompileError, &self.proto.source, pos, message)
    }
}

/// Основной компилятор AST в стековый байткод.
#[derive(Debug)]
pub(crate) struct Compiler {
    /// Имя исходного файла или фрагмента.
    pub(crate) source: String,
    /// Стек компилируемых функций (0 — корневой чанк).
    pub(crate) frames: Vec<FuncCompiler>,
}

impl Compiler {
    /// Создаёт компилятор для корневого чанка `<main>`.
    pub(crate) fn new(source: impl Into<String>) -> Self {
        let source = source.into();
        let main = FuncCompiler::new("<main>", &source);
        Self {
            source,
            frames: vec![main],
        }
    }

    /// Возвращает ссылку на текущий активный кадр компилятора.
    pub(crate) fn cur(&self) -> LuaResult<&FuncCompiler> {
        self.frames
            .last()
            .ok_or_else(|| self.error_at(SourcePos::default(), "стек компилятора пуст"))
    }

    /// Возвращает мутабельную ссылку на текущий активный кадр компилятора.
    pub(crate) fn cur_mut(&mut self) -> LuaResult<&mut FuncCompiler> {
        let source = self.source.clone();
        self.frames.last_mut().ok_or_else(|| {
            LuaError::at(
                LuaErrorCode::CompileError,
                &source,
                SourcePos::default(),
                "стек компилятора пуст",
            )
        })
    }

    /// Создаёт ошибку компиляции `E0803`.
    pub(crate) fn error_at(&self, pos: SourcePos, message: impl Into<String>) -> LuaError {
        LuaError::at(LuaErrorCode::CompileError, &self.source, pos, message)
    }

    /// Проверяет, что счётчик помещается в `u16`, иначе возвращает `E0803`.
    pub(crate) fn check_u16(&self, count: usize, what: &str, pos: SourcePos) -> LuaResult<u16> {
        u16::try_from(count).map_err(|_| {
            self.error_at(
                pos,
                format!("превышен лимит {what} (максимум {})", u16::MAX),
            )
        })
    }

    /// Разрешает переменную как upvalue по цепочке родительских функций.
    pub(crate) fn resolve_upvalue(
        &mut self,
        frame_idx: usize,
        name: &str,
        pos: SourcePos,
    ) -> LuaResult<Option<u16>> {
        if frame_idx == 0 {
            return Ok(None);
        }
        let parent_idx = frame_idx - 1;
        if let Some(slot) = self.frames[parent_idx].resolve_local(name) {
            self.frames[parent_idx].mark_captured(slot);
            let idx = self.frames[frame_idx].add_upvalue(true, slot, pos)?;
            return Ok(Some(idx));
        }
        if let Some(parent_uv) = self.resolve_upvalue(parent_idx, name, pos)? {
            let idx = self.frames[frame_idx].add_upvalue(false, parent_uv, pos)?;
            return Ok(Some(idx));
        }
        Ok(None)
    }

    /// Патчит все ожидающие `break` в верхнем цикле на `exit_ip`.
    pub(crate) fn patch_breaks(&mut self, exit_ip: u32) -> LuaResult<()> {
        let frame = self.cur_mut()?;
        let Some(loop_ctx) = frame.loops.pop() else {
            return Ok(());
        };
        for jump_ip in loop_ctx.break_jumps {
            frame.patch_jump(jump_ip, exit_ip);
        }
        Ok(())
    }

    /// Загружает значение переменной на стек (local -> upvalue -> global).
    pub(crate) fn emit_load_var(&mut self, name: &str, pos: SourcePos) -> LuaResult<()> {
        let frame_idx = self.frames.len() - 1;
        if let Some(slot) = self.frames[frame_idx].resolve_local(name) {
            self.frames[frame_idx].emit(OpCode::GetLocal(slot), pos);
            return Ok(());
        }
        if let Some(uv) = self.resolve_upvalue(frame_idx, name, pos)? {
            self.frames[frame_idx].emit(OpCode::GetUpvalue(uv), pos);
            return Ok(());
        }
        let name_idx = self.frames[frame_idx].add_name_const(name);
        self.frames[frame_idx].emit(OpCode::GetGlobal(name_idx), pos);
        Ok(())
    }

    /// Записывает вершину стека в переменную (local -> upvalue -> global).
    pub(crate) fn emit_store_var(&mut self, name: &str, pos: SourcePos) -> LuaResult<()> {
        let frame_idx = self.frames.len() - 1;
        if let Some(slot) = self.frames[frame_idx].resolve_local(name) {
            self.frames[frame_idx].emit(OpCode::SetLocal(slot), pos);
            return Ok(());
        }
        if let Some(uv) = self.resolve_upvalue(frame_idx, name, pos)? {
            self.frames[frame_idx].emit(OpCode::SetUpvalue(uv), pos);
            return Ok(());
        }
        let name_idx = self.frames[frame_idx].add_name_const(name);
        self.frames[frame_idx].emit(OpCode::SetGlobal(name_idx), pos);
        Ok(())
    }

    /// Эмитирует `CloseUpvalues`, если есть захваченные локалы глубже `depth`.
    pub(crate) fn emit_close_above(&mut self, depth: u32, pos: SourcePos) -> LuaResult<()> {
        let frame = self.cur_mut()?;
        if let Some(min_slot) = frame.first_captured_above(depth) {
            frame.emit(OpCode::CloseUpvalues(min_slot), pos);
        }
        Ok(())
    }
}
