//! Представление стекового байткода и прототипов функций Lua.
//!
//! Компактный набор инструкций упрощает компилятор и позволяет детерминированно
//! исполнять скрипты в watchdog-VM с точной позицией `line:col` для каждой
//! инструкции (`positions` параллелен `code`).

use std::sync::Arc;

use crate::engine::value::LuaValue;
use crate::error::SourcePos;

/// Описание захваченной переменной (upvalue) для инструкции `Closure`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpvalueDesc {
    /// `true`, если переменная захватывается из локального слота родителя.
    pub is_local: bool,
    /// Индекс локального слота или upvalue в родительской функции.
    pub index: u16,
}

impl UpvalueDesc {
    /// Создаёт описание upvalue.
    pub const fn new(is_local: bool, index: u16) -> Self {
        Self { is_local, index }
    }
}

/// Инструкция стековой байткод-VM `dimash-lua`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpCode {
    /// Помещает константу из таблицы `constants[idx]` на стек.
    LoadConst(u32),
    /// Помещает `nil` на стек.
    LoadNil,
    /// Помещает `true` на стек.
    LoadTrue,
    /// Помещает `false` на стек.
    LoadFalse,
    /// Снимает верхнее значение со стека.
    Pop,
    /// Дублирует верхнее значение на стеке.
    Dup,
    /// Копирует значение локального слота на стек.
    GetLocal(u16),
    /// Записывает верхнее значение стека в локальный слот (со снятием).
    SetLocal(u16),
    /// Копирует значение upvalue-ячейки на стек.
    GetUpvalue(u16),
    /// Записывает верхнее значение стека в upvalue-ячейку (со снятием).
    SetUpvalue(u16),
    /// Читает глобальную переменную по индексу строковой константы.
    GetGlobal(u32),
    /// Записывает глобальную переменную по индексу строковой константы.
    SetGlobal(u32),
    /// Создаёт пустую таблицу на вершине стека.
    NewTable,
    /// Снимает `key`, `table` и кладёт `table[key]`.
    GetTable,
    /// Снимает `val`, `key`, `table` и выполняет `table[key] = val`.
    SetTable,
    /// Снимает `val`, читает `table` под ним и записывает `table[idx] = val`.
    SetArrayItem(u32),
    /// Сложение (`+`).
    Add,
    /// Вычитание (`-`).
    Sub,
    /// Умножение (`*`).
    Mul,
    /// Вещественное деление (`/`).
    Div,
    /// Целочисленное деление (`//`).
    IDiv,
    /// Остаток от деления (`%`).
    Mod,
    /// Возведение в степень (`^`).
    Pow,
    /// Конкатенация (`..`).
    Concat,
    /// Унарный минус (`-`).
    Neg,
    /// Логическое отрицание (`not`).
    Not,
    /// Длина (`#`).
    Len,
    /// Сравнение `==`.
    Eq,
    /// Сравнение `~=`.
    Ne,
    /// Сравнение `<`.
    Lt,
    /// Сравнение `<=`.
    Le,
    /// Сравнение `>`.
    Gt,
    /// Сравнение `>=`.
    Ge,
    /// Безусловный переход на абсолютный индекс инструкции.
    Jump(u32),
    /// Снимает условие и переходит на `ip`, если оно ложно.
    JumpIfFalse(u32),
    /// Смотрит на условие без снятия и переходит на `ip`, если ложно (для `and`).
    JumpIfFalsePeek(u32),
    /// Смотрит на условие без снятия и переходит на `ip`, если истинно (для `or`).
    JumpIfTruePeek(u32),
    /// Создаёт замыкание из `protos[idx]`.
    Closure(u32),
    /// Вызывает функцию с `argc` аргументами и оставляет `retc` результатов.
    Call {
        /// Число переданных аргументов.
        argc: u16,
        /// Ожидаемое число возвращаемых значений на стеке.
        retc: u16,
    },
    /// Кладёт `count` значений vararg (`...`) на стек.
    LoadVararg(u16),
    /// Подготавливает числовой цикл `for` и при пустом диапазоне прыгает на `exit_ip`.
    ForPrep {
        /// Слот переменной цикла.
        var_slot: u16,
        /// Слот верхней границы.
        limit_slot: u16,
        /// Слот шага цикла.
        step_slot: u16,
        /// Абсолютный индекс инструкции выхода из цикла.
        exit_ip: u32,
    },
    /// Шагает числовой цикл `for` и при продолжении переходит на `body_ip`.
    ForLoop {
        /// Слот переменной цикла.
        var_slot: u16,
        /// Слот верхней границы.
        limit_slot: u16,
        /// Слот шага цикла.
        step_slot: u16,
        /// Абсолютный индекс начала тела цикла.
        body_ip: u32,
    },
    /// Возвращает `count` верхних значений со стека из текущей функции.
    Return(u16),
    /// Закрывает открытые upvalue на уровне `slot` и выше.
    CloseUpvalues(u16),
}

/// Скомпилированный прототип функции (или чанка верхнего уровня).
#[derive(Debug, Clone)]
pub struct FunctionProto {
    /// Имя функции (или `"<main>"` для чанка).
    pub name: String,
    /// Имя файла/источника для стектрейса.
    pub source: String,
    /// Число именованных параметров.
    pub params: u16,
    /// Принимает ли функция переменное число аргументов (`...`).
    pub vararg: bool,
    /// Общее число локальных слотов фрейма.
    pub local_count: u16,
    /// Последовательность инструкций байткода.
    pub code: Vec<OpCode>,
    /// Позиции исходника, параллельные `code`.
    pub positions: Vec<SourcePos>,
    /// Пул констант функции.
    pub constants: Vec<LuaValue>,
    /// Вложенные прототипы функций.
    pub protos: Vec<Arc<FunctionProto>>,
    /// Дескрипторы upvalue для захвата при создании замыкания.
    pub upvalues: Vec<UpvalueDesc>,
}

impl FunctionProto {
    /// Создаёт пустой прототип с заданным именем функции и источником.
    pub fn new(name: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            source: source.into(),
            params: 0,
            vararg: false,
            local_count: 0,
            code: Vec::new(),
            positions: Vec::new(),
            constants: Vec::new(),
            protos: Vec::new(),
            upvalues: Vec::new(),
        }
    }

    /// Добавляет константу (переиспользуя существующую равную) и возвращает её индекс.
    pub fn add_const(&mut self, val: LuaValue) -> u32 {
        if let Some(pos) = self.constants.iter().position(|c| same_const(c, &val)) {
            return pos as u32;
        }
        let idx = self.constants.len() as u32;
        self.constants.push(val);
        idx
    }

    /// Добавляет инструкцию с позицией исходника и возвращает её индекс `ip`.
    pub fn emit(&mut self, op: OpCode, pos: SourcePos) -> u32 {
        let idx = self.code.len() as u32;
        self.code.push(op);
        self.positions.push(pos);
        idx
    }

    /// Проставляет целевой `ip` в ранее выпущенной инструкции перехода или цикла.
    pub fn patch_jump(&mut self, idx: u32, target: u32) {
        let Some(op) = self.code.get_mut(idx as usize) else {
            return;
        };
        patch_op_target(op, target);
    }
}

/// Строгое сравнение констант без смешивания `Int(1)` и `Float(1.0)`.
fn same_const(a: &LuaValue, b: &LuaValue) -> bool {
    match (a, b) {
        (LuaValue::Nil, LuaValue::Nil) => true,
        (LuaValue::Bool(x), LuaValue::Bool(y)) => x == y,
        (LuaValue::Int(x), LuaValue::Int(y)) => x == y,
        (LuaValue::Float(x), LuaValue::Float(y)) => x.to_bits() == y.to_bits(),
        (LuaValue::Str(x), LuaValue::Str(y)) => x == y,
        _ => false,
    }
}

/// Обновляет адрес перехода внутри инструкции управления потоком.
fn patch_op_target(op: &mut OpCode, target: u32) {
    match op {
        OpCode::Jump(ip)
        | OpCode::JumpIfFalse(ip)
        | OpCode::JumpIfFalsePeek(ip)
        | OpCode::JumpIfTruePeek(ip)
        | OpCode::ForPrep { exit_ip: ip, .. }
        | OpCode::ForLoop { body_ip: ip, .. } => *ip = target,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proto_deduplicates_identical_constants_only() {
        let mut proto = FunctionProto::new("test", "<test>");
        let c1 = proto.add_const(LuaValue::Int(1));
        let c2 = proto.add_const(LuaValue::Int(1));
        let c3 = proto.add_const(LuaValue::Float(1.0));
        assert_eq!(c1, c2);
        assert_ne!(c1, c3);
    }

    #[test]
    fn emit_and_patch_jump_updates_target_ip() {
        let mut proto = FunctionProto::new("main", "<test>");
        let jmp_ip = proto.emit(OpCode::JumpIfFalse(0), SourcePos::new(1, 1));
        let ret_ip = proto.emit(OpCode::Return(0), SourcePos::new(2, 1));
        proto.patch_jump(jmp_ip, ret_ip);
        assert_eq!(proto.code[jmp_ip as usize], OpCode::JumpIfFalse(ret_ip));
        assert_eq!(proto.positions.len(), proto.code.len());
    }

    #[test]
    fn patch_jump_updates_for_prep_exit_ip() {
        let mut proto = FunctionProto::new("loop", "<test>");
        let prep_ip = proto.emit(
            OpCode::ForPrep {
                var_slot: 0,
                limit_slot: 1,
                step_slot: 2,
                exit_ip: 0,
            },
            SourcePos::new(3, 1),
        );
        proto.patch_jump(prep_ip, 42);
        assert_eq!(
            proto.code[prep_ip as usize],
            OpCode::ForPrep {
                var_slot: 0,
                limit_slot: 1,
                step_slot: 2,
                exit_ip: 42,
            }
        );
    }
}
