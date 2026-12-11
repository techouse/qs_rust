//! Regression tests for the behaviour of Node `qs` 6.17.2.
//!
//! Every expectation was recorded from `qs@6.17.2` itself, so none of these tests needs Node at
//! run time. The Node-backed parity suites cover the same ground against the installed fixture.

use qs_rust::{Charset, DecodeOptions, Value, decode};
use serde_json::{Value as Json, json};

fn to_json(value: &Value) -> Json {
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
fn assert_decodes(query: &str, options: &DecodeOptions, expected: Json) {
    let actual = decode(query, options)
        .unwrap_or_else(|error| panic!("decode({query:?}) failed unexpectedly: {error:?}"));
    assert_eq!(
        to_json(&Value::Object(actual)),
        expected,
        "decode({query:?})"
    );
}

mod malformed_escapes {
    use super::*;

    #[test]
    fn a_malformed_percent_escape_leaves_the_whole_value_undecoded() {
        let options = DecodeOptions::new();
        assert_decodes("a=%20%", &options, json!({ "a": "%20%" }));
        assert_decodes("a=%20%zz", &options, json!({ "a": "%20%zz" }));
        assert_decodes("a=%4", &options, json!({ "a": "%4" }));
        assert_decodes("a=%C3%A9%", &options, json!({ "a": "%C3%A9%" }));
        assert_decodes("a=b+c%", &options, json!({ "a": "b c%" }));
        assert_decodes("%zz=1", &options, json!({ "%zz": "1" }));
    }

    #[test]
    fn well_formed_escapes_still_decode() {
        let options = DecodeOptions::new();
        assert_decodes("a=%20%C3%A9", &options, json!({ "a": " é" }));
        // invalid UTF-8 was already left undecoded
        assert_decodes("a=%FF%20", &options, json!({ "a": "%FF%20" }));
    }

    #[test]
    fn latin1_decoding_keeps_decoding_the_escapes_it_can() {
        let options = DecodeOptions::new().with_charset(Charset::Iso88591);
        assert_decodes("a=%20%zz%E9", &options, json!({ "a": " %zzé" }));
    }
}
