//! Гибридные пайплайны `Bytes`/`Value`, встроенные операторы и нативные кодеки `dimash`.
//!
//! Крейт обеспечивает структурированную обработку данных без внешних зависимостей:
//! - `#![forbid(unsafe_code)]`: полностью безопасный Rust на чистом `std`;
//! - `0` `unwrap()` / `expect()` / `panic!()` в продакшн-коде;
//! - структурированные значения [`DataValue`] (`Record` с сохранением порядка ключей,
//!   `Table` со схемой колонок) и безопасный доступ к вложенным полям `a.b.c`;
//! - нативные JSON/JSONL парсер и сериализатор с лимитом глубины и защитой от битого UTF-8;
//! - форматирование таблиц [`TableFormatter`] с расчётом ширины Unicode/кириллицы;
//! - потоки [`DataStream`] с лимитами буфера против OOM и обработкой `EPIPE`;
//! - расширяемость через trait-хуки [`DataHooks`], [`DataOperator`] и [`TableFormatter`]
//!   без циклической зависимости с `dimash-lua`.

#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod codec;
pub mod error;
pub mod hooks;
pub mod ops;
pub mod predicate;
pub mod stream;
pub mod value;

pub use codec::{
    DefaultTableFormatter, MAX_JSON_DEPTH, TableStyle, bytes_to_string_lossy,
    bytes_to_string_strict, decode_json, decode_json_bytes, decode_jsonl, decode_jsonl_bytes,
    display_width, encode_json_compact, encode_json_pretty, encode_jsonl, encode_jsonl_to_writer,
    pad_to_width, truncate_to_width,
};
pub use error::{DataError, DataErrorCode, DataErrorKind, DataResult};
pub use hooks::{DataHooks, DataOperator, NoopDataHooks, TableFormatter};
pub use ops::{op_select, op_sort, op_take, op_where};
pub use predicate::{CompareOp, Predicate, SortKey, eval_predicate, parse_predicate};
pub use stream::{
    BridgeFormat, BridgeWriteStatus, DEFAULT_MAX_STREAM_BYTES, DEFAULT_MAX_STREAM_ITEMS,
    DataStream, StreamLimits, read_bytes_limited, write_value_bridge,
};
pub use value::{DataValue, TableData, compare_values, get_nested_path};
