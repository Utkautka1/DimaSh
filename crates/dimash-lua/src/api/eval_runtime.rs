//! Адаптеры Lua callbacks к вычислителю и системному runtime.

use dimash_eval::{EvalError, EvalHooks, EvalValue};
use dimash_runtime::{ExecContext, PostExecContext, RuntimeError, RuntimeErrorKind, RuntimeHooks};
use dimash_syntax::Span;

use crate::api::HookRegistry;
use crate::bridge::{eval_to_lua, lua_to_eval};
use crate::engine::value::LuaValue;

/// Реализует вычислительные и runtime trait-хуки через зарегистрированные Lua callbacks.
#[derive(Clone)]
pub struct LuaHookAdapter {
    registry: HookRegistry,
}

impl LuaHookAdapter {
    /// Создаёт адаптер над общей VM и реестром callbacks.
    pub fn new(registry: HookRegistry) -> Self {
        Self { registry }
    }

    fn call(&self, name: &str, args: &[LuaValue]) -> Result<Option<Vec<LuaValue>>, String> {
        self.registry
            .call(name, args)
            .map_err(|error| error.message)
    }
}

impl EvalHooks for LuaHookAdapter {
    fn on_eval_start(&mut self, stmt_kind: &str, span: Span) -> Result<(), String> {
        let args = [LuaValue::Str(stmt_kind.into()), span_value(span)];
        let values = self.call("on_eval_start", &args)?;
        if values.and_then(|items| items.first().and_then(LuaValue::as_bool)) == Some(false) {
            return Err("Lua on_eval_start отменил вычисление".into());
        }
        Ok(())
    }

    fn on_eval_error(&mut self, error: &EvalError) {
        let _ = self.call("on_eval_error", &[eval_to_lua(&error.to_value())]);
    }

    fn on_var_missing(&mut self, name: &str, span: Span) -> Option<EvalValue> {
        let args = [LuaValue::Str(name.into()), span_value(span)];
        self.call("on_var_missing", &args)
            .ok()
            .flatten()?
            .first()
            .and_then(|v| lua_to_eval(v).ok())
    }

    fn strict_errors_override(&self) -> Option<bool> {
        self.call("strict_errors", &[])
            .ok()
            .flatten()
            .and_then(|values| values.first().and_then(LuaValue::as_bool))
            .or_else(|| {
                self.registry
                    .config_value("strict_errors")
                    .and_then(|value| value.as_bool())
            })
    }

    fn call_external_fn(
        &mut self,
        name: &str,
        args: &[EvalValue],
        span: Span,
    ) -> Option<Result<EvalValue, EvalError>> {
        let mut lua_args = args.iter().map(eval_to_lua).collect::<Vec<_>>();
        lua_args.push(span_value(span));
        if !self.registry.contains(name) {
            return None;
        }
        Some(
            self.call(name, &lua_args)
                .map_err(|message| eval_hook_error(message, span))
                .and_then(|values| {
                    let value =
                        values
                            .and_then(|items| items.first().cloned())
                            .ok_or_else(|| {
                                eval_hook_error("Lua callback returned no value".into(), span)
                            })?;
                    lua_to_eval(&value).map_err(|error| eval_hook_error(error.message, span))
                }),
        )
    }
}

impl RuntimeHooks for LuaHookAdapter {
    fn preexec(&mut self, ctx: &ExecContext<'_>) -> Result<(), RuntimeError> {
        let args = [runtime_context(ctx)];
        let values = self.call("preexec", &args).map_err(runtime_hook_error)?;
        if values.and_then(|v| v.first().and_then(LuaValue::as_bool)) == Some(false) {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Cancelled,
                "Lua preexec отменил команду",
            ));
        }
        Ok(())
    }

    fn postexec(&mut self, ctx: &PostExecContext<'_>) {
        let _ = self.call("postexec", &[post_context(ctx)]);
    }

    fn on_cd(&mut self, old_cwd: &str, new_cwd: &str) {
        let args = [LuaValue::Str(old_cwd.into()), LuaValue::Str(new_cwd.into())];
        let _ = self.call("on_cd", &args);
    }

    fn has_custom_builtin(&self, name: &str) -> bool {
        self.registry.contains(&format!("builtin:{name}"))
    }

    fn call_custom_builtin(
        &mut self,
        name: &str,
        args: &[String],
    ) -> Option<Result<i32, RuntimeError>> {
        let key = format!("builtin:{name}");
        let values = self.call(
            &key,
            &args.iter().cloned().map(LuaValue::Str).collect::<Vec<_>>(),
        );
        Some(values.map_err(runtime_hook_error).and_then(|maybe_values| {
            maybe_values
                .and_then(|items| items.first().and_then(LuaValue::as_i64))
                .and_then(|code| i32::try_from(code).ok())
                .ok_or_else(|| {
                    RuntimeError::new(
                        RuntimeErrorKind::BuiltinError,
                        "Lua builtin must return an i32 status",
                    )
                })
        }))
    }
}

fn span_value(span: Span) -> LuaValue {
    let mut table = crate::engine::value::LuaTable::new();
    let _ = table.set(
        LuaValue::Str("start".into()),
        LuaValue::Int(span.start as i64),
    );
    let _ = table.set(LuaValue::Str("end".into()), LuaValue::Int(span.end as i64));
    LuaValue::Table(table.shared())
}

fn runtime_context(ctx: &ExecContext<'_>) -> LuaValue {
    let args = ctx
        .args
        .iter()
        .cloned()
        .map(LuaValue::Str)
        .collect::<Vec<_>>();
    let values = [
        ("name", LuaValue::Str(ctx.name.into())),
        ("cwd", LuaValue::Str(ctx.cwd.into())),
        ("background", LuaValue::Bool(ctx.background)),
        ("args", list_value(args)),
    ];
    record_value(values)
}

fn post_context(ctx: &PostExecContext<'_>) -> LuaValue {
    let values = [
        ("name", LuaValue::Str(ctx.name.into())),
        ("exit_code", LuaValue::Int(ctx.exit_code.into())),
        ("duration_ms", LuaValue::Int(ctx.duration_ms as i64)),
    ];
    record_value(values)
}

fn list_value(items: Vec<LuaValue>) -> LuaValue {
    let mut table = crate::engine::value::LuaTable::new();
    for item in items {
        table.push_array(item);
    }
    LuaValue::Table(table.shared())
}

fn record_value<const N: usize>(items: [(&str, LuaValue); N]) -> LuaValue {
    let mut table = crate::engine::value::LuaTable::new();
    for (key, value) in items {
        let _ = table.set(LuaValue::Str(key.into()), value);
    }
    LuaValue::Table(table.shared())
}

fn runtime_hook_error(message: String) -> RuntimeError {
    RuntimeError::new(RuntimeErrorKind::BuiltinError, message)
}

fn eval_hook_error(message: String, span: Span) -> EvalError {
    EvalError::new(
        dimash_eval::EvalErrorCode::HookAborted,
        dimash_eval::EvalErrorKind::Hook,
        message,
        span,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::value::NativeFunc;
    use crate::engine::vm::LuaVm;
    use std::sync::{Arc, Mutex};

    fn registry_with(name: &str, value: LuaValue) -> HookRegistry {
        let registry = HookRegistry::new(Arc::new(Mutex::new(LuaVm::new())));
        let _ = registry.register(name, value);
        registry
    }

    #[test]
    fn runtime_preexec_can_cancel_and_custom_builtin_returns_status() {
        let cancel = LuaValue::NativeFn(NativeFunc::new("cancel", |_| {
            Ok(vec![LuaValue::Bool(false)])
        }));
        let builtin =
            LuaValue::NativeFn(NativeFunc::new("builtin", |_| Ok(vec![LuaValue::Int(7)])));
        let registry = registry_with("preexec", cancel);
        let _ = registry.register("builtin:custom", builtin);
        let mut hooks = LuaHookAdapter::new(registry);
        let ctx = ExecContext {
            name: "custom",
            args: &[],
            cwd: "/tmp",
            env: &[],
            background: false,
        };
        assert_eq!(
            hooks.preexec(&ctx).err().map(|e| e.kind),
            Some(RuntimeErrorKind::Cancelled)
        );
        assert_eq!(
            hooks
                .call_custom_builtin("custom", &[])
                .and_then(Result::ok),
            Some(7)
        );
    }

    #[test]
    fn eval_external_function_bridges_arguments_and_result() {
        let callback = LuaValue::NativeFn(NativeFunc::new("sum", |args| {
            let total = args.iter().filter_map(LuaValue::as_i64).sum();
            Ok(vec![LuaValue::Int(total)])
        }));
        let mut hooks = LuaHookAdapter::new(registry_with("sum", callback));
        let output = hooks.call_external_fn(
            "sum",
            &[EvalValue::Int(3), EvalValue::Int(5)],
            Span::empty(0),
        );
        assert!(matches!(output, Some(Ok(EvalValue::Int(8)))));
    }
}
