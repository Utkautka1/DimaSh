//! Полный статический рекурсивный обход AST для поиска опасных команд.
//!
//! Гарантирует, что опасные операции не скроются внутри `$(...)`, конвейеров,
//! `if`, `for`, `while`, `match`, `fn`, `let`, `export`, `try/catch` или `&`.
//! Рекурсия по вложенным `CmdSubst` ограничена [`MAX_GUARD_DEPTH`].

use dimash_syntax::ast::{
    Block, Command, Expr, MatchArm, Program, Redirect, RedirectTarget, Stmt, WordExpr, WordPart,
};
use dimash_syntax::parse_source;
use dimash_syntax::span::Span;

use crate::guard::rules::{GuardFinding, GuardSeverity, check_builtin_command};
use crate::hooks::GuardRule;

/// Максимальная глубина рекурсивного разбора вложенных `$(...)` подстановок.
pub const MAX_GUARD_DEPTH: usize = 32;

/// Максимальное число находок, собираемых за один проход анализа AST.
pub const MAX_GUARD_FINDINGS: usize = 256;

/// Параметры запуска статического анализа AST.
pub(crate) struct AnalyzeCtx<'a> {
    pub(crate) is_prod: bool,
    pub(crate) custom_rules: &'a [Box<dyn GuardRule>],
    pub(crate) findings: Vec<GuardFinding>,
    pub(crate) depth: usize,
}

/// Анализирует всю программу [`Program`] и возвращает найденные нарушения.
pub(crate) fn analyze_program(
    program: &Program,
    is_prod: bool,
    custom_rules: &[Box<dyn GuardRule>],
) -> Vec<GuardFinding> {
    let mut ctx = AnalyzeCtx {
        is_prod,
        custom_rules,
        findings: Vec::new(),
        depth: 0,
    };
    visit_stmts(&program.stmts, &mut ctx);
    ctx.findings
}

/// Возвращает `true`, если достигнут лимит находок [`MAX_GUARD_FINDINGS`].
fn limit_reached(ctx: &AnalyzeCtx<'_>) -> bool {
    ctx.findings.len() >= MAX_GUARD_FINDINGS
}

/// Добавляет находки, не превышая жёсткий лимит [`MAX_GUARD_FINDINGS`].
fn push_findings(ctx: &mut AnalyzeCtx<'_>, items: Vec<GuardFinding>) {
    let remaining = MAX_GUARD_FINDINGS.saturating_sub(ctx.findings.len());
    ctx.findings.extend(items.into_iter().take(remaining));
}

/// Обходит последовательность инструкций.
fn visit_stmts(stmts: &[Stmt], ctx: &mut AnalyzeCtx<'_>) {
    for stmt in stmts {
        if limit_reached(ctx) {
            return;
        }
        visit_stmt(stmt, ctx);
    }
}

/// Обходит блок инструкций.
fn visit_block(block: &Block, ctx: &mut AnalyzeCtx<'_>) {
    visit_stmts(&block.stmts, ctx);
}

/// Обходит любую форму инструкции [`Stmt`] без пропусков с защитой по глубине и лимиту.
fn visit_stmt(stmt: &Stmt, ctx: &mut AnalyzeCtx<'_>) {
    if limit_reached(ctx) || ctx.depth > MAX_GUARD_DEPTH {
        return;
    }
    match stmt {
        Stmt::Command(cmd) => visit_command(cmd, ctx),
        Stmt::Pipeline(pipe) => visit_stmts(&pipe.stages, ctx),
        Stmt::List(list) => visit_list(list, ctx),
        Stmt::If(node) => visit_if(node, ctx),
        Stmt::For(node) => visit_expr_and_block(&node.iter, &node.body, ctx),
        Stmt::While(node) => visit_expr_and_block(&node.condition, &node.body, ctx),
        Stmt::Match(node) => visit_match(node, ctx),
        Stmt::FnDef(node) => visit_block(&node.body, ctx),
        Stmt::Let(node) => visit_expr(&node.value, ctx),
        Stmt::Export(node) => visit_opt_word(&node.value, ctx),
        Stmt::TryCatch(node) => {
            visit_block(&node.try_block, ctx);
            visit_block(&node.catch_block, ctx);
        }
        Stmt::Return(Some(expr), _) | Stmt::Expr(expr) => visit_expr(expr, ctx),
        Stmt::Background(inner, _) => visit_stmt(inner, ctx),
        Stmt::Return(None, _) | Stmt::Break(_) | Stmt::Continue(_) => {}
    }
}

/// Обходит цепочку команд `&&` / `||` / `;`.
fn visit_list(list: &dimash_syntax::ast::ListStmt, ctx: &mut AnalyzeCtx<'_>) {
    visit_stmt(&list.first, ctx);
    for (_, item) in &list.rest {
        visit_stmt(item, ctx);
    }
}

/// Обходит пару «выражение + тело» для циклов `for` и `while`.
fn visit_expr_and_block(expr: &Expr, body: &Block, ctx: &mut AnalyzeCtx<'_>) {
    visit_expr(expr, ctx);
    visit_block(body, ctx);
}

/// Обходит конструкцию `match` и все её ветки.
fn visit_match(node: &dimash_syntax::ast::MatchStmt, ctx: &mut AnalyzeCtx<'_>) {
    visit_expr(&node.subject, ctx);
    visit_match_arms(&node.arms, ctx);
}

/// Обходит условие, ветки `else if` и ветку `else` инструкции `if`.
fn visit_if(node: &dimash_syntax::ast::IfStmt, ctx: &mut AnalyzeCtx<'_>) {
    visit_expr(&node.condition, ctx);
    visit_block(&node.then_block, ctx);
    for (cond, block) in &node.else_ifs {
        visit_expr(cond, ctx);
        visit_block(block, ctx);
    }
    if let Some(ref else_block) = node.else_block {
        visit_block(else_block, ctx);
    }
}

/// Обходит ветки `match`, включая guard-выражения.
fn visit_match_arms(arms: &[MatchArm], ctx: &mut AnalyzeCtx<'_>) {
    for arm in arms {
        if let Some(ref guard) = arm.guard {
            visit_expr(guard, ctx);
        }
        visit_block(&arm.body, ctx);
    }
}

/// Проверяет простую команду, её аргументы, перенаправления и env-присваивания.
fn visit_command(cmd: &Command, ctx: &mut AnalyzeCtx<'_>) {
    if limit_reached(ctx) {
        return;
    }
    push_findings(ctx, check_builtin_command(cmd, ctx.is_prod));
    for rule in ctx.custom_rules {
        if limit_reached(ctx) {
            return;
        }
        push_findings(ctx, rule.check_command(cmd, ctx.is_prod));
    }
    visit_word(&cmd.name, ctx);
    for arg in &cmd.args {
        visit_word(arg, ctx);
    }
    for redir in &cmd.redirects {
        visit_redirect(redir, ctx);
    }
    for assign in &cmd.env_overrides {
        visit_word(&assign.value, ctx);
    }
}

/// Проверяет необязательное слово (например, значение `export`).
fn visit_opt_word(word: &Option<WordExpr>, ctx: &mut AnalyzeCtx<'_>) {
    if let Some(w) = word {
        visit_word(w, ctx);
    }
}

/// Проверяет путь перенаправления на наличие вложенных подстановок команд.
fn visit_redirect(redir: &Redirect, ctx: &mut AnalyzeCtx<'_>) {
    if let RedirectTarget::Path(ref word) = redir.target {
        visit_word(word, ctx);
    }
}

/// Рекурсивно ищет `WordPart::CmdSubst` внутри составного слова.
fn visit_word(word: &WordExpr, ctx: &mut AnalyzeCtx<'_>) {
    for part in &word.parts {
        if let WordPart::CmdSubst { raw, span } = part {
            analyze_cmd_subst(raw, *span, ctx);
        }
    }
}

/// Обходит выражения на предмет вложенных `Expr::CmdSubst` с защитой по глубине и лимиту.
fn visit_expr(expr: &Expr, ctx: &mut AnalyzeCtx<'_>) {
    if limit_reached(ctx) || ctx.depth > MAX_GUARD_DEPTH {
        return;
    }
    match expr {
        Expr::Unary { expr: inner, .. } => visit_expr(inner, ctx),
        Expr::Binary { left, right, .. } => visit_expr_pair(left, right, ctx),
        Expr::Index { target, index, .. } => visit_expr_pair(target, index, ctx),
        Expr::List { items, .. } => items.iter().for_each(|i| visit_expr(i, ctx)),
        Expr::Record { fields, .. } => fields.iter().for_each(|(_, v)| visit_expr(v, ctx)),
        Expr::Call { callee, args, .. } => {
            visit_expr(callee, ctx);
            args.iter().for_each(|a| visit_expr(a, ctx));
        }
        Expr::CmdSubst { raw, span } => analyze_cmd_subst(raw, *span, ctx),
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Bool { .. }
        | Expr::Str { .. }
        | Expr::Null { .. }
        | Expr::Var { .. } => {}
    }
}

/// Обходит два дочерних выражения подряд.
fn visit_expr_pair(first: &Expr, second: &Expr, ctx: &mut AnalyzeCtx<'_>) {
    visit_expr(first, ctx);
    visit_expr(second, ctx);
}

/// Разбирает сырой текст внутри `$(...)` и рекурсивно проверяет его AST с лимитом глубины.
fn analyze_cmd_subst(raw: &str, span: Span, ctx: &mut AnalyzeCtx<'_>) {
    if limit_reached(ctx) {
        return;
    }
    if ctx.depth >= MAX_GUARD_DEPTH {
        push_findings(
            ctx,
            vec![GuardFinding::new(
                "guard.depth_limit",
                GuardSeverity::Warn,
                format!("превышен лимит глубины анализа $() ({MAX_GUARD_DEPTH})"),
                Vec::new(),
                span,
            )],
        );
        return;
    }
    let parsed = parse_source(raw);
    ctx.depth += 1;
    visit_stmts(&parsed.program.stmts, ctx);
    ctx.depth -= 1;
}
