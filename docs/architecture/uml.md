# UML проекта `dimash`

Обновлено: 2026-12-21 — `dimash-cli` добавлен как точка композиции всех восьми библиотечных крейтов; job control передаёт терминал process group foreground-команды и возвращает его shell после завершения или остановки.

## Компоненты workspace

```mermaid
flowchart LR
    subgraph Implemented["Реализовано (Блоки 0–9, Lua API subsystem hooks)"]
        syntax["dimash-syntax<br/>#![forbid(unsafe_code)]<br/>0 внешних crate'ов"]
        eval["dimash-eval<br/>#![forbid(unsafe_code)]<br/>0 внешних crate'ов"]
        runtime["dimash-runtime<br/>isolated extern C sys/<br/>0 внешних crate'ов"]
        data["dimash-data<br/>#![forbid(unsafe_code)]<br/>0 внешних crate'ов"]
        context["dimash-context<br/>#![forbid(unsafe_code)]<br/>0 внешних crate'ов"]
        history["dimash-history<br/>#![forbid(unsafe_code)]<br/>0 внешних crate'ов"]
        line["dimash-line<br/>isolated termios sys/<br/>0 внешних crate'ов"]
        lua["dimash-lua<br/>native bytecode VM<br/>trait adapters + require + cycle GC"]
    end

    subgraph Application["Точка сборки"]
        cli["dimash-cli<br/>args / runner / wiring / editor"]
    end

    syntax --> eval
    syntax --> context
    syntax --> line
    data --> history
    context --> line
    history --> line

    syntax --> lua
    eval --> lua
    context --> lua
    data --> lua
    runtime -.-> lua
    history --> lua
    line --> lua
    lua --> cli
    runtime --> cli
    eval --> cli
    context --> cli
    data --> cli
    history --> cli
    line --> cli
```

## CLI и исполнение пользовательской команды

```mermaid
flowchart LR
    Args["args::parse_args"] --> Runner["runner::run"]
    Runner --> Check["--check: syntax + diagnostics"]
    Runner --> Session["ShellSession"]
    Session --> Syntax["dimash-syntax"]
    Session --> Guard["dimash-context: GuardEngine"]
    Session --> Eval["dimash-eval: Evaluator"]
    Eval --> Wiring["wiring::ProcessExecutor"]
    Wiring --> Runtime["dimash-runtime: process / pipeline / builtins"]
    Runtime --> Jobs["JobTable: jobs / fg / bg"]
    Jobs --> TTY["TtyGuard: tcsetpgrp + termios"]
    Runtime --> Signals["SignalController: shell ignores job-control signals"]
    Wiring --> Data["dimash-data: JSON + operators"]
    Wiring --> History["dimash-history: command / incident stores"]
    Lua["dimash-lua hooks"] -.-> Session
    Editor["dimash-line editor"] --> Session
    Editor -.-> Lua
```

The `--check` path ends after parsing and diagnostics. Interactive Lua hooks are selected when a configured hook registry exists; non-configured sessions use no-op adapters.

## Поток данных внутри `dimash-syntax`

```mermaid
flowchart LR
    input["&str (source)"]
    span["span/<br/>SourceFile, SourceMap, Span, LineCol"]
    token["token/<br/>Token, TokenKind, DoubleQuotePart"]
    lexer["lexer/<br/>Lexer (Strict / Lossy)<br/>cursor, strings, word"]
    ast["ast/<br/>Program, Stmt, Expr, WordExpr, Redirect"]
    parser["parser/<br/>Parser, ParseResult, ParseStatus<br/>stmt, pipeline, command, word, expr"]
    diag["diagnostics/<br/>Diagnostic, DiagnosticCode, HintProvider<br/>format_diagnostic"]

    input --> span
    input --> lexer
    lexer --> token
    token --> parser
    parser --> ast
    parser --> diag
    span --> token
    span --> ast
    span --> diag
```

## Классы и типы `dimash-syntax`

```mermaid
classDiagram
    %% === span ===
    class SourceId {
        +u32 0
    }
    class Span {
        +usize start
        +usize end
        +new(start, end)$ Span
        +empty(pos)$ Span
        +merge(other) Span
        +len() usize
        +is_empty() bool
    }
    class LineCol {
        +u32 line
        +u32 col
    }
    class SourceFile {
        +new(id, name, text)$ SourceFile
        +id() SourceId
        +name() str
        +text() str
        +slice(span) Option~str~
        +line_count() usize
        +line_text(line_no) Option~str~
        +line_col(offset) LineCol
    }
    class SourceMap {
        +new()$ SourceMap
        +add(name, text) SourceId
        +get(id) Option~SourceFile~
    }
    SourceMap o-- SourceFile
    SourceFile --> SourceId
    SourceFile ..> Span
    SourceFile ..> LineCol

    %% === token ===
    class Token {
        +TokenKind kind
        +Span span
        +new(kind, span)$ Token
        +is_eof() bool
    }
    class TokenKind {
        <<enum>>
        +keyword_from_str(word)$ Option~TokenKind~
        +is_command_terminator() bool
    }
    class DoubleQuotePart {
        <<enum>>
        Text(String)
        Var(name, span)
        CmdSubst(raw, span)
    }
    Token *-- TokenKind
    Token *-- Span
    TokenKind *-- DoubleQuotePart

    %% === lexer ===
    class LexerMode {
        <<enum>>
        Strict
        Lossy
    }
    class LexerError {
        +String message
        +Span span
        +new(message, span)$ LexerError
    }
    class Lexer {
        +new(input, mode)$ Lexer
        +errors() LexerError[]
        +next_token() Token
        +tokenize_all() Result~Vec~Token~, Vec~LexerError~~
        +tokenize_lossy_all() Vec~Token~
    }
    Lexer --> LexerMode
    Lexer ..> Token
    Lexer ..> LexerError

    %% === ast ===
    class Program {
        +Vec~Stmt~ stmts
        +Span span
        +span() Span
    }
    class Block {
        +Vec~Stmt~ stmts
        +Span span
        +span() Span
    }
    class Assignment {
        +String name
        +WordExpr value
        +Span span
        +span() Span
    }
    class WordExpr {
        +Vec~WordPart~ parts
        +Span span
        +literal(value, span)$ WordExpr
        +span() Span
        +is_literal() bool
    }
    class WordPart {
        <<enum>>
        Literal(String)
        SingleQuoted(String)
        RawString(String)
        Var(name, span)
        CmdSubst(raw, span)
        GlobPattern(String)
    }
    class Redirect {
        +RedirectKind kind
        +RedirectTarget target
        +Span span
        +span() Span
    }
    class RedirectKind {
        <<enum>>
        Read
        Write
        Append
        WriteErr
        ErrToOut
        WriteAll
    }
    class RedirectTarget {
        <<enum>>
        Path(WordExpr)
        Fd(u32)
    }
    class Stmt {
        <<enum>>
        +span() Span
    }
    class Command {
        +WordExpr name
        +Vec~WordExpr~ args
        +Vec~Redirect~ redirects
        +Vec~Assignment~ env_overrides
        +Span span
        +span() Span
    }
    class Pipeline {
        +Vec~Stmt~ stages
        +Span span
        +span() Span
    }
    class ListStmt {
        +Box~Stmt~ first
        +Vec~ListOp_Stmt~ rest
        +Span span
        +span() Span
    }
    class Expr {
        <<enum>>
        +span() Span
    }
    class Pattern {
        <<enum>>
        +span() Span
    }
    Program *-- Stmt
    Block *-- Stmt
    Stmt *-- Command
    Stmt *-- Pipeline
    Stmt *-- ListStmt
    Stmt *-- Expr
    Command *-- WordExpr
    Command *-- Redirect
    Command *-- Assignment
    Assignment *-- WordExpr
    WordExpr *-- WordPart
    Redirect *-- RedirectKind
    Redirect *-- RedirectTarget
    RedirectTarget *-- WordExpr

    %% === parser ===
    class ParseStatus {
        <<enum>>
        Ok
        Incomplete
        Error
    }
    class ParseResult {
        +Program program
        +Vec~Diagnostic~ diagnostics
        +ParseStatus status
    }
    class Parser {
        +MAX_PARSE_DEPTH = 64$
        +new(tokens)$ Parser
        +parse_program() ParseResult
    }
    Parser ..> Token
    Parser ..> ParseResult
    ParseResult *-- Program
    ParseResult *-- Diagnostic
    ParseResult *-- ParseStatus

    %% === diagnostics ===
    class Severity {
        <<enum>>
        Error
        Warning
        Note
        +as_str() str
    }
    class DiagnosticCode {
        <<enum>>
        E0101 UnterminatedString
        E0102 UnexpectedToken
        E0103 MaxDepthExceeded
        E0104 EmptyPipeline
        E0105 InvalidRedirect
        E0106 InvalidSubstitution
        E0107 UnexpectedEof
        E0108 InvalidNumber
        E0109 InvalidSyntax
        +as_str() str
        +default_hint() str
    }
    class DiagnosticLabel {
        +Span span
        +String message
    }
    class Diagnostic {
        +DiagnosticCode code
        +Severity severity
        +String message
        +Span span
        +Vec~DiagnosticLabel~ labels
        +Option~String~ hint
        +error(code, message, span)$ Diagnostic
        +warning(code, message, span)$ Diagnostic
        +with_label(span, message) Diagnostic
        +with_hint(hint) Diagnostic
    }
    class HintProvider {
        <<trait>>
        +hint_for(code) Option~String~
    }
    class DefaultHintProvider {
        +hint_for(code) Option~String~
    }
    Diagnostic *-- DiagnosticCode
    Diagnostic *-- Severity
    Diagnostic *-- DiagnosticLabel
    Diagnostic *-- Span
    HintProvider <|.. DefaultHintProvider
    HintProvider ..> DiagnosticCode
```

## Классы и типы `dimash-eval`

```mermaid
classDiagram
    %% === value ===
    class EvalValue {
        <<enum>>
        Null
        Bool(bool)
        Int(i64)
        Float(f64)
        Str(String)
        List(Vec~EvalValue~)
        Map(BTreeMap~String_EvalValue~)
        +type_name() str
        +is_truthy() bool
        +to_arg_string() String
        +to_exit_code() i32
    }

    %% === error ===
    class EvalErrorCode {
        <<enum>>
        E0201 CommandFailed
        E0202 UndefinedVariable
        E0203 TypeMismatch
        E0204 DivisionByZero
        E0205 IntegerOverflow
        E0206 IndexOutOfBounds
        E0207 MaxCallDepthExceeded
        E0208 MaxAliasDepthExceeded
        E0209 AliasCycleDetected
        E0210 ArityMismatch
        E0211 UndefinedFunction
        E0212 SubstLimitExceeded
        E0213 HookAborted
        E0214 InvalidControlFlow
        +as_str() str
        +default_hint() str
    }
    class EvalError {
        +EvalErrorCode code
        +EvalErrorKind kind
        +String message
        +Span span
        +i32 exit_code
        +Vec~StackFrame~ stack_trace
        +to_value() EvalValue
    }
    EvalError *-- EvalErrorCode
    EvalError ..> EvalValue

    %% === hooks ===
    class EvalHooks {
        <<trait>>
        +on_eval_start(stmt_kind, span) Result
        +on_eval_error(error)
        +on_var_missing(name, span) Option~EvalValue~
        +strict_errors_override() Option~bool~
        +call_external_fn(name, args, span) Option~Result~
    }
    class NoopEvalHooks
    EvalHooks <|.. NoopEvalHooks

    %% === scope / alias / func ===
    class ScopeStack {
        +new()$ ScopeStack
        +push_frame()
        +pop_frame() bool
        +define_local(name, val)
        +export(name, val)
        +unset(name) bool
        +get(name) Option~EvalValue~
        +env_snapshot() BTreeMap
        +env_diff(before, after)$ EnvDiff
    }
    class AliasTable {
        +MAX_ALIAS_DEPTH = 16$
        +set(name, expansion)
        +expand(name, max_depth, span) Result~String~
    }
    class FunctionTable {
        +register(def)
        +get(name) Option~FunctionDef~
    }
    class CallDepthGuard {
        +MAX_CALL_DEPTH = 64$
        +enter(name, span) Result
        +exit()
    }

    %% === executor ===
    class CommandExecutor {
        <<trait>>
        +execute(req) Result~CommandOutput~
        +execute_pipeline(stages) Result~CommandOutput~
        +execute_legacy_sh(script, args, env, cwd, span) Result~CommandOutput~
    }
    class CommandRequest {
        +String name
        +Vec~String~ args
        +Vec~EnvPair~ env
        +Vec~RedirectSpec~ redirects
        +bool background
        +bool capture_stdout
        +Span span
    }
    class CommandOutput {
        +i32 exit_code
        +Vec~u8~ stdout
        +Vec~u8~ stderr
    }
    CommandExecutor ..> CommandRequest
    CommandExecutor ..> CommandOutput

    %% === control ===
    class EvalConfig {
        +bool strict_errors
        +usize max_call_depth
        +usize max_alias_depth
        +usize max_subst_bytes
        +bool unset_var_is_error
    }
    class Evaluator {
        +ScopeStack scope
        +AliasTable aliases
        +FunctionTable functions
        +E executor
        +H hooks
        +EvalConfig config
        +i32 last_exit_code
        +eval_program(program) Result~EvalValue~
        +eval_block(block) Result~ControlFlow~
        +eval_stmt(stmt) Result~ControlFlow~
        +call_function(name, args, span) Result~EvalValue~
        +eval_expr_in(expr) Result~EvalValue~
    }
    Evaluator *-- ScopeStack
    Evaluator *-- AliasTable
    Evaluator *-- FunctionTable
    Evaluator *-- CallDepthGuard
    Evaluator *-- EvalConfig
    Evaluator --> CommandExecutor
    Evaluator --> EvalHooks
    Evaluator ..> EvalError
    Evaluator ..> EvalValue
```

## Классы и модули `dimash-runtime`

```mermaid
classDiagram
    class OwnedFd {
        -i32 0
        +from_raw(fd)$ Result~OwnedFd~
        +pipe_cloexec()$ Result~OwnedFd_OwnedFd~
        +open_cloexec(path, flags, mode)$ Result~OwnedFd~
        +try_clone() Result~OwnedFd~
        +read_eintr(buf) Result~usize~
        +write_all_epipe(data) Result~bool~
    }
    class FdRestoreGuard {
        -Vec saved
        +apply_redirects(redirects)$ Result~FdRestoreGuard~
        +save_and_dup(target, replacement)$ Result~FdRestoreGuard~
        +restore()
    }
    class PathCache {
        +resolve(name, path_var) Result~PathBuf~
        +clear()
        +contains(name) bool
    }
    class SignalController {
        +install_shell_handlers() Result
        +restore_child_defaults()$
        +query_winsize(fd)$ Result~Winsize~
        +send_signal(pid, sig)$ Result
        +send_group_signal(pgid, sig)$ Result
    }
    class SignalFlags {
        +take_sigint()$ bool
        +take_sigchld()$ bool
        +take_sigwinch()$ bool
        +clear_all()$
    }
    class JobState {
        <<enum>>
        Running
        Stopped
        Done(i32)
    }
    class Job {
        +JobId id
        +i32 pgid
        +JobState state
        +String command
        +Vec~i32~ pids
        +bool background
        +format_line() String
    }
    class JobTable {
        +add(pgid, pids, cmd, bg, state) JobId
        +reap_background() Vec~Job~
        +resume_fg(id) Result~i32~
        +resume_bg(id) Result~i32~
        +prune_done() Vec~Job~
    }
    class TtyGuard {
        +acquire(tty_fd, shell_pgid, target_pgid)$ Result~TtyGuard~
        +save_termios() Result
        +restore()
    }
    class RuntimeHooks {
        <<trait>>
        +preexec(ctx) Result
        +postexec(ctx)
        +on_cd(old_cwd, new_cwd)
        +has_custom_builtin(name) bool
        +call_custom_builtin(name, args) Option~Result~
    }
    class NoopRuntimeHooks
    class BuiltinRegistry {
        +new()$ BuiltinRegistry
        +is_builtin(name) bool
        +execute(name, args, ctx) Option~Result~
    }
    class MetaPorts {
        <<trait>>
        +run_history(args, out) Result~i32~
        +run_guard(args, out) Result~i32~
        +run_report(args, out) Result~i32~
        +run_context(args, out) Result~i32~
    }
    Job *-- JobState
    JobTable o-- Job
    RuntimeHooks <|.. NoopRuntimeHooks
    BuiltinRegistry --> RuntimeHooks
    BuiltinRegistry --> MetaPorts
    BuiltinRegistry --> JobTable
    BuiltinRegistry --> PathCache
    FdRestoreGuard o-- OwnedFd
```

## Классы и модули `dimash-data`

```mermaid
classDiagram
    class DataValue {
        <<enum>>
        Null
        Bool(bool)
        Int(i64)
        Float(f64)
        String(String)
        Bytes(Vec~u8~)
        List(Vec~DataValue~)
        Record(Vec~String_DataValue~)
        Table(TableData)
        +type_name() str
        +get_path(path) Option~DataValue~
        +record_get(key) Option~DataValue~
        +record_insert(key, val) bool
        +display_scalar() String
    }
    class TableData {
        +Vec~String~ columns
        +Vec~Vec~DataValue~~ rows
        +empty(columns)$ TableData
        +to_records() Vec~DataValue~
        +from_records(records)$ TableData
    }
    class DataErrorCode {
        <<enum>>
        E0401 InvalidJson
        E0402 JsonDepthExceeded
        E0403 InvalidUtf8
        E0404 NonFiniteFloat
        E0405 InvalidPredicate
        E0406 TypeMismatch
        E0407 InvalidArgument
        E0408 LimitExceeded
        E0409 Io
        E0410 HookError
    }
    class DataError {
        +DataErrorCode code
        +DataErrorKind kind
        +String message
        +Option~usize~ offset
    }
    class Predicate {
        <<enum>>
        Compare
        IsNull
        NotNull
        Exists
        And
        Or
        Not
    }
    class SortKey {
        +String field
        +bool desc
    }
    class DataStream {
        <<enum>>
        Bytes(Read)
        Value(DataValue)
    }
    class StreamLimits {
        +usize max_bytes
        +usize max_items
        +check_bytes(len) Result
        +check_items(count) Result
    }
    class BridgeFormat {
        <<enum>>
        Jsonl
        Table
    }
    class BridgeWriteStatus {
        <<enum>>
        Completed
        BrokenPipe
    }
    class DataOperator {
        <<trait>>
        +name() str
        +apply(input, args) Result~DataValue~
    }
    class TableFormatter {
        <<trait>>
        +format_table(value) Result~String~
    }
    class DefaultTableFormatter {
        -TableStyle style
        +format_table(value) Result~String~
    }
    class DataHooks {
        <<trait>>
        +on_custom_operator(name, input, args) Option~Result~
        +custom_comparator(left, right) Option~Ordering~
        +table_formatter() Option~TableFormatter~
        +default_bridge_format() BridgeFormat
    }
    class NoopDataHooks
    DataValue *-- TableData
    DataError *-- DataErrorCode
    DataStream *-- DataValue
    TableFormatter <|.. DefaultTableFormatter
    DataHooks <|.. NoopDataHooks
    DataHooks ..> DataOperator
    DataHooks ..> TableFormatter
    DataHooks ..> BridgeFormat
```

## Классы и модули `dimash-context`

```mermaid
classDiagram
    class ContextErrorCode {
        <<enum>>
        E0501–E0508
    }
    class ContextProfile {
        +String id
        +String name
        +Option~PathBuf~ root
        +bool is_prod
        +Vec~String~ env_tags
        +GuardMode guard_mode
        +ProfileSource source
    }
    class ContextManager {
        +resolve(layers) ContextProfile
        +format_summary(profile) String
    }
    class TrustStore {
        +load(path)$ Result~TrustStore~
        +allow(path) Result~TrustEntry~
        +revoke(path) bool
        +list() Vec~TrustEntry~
        +check(path) Result~TrustDecision~
        +save() Result
    }
    class GuardMode {
        <<enum>>
        Off
        Warn
        Block
    }
    class GuardFinding {
        +String rule_id
        +GuardSeverity severity
        +String message
        +Vec~String~ targets
        +Span span
    }
    class GuardEngine {
        +check_program(program, profile) Vec~GuardFinding~
        +evaluate(program, profile, prompter) Result
    }
    class ConfirmPrompter {
        <<trait>>
        +confirm(findings) bool
    }
    class ContextHooks {
        <<trait>>
    }
    class NoopContextHooks
    ContextProfile *-- GuardMode
    ContextManager ..> ContextProfile
    GuardEngine ..> GuardFinding
    GuardEngine ..> ConfirmPrompter
    ContextHooks <|.. NoopContextHooks
```

## Классы и модули `dimash-history`

```mermaid
classDiagram
    class HistoryErrorCode {
        <<enum>>
        E0601–E0607
    }
    class HistoryEntry {
        +u64 id
        +u64 ts
        +String cmd
        +String cwd
        +i32 exit_code
        +u64 duration_ms
        +String context
        +String host
        +to_jsonl_line() Result~String~
        +from_jsonl_line(line)$ Result~HistoryEntry~
    }
    class HistoryStore {
        +append(entry, hooks) Result~bool~
        +load() Result~LoadReport~
        +rotate_if_needed() Result
    }
    class SearchQuery {
        +Option~String~ prefix
        +Option~String~ substring
        +Option~i32~ exit_code
        +Option~StatusFilter~ status_filter
        +Option~String~ context
        +Option~String~ cwd
        +Option~usize~ limit
    }
    class TailRingBuffer {
        +push(bytes)
        +to_utf8_string() String
    }
    class IncidentSnapshot {
        +u64 id
        +u64 ts
        +String command
        +Vec~String~ args
        +EnvDiff env_diff
        +String stdout_tail
        +String stderr_tail
    }
    class SnapshotStore {
        +save_if_allowed(snap, policy) Result~bool~
        +load_all() Result~SnapshotLoadReport~
        +rotate() Result
    }
    class HistoryHooks {
        <<trait>>
    }
    class NoopHistoryHooks
    HistoryStore ..> HistoryEntry
    SnapshotStore ..> IncidentSnapshot
    HistoryHooks <|.. NoopHistoryHooks
```

## Классы и модули `dimash-line`

```mermaid
classDiagram
    class LineErrorCode {
        <<enum>>
        E0701–E0706
    }
    class TerminalBackend {
        <<trait>>
        +get_termios() Result~RawTermios~
        +set_raw_mode(orig) Result
        +restore_termios(orig) Result
        +winsize() Result~WinSize~
    }
    class RawModeGuard {
        +enter(backend)$ Result~RawModeGuard~
    }
    class KeyDecoder {
        +feed(bytes) Vec~KeyEvent~
    }
    class DiffRenderer {
        +render(prompt, line, cursor) Vec~u8~
    }
    class LineBuffer {
        +insert_char(ch)
        +insert_paste(text)
        +is_incomplete() bool
    }
    class Keymap {
        +handle_key(event, mode) EditorAction
    }
    class Highlighter {
        +highlight(input, profile) Vec~HighlightSpan~
    }
    class CompletionEngine {
        +complete(req, timeout) CompletionResult
    }
    class PromptEngine {
        +render(ctx, timeout) PromptResult
    }
    class HistoryNavigator {
        +prev(entries, prefix) Option~String~
        +next() Option~String~
    }
    class IncrementalSearch {
        +update(entries, query) Vec~HistoryEntry~
    }
    class LineHooks {
        <<trait>>
    }
    class NoopLineHooks
    RawModeGuard --> TerminalBackend
    LineHooks <|.. NoopLineHooks
```
