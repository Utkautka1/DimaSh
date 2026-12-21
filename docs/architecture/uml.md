# UML проекта `dimash`

Обновлено: 2026-12-21 — добавлена полная диаграмма реализованного крейта `dimash-syntax` и статус планируемых крейтов workspace.

## Компоненты workspace

```mermaid
flowchart LR
    subgraph Implemented["Реализовано (v0.1)"]
        syntax["dimash-syntax<br/>#![forbid(unsafe_code)]<br/>0 внешних crate'ов"]
    end

    subgraph Planned["Запланировано (Roadmap v0.1–v0.5)"]
        eval["dimash-eval (запланирован)"]
        context["dimash-context (запланирован)"]
        data["dimash-data (запланирован)"]
        runtime["dimash-runtime (запланирован)"]
        history["dimash-history (запланирован)"]
        line["dimash-line (запланирован)"]
        lua["dimash-lua (запланирован)"]
        cli["dimash-cli (запланирован)"]
    end

    syntax --> eval
    syntax --> context
    syntax --> data
    syntax --> line
    syntax --> lua
    syntax --> cli

    eval -.-> runtime
    context -.-> runtime
    data -.-> runtime
    context -.-> line
    history -.-> line
    runtime -.-> lua
    eval -.-> lua
    context -.-> lua
    data -.-> lua
    history -.-> lua
    line -.-> lua
    lua -.-> cli
    runtime -.-> cli
```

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
