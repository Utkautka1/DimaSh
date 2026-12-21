# Синтаксический крейт `dimash-syntax`

Документ описывает **реально реализованный** крейт [`crates/dimash-syntax`](../../crates/dimash-syntax) — полный конвейер от исходного текста команды или скрипта до строго типизированного AST и человекочитаемой диагностики с позициями `line:col`.

Документ предназначен как для разработчиков, так и для ИИ-агентов: каждое имя типа, метода, константы, кода ошибки и пути файла сверено с текущим исходным кодом.

---

## 1. Назначение и границы крейта

`dimash-syntax` реализует лексический и синтаксический анализ командного языка `dimash`, не выполняя команд, не обращаясь к файловой системе и не раскрывая переменные окружения.

| Характеристика | Значение |
| --- | --- |
| **Зависимости** | **0** внешних crate'ов (только Rust `std`) |
| **Политика `unsafe`** | `#![forbid(unsafe_code)]` в [`src/lib.rs`](../../crates/dimash-syntax/src/lib.rs) |
| **Политика паник** | **0** `unwrap()` / `expect()` / `panic!()` / `unimplemented!()` / `dbg!()` (workspace lints `deny`) |
| **Rust edition / MSRV** | `edition = "2024"`, `rust-version = "1.85"` |
| **Глубина рекурсии** | Явный лимит `MAX_PARSE_DEPTH = 64` |
| **Ключевой инвариант** | Сохранение различия между кавыченным, некавыченным, raw-текстом, подстановками и glob-шаблонами (никакого неявного word splitting и неожиданного globbing) |
| **Точка расширения Lua** | `diagnostics::HintProvider` (без зависимости от `dimash-lua`) |

### Конвейер обработки

```mermaid
flowchart LR
    Src["Исходный текст (&str)"]
    File["SourceFile / SourceMap (байтовые Span, O(log N) LineCol)"]
    LexStrict["Lexer (LexerMode::Strict)"]
    LexLossy["Lexer (LexerMode::Lossy)"]
    Tok["Vec<Token> (TokenKind + Span)"]
    Parse["Parser (recursive descent + Pratt, MAX_PARSE_DEPTH=64)"]
    Res["ParseResult { program, diagnostics, status }"]
    Ast["Program / Stmt / Expr / WordExpr"]
    Diag["Vec<Diagnostic> (E0101..E0109)"]
    Hints["HintProvider (DefaultHintProvider / Lua)"]
    Fmt["format_diagnostic() (UTF-8 ^^^)"]

    Src --> LexStrict --> Tok
    Src --> LexLossy --> Tok
    Src --> File
    Tok --> Parse --> Res
    Res --> Ast
    Res --> Diag
    File --> Fmt
    Diag --> Fmt
    Hints --> Fmt
```

> **Почему `parse_source` использует `LexerMode::Lossy`:** при незакрытой кавычке или `${...}` lossy-лексер оборачивает проблему в `TokenKind::Error(msg)` и продолжает сканировать до `Eof`. Это позволяет парсеру за один проход собрать и диагностику (`E0101` / `E0106`), и корректно выставить `ParseStatus::Incomplete` для многострочного ввода в `dimash-line`.

---

## 2. Карта файлов `crates/dimash-syntax/`

```text
crates/dimash-syntax/
├── Cargo.toml                     # Манифест крейта, [lints] workspace = true, 0 зависимостей
├── src/
│   ├── lib.rs                     # #![forbid(unsafe_code)], pub mod и основные pub use
│   ├── span/
│   │   └── mod.rs                 # SourceId, Span, LineCol, SourceFile, SourceMap + 4 unit-теста
│   ├── token/
│   │   └── mod.rs                 # Token, DoubleQuotePart, TokenKind + 2 unit-теста
│   ├── lexer/
│   │   ├── mod.rs                 # Lexer, LexerMode, LexerError, tokenize, tokenize_lossy
│   │   ├── cursor.rs              # Безопасный UTF-8 Cursor<'a> без сырой индексации
│   │   ├── strings.rs             # Сканирование '...', "...", r'...', r#"..."#, escape и ${}/$()
│   │   ├── word.rs                # Комментарии, $, слова, ключевые слова и glob-классы
│   │   └── tests.rs               # 10 unit-тестов лексера
│   ├── ast/
│   │   ├── mod.rs                 # Program, Block, Assignment и реэкспорты ast::*
│   │   ├── word.rs                # WordPart, WordExpr, RedirectKind, RedirectTarget, Redirect
│   │   ├── stmt.rs                # Command, Pipeline, ListOp, ListStmt, If/For/While/Match/FnDef/Let/Export/TryCatch, Pattern, Stmt
│   │   ├── expr.rs                # UnaryOp, BinaryOp, Expr
│   │   └── tests.rs               # 4 unit-теста AST
│   ├── parser/
│   │   ├── mod.rs                 # MAX_PARSE_DEPTH, ParseStatus, ParseResult, Parser, parse_source
│   │   ├── stmt.rs                # Списки (; && || &), блоки и управляющие конструкции
│   │   ├── pipeline.rs            # Конвейеры `|` и диагностика E0104 EmptyPipeline
│   │   ├── command.rs             # Простые команды, env_overrides KEY=VAL и редиректы (E0105)
│   │   ├── word.rs                # Склейка примыкающих токенов в WordExpr и сборка $(...)
│   │   ├── expr.rs                # Pratt-парсер выражений, литералы списков/записей, вызовы/индексы
│   │   └── tests.rs               # 5 unit-тестов парсера
│   └── diagnostics/
│       ├── mod.rs                 # Severity, DiagnosticLabel, Diagnostic, HintProvider, DefaultHintProvider
│       ├── codes.rs               # DiagnosticCode (E0101–E0109), as_str(), default_hint()
│       ├── format.rs              # format_diagnostic() с UTF-8 выравниванием ^^^
│       └── tests.rs               # 5 unit-тестов диагностики
└── tests/
    └── syntax_integration.rs      # 8 интеграционных тестов полного конвейера
```

### Публичные реэкспорты из `src/lib.rs`

- **AST:** `Assignment`, `Block`, `Command`, `Expr`, `FnDef`, `ForStmt`, `IfStmt`, `ListOp`, `ListStmt`, `MatchArm`, `MatchStmt`, `Pattern`, `Pipeline`, `Program`, `Redirect`, `RedirectKind`, `RedirectTarget`, `Stmt`, `TryCatchStmt`, `WhileStmt`, `WordExpr`, `WordPart`.
- **Диагностика:** `Diagnostic`, `DiagnosticCode`, `HintProvider`, `Severity`, `format_diagnostic`.
- **Лексер:** `Lexer`, `LexerMode`, `tokenize`, `tokenize_lossy`.
- **Парсер:** `MAX_PARSE_DEPTH`, `ParseResult`, `ParseStatus`, `Parser`, `parse_source`.
- **Позиции:** `LineCol`, `SourceFile`, `SourceId`, `SourceMap`, `Span`.
- **Токены:** `Token`, `TokenKind`.

Типы, доступные через подмодули (не продублированы в корне `lib.rs`):
- `dimash_syntax::lexer::LexerError`
- `dimash_syntax::token::DoubleQuotePart`
- `dimash_syntax::ast::{BinaryOp, UnaryOp, LetStmt, ExportStmt}`
- `dimash_syntax::diagnostics::{DefaultHintProvider, DiagnosticLabel}`

---

## 3. Подробное описание модулей

### 3.1. `span` — позиции и карта исходников

Файл: [`src/span/mod.rs`](../../crates/dimash-syntax/src/span/mod.rs).

Хранит **байтовые** полуоткрытые диапазоны `[start, end)`, чтобы:
- срезы `&source[span.start..span.end]` работали за `O(1)`;
- соседние узлы объединялись за `O(1)` через `Span::merge`;
- `line_col()` не сканировал файл повторно, а использовал бинарный поиск по предвычисленному `line_starts` за `O(log N)`.

| Тип | Ключевые поля / методы | Особенности |
| --- | --- | --- |
| `SourceId(pub u32)` | `Copy`, `Eq`, `Ord`, `Hash` | Идентификатор файла внутри `SourceMap` |
| `Span` | `start: usize`, `end: usize`; `new`, `empty`, `merge`, `len`, `is_empty` | `Span::new(a, b)` нормализует порядок (`start <= end`) |
| `LineCol` | `line: u32`, `col: u32`; `Display` → `"{line}:{col}"` | 1-indexed строки и **UTF-8 символьные** колонки (корректно для кириллицы и эмодзи) |
| `SourceFile` | `new`, `id`, `name`, `text`, `slice`, `line_count`, `line_text`, `line_col` | Поддерживает LF и CRLF; `clamp_to_char_boundary` защищает от паник при смещении в середину UTF-8 символа |
| `SourceMap` | `new`, `add`, `get` | Реестр исходных файлов для совместного использования между крейтами |

---

### 3.2. `token` — лексическая модель

Файл: [`src/token/mod.rs`](../../crates/dimash-syntax/src/token/mod.rs).

Токены сохраняют форму кавычек и структуру интерполяции, чтобы парсер и будущая подсветка в `dimash-line` различали `'a b'`, `"a $b"`, `r'...'` и обычные слова.

- `Token { kind: TokenKind, span: Span }` (методы `new`, `is_eof`).
- `DoubleQuotePart`:
  - `Text(String)` — декодированный буквальный фрагмент;
  - `Var { name: String, span: Span }` — `$name` или `${name}` внутри `"..."`;
  - `CmdSubst { raw: String, span: Span }` — `$(...)` внутри `"..."`.
- `TokenKind::keyword_from_str(&str) -> Option<TokenKind>` — распознаёт **19** зарезервированных слов:
  `if`, `else`, `for`, `in`, `while`, `match`, `fn`, `let`, `export`, `try`, `catch`, `or`, `and`, `not`, `return`, `break`, `continue`, `true`, `false`.
- `TokenKind::is_command_terminator(&self) -> bool` — `true` для `Newline`, `Semicolon`, `Pipe`, `AndAnd`, `OrOr`, `Amp`, `RBrace`, `RParen`, `Eof`.

#### Группы `TokenKind`

| Группа | Варианты |
| --- | --- |
| Слова и строки | `Word(String)`, `Glob(String)`, `SingleQuoted(String)`, `DoubleQuoted(Vec<DoubleQuotePart>)`, `RawString(String)` |
| Подстановки и скобки | `Var(String)`, `DollarLParen`, `Dollar`, `LParen`, `RParen`, `LBracket`, `RBracket`, `LBrace`, `RBrace` |
| Композиция и редиректы | `Pipe` (`\|`), `Semicolon` (`;`), `AndAnd` (`&&`), `OrOr` (`\|\|`), `Amp` (`&`), `Gt` (`>`), `GtGt` (`>>`), `Lt` (`<`), `TwoGt` (`2>`), `TwoGtAmpOne` (`2>&1`), `AmpGt` (`&>`) |
| Операторы и пунктуация | `Eq` (`=`), `FatArrow` (`=>`), `Comma` (`,`), `Colon` (`:`), `Plus` (`+`), `Minus` (`-`), `Star` (`*`), `Slash` (`/`), `Percent` (`%`), `EqEq` (`==`), `BangEq` (`!=`), `LtEq` (`<=`), `GtEq` (`>=`) |
| Ключевые слова | `If`, `Else`, `For`, `In`, `While`, `Match`, `Fn`, `Let`, `Export`, `Try`, `Catch`, `Or`, `And`, `Not`, `Return`, `Break`, `Continue`, `True`, `False` |
| Служебные | `Newline`, `Comment(String)`, `Eof`, `Error(String)` |

---

### 3.3. `lexer` — потоковый лексер

Файлы: [`mod.rs`](../../crates/dimash-syntax/src/lexer/mod.rs), [`cursor.rs`](../../crates/dimash-syntax/src/lexer/cursor.rs), [`strings.rs`](../../crates/dimash-syntax/src/lexer/strings.rs), [`word.rs`](../../crates/dimash-syntax/src/lexer/word.rs).

#### Режимы `LexerMode`

| Режим | Входная функция | Поведение при ошибке | Назначение |
| --- | --- | --- | --- |
| `LexerMode::Strict` | `tokenize(input) -> Result<Vec<Token>, Vec<LexerError>>` | Копит ошибки в `errors` и возвращает `Err(Vec<LexerError>)` | Проверка и строгий лексинг |
| `LexerMode::Lossy` | `tokenize_lossy(input) -> Vec<Token>` | Оборачивает ошибку в `TokenKind::Error(message)` и продолжает до `Eof` | Подсветка (`dimash-line`) и `parse_source` |

#### Правила сканирования

1. **Пробелы и переводы строк:** горизонтальные пробелы (`' '`, `'\t'`) пропускаются. `\n`, `\r\n` и одиночный `\r` превращаются в единый токен `TokenKind::Newline`.
2. **Комментарии:** `# ...` читается до `\n` / `\r` (не включая его) и сохраняется в `TokenKind::Comment(String)` для подсветки.
3. **Одинарные кавычки `'...'`:** полностью буквальные, без escape и без интерполяции (`SingleQuoted`). Незакрытая кавычка → `LexerError("незакрытая одинарная кавычка", ...)`.
4. **Двойные кавычки `"..."`:**
   - Escape-последовательности: `\"` → `"`, `\\` → `\`, `\n` → перевод строки, `\t` → табуляция, `\$` → `$`; прочие `\X` сохраняются буквально как `\X`.
   - Подстановки: `$name`, `${name}` → `DoubleQuotePart::Var`; `$(...)` → `DoubleQuotePart::CmdSubst` (учитывает вложенные скобки `(` / `)` и вложенные `'...'` / `"..."` через `skip_nested_quote`).
   - Одиночный `$` (не перед `(` / `{` / `is_ident_start`) добавляется как буквальный символ `$`.
   - Ошибки: незакрытая `"`, незавершённая escape-последовательность, некорректный/незакрытый `${...}`, незакрытый `$(...)`.
5. **Raw-строки (`detect_raw_header`):**
   - `r'...'` и `r"..."` (`hashes == 0`).
   - `r#"..."#`, `r##"..."##`, ... (`hashes > 0` — только с двойными кавычками `"`).
   - Никакой обработки escape и подстановок.
6. **Подстановка `$` вне кавычек (`scan_dollar`):**
   - `$(` → `TokenKind::DollarLParen` (тело собирается парсером, а не лексером).
   - `${name}` → `TokenKind::Var(name)` (только `is_ident_start` + `is_ident_continue`).
   - `$name` → `TokenKind::Var(name)`.
   - Иначе → `TokenKind::Dollar`.
7. **Многосимвольные операторы:** проверяются длинные префиксы раньше коротких: `2>&1`, `2>`, `&&`, `||`, `>>`, `&>`, `==`, `!=`, `<=`, `>=`, `=>`.
8. **Слова и явные glob-паттерны (`scan_word_or_glob`):**
   - Символы `*`, `?` и класс `[...]` вне кавычек помечают токен как `TokenKind::Glob(text)`.
   - В начале токена `starts_with_glob` отличает glob (`*.rs`, `file?.txt`, `a[0-9]b`) от арифметики (`2 * 3`) и списков (`[1, 2]`): перед `]` не должно быть пробелов, переводов строк или `,`.
   - Перед `!=` сканирование слова останавливается, чтобы `a!=b` разбирался как `Word("a")`, `BangEq`, `Word("b")`.
   - Символы `is_word_stop` (`-`, `+`, `/`, `%`, `:`, `,`, `=` и т. д.) завершают `Word`, а в командной позиции парсер склеивает примыкающие токены обратно в одно `WordExpr`.

---

### 3.4. `ast` — типизированное дерево

Файлы: [`mod.rs`](../../crates/dimash-syntax/src/ast/mod.rs), [`word.rs`](../../crates/dimash-syntax/src/ast/word.rs), [`stmt.rs`](../../crates/dimash-syntax/src/ast/stmt.rs), [`expr.rs`](../../crates/dimash-syntax/src/ast/expr.rs).

#### Защита от неявного word splitting и неожиданного globbing

В классических shell строка `"a b"` или результат `$VAR` после подстановки может быть заново разрезан по `IFS` и развёрнут как glob. В `dimash-syntax` аргумент команды — это `WordExpr { parts: Vec<WordPart>, span: Span }`:

| Вариант `WordPart` | Откуда появляется | Можно ли раскрывать glob / резать по пробелам? |
| --- | --- | --- |
| `Literal(String)` | Обычное слово или текстовый фрагмент `"..."` | Нет (буквальный текст; для `"a b"` хранится одним элементом `Literal("a b")`) |
| `SingleQuoted(String)` | `'...'` | Нет |
| `RawString(String)` | `r'...'` / `r#"..."#` | Нет |
| `Var { name, span }` | `$var`, `${var}` (вне или внутри `"..."`) | Нет (подстановка без word splitting) |
| `CmdSubst { raw, span }` | `$(...)` (вне или внутри `"..."`) | Нет (подстановка вывода команды) |
| `GlobPattern(String)` | Только **некавыченные** `*`, `?`, `[...]` | **Да** — явный glob |

Метод `WordExpr::is_literal(&self)` возвращает `true`, только если все части — `Literal`, `SingleQuoted` или `RawString`.

#### Перенаправления (`Redirect`)

| `RedirectKind` | Оператор | `RedirectTarget` |
| --- | --- | --- |
| `Read` | `<` | `Path(WordExpr)` |
| `Write` | `>` | `Path(WordExpr)` |
| `Append` | `>>` | `Path(WordExpr)` |
| `WriteErr` | `2>` | `Path(WordExpr)` |
| `ErrToOut` | `2>&1` | `Fd(1)` (цель фиксирована парсером) |
| `WriteAll` | `&>` | `Path(WordExpr)` |

#### Инструкции (`Stmt`)

Все 16 вариантов `Stmt`:
`Command(Command)`, `Pipeline(Pipeline)`, `List(ListStmt)`, `If(IfStmt)`, `For(ForStmt)`, `While(WhileStmt)`, `Match(MatchStmt)`, `FnDef(FnDef)`, `Let(LetStmt)`, `Export(ExportStmt)`, `TryCatch(TryCatchStmt)`, `Return(Option<Expr>, Span)`, `Break(Span)`, `Continue(Span)`, `Background(Box<Stmt>, Span)`, `Expr(Expr)`.

Шаблоны `match` (`Pattern`): `Wildcard`, `Literal { value, span }`, `Binding { name, span }`, `List { items, span }`.

#### Выражения (`Expr`)

Все 13 вариантов `Expr`:
`Int`, `Float`, `Bool`, `Str`, `Null`, `Var`, `Unary`, `Binary`, `List`, `Record`, `Index`, `Call`, `CmdSubst`.

Все узлы (`Program`, `Block`, `Assignment`, `WordExpr`, `Redirect`, `Stmt`, `Pattern`, `MatchArm`, `Expr`) предоставляют метод `.span() -> Span`.

---

### 3.5. `parser` — рекурсивный спуск + Pratt

Файлы: [`mod.rs`](../../crates/dimash-syntax/src/parser/mod.rs), [`stmt.rs`](../../crates/dimash-syntax/src/parser/stmt.rs), [`pipeline.rs`](../../crates/dimash-syntax/src/parser/pipeline.rs), [`command.rs`](../../crates/dimash-syntax/src/parser/command.rs), [`word.rs`](../../crates/dimash-syntax/src/parser/word.rs), [`expr.rs`](../../crates/dimash-syntax/src/parser/expr.rs).

#### EBNF-грамматика (фактически принимаемая парсером)

```ebnf
Program       ::= sep* ( ListStmt sep* )* EOF
sep           ::= NEWLINE | ';' | COMMENT

ListStmt      ::= PipelineStmt ( ( '&&' | '||' | ';' ) NEWLINE* PipelineStmt )* '&'?
PipelineStmt  ::= SingleStmt ( '|' NEWLINE* SingleStmt )*

SingleStmt    ::= IfStmt | ForStmt | WhileStmt | MatchStmt
                | FnDef | LetStmt | ExportStmt | TryCatchStmt
                | ReturnStmt | 'break' | 'continue' | SimpleCommand

IfStmt        ::= 'if' Expr Block ( NEWLINE* 'else' ( 'if' Expr Block | Block ) )*
ForStmt       ::= 'for' IDENT 'in' Expr Block
WhileStmt     ::= 'while' Expr Block
MatchStmt     ::= 'match' Expr '{' ( MatchArm ','? sep* )* '}'
MatchArm      ::= Pattern ( 'if' Expr )? '=>' Block
Pattern       ::= '_' | '[' ( Pattern ( ',' NEWLINE* Pattern )* )? ']' | BINDING | Expr
FnDef         ::= 'fn' IDENT '(' ( IDENT ( ',' NEWLINE* IDENT )* )? ')' Block
LetStmt       ::= 'let' IDENT '=' Expr
ExportStmt    ::= 'export' IDENT ( '=' Word )?
TryCatchStmt  ::= 'try' Block NEWLINE* 'catch' IDENT? Block
ReturnStmt    ::= 'return' Expr?
Block         ::= '{' sep* ( ListStmt sep* )* '}'

SimpleCommand ::= EnvOverride* ( Word ( Word | Redirect )* | Redirect* )
EnvOverride   ::= ENV_NAME '=' Word?          (* без пробела после '=' для непустого значения *)
Redirect      ::= '2>&1' | ( '<' | '>' | '>>' | '2>' | '&>' ) Word
Word          ::= WordFragment+               (* без пробелов между соседними токенами *)

Expr          ::= BinaryExpr
UnaryExpr     ::= ( 'not' | '-' ) UnaryExpr | PostfixExpr
PostfixExpr   ::= PrimaryExpr ( '(' ArgList? ')' | '[' Expr ']' )*
PrimaryExpr   ::= 'true' | 'false' | 'null' | INT | FLOAT | STR | VAR | IDENT
                | '(' Expr ')' | '[' ExprList? ']' | '{' FieldList? '}' | '$(' ... ')'
```

#### Приоритеты бинарных выражений (`peek_binary_op`, левая ассоциативность)

| Приоритет | Токены | `BinaryOp` |
| --- | --- | --- |
| 1 (низший) | `or` | `Or` |
| 2 | `and` | `And` |
| 3 | `==`, `!=` | `Eq`, `Ne` |
| 4 | `<`, `<=`, `>`, `>=` | `Lt`, `Le`, `Gt`, `Ge` |
| 5 | `+`, `-` | `Add`, `Sub` |
| 6 | `*`, `/`, `%` | `Mul`, `Div`, `Mod` |
| Унарные | `not`, `-` | `UnaryOp::Not`, `UnaryOp::Neg` |
| Постфиксные (высший) | `callee(args...)`, `target[index]` | `Expr::Call`, `Expr::Index` |

> **Важная деталь реализации:** в текущей версии `parser/expr.rs` логические операторы внутри выражений — это ключевые слова `or`, `and`, `not` (символы `&&` и `||` разбираются в `parser/stmt.rs` как `ListOp::And` / `ListOp::Or`). Также внутри выражений `DoubleQuoted` склеивается в `Expr::Str` через `flatten_dq_parts` (подстановки `$var` и `$(...)` остаются в тексте строки), тогда как в командной позиции (`parser/word.rs`) они раскладываются на `WordPart::Var` и `WordPart::CmdSubst`.

#### `MAX_PARSE_DEPTH = 64`

Счётчик `depth` увеличивается через `enter_depth(span)` и уменьшается через `leave_depth()` в:
- `parse_block` (`{ ... }`)
- `parse_if_stmt`, `parse_for_stmt`, `parse_while_stmt`, `parse_match_stmt`
- `collect_cmd_subst` (`$(...)`)
- `parse_unary_expr`, `parse_call_postfix`, `parse_index_postfix`, `parse_grouped_expr`, `parse_list_expr`, `parse_record_expr`.

При `self.depth >= MAX_PARSE_DEPTH` эмитится `DiagnosticCode::MaxDepthExceeded` (`E0103`) и возвращается `None`.

#### `ParseStatus` и восстановление после ошибок

| Статус | Когда возвращается |
| --- | --- |
| `ParseStatus::Ok` | Нет ни `has_hard_error`, ни `incomplete`, и `diagnostics` пуст |
| `ParseStatus::Incomplete` | `incomplete == true` и нет жёстких ошибок (незакрытый `{`, `"`, `'`, raw-строка, `$(`, `${`, либо `Eof` в `expect_token`) |
| `ParseStatus::Error` | `has_hard_error == true` (имеет приоритет над `Incomplete`!) или `diagnostics` не пуст |

При сбое в `parse_top_level_stmts`, `parse_block_body` или `parse_match_arms` вызывается `Parser::synchronize()`, который пропускает токены до ближайшего `;`, `\n`, `}` или `Eof`. Благодаря этому за один проход собирается несколько независимых ошибок (проверено тестом `recovers_and_collects_multiple_errors`).

---

### 3.6. `diagnostics` — коды, форматирование и `HintProvider`

Файлы: [`mod.rs`](../../crates/dimash-syntax/src/diagnostics/mod.rs), [`codes.rs`](../../crates/dimash-syntax/src/diagnostics/codes.rs), [`format.rs`](../../crates/dimash-syntax/src/diagnostics/format.rs).

#### Таблица кодов диагностики `DiagnosticCode`

| Код | Вариант enum | `default_hint()` | Где используется сейчас |
| --- | --- | --- | --- |
| `E0101` | `UnterminatedString` | `"add the matching closing quote before end of input"` | `Parser::report_lex_error` для незакрытых `'`, `"`, raw-строк и escape |
| `E0102` | `UnexpectedToken` | `"check the syntax around this token"` | Лишняя `}`, `eat_ident`, `expect_token` (не в `Eof`), невалидный старт выражения |
| `E0103` | `MaxDepthExceeded` | `"simplify or split deeply nested expressions"` | `Parser::enter_depth` при превышении `MAX_PARSE_DEPTH = 64` |
| `E0104` | `EmptyPipeline` | `"provide a command on both sides of '|'"` | `pipeline.rs` для `\| ls` и `ls \|` |
| `E0105` | `InvalidRedirect` | `"specify a valid file path or file descriptor after the redirect"` | `command.rs` при отсутствии цели после `<`, `>`, `>>`, `2>`, `&>` |
| `E0106` | `InvalidSubstitution` | `"ensure variable and command substitutions are properly closed"` | Незакрытые/некорректные `${...}` и `$(...)` |
| `E0107` | `UnexpectedEof` | `"close any open blocks, parentheses, or quotes"` | `expect_token` на `Eof` и незакрытый блок `{` в `finish_block_close` |
| `E0108` | `InvalidNumber` | `"check the numeric literal format and base prefix"` | Зарезервирован (сейчас лексер/парсер его ещё не эмитят) |
| `E0109` | `InvalidSyntax` | `"review the command or statement syntax"` | Запасная категория в `Parser::report_lex_error` |

#### `format_diagnostic(source, diag, hints)`

1. Печатает заголовок: `error[E0101]: <message>` (или `warning`/`note` через `Severity::as_str()`).
2. Печатает позицию: `  --> <name>:<line>:<col>`.
3. Выводит строку исходника и подчёркивание `^^^`, рассчитанное **по UTF-8 символьным колонкам** (`LineCol::col`).
4. Выводит все дополнительные `DiagnosticLabel` (если есть).
5. Выбирает подсказку по строгому приоритету:
   `diag.hint` → `hints.and_then(|p| p.hint_for(diag.code))` → не печатается.

Пример вывода (из `format_diagnostic_renders_header_location_underline_and_default_hint`):

```text
error[E0101]: unterminated string literal
  --> script.dsh:1:6
  |
1 | echo "hello
  |      ^^^^^^
hint: add the matching closing quote before end of input
```

---

## 4. Примеры AST

### Пример 1: команда с `env_overrides`, конвейером, редиректами и списком

Вход: `FOO=bar ls -la | grep foo > out.txt 2>&1 && echo ok || echo fail`

```text
Program
└─ List
   ├─ first: Pipeline
   │  ├─ stages[0]: Command
   │  │  ├─ env_overrides: [Assignment { name: "FOO", value: [Literal("bar")] }]
   │  │  ├─ name: [Literal("ls")]
   │  │  └─ args: [[Literal("-la")]]
   │  └─ stages[1]: Command
   │     ├─ name: [Literal("grep")]
   │     ├─ args: [[Literal("foo")]]
   │     └─ redirects:
   │        ├─ Redirect { kind: Write, target: Path([Literal("out.txt")]) }
   │        └─ Redirect { kind: ErrToOut, target: Fd(1) }
   └─ rest:
      ├─ (ListOp::And, Command { name: "echo", args: ["ok"] })
      └─ (ListOp::Or,  Command { name: "echo", args: ["fail"] })
```

### Пример 2: защита от word splitting

Вход: `echo "a b"`

```text
Command
├─ name: WordExpr { parts: [Literal("echo")] }
└─ args: [
     WordExpr { parts: [Literal("a b")] }   // один аргумент, пробел не разрезает слово
   ]
```

### Пример 3: приоритет выражений

Вход: `let x = 1 + 2 * 3`

```text
Stmt::Let(LetStmt {
  name: "x",
  value: Expr::Binary {
    op: BinaryOp::Add,
    left: Expr::Int { value: 1 },
    right: Expr::Binary {
      op: BinaryOp::Mul,
      left: Expr::Int { value: 2 },
      right: Expr::Int { value: 3 },
    },
  },
})
```

---

## 5. Пошаговые рецепты «Как безопасно изменить `dimash-syntax`»

> **Перед любыми правками:** соблюдайте ограничение ≤ 25 строк на функцию, `#![forbid(unsafe_code)]`, 0 `unwrap()`/`expect()`/`panic!()`, `///`-документацию на каждый новый публичный элемент.

### 5.1. Как добавить новое ключевое слово

1. Добавить вариант в `enum TokenKind` в [`src/token/mod.rs`](../../crates/dimash-syntax/src/token/mod.rs) с `///` doc-комментарием.
2. Добавить ветку в `TokenKind::keyword_from_str`.
3. Если ключевое слово начинает инструкцию — добавить ветку в `Parser::parse_single_stmt` в [`src/parser/stmt.rs`](../../crates/dimash-syntax/src/parser/stmt.rs).
4. Если ключевое слово участвует в выражениях или склеиваемых словах — обновить `src/parser/expr.rs` и/или `word_fragment_kind` + `token_as_word_text` в `src/parser/word.rs`.
5. Добавить проверки в `token/mod.rs::tests`, `lexer/tests.rs` (`lexes_keywords_and_words`) и `parser/tests.rs`.
6. Обновить список ключевых слов в этом документе (`docs/syntax/dimash-syntax.md`).

### 5.2. Как добавить новый оператор или редирект

1. Добавить вариант в `TokenKind` ([`src/token/mod.rs`](../../crates/dimash-syntax/src/token/mod.rs)).
2. В [`src/lexer/mod.rs`](../../crates/dimash-syntax/src/lexer/mod.rs):
   - для многосимвольного оператора добавить `(op, TokenKind::...)` в массив `MULTI` **строго перед** более короткими префиксами;
   - для односимвольного — добавить в `match_single_operator` и при необходимости в `is_word_stop` ([`src/lexer/word.rs`](../../crates/dimash-syntax/src/lexer/word.rs)).
3. Для **редиректа**:
   - добавить вариант в `RedirectKind` ([`src/ast/word.rs`](../../crates/dimash-syntax/src/ast/word.rs));
   - добавить отображение в `redirect_kind_of` ([`src/parser/command.rs`](../../crates/dimash-syntax/src/parser/command.rs)) и, если цель — не путь (как `2>&1`), обработать её в `parse_redirect`.
4. Для **бинарного оператора выражения**:
   - добавить вариант в `BinaryOp` ([`src/ast/expr.rs`](../../crates/dimash-syntax/src/ast/expr.rs));
   - добавить `(op, prec)` в `peek_binary_op` ([`src/parser/expr.rs`](../../crates/dimash-syntax/src/parser/expr.rs)).
5. Обновить `lexes_multi_char_operators` / `lexes_single_operators_and_brackets` и добавить тест парсера (включая негативный кейс для редиректа без цели → `E0105`).
6. Обновить таблицы в `docs/syntax/dimash-syntax.md`.

### 5.3. Как добавить новую конструкцию `Stmt` или `Expr`

1. Описать структуру/вариант в [`src/ast/stmt.rs`](../../crates/dimash-syntax/src/ast/stmt.rs) (или `expr.rs`), реализовать `.span()` и добавить реэкспорт в `src/ast/mod.rs` и `src/lib.rs`.
2. Реализовать разбор в `src/parser/stmt.rs` (или `expr.rs`), декомпозируя логику на функции ≤ 25 строк.
3. Если конструкция может быть вложенной — обязательно обернуть внутренний вызов в `enter_depth(span)` / `leave_depth()` (гарантия соблюдения `MAX_PARSE_DEPTH = 64`).
4. Если конструкция заканчивается закрывающей скобкой/блоком — использовать `expect_token` / `finish_block_close`, чтобы корректно выставлять `ParseStatus::Incomplete`.
5. Добавить тесты в `ast/tests.rs`, `parser/tests.rs` и `tests/syntax_integration.rs` (включая незакрытый ввод и превышение глубины).
6. Обновить `docs/syntax/dimash-syntax.md` и `docs/architecture/uml.md`.

### 5.4. Как добавить новый код диагностики `E01xx`

1. Добавить вариант в `enum DiagnosticCode` ([`src/diagnostics/codes.rs`](../../crates/dimash-syntax/src/diagnostics/codes.rs)) с `///` doc-комментарием.
2. Задать следующий стабильный строковый код в `as_str()` (например, `"E0110"`) и встроенную подсказку в `default_hint()`. Существующие коды `E0101`–`E0109` **не переименовывать**.
3. Эмитить ошибку через `self.emit_error(...)` (жёсткая ошибка) или `self.emit_incomplete(...)` (незавершённый ввод).
4. Добавить тест в `diagnostics/tests.rs` и/или `tests/syntax_integration.rs`.
5. Обновить таблицу кодов в разделе 3.6 этого документа.

### 5.5. Как переопределить подсказку через Lua (`HintProvider`)

`dimash-syntax` не зависит от `dimash-lua` — он определяет trait `HintProvider`:

```rust
use dimash_syntax::{DiagnosticCode, HintProvider, SourceFile, SourceId, format_diagnostic, parse_source};

struct CustomHints;

impl HintProvider for CustomHints {
    fn hint_for(&self, code: DiagnosticCode) -> Option<String> {
        match code {
            DiagnosticCode::EmptyPipeline => {
                Some("укажите команду слева и справа от '|'".to_owned())
            }
            _ => None, // fallback: подсказка не выводится (или можно делегировать в DefaultHintProvider)
        }
    }
}

let src = SourceFile::new(SourceId(0), "input.dsh", "| ls");
let res = parse_source(src.text());
let rendered = format_diagnostic(&src, &res.diagnostics[0], Some(&CustomHints));
```

При подключении `dimash-lua` реализация `LuaHintProvider` живёт в `dimash-lua`, оборачивает вызов Lua-таблицы в таймаут и возвращает `None` при ошибке скрипта, чтобы никогда не скрывать исходную ошибку парсера (см. [`../lua/api.md`](../lua/api.md)).

---

## 6. Как запускать проверки и покрытие тестами

### Команды проверки (те же, что в CI)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p dimash-syntax
RUSTDOCFLAGS="-D warnings" cargo doc -p dimash-syntax --no-deps
```

### Текущее покрытие тестами (38 тестов)

| Модуль / файл тестов | Кол-во | Что проверяет |
| --- | --- | --- |
| `src/span/mod.rs` (`mod tests`) | 4 | Нормализация и `merge` `Span`, LF/CRLF, UTF-8 кириллица и эмодзи, пустой файл и `SourceMap` |
| `src/token/mod.rs` (`mod tests`) | 2 | Распознавание ключевых слов (`keyword_from_str`) и терминаторов (`is_command_terminator`) |
| `src/lexer/tests.rs` | 10 | Многосимвольные и одиночные операторы, ключевые слова, `'...'`/raw/`"..."` с escape и интерполяцией, переменные/комментарии/переводы строк, glob без поломки `[1, 2]` и `2 * 3`, `Strict`-ошибки со спанами, `Lossy`-восстановление, UTF-8 срезы |
| `src/ast/tests.rs` | 4 | `WordExpr::is_literal`, `.span()` для всех вариантов `Expr`, `Stmt` (16 шт.), `Program` и `Pattern` |
| `src/parser/tests.rs` | 5 | Простая команда с флагами, приоритет `1 + 2 * 3`, пустой пайплайн (`E0104`), редиректы (`E0105` и `2>&1`), лимит `MAX_PARSE_DEPTH` (`E0103`) |
| `src/diagnostics/tests.rs` | 5 | `Display` и `default_hint()`, форматирование заголовка/позиции/подчёркивания, UTF-8 выравнивание `^^^`, приоритет явной подсказки и `HintProvider`, многострочные `Span` и метки |
| `tests/syntax_integration.rs` | 8 | Полный конвейер с `env_overrides`/пайпами/редиректами/списками, отсутствие word splitting для `"a b"`, все управляющие конструкции, вложенные `$(...)` и `"$var"`, негативные ошибки, `ParseStatus::Incomplete`, восстановление с несколькими ошибками, `format_diagnostic` с `DefaultHintProvider` и `CustomHints` |
