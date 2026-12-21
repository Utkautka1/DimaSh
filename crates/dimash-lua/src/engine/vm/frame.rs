//! Представление кадра стека вызовов (`CallFrame`) для байткод-VM.
//!
//! Каждый активный вызов Lua-функции хранит замыкание, счётчик инструкций,
//! базовое смещение локальных слотов на общем стеке VM и буфер vararg-аргументов.

use crate::engine::bytecode::OpCode;
use crate::engine::value::{LuaClosure, LuaValue};
use crate::error::{SourcePos, StackFrame};

/// Активный кадр вызова Lua-функции в `LuaVm`.
#[derive(Debug, Clone)]
pub(crate) struct CallFrame {
    /// Замыкание, чьи инструкции и upvalue выполняются в этом кадре.
    pub(crate) closure: LuaClosure,
    /// Индекс следующей инструкции внутри `closure.proto.code`.
    pub(crate) ip: usize,
    /// Индекс локального слота `0` данного кадра на общем стеке VM.
    pub(crate) base: usize,
    /// Дополнительные аргументы (`...`) сверх именованных параметров.
    pub(crate) varargs: Vec<LuaValue>,
    /// Число возвращаемых значений, ожидаемых вызывающим кадром.
    pub(crate) expected_retc: usize,
    /// `true`, если возврат из этого кадра должен завершить вызов `run_until_depth`.
    pub(crate) is_entry: bool,
}

impl CallFrame {
    /// Создаёт новый кадр вызова с заданной базой стека и режимом возврата.
    pub(crate) fn new(
        closure: LuaClosure,
        base: usize,
        varargs: Vec<LuaValue>,
        expected_retc: usize,
        is_entry: bool,
    ) -> Self {
        Self {
            closure,
            ip: 0,
            base,
            varargs,
            expected_retc,
            is_entry,
        }
    }

    /// Возвращает позицию текущей (последней прочитанной) инструкции для стектрейса.
    pub(crate) fn current_pos(&self) -> SourcePos {
        let idx = self.ip.saturating_sub(1);
        self.closure
            .proto
            .positions
            .get(idx)
            .copied()
            .unwrap_or_default()
    }

    /// Преобразует кадр в `StackFrame` для форматирования диагностики.
    pub(crate) fn to_stack_frame(&self) -> StackFrame {
        StackFrame::new(
            self.closure.proto.source.clone(),
            self.closure.proto.name.clone(),
            self.current_pos(),
        )
    }

    /// Считывает следующую инструкцию и сдвигает `ip`, либо возвращает `None` в конце кода.
    pub(crate) fn fetch_op(&mut self) -> Option<OpCode> {
        let op = self.closure.proto.code.get(self.ip).copied()?;
        self.ip += 1;
        Some(op)
    }
}
