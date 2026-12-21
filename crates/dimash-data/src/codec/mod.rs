//! Нативные кодеки `dimash-data`: UTF-8, ширина Unicode, JSON, JSONL и таблицы.
//!
//! Модуль реализован целиком на `std` без внешних зависимостей (`serde`,
//! `serde_json`, `unicode-width`) и гарантирует детерминированный порядок
//! ключей в `Record`, защиту от глубокой рекурсии и корректное выравнивание
//! кириллицы/Unicode в таблицах.

pub mod json_decode;
pub mod json_encode;
pub mod jsonl;
pub mod table;
pub mod unicode_width;
pub mod utf8;

pub use json_decode::{MAX_JSON_DEPTH, decode_json, decode_json_bytes};
pub use json_encode::{encode_json_compact, encode_json_pretty};
pub use jsonl::{decode_jsonl, decode_jsonl_bytes, encode_jsonl, encode_jsonl_to_writer};
pub use table::{DefaultTableFormatter, TableStyle};
pub use unicode_width::{display_width, pad_to_width, truncate_to_width};
pub use utf8::{bytes_to_string_lossy, bytes_to_string_strict};
