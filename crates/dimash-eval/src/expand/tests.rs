//! Модульные тесты раскрытия слов, glob-матчинга и подстановки команд.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use dimash_syntax::{Span, WordExpr, WordPart};

use super::glob::{expand_glob, matches_glob};
use super::{ExpandContext, expand_word, expand_word_to_args};
use crate::error::{EvalError, EvalErrorCode};
use crate::executor::{CommandExecutor, CommandOutput, CommandRequest};
use crate::hooks::{EvalHooks, NoopEvalHooks};
use crate::scope::ScopeStack;
use crate::value::EvalValue;

struct MockExecutor {
    output: CommandOutput,
    last_request: Option<CommandRequest>,
}

impl MockExecutor {
    fn returning(stdout: Vec<u8>, exit_code: i32) -> Self {
        Self {
            output: CommandOutput {
                exit_code,
                stdout,
                stderr: Vec::new(),
            },
            last_request: None,
        }
    }
}

impl CommandExecutor for MockExecutor {
    fn execute(&mut self, request: &CommandRequest) -> Result<CommandOutput, EvalError> {
        self.last_request = Some(request.clone());
        Ok(self.output.clone())
    }
}

struct FallbackHook {
    value: EvalValue,
}

impl EvalHooks for FallbackHook {
    fn on_var_missing(&mut self, _name: &str, _span: Span) -> Option<EvalValue> {
        Some(self.value.clone())
    }
}

fn word(parts: Vec<WordPart>) -> WordExpr {
    WordExpr {
        parts,
        span: Span::new(0, 1),
    }
}

fn make_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn var_expansion_does_not_split_words() {
    let mut scope = ScopeStack::new();
    scope.define_local("msg", EvalValue::Str("hello world  tab\there".into()));
    let mut exec = MockExecutor::returning(Vec::new(), 0);
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExpandContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: true,
        max_subst_bytes: 1024,
    };
    let args = expand_word_to_args(
        &word(vec![WordPart::Var {
            name: "msg".into(),
            span: Span::new(0, 4),
        }]),
        &mut ctx,
    )
    .expect("expand");
    assert_eq!(args, vec!["hello world  tab\there"]);
}

#[test]
fn quoted_and_literal_wildcards_never_glob() {
    let scope = ScopeStack::new();
    let mut exec = MockExecutor::returning(Vec::new(), 0);
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExpandContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: false,
        max_subst_bytes: 1024,
    };
    for part in [
        WordPart::SingleQuoted("*".into()),
        WordPart::RawString("*".into()),
        WordPart::Literal("*".into()),
    ] {
        let args = expand_word_to_args(&word(vec![part]), &mut ctx).expect("expand");
        assert_eq!(args, vec!["*"]);
    }
}

#[test]
fn glob_matcher_supports_star_question_and_classes() {
    assert!(matches_glob("*.rs", "main.rs"));
    assert!(!matches_glob("*.rs", "main.py"));
    assert!(matches_glob("a?c", "abc"));
    assert!(!matches_glob("a?c", "ac"));
    assert!(matches_glob("file[0-9].txt", "file7.txt"));
    assert!(!matches_glob("file[0-9].txt", "filex.txt"));
    assert!(matches_glob("item[!a].log", "itemb.log"));
    assert!(!matches_glob("item[!a].log", "itema.log"));
}

#[test]
fn expand_glob_sorts_and_skips_hidden_files() {
    let dir = make_temp_dir("dimash_glob");
    fs::write(dir.join("b.txt"), "b").expect("write b");
    fs::write(dir.join("a.txt"), "a").expect("write a");
    fs::write(dir.join(".hidden.txt"), "h").expect("write hidden");
    fs::write(dir.join("c.rs"), "c").expect("write c");

    let pattern = format!("{}/*.txt", dir.display());
    let matches = expand_glob(&pattern);
    assert_eq!(
        matches,
        vec![
            format!("{}/a.txt", dir.display()),
            format!("{}/b.txt", dir.display()),
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unmatched_glob_returns_literal_pattern() {
    let scope = ScopeStack::new();
    let mut exec = MockExecutor::returning(Vec::new(), 0);
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExpandContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: false,
        max_subst_bytes: 1024,
    };
    let pat = "/nonexistent_dimash_dir_xyz/*.nomatch";
    let args = expand_word_to_args(&word(vec![WordPart::GlobPattern(pat.into())]), &mut ctx)
        .expect("expand");
    assert_eq!(args, vec![pat]);
}

#[test]
fn cmd_subst_trims_trailing_newlines() {
    let scope = ScopeStack::new();
    let mut exec = MockExecutor::returning(b"ok output\r\n\n".to_vec(), 0);
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExpandContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: false,
        max_subst_bytes: 1024,
    };
    let out = expand_word(
        &word(vec![WordPart::CmdSubst {
            raw: "echo ok".into(),
            span: Span::new(0, 10),
        }]),
        &mut ctx,
    )
    .expect("subst");
    assert_eq!(out, "ok output");
    assert!(exec.last_request.as_ref().is_some_and(|r| r.capture_stdout));
}

#[test]
fn cmd_subst_enforces_max_bytes_limit() {
    let scope = ScopeStack::new();
    let mut exec = MockExecutor::returning(vec![b'x'; 32], 0);
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExpandContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: false,
        max_subst_bytes: 16,
    };
    let err = expand_word(
        &word(vec![WordPart::CmdSubst {
            raw: "big".into(),
            span: Span::new(0, 6),
        }]),
        &mut ctx,
    )
    .expect_err("limit exceeded");
    assert_eq!(err.code, EvalErrorCode::SubstLimitExceeded);
}

#[test]
fn undefined_var_errors_or_uses_hook() {
    let scope = ScopeStack::new();
    let mut exec = MockExecutor::returning(Vec::new(), 0);
    let mut hooks = NoopEvalHooks;
    let mut ctx = ExpandContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut hooks,
        unset_var_is_error: true,
        max_subst_bytes: 1024,
    };
    let err = expand_word(
        &word(vec![WordPart::Var {
            name: "MISSING".into(),
            span: Span::new(0, 8),
        }]),
        &mut ctx,
    )
    .expect_err("undefined var");
    assert_eq!(err.code, EvalErrorCode::UndefinedVariable);

    let mut fallback = FallbackHook {
        value: EvalValue::Str("from_hook".into()),
    };
    let mut ctx_hook = ExpandContext {
        scope: &scope,
        executor: &mut exec,
        hooks: &mut fallback,
        unset_var_is_error: true,
        max_subst_bytes: 1024,
    };
    let val = expand_word(
        &word(vec![WordPart::Var {
            name: "MISSING".into(),
            span: Span::new(0, 8),
        }]),
        &mut ctx_hook,
    )
    .expect("hook fallback");
    assert_eq!(val, "from_hook");
}
