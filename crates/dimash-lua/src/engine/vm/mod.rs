//! Стековая байткод-виртуальная машина `LuaVm` для `dimash-lua`.
//!
//! Обеспечивает потокобезопасное (`Send`) исполнение прототипов функций Lua
//! с поддержкой замыканий, открытых/закрытых upvalue, защищённых вызовов
//! `pcall`/`xpcall`, стектрейсов и настраиваемого `Watchdog`.

mod exec;
mod frame;
mod gc;
mod ops;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use dimash_context::trust::TrustStore;

use crate::engine::ast;
use crate::engine::bytecode::FunctionProto;
use crate::engine::compiler;
use crate::engine::stdlib::{OutputSinkCell, install_stdlib_with_sink};
use crate::engine::value::{LuaClosure, LuaTable, LuaValue, NativeFunc, lock_table};
use crate::error::{LuaError, LuaErrorCode, LuaResult, StackFrame};
use crate::timeout::{TimeoutConfig, Watchdog};

use frame::CallFrame;

/// Максимальная глубина вложенных вызовов Lua-функций до `StackOverflow`.
pub const MAX_CALL_DEPTH: usize = 128;

/// Тип замыкания для маркерных нативных функций (`pcall`/`xpcall`).
type NativeMarker = Arc<dyn Fn(&[LuaValue]) -> LuaResult<Vec<LuaValue>> + Send + Sync>;

/// Стековая виртуальная машина Lua с поддержкой `Watchdog` и стандартной библиотеки.
pub struct LuaVm {
    globals: Arc<Mutex<LuaTable>>,
    stack: Vec<LuaValue>,
    frames: Vec<CallFrame>,
    open_upvalues: Vec<(usize, Arc<Mutex<LuaValue>>)>,
    watchdog: Watchdog,
    default_timeout: TimeoutConfig,
    output_sink: OutputSinkCell,
    pcall_marker: NativeMarker,
    xpcall_marker: NativeMarker,
    require_marker: NativeMarker,
    collect_marker: NativeMarker,
    require_root: Option<PathBuf>,
    module_cache: HashMap<String, LuaValue>,
    require_trust: Option<TrustStore>,
}

impl Default for LuaVm {
    fn default() -> Self {
        Self::new()
    }
}

impl LuaVm {
    /// Создаёт новый экземпляр `LuaVm`, устанавливает stdlib, `_G`, `pcall` и `xpcall`.
    pub fn new() -> Self {
        let globals = LuaTable::new().shared();
        let output_sink: OutputSinkCell = Arc::new(Mutex::new(None));
        let pcall_nf = make_vm_marker("pcall");
        let xpcall_nf = make_vm_marker("xpcall");
        let require_nf = make_vm_marker("require");
        let collect_nf = make_vm_marker("collectgarbage");
        install_globals(
            &globals,
            &output_sink,
            &pcall_nf,
            &xpcall_nf,
            &require_nf,
            &collect_nf,
        );
        Self {
            globals,
            stack: Vec::with_capacity(64),
            frames: Vec::with_capacity(16),
            open_upvalues: Vec::new(),
            watchdog: Watchdog::disabled(),
            default_timeout: TimeoutConfig::default(),
            output_sink,
            pcall_marker: pcall_nf.func,
            xpcall_marker: xpcall_nf.func,
            require_marker: require_nf.func,
            collect_marker: collect_nf.func,
            require_root: None,
            module_cache: HashMap::new(),
            require_trust: None,
        }
    }

    /// Назначает каталог для Lua `require`; по умолчанию используется каталог init.lua.
    pub fn set_require_root(&mut self, root: impl Into<PathBuf>) {
        self.require_root = Some(root.into());
    }

    /// Требует allowlist проверки для `require` модулей проектного конфига.
    pub fn set_require_trust(&mut self, trust: Option<TrustStore>) {
        self.require_trust = trust;
    }

    /// Возвращает разделяемую таблицу глобальных переменных (`_G`).
    pub fn globals(&self) -> Arc<Mutex<LuaTable>> {
        Arc::clone(&self.globals)
    }

    /// Читает глобальную переменную по имени (возвращает `nil`, если отсутствует).
    pub fn get_global(&self, name: &str) -> LuaValue {
        lock_table(&self.globals).get_str(name)
    }

    /// Записывает значение в таблицу глобальных переменных.
    pub fn set_global(&mut self, name: impl Into<String>, value: LuaValue) {
        lock_table(&self.globals).set_str(name, value);
    }

    /// Обновляет конфигурацию таймаута по умолчанию для последующих запусков.
    pub fn set_timeout(&mut self, config: TimeoutConfig) {
        self.default_timeout = config;
    }

    /// Возвращает текущую конфигурацию таймаута по умолчанию.
    pub const fn timeout_config(&self) -> TimeoutConfig {
        self.default_timeout
    }

    /// Перенаправляет вывод `print` и `io.write` в буфер или возвращает `stdout`.
    pub fn set_output_sink(&mut self, sink: Option<Arc<Mutex<Vec<u8>>>>) {
        *self
            .output_sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = sink;
    }

    /// Выполняет скомпилированный прототип функции с таймаутом по умолчанию.
    pub fn exec_proto(
        &mut self,
        proto: Arc<FunctionProto>,
        args: &[LuaValue],
    ) -> LuaResult<Vec<LuaValue>> {
        let timeout = self.default_timeout;
        self.exec_proto_with_timeout(proto, args, timeout)
    }

    /// Выполняет прототип с явным `TimeoutConfig`, восстанавливая прежний watchdog.
    pub fn exec_proto_with_timeout(
        &mut self,
        proto: Arc<FunctionProto>,
        args: &[LuaValue],
        timeout: TimeoutConfig,
    ) -> LuaResult<Vec<LuaValue>> {
        let callee = LuaValue::Function(LuaClosure::new(proto, Vec::new()));
        self.call_value_with_timeout(&callee, args, timeout)
    }

    /// Вызывает значение Lua (замыкание или нативную функцию) с таймаутом по умолчанию.
    pub fn call_value(&mut self, callee: &LuaValue, args: &[LuaValue]) -> LuaResult<Vec<LuaValue>> {
        let timeout = self.default_timeout;
        self.call_value_with_timeout(callee, args, timeout)
    }

    /// Вызывает значение Lua с явным `TimeoutConfig`, сохраняя и восстанавливая watchdog.
    pub fn call_value_with_timeout(
        &mut self,
        callee: &LuaValue,
        args: &[LuaValue],
        timeout: TimeoutConfig,
    ) -> LuaResult<Vec<LuaValue>> {
        let prev = std::mem::replace(&mut self.watchdog, Watchdog::start(timeout));
        let saved_frames = self.frames.len();
        let saved_stack = self.stack.len();
        let result = self.call_value_inner(callee, args);
        if result.is_err() {
            self.unwind_to(saved_frames, saved_stack);
        }
        self.watchdog = prev;
        let _ = self.collect_cycles();
        result
    }

    /// Разбирает и компилирует исходный код Lua в прототип функции.
    pub fn compile_source(&self, source_name: &str, code: &str) -> LuaResult<Arc<FunctionProto>> {
        let chunk = ast::parse(source_name, code)?;
        compiler::compile(&chunk)
    }

    /// Компилирует и выполняет строку Lua с таймаутом по умолчанию.
    pub fn eval(&mut self, source_name: &str, code: &str) -> LuaResult<Vec<LuaValue>> {
        let timeout = self.default_timeout;
        self.eval_with_timeout(source_name, code, timeout)
    }

    /// Компилирует и выполняет строку Lua с явным `TimeoutConfig`.
    pub fn eval_with_timeout(
        &mut self,
        source_name: &str,
        code: &str,
        timeout: TimeoutConfig,
    ) -> LuaResult<Vec<LuaValue>> {
        let proto = self.compile_source(source_name, code)?;
        let result = self.exec_proto_with_timeout(proto, &[], timeout);
        let _ = self.collect_cycles();
        result
    }

    /// Формирует стектрейс от самого глубокого кадра к точке входа.
    pub fn build_traceback(&self) -> Vec<StackFrame> {
        self.frames
            .iter()
            .rev()
            .map(CallFrame::to_stack_frame)
            .collect()
    }

    /// Внутренний вызов значения без замены watchdog.
    pub(crate) fn call_value_inner(
        &mut self,
        callee: &LuaValue,
        args: &[LuaValue],
    ) -> LuaResult<Vec<LuaValue>> {
        match callee {
            LuaValue::Function(closure) => {
                let target_depth = self.frames.len();
                self.push_frame(closure.clone(), args, 0, true)?;
                self.run_until_depth(target_depth)
            }
            LuaValue::NativeFn(nf) => self.invoke_native(nf, args),
            other => Err(self.error_with_trace(
                LuaErrorCode::RuntimeError,
                format!("attempt to call a {} value", other.type_name()),
            )),
        }
    }

    /// Создаёт ошибку с текущим стектрейсом VM.
    pub(crate) fn error_with_trace(
        &self,
        code: LuaErrorCode,
        message: impl Into<String>,
    ) -> LuaError {
        let err = LuaError::new(code, message);
        self.attach_trace(err)
    }

    /// Прикрепляет стектрейс и позицию верхнего кадра, если их ещё нет.
    pub(crate) fn attach_trace(&self, mut err: LuaError) -> LuaError {
        if err.traceback.is_empty() {
            err.traceback = self.build_traceback();
        }
        if !err.pos.is_known() {
            if let Some(frame) = self.frames.last() {
                err.source = frame.closure.proto.source.clone();
                err.pos = frame.current_pos();
            }
        }
        err
    }
}

/// Создаёт маркерную нативную функцию для перехвата внутри `LuaVm::invoke_native`.
fn make_vm_marker(name: &'static str) -> NativeFunc {
    NativeFunc::new(name, move |_| {
        Err(LuaError::new(
            LuaErrorCode::RuntimeError,
            format!("{name} must be called from within LuaVm"),
        ))
    })
}

/// Устанавливает stdlib, маркеры `pcall`/`xpcall` и ссылку `_G` в таблицу глобалов.
fn install_globals(
    globals: &Arc<Mutex<LuaTable>>,
    output_sink: &OutputSinkCell,
    pcall_nf: &NativeFunc,
    xpcall_nf: &NativeFunc,
    require_nf: &NativeFunc,
    collect_nf: &NativeFunc,
) {
    let mut g = lock_table(globals);
    install_stdlib_with_sink(&mut g, Arc::clone(output_sink));
    g.set_str("pcall", LuaValue::NativeFn(pcall_nf.clone()));
    g.set_str("xpcall", LuaValue::NativeFn(xpcall_nf.clone()));
    g.set_str("require", LuaValue::NativeFn(require_nf.clone()));
    g.set_str("collectgarbage", LuaValue::NativeFn(collect_nf.clone()));
    g.set_str("_G", LuaValue::Table(Arc::clone(globals)));
}
