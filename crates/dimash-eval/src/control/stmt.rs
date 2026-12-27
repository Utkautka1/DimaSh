//! Исполнение инструкций AST: команд, конвейеров, списков, `if`, `let`, `export`, `try/catch`.
//!
//! Логика вынесена из `control/mod.rs`, чтобы удерживать каждый модуль
//! компактным и соблюдать строгий принцип единственной ответственности.

use dimash_syntax::ast::{ExportStmt, LetStmt};
use dimash_syntax::{
    Command, FnDef, IfStmt, ListOp, ListStmt, Pipeline, Redirect, RedirectKind, RedirectTarget,
    Stmt, TryCatchStmt, WordExpr,
};

use crate::error::{EvalError, EvalErrorCode};
use crate::executor::{
    CommandExecutor, CommandRequest, RedirectSpec, RedirectSpecKind, RedirectSpecTarget,
};
use crate::expand::{ExpandContext, expand_word, expand_word_to_args};
use crate::func::FunctionDef;
use crate::hooks::EvalHooks;
use crate::value::EvalValue;

use super::{ControlFlow, Evaluator};

impl<E: CommandExecutor, H: EvalHooks> Evaluator<E, H> {
    /// Диспетчеризует выполнение инструкции по варианту [`Stmt`].
    pub(crate) fn dispatch_stmt(&mut self, stmt: &Stmt) -> Result<ControlFlow, EvalError> {
        match stmt {
            Stmt::Command(cmd) => self.eval_command(cmd, false),
            Stmt::Pipeline(pipe) => self.eval_pipeline(pipe),
            Stmt::List(list) => self.eval_list_stmt(list),
            Stmt::If(if_stmt) => self.eval_if(if_stmt),
            Stmt::For(for_stmt) => self.eval_for(for_stmt),
            Stmt::While(while_stmt) => self.eval_while(while_stmt),
            Stmt::Match(match_stmt) => self.eval_match(match_stmt),
            Stmt::FnDef(def) => self.eval_fn_def(def),
            Stmt::Let(let_stmt) => self.eval_let(let_stmt),
            Stmt::Export(exp) => self.eval_export(exp),
            Stmt::TryCatch(tc) => self.eval_try_catch(tc),
            Stmt::Return(expr_opt, _) => self.eval_return(expr_opt.as_ref()),
            Stmt::Break(_) => Ok(ControlFlow::Break),
            Stmt::Continue(_) => Ok(ControlFlow::Continue),
            Stmt::Background(inner, _) => self.eval_background(inner),
            Stmt::Expr(expr) => self.eval_expr_in(expr).map(ControlFlow::Normal),
        }
    }

    /// Проверяет действующий режим строгих ошибок с учётом переопределения хуком.
    fn is_strict_errors(&self) -> bool {
        self.hooks
            .strict_errors_override()
            .unwrap_or(self.config.strict_errors)
    }

    /// Выполняет список инструкций (`;`, `&&`, `||`) с корректной обработкой сбоев.
    fn eval_list_stmt(&mut self, list: &ListStmt) -> Result<ControlFlow, EvalError> {
        let mut last = self.eval_stmt(&list.first);
        for (op, next) in &list.rest {
            last = self.eval_list_step(last, *op, next);
            if matches!(
                last,
                Ok(ControlFlow::Return(_) | ControlFlow::Break | ControlFlow::Continue)
            ) {
                return last;
            }
        }
        last
    }

    /// Выполняет один шаг списка `;`, `&&` или `||`.
    ///
    /// Для `&&` и `||` ошибка [`EvalErrorCode::CommandFailed`] считается
    /// явно обработанным условием и не прерывает внешний блок.
    fn eval_list_step(
        &mut self,
        prev: Result<ControlFlow, EvalError>,
        op: ListOp,
        next: &Stmt,
    ) -> Result<ControlFlow, EvalError> {
        match op {
            ListOp::Seq => {
                prev?;
                self.eval_stmt(next)
            }
            ListOp::And => self.eval_and_step(prev, next),
            ListOp::Or => self.eval_or_step(prev, next),
        }
    }

    /// Реализует шаг `&&`: при сбое левой команды пропускает правую.
    fn eval_and_step(
        &mut self,
        prev: Result<ControlFlow, EvalError>,
        next: &Stmt,
    ) -> Result<ControlFlow, EvalError> {
        match prev {
            Ok(ControlFlow::Normal(val)) if val.is_truthy() => self.eval_stmt(next),
            Ok(ControlFlow::Normal(_)) => Ok(ControlFlow::Normal(EvalValue::Bool(false))),
            Err(err) if err.code == EvalErrorCode::CommandFailed => {
                self.last_exit_code = err.exit_code;
                Ok(ControlFlow::Normal(EvalValue::Bool(false)))
            }
            other => other,
        }
    }

    /// Реализует шаг `||`: при сбое левой команды запускает правую.
    fn eval_or_step(
        &mut self,
        prev: Result<ControlFlow, EvalError>,
        next: &Stmt,
    ) -> Result<ControlFlow, EvalError> {
        match prev {
            Ok(ControlFlow::Normal(val)) if val.is_truthy() => Ok(ControlFlow::Normal(val)),
            Ok(ControlFlow::Normal(_)) => self.eval_stmt(next),
            Err(err) if err.code == EvalErrorCode::CommandFailed => {
                self.last_exit_code = err.exit_code;
                self.eval_stmt(next)
            }
            other => other,
        }
    }

    /// Выполняет команду, предварительно раскрывая алиасы и проверяя user-функции.
    fn eval_command(&mut self, cmd: &Command, background: bool) -> Result<ControlFlow, EvalError> {
        let (name, args) = self.resolve_command_head(cmd)?;
        if !background && self.functions.get(&name).is_some() {
            let arg_vals: Vec<EvalValue> = args.into_iter().map(EvalValue::Str).collect();
            return self
                .call_function(&name, &arg_vals, cmd.span)
                .map(ControlFlow::Normal);
        }
        let req = self.build_command_request(cmd, name, args, background)?;
        self.run_command_request(&req)
    }

    /// Раскрывает имя команды, алиас и аргументы без неявного word splitting.
    fn resolve_command_head(&mut self, cmd: &Command) -> Result<(String, Vec<String>), EvalError> {
        let raw_name = self.expand_single_word(&cmd.name)?;
        let expanded = self
            .aliases
            .expand(&raw_name, self.config.max_alias_depth, cmd.span)?;
        let (name, mut args) = split_alias_command(&expanded);
        for arg in &cmd.args {
            args.extend(self.expand_arg_word(arg)?);
        }
        Ok((name, args))
    }

    /// Собирает готовый [`CommandRequest`] с окружением и перенаправлениями.
    fn build_command_request(
        &mut self,
        cmd: &Command,
        name: String,
        args: Vec<String>,
        background: bool,
    ) -> Result<CommandRequest, EvalError> {
        let env = if cmd.env_overrides.is_empty() && !self.executor.needs_env(&name) {
            Vec::new()
        } else {
            self.build_command_env(cmd)?
        };
        let redirects = self.expand_redirects(&cmd.redirects)?;
        Ok(CommandRequest {
            name,
            args,
            env,
            redirects,
            background,
            capture_stdout: false,
            span: cmd.span,
        })
    }

    /// Запускает подготовленный запрос и применяет политику строгих ошибок.
    fn run_command_request(&mut self, req: &CommandRequest) -> Result<ControlFlow, EvalError> {
        let output = self.executor.execute(req)?;
        self.apply_executor_updates();
        if let Some(status) = self.executor.take_exit_request() {
            self.last_exit_code = status;
            return Ok(ControlFlow::Return(EvalValue::Int(i64::from(status))));
        }
        self.last_exit_code = output.exit_code;
        if output.exit_code != 0 && self.is_strict_errors() {
            return Err(EvalError::command_failed(
                format!(
                    "команда '{}' завершилась с кодом {}",
                    req.name, output.exit_code
                ),
                req.span,
                output.exit_code,
            ));
        }
        Ok(ControlFlow::Normal(EvalValue::Bool(output.exit_code == 0)))
    }

    fn apply_executor_updates(&mut self) {
        let update = self.executor.take_state_update();
        for (name, value) in update.env {
            match value {
                Some(value) => self.scope.export(name, Some(EvalValue::Str(value))),
                None => {
                    self.scope.unset(&name);
                }
            }
        }
        for (name, value) in update.aliases {
            match value {
                Some(value) => self.aliases.set(name, value),
                None => {
                    self.aliases.unset(&name);
                }
            }
        }
    }

    /// Выполняет конвейер ступеней команд через [`CommandExecutor::execute_pipeline`].
    fn eval_pipeline(&mut self, pipe: &Pipeline) -> Result<ControlFlow, EvalError> {
        let mut stages = Vec::with_capacity(pipe.stages.len());
        for stage in &pipe.stages {
            stages.push(self.expand_pipeline_stage(stage)?);
        }
        let output = self.executor.execute_pipeline(&stages)?;
        self.last_exit_code = output.exit_code;
        if output.exit_code != 0 && self.is_strict_errors() {
            return Err(EvalError::command_failed(
                format!("конвейер завершился с кодом {}", output.exit_code),
                pipe.span,
                output.exit_code,
            ));
        }
        Ok(ControlFlow::Normal(EvalValue::Bool(output.exit_code == 0)))
    }

    /// Преобразует одну ступень конвейера в [`CommandRequest`].
    fn expand_pipeline_stage(&mut self, stage: &Stmt) -> Result<CommandRequest, EvalError> {
        let Stmt::Command(cmd) = stage else {
            return Err(EvalError::new(
                EvalErrorCode::TypeMismatch,
                crate::error::EvalErrorKind::Type,
                "ступень конвейера должна быть командой",
                stage.span(),
            ));
        };
        let (name, args) = self.resolve_command_head(cmd)?;
        self.build_command_request(cmd, name, args, false)
    }

    /// Объединяет экспортируемое окружение с временными переопределениями команды.
    fn build_command_env(&mut self, cmd: &Command) -> Result<Vec<(String, String)>, EvalError> {
        let mut env = self.scope.exported_pairs();
        for assign in &cmd.env_overrides {
            let value = self.expand_single_word(&assign.value)?;
            if let Some(entry) = env.iter_mut().find(|(k, _)| k == &assign.name) {
                entry.1 = value;
            } else {
                env.push((assign.name.clone(), value));
            }
        }
        Ok(env)
    }

    /// Вычисляет все перенаправления ввода-вывода команды.
    fn expand_redirects(&mut self, redirects: &[Redirect]) -> Result<Vec<RedirectSpec>, EvalError> {
        let mut specs = Vec::with_capacity(redirects.len());
        for redir in redirects {
            let target = match &redir.target {
                RedirectTarget::Path(word) => {
                    RedirectSpecTarget::Path(self.expand_single_word(word)?)
                }
                RedirectTarget::Fd(fd) => RedirectSpecTarget::Fd(*fd),
            };
            specs.push(RedirectSpec {
                kind: convert_redirect_kind(redir.kind),
                target,
                span: redir.span,
            });
        }
        Ok(specs)
    }

    /// Выполняет условное ветвление `if / else if / else`.
    fn eval_if(&mut self, if_stmt: &IfStmt) -> Result<ControlFlow, EvalError> {
        if self.eval_expr_in(&if_stmt.condition)?.is_truthy() {
            return self.eval_block(&if_stmt.then_block);
        }
        for (cond, block) in &if_stmt.else_ifs {
            if self.eval_expr_in(cond)?.is_truthy() {
                return self.eval_block(block);
            }
        }
        match &if_stmt.else_block {
            Some(block) => self.eval_block(block),
            None => Ok(ControlFlow::Normal(EvalValue::Null)),
        }
    }

    /// Регистрирует новую пользовательскую функцию в таблице.
    fn eval_fn_def(&mut self, def: &FnDef) -> Result<ControlFlow, EvalError> {
        self.functions.register(FunctionDef {
            name: def.name.clone(),
            params: def.params.clone(),
            body: def.body.clone(),
            span: def.span,
        });
        Ok(ControlFlow::Normal(EvalValue::Null))
    }

    /// Вычисляет выражение и сохраняет локальную переменную в текущем кадре.
    fn eval_let(&mut self, let_stmt: &LetStmt) -> Result<ControlFlow, EvalError> {
        let value = self.eval_expr_in(&let_stmt.value)?;
        self.scope
            .define_local(let_stmt.name.clone(), value.clone());
        Ok(ControlFlow::Normal(value))
    }

    /// Экспортирует переменную в окружение дочерних процессов.
    fn eval_export(&mut self, exp: &ExportStmt) -> Result<ControlFlow, EvalError> {
        let value = match &exp.value {
            Some(word) => Some(EvalValue::Str(self.expand_single_word(word)?)),
            None => None,
        };
        self.scope.export(exp.name.clone(), value);
        Ok(ControlFlow::Normal(EvalValue::Null))
    }

    /// Выполняет блок `try` и при ошибке передаёт её в блок `catch`.
    fn eval_try_catch(&mut self, tc: &TryCatchStmt) -> Result<ControlFlow, EvalError> {
        match self.eval_block(&tc.try_block) {
            Ok(cf) => Ok(cf),
            Err(err) => self.run_catch_block(tc, err),
        }
    }

    /// Связывает перехваченную ошибку с переменной `catch_var` в отдельном кадре.
    fn run_catch_block(
        &mut self,
        tc: &TryCatchStmt,
        err: EvalError,
    ) -> Result<ControlFlow, EvalError> {
        self.scope.push_frame();
        if let Some(var_name) = &tc.catch_var {
            self.scope.define_local(var_name.clone(), err.to_value());
        }
        let result = self.eval_block_body(&tc.catch_block.stmts);
        self.scope.pop_frame();
        result
    }

    /// Формирует возврат значения из функции или программы.
    fn eval_return(
        &mut self,
        expr_opt: Option<&dimash_syntax::Expr>,
    ) -> Result<ControlFlow, EvalError> {
        let value = match expr_opt {
            Some(expr) => self.eval_expr_in(expr)?,
            None => EvalValue::Null,
        };
        Ok(ControlFlow::Return(value))
    }

    /// Запускает вложенную команду в фоновом режиме (`background = true`).
    fn eval_background(&mut self, inner: &Stmt) -> Result<ControlFlow, EvalError> {
        match inner {
            Stmt::Command(cmd) => self.eval_command(cmd, true),
            other => self.eval_stmt(other),
        }
    }

    /// Раскрывает составное слово в единую строку без разбиения.
    fn expand_single_word(&mut self, word: &WordExpr) -> Result<String, EvalError> {
        let mut ctx = ExpandContext {
            scope: &self.scope,
            executor: &mut self.executor,
            hooks: &mut self.hooks,
            unset_var_is_error: self.config.unset_var_is_error,
            max_subst_bytes: self.config.max_subst_bytes,
        };
        expand_word(word, &mut ctx)
    }

    /// Раскрывает аргумент команды с явной поддержкой некавыченных glob-шаблонов.
    fn expand_arg_word(&mut self, word: &WordExpr) -> Result<Vec<String>, EvalError> {
        let mut ctx = ExpandContext {
            scope: &self.scope,
            executor: &mut self.executor,
            hooks: &mut self.hooks,
            unset_var_is_error: self.config.unset_var_is_error,
            max_subst_bytes: self.config.max_subst_bytes,
        };
        expand_word_to_args(word, &mut ctx)
    }
}

/// Делит раскрытый алиас на имя команды и предписанные аргументы.
fn split_alias_command(expanded: &str) -> (String, Vec<String>) {
    let mut parts = expanded.split_whitespace();
    let name = parts.next().unwrap_or_default().to_owned();
    let args = parts.map(ToOwned::to_owned).collect();
    (name, args)
}

/// Переводит вид перенаправления из AST в представление [`CommandExecutor`].
fn convert_redirect_kind(kind: RedirectKind) -> RedirectSpecKind {
    match kind {
        RedirectKind::Read => RedirectSpecKind::Read,
        RedirectKind::Write => RedirectSpecKind::Write,
        RedirectKind::Append => RedirectSpecKind::Append,
        RedirectKind::WriteErr => RedirectSpecKind::WriteErr,
        RedirectKind::ErrToOut => RedirectSpecKind::ErrToOut,
        RedirectKind::WriteAll => RedirectSpecKind::WriteAll,
    }
}

/// Возвращает стабильное имя типа инструкции для передачи в хук `on_eval_start`.
pub(crate) fn stmt_kind_name(stmt: &Stmt) -> &'static str {
    match stmt {
        Stmt::Command(_) => "command",
        Stmt::Pipeline(_) => "pipeline",
        Stmt::List(_) => "list",
        Stmt::If(_) => "if",
        Stmt::For(_) => "for",
        Stmt::While(_) => "while",
        Stmt::Match(_) => "match",
        Stmt::FnDef(_) => "fn_def",
        Stmt::Let(_) => "let",
        Stmt::Export(_) => "export",
        Stmt::TryCatch(_) => "try_catch",
        Stmt::Return(_, _) => "return",
        Stmt::Break(_) => "break",
        Stmt::Continue(_) => "continue",
        Stmt::Background(_, _) => "background",
        Stmt::Expr(_) => "expr",
    }
}
