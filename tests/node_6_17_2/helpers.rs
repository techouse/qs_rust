use qs_rust::{DecodeOptions, EncodeOptions, Value, decode, encode};
use serde_json::{Value as Json, json};

pub(crate) fn to_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(flag) => Json::Bool(*flag),
        Value::I64(number) => json!(number),
        Value::U64(number) => json!(number),
        Value::F64(number) => json!(number),
        Value::String(text) => Json::String(text.clone()),
        Value::Array(items) => Json::Array(items.iter().map(to_json).collect()),
        Value::Object(entries) => Json::Object(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), to_json(value)))
                .collect(),
        ),
        other => Json::String(format!("{other:?}")),
    }
}

#[track_caller]
pub(crate) fn assert_decodes(query: &str, options: &DecodeOptions, expected: Json) {
    let actual = decode(query, options)
        .unwrap_or_else(|error| panic!("decode({query:?}) failed unexpectedly: {error:?}"));
    assert_eq!(
        to_json(&Value::Object(actual)),
        expected,
        "decode({query:?})"
    );
}

pub(crate) fn to_value(json: &Json) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(flag) => Value::Bool(*flag),
        Json::Number(number) => number.as_i64().map_or_else(
            || Value::F64(number.as_f64().expect("a finite number")),
            Value::I64,
        ),
        Json::String(text) => Value::String(text.clone()),
        Json::Array(items) => Value::Array(items.iter().map(to_value).collect()),
        Json::Object(entries) => Value::Object(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), to_value(value)))
                .collect(),
        ),
    }
}

#[track_caller]
pub(crate) fn assert_encodes(value: Json, options: &EncodeOptions, expected: &str) {
    let actual = encode(&to_value(&value), options)
        .unwrap_or_else(|error| panic!("encode({value}) failed unexpectedly: {error:?}"));
    assert_eq!(actual, expected, "encode({value})");
}

#[track_caller]
pub(crate) fn assert_list_limit_error(query: &str, options: &DecodeOptions) {
    match decode(query, options) {
        Err(error) => assert!(
            error.is_list_limit_exceeded(),
            "decode({query:?}) failed with {error:?}"
        ),
        Ok(value) => panic!("decode({query:?}) should exceed the list limit, got {value:?}"),
    }
}
