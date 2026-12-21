//! Builtin structured-data operators exposed at the CLI composition boundary.

use dimash_data::{
    DataHooks, DataValue, SortKey, decode_json, encode_json_compact, op_select, op_sort, op_take,
    op_where, parse_predicate,
};
use dimash_lua::api::LuaDataHooks;
use dimash_runtime::{RuntimeError, RuntimeErrorKind};

/// Decodes one JSON argument, applies a native or Lua data operator and encodes JSON.
pub fn execute(args: &[String], hooks: &mut Option<LuaDataHooks>) -> Result<String, RuntimeError> {
    let operator = required_arg(
        args,
        0,
        "usage: data <take|where|select|sort|custom> <json> ...",
    )?;
    let json = required_arg(args, 1, "data: JSON argument is required")?;
    let input = decode_json(json).map_err(data_error)?;
    let output = apply_operator(operator, &input, &args[2..], hooks)?;
    encode_json_compact(&output).map_err(data_error)
}

fn apply_operator(
    name: &str,
    input: &DataValue,
    args: &[String],
    hooks: &mut Option<LuaDataHooks>,
) -> Result<DataValue, RuntimeError> {
    match name {
        "take" => apply_take(input, args),
        "where" => apply_where(input, args),
        "select" => apply_select(input, args),
        "sort" => apply_sort(input, args),
        "custom" => apply_custom(input, args, hooks),
        _ => Err(usage_error("unknown data operator")),
    }
}

fn apply_take(input: &DataValue, args: &[String]) -> Result<DataValue, RuntimeError> {
    let count = required_arg(args, 0, "data take <json> <count>")?
        .parse::<i64>()
        .map_err(|_| usage_error("take count must be an integer"))?;
    op_take(input, count).map_err(data_error)
}

fn apply_where(input: &DataValue, args: &[String]) -> Result<DataValue, RuntimeError> {
    let source = required_arg(args, 0, "data where <json> <predicate>")?;
    let predicate = parse_predicate(source).map_err(data_error)?;
    op_where(input, &predicate).map_err(data_error)
}

fn apply_select(input: &DataValue, args: &[String]) -> Result<DataValue, RuntimeError> {
    if args.is_empty() {
        return Err(usage_error("data select <json> <field> ..."));
    }
    let fields = args.iter().map(String::as_str).collect::<Vec<_>>();
    op_select(input, &fields).map_err(data_error)
}

fn apply_sort(input: &DataValue, args: &[String]) -> Result<DataValue, RuntimeError> {
    let field = required_arg(args, 0, "data sort <json> <field> [desc]")?;
    let key = SortKey::new(field, args.get(1).is_some_and(|value| value == "desc"));
    op_sort(input, &key).map_err(data_error)
}

fn apply_custom(
    input: &DataValue,
    args: &[String],
    hooks: &mut Option<LuaDataHooks>,
) -> Result<DataValue, RuntimeError> {
    let name = required_arg(args, 0, "data custom <json> <operator> [args...]")?;
    let Some(hooks) = hooks else {
        return Err(usage_error("Lua data operator requires a loaded config"));
    };
    hooks
        .on_custom_operator(name, input, &args[1..])
        .ok_or_else(|| usage_error("custom data operator is not registered"))?
        .map_err(data_error)
}

fn required_arg<'a>(
    args: &'a [String],
    index: usize,
    message: &str,
) -> Result<&'a str, RuntimeError> {
    args.get(index)
        .map(String::as_str)
        .ok_or_else(|| usage_error(message))
}

fn data_error(error: dimash_data::DataError) -> RuntimeError {
    RuntimeError::new(RuntimeErrorKind::BuiltinError, error.to_string())
}

fn usage_error(message: &str) -> RuntimeError {
    RuntimeError::new(RuntimeErrorKind::BuiltinError, message)
}
