//! Интеграционные тесты крейта `dimash-data`.
//!
//! Проверяют сквозные сценарии: цепочки операторов (`where`, `select`, `sort`,
//! `take`), round-trip JSON/JSONL, выравнивание таблиц с кириллицей, битый
//! UTF-8, `EPIPE` при записи во внешний закрывающийся поток, лимиты памяти и
//! глубины JSON, а также пользовательские `DataHooks`/`DataOperator`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;
use std::io::{self, Write};

use dimash_data::{
    BridgeFormat, BridgeWriteStatus, DataErrorCode, DataHooks, DataOperator, DataResult,
    DataStream, DataValue, DefaultTableFormatter, MAX_JSON_DEPTH, NoopDataHooks, SortKey,
    StreamLimits, TableData, TableFormatter, TableStyle, bytes_to_string_lossy,
    bytes_to_string_strict, decode_json, decode_json_bytes, decode_jsonl, decode_jsonl_bytes,
    display_width, encode_json_compact, encode_json_pretty, encode_jsonl, op_select, op_sort,
    op_take, op_where, parse_predicate, read_bytes_limited, write_value_bridge,
};

struct BrokenPipeWriter;

impl Write for BrokenPipeWriter {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }
}

struct CountOperator;

impl DataOperator for CountOperator {
    fn name(&self) -> &str {
        "count"
    }

    fn apply(&mut self, input: &DataValue, _args: &[String]) -> DataResult<DataValue> {
        let len = match input {
            DataValue::List(items) => items.len(),
            DataValue::Table(t) => t.rows.len(),
            DataValue::Record(entries) => entries.len(),
            _ => 1,
        };
        Ok(DataValue::Int(len as i64))
    }
}

struct CustomTableFormatter;

impl TableFormatter for CustomTableFormatter {
    fn format_table(&self, value: &DataValue) -> DataResult<String> {
        Ok(format!("CUSTOM:{}", value.type_name()))
    }
}

struct CustomHooks {
    formatter: CustomTableFormatter,
    count_op: CountOperator,
}

impl DataHooks for CustomHooks {
    fn on_custom_operator(
        &mut self,
        name: &str,
        input: &DataValue,
        args: &[String],
    ) -> Option<DataResult<DataValue>> {
        if name == self.count_op.name() {
            Some(self.count_op.apply(input, args))
        } else {
            None
        }
    }

    fn custom_comparator(&mut self, left: &DataValue, right: &DataValue) -> Option<Ordering> {
        match (left, right) {
            (DataValue::Int(a), DataValue::Int(b)) => Some(b.cmp(a)),
            _ => None,
        }
    }

    fn table_formatter(&self) -> Option<&dyn TableFormatter> {
        Some(&self.formatter)
    }

    fn default_bridge_format(&self) -> BridgeFormat {
        BridgeFormat::Table
    }
}

fn sample_users_table() -> DataValue {
    DataValue::Table(TableData::new(
        vec!["id".into(), "name".into(), "score".into()],
        vec![
            vec![
                DataValue::Int(1),
                DataValue::String("Анна".into()),
                DataValue::Int(95),
            ],
            vec![
                DataValue::Int(2),
                DataValue::String("Борис".into()),
                DataValue::Null,
            ],
            vec![
                DataValue::Int(3),
                DataValue::String("Вера".into()),
                DataValue::Float(88.5),
            ],
            vec![
                DataValue::Int(4),
                DataValue::String("Глеб".into()),
                DataValue::Int(100),
            ],
        ],
    ))
}

#[test]
fn pipeline_where_sort_select_take_on_table() {
    let table = sample_users_table();
    let pred = parse_predicate("score >= 88").expect("valid predicate");
    let filtered = op_where(&table, &pred).expect("where ok");
    let sorted = op_sort(&filtered, &SortKey::new("score", true)).expect("sort ok");
    let projected = op_select(&sorted, &["name", "score", "missing"]).expect("select ok");
    let taken = op_take(&projected, 2).expect("take ok");

    let DataValue::Table(result) = taken else {
        panic!("expected table");
    };
    assert_eq!(result.columns, vec!["name", "score", "missing"]);
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[0][0], DataValue::String("Глеб".into()));
    assert_eq!(result.rows[0][2], DataValue::Null);
    assert_eq!(result.rows[1][0], DataValue::String("Анна".into()));
}

#[test]
fn operators_handle_empty_single_and_mixed_tables() {
    let empty = DataValue::Table(TableData::empty(vec!["a".into(), "b".into()]));
    let pred = parse_predicate("a == 1").expect("valid predicate");
    assert_eq!(op_where(&empty, &pred).expect("where"), empty);
    assert_eq!(
        op_sort(&empty, &SortKey::new("a", false)).expect("sort"),
        empty
    );
    assert_eq!(op_take(&empty, 5).expect("take"), empty);

    let single = DataValue::List(vec![DataValue::Record(vec![(
        "nested".into(),
        DataValue::Record(vec![("x".into(), DataValue::Int(7))]),
    )])]);
    let selected = op_select(&single, &["nested.x", "absent"]).expect("select nested");
    let DataValue::List(items) = selected else {
        panic!("expected list");
    };
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].record_get("nested.x"), Some(&DataValue::Int(7)));
    assert_eq!(items[0].record_get("absent"), Some(&DataValue::Null));

    let mixed = DataValue::List(vec![
        DataValue::Record(vec![("k".into(), DataValue::String("z".into()))]),
        DataValue::Record(vec![("k".into(), DataValue::Null)]),
        DataValue::Record(vec![("k".into(), DataValue::Int(10))]),
    ]);
    let sorted = op_sort(&mixed, &SortKey::new("k", false)).expect("sort mixed");
    let DataValue::List(rows) = sorted else {
        panic!("expected list");
    };
    assert_eq!(rows[0].get_path("k"), Some(&DataValue::Null));
    assert_eq!(rows[1].get_path("k"), Some(&DataValue::Int(10)));
    assert_eq!(rows[2].get_path("k"), Some(&DataValue::String("z".into())));

    let err = op_take(&mixed, -1).expect_err("negative take must fail");
    assert_eq!(err.code, DataErrorCode::InvalidArgument);
}

#[test]
fn round_trip_json_compact_pretty_and_jsonl() {
    let original = DataValue::Record(vec![
        ("first".into(), DataValue::String("привет \"мир\"".into())),
        ("second".into(), DataValue::Int(42)),
        (
            "third".into(),
            DataValue::List(vec![DataValue::Bool(true), DataValue::Null]),
        ),
    ]);

    let compact = encode_json_compact(&original).expect("compact json");
    let decoded = decode_json(&compact).expect("decode compact");
    assert_eq!(decoded, original);

    let pretty = encode_json_pretty(&original).expect("pretty json");
    assert!(pretty.contains('\n'));
    assert_eq!(decode_json(&pretty).expect("decode pretty"), original);

    let table = sample_users_table();
    let jsonl = encode_jsonl(&table).expect("jsonl");
    let rows = decode_jsonl(&jsonl).expect("decode jsonl");
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows[0].get_path("name"),
        Some(&DataValue::String("Анна".into()))
    );
    assert_eq!(rows[1].get_path("score"), Some(&DataValue::Null));
}

#[test]
fn table_formatter_aligns_cyrillic_and_truncates() {
    let style = TableStyle {
        max_col_width: 8,
        ..TableStyle::default()
    };
    let formatter = DefaultTableFormatter::new(style);
    let table = DataValue::Table(TableData::new(
        vec!["имя".into(), "описание".into()],
        vec![
            vec![
                DataValue::String("Алиса".into()),
                DataValue::String("очень длинная строка".into()),
            ],
            vec![DataValue::String("Боб".into())],
        ],
    ));

    let rendered = formatter.format_table(&table).expect("table format");
    let lines: Vec<&str> = rendered.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(display_width(lines[0]), display_width(lines[2]));
    assert_eq!(display_width(lines[2]), display_width(lines[3]));
    assert!(lines[2].contains('…'));
    assert!(lines[3].contains("null"));
}

#[test]
fn invalid_utf8_is_handled_strictly_and_lossily() {
    let bad = b"{\"k\":\"\xff\xfe\"}";
    let err = decode_json_bytes(bad, true).expect_err("strict utf-8 must fail");
    assert_eq!(err.code, DataErrorCode::InvalidUtf8);

    let decoded = decode_json_bytes(bad, false).expect("lossy utf-8 succeeds");
    let val = decoded
        .get_path("k")
        .and_then(DataValue::as_str)
        .expect("string");
    assert!(val.contains('\u{FFFD}'));

    assert!(bytes_to_string_strict(b"\xff").is_err());
    assert!(bytes_to_string_lossy(b"\xff").contains('\u{FFFD}'));
    assert!(decode_jsonl_bytes(b"{\"a\":1}\n\xff\n", true).is_err());
}

#[test]
fn bridge_handles_epipe_and_formats_cleanly() {
    let table = sample_users_table();
    let formatter = DefaultTableFormatter::default();

    let mut out = Vec::new();
    let status = write_value_bridge(&table, BridgeFormat::Jsonl, &mut out, &formatter)
        .expect("jsonl bridge ok");
    assert_eq!(status, BridgeWriteStatus::Completed);
    assert_eq!(String::from_utf8(out).expect("utf8").lines().count(), 4);

    let mut pipe = BrokenPipeWriter;
    let status_jsonl = write_value_bridge(&table, BridgeFormat::Jsonl, &mut pipe, &formatter)
        .expect("epipe must not error");
    assert_eq!(status_jsonl, BridgeWriteStatus::BrokenPipe);

    let status_table = write_value_bridge(&table, BridgeFormat::Table, &mut pipe, &formatter)
        .expect("epipe must not error");
    assert_eq!(status_table, BridgeWriteStatus::BrokenPipe);
}

#[test]
fn enforces_stream_limits_and_json_depth_limit() {
    let data = vec![b'x'; 128];
    let mut reader = io::Cursor::new(data);
    let err = read_bytes_limited(&mut reader, 64).expect_err("exceeds buffer limit");
    assert_eq!(err.code, DataErrorCode::LimitExceeded);

    let limits = StreamLimits::new(10, 2);
    assert!(limits.check_bytes(10).is_ok());
    assert!(limits.check_bytes(11).is_err());
    assert!(limits.check_items(3).is_err());

    let deep = format!(
        "{}1{}",
        "[".repeat(MAX_JSON_DEPTH + 1),
        "]".repeat(MAX_JSON_DEPTH + 1)
    );
    let err = decode_json(&deep).expect_err("depth limit must trigger");
    assert_eq!(err.code, DataErrorCode::JsonDepthExceeded);
}

#[test]
fn data_stream_and_custom_hooks_work_together() {
    let stream = DataStream::from_value(sample_users_table());
    assert!(stream.is_value());
    let val = stream.into_value().expect("value");

    let mut hooks = CustomHooks {
        formatter: CustomTableFormatter,
        count_op: CountOperator,
    };
    let count = hooks
        .on_custom_operator("count", &val, &[])
        .expect("registered")
        .expect("ok");
    assert_eq!(count, DataValue::Int(4));
    assert_eq!(
        hooks.custom_comparator(&DataValue::Int(1), &DataValue::Int(2)),
        Some(Ordering::Greater)
    );
    assert_eq!(hooks.default_bridge_format(), BridgeFormat::Table);
    let rendered = hooks
        .table_formatter()
        .expect("formatter")
        .format_table(&val)
        .expect("format");
    assert_eq!(rendered, "CUSTOM:table");

    let noop = NoopDataHooks;
    assert_eq!(noop.default_bridge_format(), BridgeFormat::Jsonl);
}
