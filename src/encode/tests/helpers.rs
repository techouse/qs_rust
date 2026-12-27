use std::sync::{Arc, Mutex};

use super::{
    Charset, EncodeOptions, EncodeToken, EncodeTokenEncoder, Format, Ordering, Sorter, Value,
    WhitelistSelector, encode, encode_comma_array, encode_key_only_fragment, encoded_dot_escape,
    escape_dots_in_materialized_path, percent_encode_bytes, percent_encode_latin1,
};
use crate::decode;
use crate::options::{DecodeOptions, ListFormat};

#[test]
fn comma_encode_values_only_keeps_literal_commas_between_encoded_elements() {
    let parts = encode_comma_array(
        &[
            Value::String("a b".to_owned()),
            Value::String("c".to_owned()),
        ],
        &super::KeyPathNode::from_raw("letters"),
        &EncodeOptions::new()
            .with_list_format(ListFormat::Comma)
            .with_encode_values_only(true),
    );
    assert_eq!(parts, vec!["letters=a%20b,c".to_owned()]);
}

#[test]
fn comma_bytes_use_the_configured_charset_when_stringifying() {
    let parts = encode_comma_array(
        &[Value::Bytes(vec![0xE4]), Value::Bytes(vec![0xF6])],
        &super::KeyPathNode::from_raw("letters"),
        &EncodeOptions::new()
            .with_list_format(ListFormat::Comma)
            .with_encode(false)
            .with_charset(Charset::Iso88591),
    );
    assert_eq!(parts, vec!["letters=\u{00E4},\u{00F6}".to_owned()]);
}

#[test]
fn comma_compact_nulls_drops_null_entries_and_omits_all_null_keys() {
    let some = encode(
        &Value::Object(
            [(
                "a".to_owned(),
                Value::Array(vec![
                    Value::String("x".to_owned()),
                    Value::Null,
                    Value::String("y".to_owned()),
                ]),
            )]
            .into(),
        ),
        &EncodeOptions::new()
            .with_list_format(ListFormat::Comma)
            .with_encode(false)
            .with_comma_compact_nulls(true),
    )
    .unwrap();
    assert_eq!(some, "a=x,y");

    let all_null = encode(
        &Value::Object([("a".to_owned(), Value::Array(vec![Value::Null, Value::Null]))].into()),
        &EncodeOptions::new()
            .with_list_format(ListFormat::Comma)
            .with_encode(false)
            .with_comma_compact_nulls(true),
    )
    .unwrap();
    assert_eq!(all_null, "");
}

#[test]
fn comma_arrays_emit_empty_list_suffixes_only_when_allowed() {
    let path = super::KeyPathNode::from_raw("letters");
    let base = EncodeOptions::new()
        .with_encode(false)
        .with_list_format(ListFormat::Comma);

    assert_eq!(encode_comma_array(&[], &path, &base), Vec::<String>::new());
    assert_eq!(
        encode_comma_array(&[], &path, &base.clone().with_allow_empty_lists(true)),
        vec!["letters[]".to_owned()]
    );
}

#[test]
fn comma_arrays_follow_node_null_joining_rules() {
    let path = super::KeyPathNode::from_raw("letters");
    let base = EncodeOptions::new()
        .with_encode(false)
        .with_list_format(ListFormat::Comma);

    assert_eq!(
        encode_comma_array(
            &[Value::Null, Value::String("x".to_owned())],
            &path,
            &base
                .clone()
                .with_skip_nulls(true)
                .with_strict_null_handling(true),
        ),
        vec!["letters=,x".to_owned()]
    );
    assert_eq!(
        encode_comma_array(
            &[Value::Null, Value::Null],
            &path,
            &base
                .clone()
                .with_skip_nulls(true)
                .with_strict_null_handling(true),
        ),
        vec!["letters=,".to_owned()]
    );
    assert_eq!(
        encode_comma_array(
            &[Value::Null],
            &path,
            &base
                .clone()
                .with_skip_nulls(true)
                .with_strict_null_handling(true),
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        encode_comma_array(
            &[Value::Null],
            &path,
            &base.clone().with_strict_null_handling(true),
        ),
        vec!["letters".to_owned()]
    );
    assert_eq!(
        encode_comma_array(
            &[Value::Null],
            &path,
            &base
                .clone()
                .with_strict_null_handling(true)
                .with_comma_round_trip(true),
        ),
        vec!["letters[]".to_owned()]
    );
}

#[test]
fn comma_arrays_round_trip_single_non_null_values_with_suffixes() {
    let path = super::KeyPathNode::from_raw("letters");
    let parts = encode_comma_array(
        &[Value::String("solo".to_owned())],
        &path,
        &EncodeOptions::new()
            .with_encode(false)
            .with_list_format(ListFormat::Comma)
            .with_comma_round_trip(true),
    );

    assert_eq!(parts, vec!["letters[]=solo".to_owned()]);
}

#[test]
fn controlled_comma_arrays_cover_empty_inputs_and_out_of_range_whitelists() {
    let path = super::KeyPathNode::from_raw("letters");
    let base = EncodeOptions::new()
        .with_encode(false)
        .with_list_format(ListFormat::Comma);

    assert_eq!(encode_comma_array(&[], &path, &base), Vec::<String>::new());
    assert_eq!(
        encode_comma_array(&[], &path, &base.clone().with_allow_empty_lists(true)),
        vec!["letters[]".to_owned()]
    );
    assert_eq!(
        encode_comma_array(
            &[Value::String("kept".to_owned())],
            &path,
            &base
                .clone()
                .with_whitelist(Some(vec![WhitelistSelector::Index(4)])),
        ),
        Vec::<String>::new()
    );
}

#[test]
fn controlled_comma_arrays_can_compact_or_strictify_nulls() {
    let path = super::KeyPathNode::from_raw("letters");
    let items = [Value::Null];
    let base = EncodeOptions::new()
        .with_encode(false)
        .with_list_format(ListFormat::Comma)
        .with_whitelist(Some(vec![WhitelistSelector::Index(0)]));

    assert_eq!(
        encode_comma_array(&items, &path, &base.clone().with_comma_compact_nulls(true),),
        Vec::<String>::new()
    );
    assert_eq!(
        encode_comma_array(
            &items,
            &path,
            &base
                .clone()
                .with_skip_nulls(true)
                .with_strict_null_handling(true)
                .with_comma_round_trip(true),
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        encode_comma_array(
            &items,
            &path,
            &base
                .clone()
                .with_strict_null_handling(true)
                .with_comma_round_trip(true),
        ),
        vec!["letters[]".to_owned()]
    );

    let mixed_items = [Value::Null, Value::String(String::new())];
    assert_eq!(
        encode_comma_array(
            &mixed_items,
            &path,
            &EncodeOptions::new()
                .with_encode(false)
                .with_list_format(ListFormat::Comma)
                .with_comma_compact_nulls(true)
                .with_strict_null_handling(true)
                .with_comma_round_trip(true)
                .with_whitelist(Some(vec![
                    WhitelistSelector::Index(0),
                    WhitelistSelector::Index(1),
                ])),
        ),
        vec!["letters[]".to_owned()]
    );
}

#[test]
fn controlled_comma_arrays_join_selected_values_after_filtering() {
    let path = super::KeyPathNode::from_raw("letters");
    let items = [
        Value::String("a b".to_owned()),
        Value::String("ignored".to_owned()),
    ];
    let options = EncodeOptions::new()
        .with_encode(false)
        .with_list_format(ListFormat::Comma)
        .with_comma_round_trip(true)
        .with_whitelist(Some(vec![
            WhitelistSelector::Index(4),
            WhitelistSelector::Index(0),
        ]));

    assert_eq!(
        encode_comma_array(&items, &path, &options),
        vec!["letters[]=a b".to_owned()]
    );
}

#[test]
fn controlled_comma_arrays_encode_selected_values_only_with_custom_tokens() {
    let path = super::KeyPathNode::from_raw("letters");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let parts = encode_comma_array(
        &[Value::String("a b".to_owned())],
        &path,
        &EncodeOptions::new()
            .with_encode(false)
            .with_list_format(ListFormat::Comma)
            .with_encode_values_only(true)
            .with_comma_round_trip(true)
            .with_encoder(Some(EncodeTokenEncoder::new(move |token, _, _| {
                capture.lock().unwrap().push(describe_token(token));
                match token {
                    EncodeToken::Value(Value::String(text)) => format!("<{text}>"),
                    EncodeToken::Key(_) | EncodeToken::TextValue(_) | EncodeToken::Value(_) => {
                        "unexpected".to_owned()
                    }
                }
            }))),
    );

    assert_eq!(parts, vec!["letters[]=<a b>".to_owned()]);
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["value:String(\"a b\")".to_owned()]
    );
}

#[test]
fn custom_value_encoder_and_sorter_take_effect() {
    let value = Value::Object(
        [
            ("b".to_owned(), Value::I64(2)),
            ("a".to_owned(), Value::I64(1)),
        ]
        .into(),
    );

    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_encoder(Some(EncodeTokenEncoder::new(|token, _, _| match token {
                EncodeToken::Key(key) => key.to_owned(),
                EncodeToken::Value(Value::I64(number)) => format!("n:{number}"),
                EncodeToken::Value(_) | EncodeToken::TextValue(_) => String::new(),
            })))
            .with_sorter(Some(Sorter::new(|left, right| {
                right.cmp(left).then(Ordering::Equal)
            }))),
    )
    .unwrap();

    assert_eq!(encoded, "b=n:2&a=n:1");
}

#[test]
fn strict_null_key_only_fragments_route_keys_through_the_encoder() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let encoded = encode(
        &Value::Object([("key".to_owned(), Value::Null)].into()),
        &EncodeOptions::new()
            .with_encode(false)
            .with_strict_null_handling(true)
            .with_encoder(Some(EncodeTokenEncoder::new(move |token, _, _| {
                capture.lock().unwrap().push(describe_token(token));
                match token {
                    EncodeToken::Key(key) => format!("K({key})"),
                    EncodeToken::Value(_) | EncodeToken::TextValue(_) => "unused".to_owned(),
                }
            }))),
    )
    .unwrap();

    assert_eq!(encoded, "K(key)");
    assert_eq!(*seen.lock().unwrap(), vec!["key:key".to_owned()]);
}

#[test]
fn nested_strict_null_fragments_bypass_the_encoder_when_encode_values_only_is_true() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let encoded = encode(
        &Value::Object(
            [(
                "root".to_owned(),
                Value::Object([("a".to_owned(), Value::Null)].into()),
            )]
            .into(),
        ),
        &EncodeOptions::new()
            .with_encode(false)
            .with_strict_null_handling(true)
            .with_encode_values_only(true)
            .with_encoder(Some(EncodeTokenEncoder::new(move |token, _, _| {
                capture.lock().unwrap().push(describe_token(token));
                "unused".to_owned()
            }))),
    )
    .unwrap();

    assert_eq!(encoded, "root[a]");
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn nested_keys_and_values_route_through_the_encoder_when_encode_values_only_is_false() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let encoded = encode(
        &Value::Object(
            [(
                "root".to_owned(),
                Value::Object([("a".to_owned(), Value::String("v".to_owned()))].into()),
            )]
            .into(),
        ),
        &EncodeOptions::new()
            .with_encode(false)
            .with_encode_values_only(false)
            .with_encoder(Some(EncodeTokenEncoder::new(
                move |token, _, _| match token {
                    EncodeToken::Key(key) => {
                        capture.lock().unwrap().push(format!("key:{key}"));
                        format!("K({key})")
                    }
                    EncodeToken::Value(Value::String(text)) => {
                        capture.lock().unwrap().push(format!("value:{text}"));
                        format!("V({text})")
                    }
                    EncodeToken::Value(other) => format!("V({other:?})"),
                    EncodeToken::TextValue(text) => format!("T({text})"),
                },
            ))),
    )
    .unwrap();

    assert_eq!(encoded, "K(root[a])=V(v)");
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["key:root[a]".to_owned(), "value:v".to_owned()]
    );
}

#[test]
fn comma_lists_use_per_element_value_tokens_when_encode_values_only_is_true() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let encoded = encode(
        &Value::Object(
            [(
                "tags".to_owned(),
                Value::Array(vec![
                    Value::String("a b".to_owned()),
                    Value::String("c".to_owned()),
                ]),
            )]
            .into(),
        ),
        &EncodeOptions::new()
            .with_list_format(ListFormat::Comma)
            .with_encode_values_only(true)
            .with_encoder(Some(EncodeTokenEncoder::new(move |token, _, _| {
                capture.lock().unwrap().push(describe_token(token));
                match token {
                    EncodeToken::Value(Value::String(text)) => format!("<{text}>"),
                    EncodeToken::Key(_) | EncodeToken::TextValue(_) | EncodeToken::Value(_) => {
                        "unexpected".to_owned()
                    }
                }
            }))),
    )
    .unwrap();

    assert_eq!(encoded, "tags=%3Ca%20b%3E,%3Cc%3E");
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            "value:String(\"a b\")".to_owned(),
            "value:String(\"c\")".to_owned()
        ]
    );
}

#[test]
fn comma_lists_call_the_encoder_once_per_element_with_a_value_token() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let encoded = encode(
        &Value::Object(
            [(
                "tags".to_owned(),
                Value::Array(vec![
                    Value::String("a b".to_owned()),
                    Value::String("c".to_owned()),
                ]),
            )]
            .into(),
        ),
        &EncodeOptions::new()
            .with_encode(false)
            .with_list_format(ListFormat::Comma)
            .with_encoder(Some(EncodeTokenEncoder::new(move |token, _, _| {
                capture.lock().unwrap().push(describe_token(token));
                match token {
                    EncodeToken::Key(key) => key.to_owned(),
                    EncodeToken::TextValue(text) => text.to_owned(),
                    EncodeToken::Value(Value::String(text)) => format!("E({text})"),
                    EncodeToken::Value(_) => "unexpected".to_owned(),
                }
            }))),
    )
    .unwrap();

    // Node `qs` 6.17.2 encodes each element and joins them with a literal comma; the joined text is
    // not passed to the encoder again.
    assert_eq!(encoded, "tags=E(a b),E(c)");
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            "value:String(\"a b\")".to_owned(),
            "value:String(\"c\")".to_owned(),
            "key:tags".to_owned()
        ]
    );
}

#[test]
fn dot_encoded_key_tokens_are_exposed_before_final_key_formatting() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let encoded = encode(
        &Value::Object(
            [(
                "name.obj".to_owned(),
                Value::Object(
                    [("first.given".to_owned(), Value::String("John".to_owned()))].into(),
                ),
            )]
            .into(),
        ),
        &EncodeOptions::new()
            .with_encode(false)
            .with_allow_dots(true)
            .with_encode_dot_in_keys(true)
            .with_encoder(Some(EncodeTokenEncoder::new(move |token, _, _| {
                capture.lock().unwrap().push(describe_token(token));
                match token {
                    EncodeToken::Key(key) => key.to_owned(),
                    EncodeToken::Value(Value::String(text)) => text.clone(),
                    EncodeToken::Value(_) | EncodeToken::TextValue(_) => String::new(),
                }
            }))),
    )
    .unwrap();

    assert_eq!(encoded, "name%2Eobj.first%2Egiven=John");
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            "key:name%2Eobj.first%2Egiven".to_owned(),
            "value:String(\"John\")".to_owned()
        ]
    );
}

#[test]
fn empty_output_ignores_query_prefix_and_charset_sentinel() {
    assert_eq!(
        encode(
            &Value::Object(Default::default()),
            &EncodeOptions::new()
                .with_add_query_prefix(true)
                .with_charset_sentinel(true),
        )
        .unwrap(),
        ""
    );
}

#[test]
fn all_empty_fragments_are_treated_as_blank_output() {
    let encoded = encode(
        &Value::Object([("".to_owned(), Value::Null)].into()),
        &EncodeOptions::new()
            .with_strict_null_handling(true)
            .with_charset_sentinel(true),
    )
    .unwrap();

    assert_eq!(encoded, "");
}

#[test]
fn dot_escape_helper_matches_encode_flag() {
    assert_eq!(encoded_dot_escape(&EncodeOptions::new()), "%2E");
    assert_eq!(
        encoded_dot_escape(&EncodeOptions::new().with_encode(false)),
        "%2E"
    );
    assert_eq!(
        encoded_dot_escape(&EncodeOptions::new().with_encode_values_only(true)),
        "%2E"
    );
    assert_eq!(
        escape_dots_in_materialized_path("a.b", &EncodeOptions::new()),
        "a%2Eb"
    );
}

#[test]
fn strict_null_key_only_fragments_apply_rfc1738_formatting() {
    assert_eq!(
        encode_key_only_fragment("a b", &EncodeOptions::new().with_format(Format::Rfc1738)),
        "a+b"
    );
    assert_eq!(
        encode_key_only_fragment("a b", &EncodeOptions::new().with_format(Format::Rfc3986)),
        "a%20b"
    );
    assert_eq!(
        encode_key_only_fragment("a+b", &EncodeOptions::new().with_encode(false)),
        "a+b"
    );
}

#[test]
fn percent_encoding_helpers_match_swift_utils_examples() {
    assert_eq!(percent_encode_latin1("☺", Format::Rfc3986), "%26%239786%3B");
    assert_eq!(percent_encode_latin1("()", Format::Rfc1738), "%28%29");
    assert_eq!(
        percent_encode_bytes("💩".as_bytes(), Format::Rfc3986),
        "%F0%9F%92%A9"
    );
    assert_eq!(
        percent_encode_bytes("foo(bar)".as_bytes(), Format::Rfc1738),
        "foo(bar)"
    );
}

#[test]
fn percent_encoding_preserves_astral_characters_at_node_chunk_boundaries() {
    for prefix_length in [1023, 2047] {
        let prefix = "a".repeat(prefix_length);
        let input = format!("{prefix}😀");
        let expected = format!("{prefix}%F0%9F%98%80");

        assert_eq!(
            percent_encode_bytes(input.as_bytes(), Format::Rfc3986),
            expected
        );
    }
}

#[test]
fn format_whatwg_utf8_matches_urlsearchparams_for_all_ascii_and_unicode() {
    for byte in 0u8..=0x7Fu8 {
        let ch = byte as char;
        let encoded = percent_encode_bytes(&[byte], Format::Whatwg);
        let expected = if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'*')
        {
            ch.to_string()
        } else if byte == b' ' {
            "+".to_owned()
        } else {
            format!("%{byte:02X}")
        };
        assert_eq!(
            encoded, expected,
            "WHATWG ASCII mismatch for byte 0x{byte:02X} ({ch:?})"
        );
    }

    let sample = Value::Object([("a".to_owned(), Value::String("*~()@/_ +é😀".to_owned()))].into());
    assert_eq!(
        encode(&sample, &EncodeOptions::new().with_format(Format::Whatwg)).unwrap(),
        "a=*%7E%28%29%40%2F_+%2B%C3%A9%F0%9F%98%80"
    );
    assert_eq!(
        encode(&sample, &EncodeOptions::new().with_format(Format::Rfc3986)).unwrap(),
        "a=%2A~%28%29%40%2F_%20%2B%C3%A9%F0%9F%98%80"
    );
    assert_eq!(
        encode(&sample, &EncodeOptions::new().with_format(Format::Rfc1738)).unwrap(),
        "a=%2A~()%40%2F_+%2B%C3%A9%F0%9F%98%80"
    );

    // Custom EncodeTokenEncoder receives Format::Whatwg.
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let custom = encode(
        &Value::Object([("a".to_owned(), Value::String("b c".to_owned()))].into()),
        &EncodeOptions::new()
            .with_format(Format::Whatwg)
            .with_encoder(Some(EncodeTokenEncoder::new(
                move |token, charset, format| {
                    capture.lock().unwrap().push((charset, format));
                    match token {
                        EncodeToken::Key(k) => k.to_owned(),
                        EncodeToken::Value(Value::String(v)) => v.clone(),
                        _ => String::new(),
                    }
                },
            ))),
    )
    .unwrap();
    assert_eq!(custom, "a=b+c");
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            (Charset::Utf8, Format::Whatwg),
            (Charset::Utf8, Format::Whatwg)
        ]
    );
}

#[test]
fn u8_iso88591_encodes_plus_as_percent_2b_and_round_trips() {
    let value = Value::Object([("a+b".to_owned(), Value::String("c+d".to_owned()))].into());
    let encoded = encode(
        &value,
        &EncodeOptions::new().with_charset(Charset::Iso88591),
    )
    .unwrap();
    assert_eq!(encoded, "a%2Bb=c%2Bd");

    let decoded = crate::decode(
        &encoded,
        &crate::DecodeOptions::new().with_charset(Charset::Iso88591),
    )
    .unwrap();
    assert_eq!(decoded.get("a+b"), Some(&Value::String("c+d".to_owned())));
}

#[test]
fn u9_comma_encode_values_only_respects_charset_format_and_skips_null() {
    let value = Value::Object(
        [(
            "a".to_owned(),
            Value::Array(vec![
                Value::String("x y+z".to_owned()),
                Value::Null,
                Value::String("é".to_owned()),
            ]),
        )]
        .into(),
    );

    // Each element is encoded on its own and joined with a literal comma, whatever encode_values_only says.
    assert_eq!(
        encode(
            &value,
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
        )
        .unwrap(),
        "a=x%20y%2Bz,,%C3%A9"
    );

    // encode_values_only: true with Iso88591, Rfc1738, and Whatwg.
    assert_eq!(
        encode(
            &value,
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode_values_only(true)
                .with_charset(Charset::Iso88591),
        )
        .unwrap(),
        "a=x%20y%2Bz,,%E9"
    );
    assert_eq!(
        encode(
            &value,
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode_values_only(true)
                .with_format(Format::Rfc1738),
        )
        .unwrap(),
        "a=x+y%2Bz,,%C3%A9"
    );
    assert_eq!(
        encode(
            &Value::Object(
                [(
                    "a".to_owned(),
                    Value::Array(vec![
                        Value::String("*~() ".to_owned()),
                        Value::Null,
                        Value::String("b".to_owned()),
                    ]),
                )]
                .into(),
            ),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode_values_only(true)
                .with_format(Format::Whatwg),
        )
        .unwrap(),
        "a=*%7E%28%29+,,b"
    );

    // Custom encoder is NOT invoked on Value::Null items in comma + encode_values_only mode.
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let custom = encode(
        &value,
        &EncodeOptions::new()
            .with_list_format(ListFormat::Comma)
            .with_encode_values_only(true)
            .with_format(Format::Whatwg)
            .with_encoder(Some(EncodeTokenEncoder::new(
                move |token, charset, format| {
                    capture
                        .lock()
                        .unwrap()
                        .push((describe_token(token), charset, format));
                    match token {
                        EncodeToken::Value(Value::String(s)) => s.clone(),
                        _ => "unexpected".to_owned(),
                    }
                },
            ))),
    )
    .unwrap();
    assert_eq!(custom, "a=x+y%2Bz,,%C3%A9");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[test]
fn u13_allow_empty_lists_encodes_and_formats_prefix_across_all_paths() {
    let cases = [
        (
            Value::Object([("a b".to_owned(), Value::Array(vec![]))].into()),
            EncodeOptions::new().with_allow_empty_lists(true),
            "a%20b[]",
        ),
        (
            Value::Object([("a b".to_owned(), Value::Array(vec![]))].into()),
            EncodeOptions::new()
                .with_allow_empty_lists(true)
                .with_format(Format::Rfc1738),
            "a+b[]",
        ),
        (
            Value::Object([("a b".to_owned(), Value::Array(vec![]))].into()),
            EncodeOptions::new()
                .with_allow_empty_lists(true)
                .with_format(Format::Whatwg),
            "a+b[]",
        ),
        (
            Value::Object([("a&b=c".to_owned(), Value::Array(vec![]))].into()),
            EncodeOptions::new().with_allow_empty_lists(true),
            "a%26b%3Dc[]",
        ),
        (
            Value::Object([("a%20b".to_owned(), Value::Array(vec![]))].into()),
            EncodeOptions::new()
                .with_allow_empty_lists(true)
                .with_encode(false)
                .with_format(Format::Rfc1738),
            "a+b[]",
        ),
        (
            Value::Object([("a%20b".to_owned(), Value::Array(vec![]))].into()),
            EncodeOptions::new()
                .with_allow_empty_lists(true)
                .with_encode(false)
                .with_format(Format::Whatwg),
            "a+b[]",
        ),
        (
            Value::Object([("a%20b".to_owned(), Value::Array(vec![]))].into()),
            EncodeOptions::new()
                .with_allow_empty_lists(true)
                .with_encode_values_only(true)
                .with_format(Format::Whatwg),
            "a+b[]",
        ),
        (
            Value::Object(
                [(
                    "a".to_owned(),
                    Value::Object([("b c".to_owned(), Value::Array(vec![]))].into()),
                )]
                .into(),
            ),
            EncodeOptions::new()
                .with_allow_empty_lists(true)
                .with_format(Format::Whatwg),
            "a%5Bb+c%5D[]",
        ),
        (
            Value::Object(
                [(
                    "a".to_owned(),
                    Value::Object([("b c".to_owned(), Value::Array(vec![]))].into()),
                )]
                .into(),
            ),
            EncodeOptions::new()
                .with_allow_empty_lists(true)
                .with_encode_values_only(true),
            "a[b c][]",
        ),
    ];

    for list_format in [
        ListFormat::Indices,
        ListFormat::Brackets,
        ListFormat::Repeat,
        ListFormat::Comma,
    ] {
        for (value, options, expected) in &cases {
            let encoded = encode(value, &options.clone().with_list_format(list_format)).unwrap();
            assert_eq!(
                encoded, *expected,
                "allow_empty_lists mismatch for {list_format:?}"
            );
        }
    }
}

#[test]
fn u13_empty_list_key_skips_encoder_callback_when_encode_false_or_values_only_and_keeps_raw_scalars_unmodified()
 {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&calls);
    let callback = EncodeTokenEncoder::new(move |token, _, _| {
        capture.lock().unwrap().push(describe_token(token));
        "rewritten%20key".to_owned()
    });
    let empty_list = Value::Object([("raw%20key".to_owned(), Value::Array(vec![]))].into());

    // U13: encode=false formats the original prefix without invoking the key callback.
    let encoded_raw = encode(
        &empty_list,
        &EncodeOptions::new()
            .with_allow_empty_lists(true)
            .with_format(Format::Rfc1738)
            .with_encode(false)
            .with_encoder(Some(callback.clone())),
    )
    .unwrap();
    assert_eq!(encoded_raw, "raw+key[]");
    assert!(calls.lock().unwrap().is_empty());

    // U13: encode_values_only=true likewise formats the original prefix without calling the callback.
    let encoded_values_only = encode(
        &empty_list,
        &EncodeOptions::new()
            .with_allow_empty_lists(true)
            .with_format(Format::Rfc1738)
            .with_encode_values_only(true)
            .with_encoder(Some(callback)),
    )
    .unwrap();
    assert_eq!(encoded_values_only, "raw+key[]");
    assert!(calls.lock().unwrap().is_empty());

    // Text that is not encoded is taken as already encoded, so the format still turns %20 into a
    // plus sign, as Node `qs` does.
    let raw_scalar = encode(
        &Value::Object([("a".to_owned(), Value::String("x%20y".to_owned()))].into()),
        &EncodeOptions::new()
            .with_format(Format::Rfc1738)
            .with_encode(false),
    )
    .unwrap();
    assert_eq!(raw_scalar, "a=x+y");

    let values_only_key = encode(
        &Value::Object([("a%20b".to_owned(), Value::String("x".to_owned()))].into()),
        &EncodeOptions::new()
            .with_format(Format::Rfc1738)
            .with_encode_values_only(true),
    )
    .unwrap();
    assert_eq!(values_only_key, "a+b=x");
}

fn describe_token(token: EncodeToken<'_>) -> String {
    match token {
        EncodeToken::Key(key) => format!("key:{key}"),
        EncodeToken::Value(value) => format!("value:{value:?}"),
        EncodeToken::TextValue(text) => format!("text:{text}"),
    }
}

#[test]
fn comma_items_are_written_the_same_whether_or_not_they_need_a_copy() {
    let list = |key: &str| {
        let items = [
            Value::String("a b".to_owned()),
            Value::String(String::new()),
            Value::String("c,d&%20".to_owned()),
            Value::String("ü()~*".to_owned()),
            Value::Null,
            Value::I64(-1),
        ];
        Value::Object([(key.to_owned(), Value::Array(items.into()))].into())
    };
    let comma = || EncodeOptions::new().with_list_format(ListFormat::Comma);
    for (options, expected) in [
        (comma(), "k%20=a%20b,,c%2Cd%26%2520,%C3%BC%28%29~%2A,,-1"),
        (
            comma().with_format(Format::Rfc1738),
            "k+=a+b,,c%2Cd%26%2520,%C3%BC()~%2A,,-1",
        ),
        (
            comma().with_format(Format::Whatwg),
            "k+=a+b,,c%2Cd%26%2520,%C3%BC%28%29%7E*,,-1",
        ),
        (
            comma().with_charset(Charset::Iso88591),
            "k%20=a%20b,,c%2Cd%26%2520,%FC%28%29%7E*,,-1",
        ),
        (
            comma().with_encode_values_only(true),
            "k =a%20b,,c%2Cd%26%2520,%C3%BC%28%29~%2A,,-1",
        ),
        (comma().with_encode(false), "k =a b,,c,d&%20,ü()~*,,-1"),
        (
            comma().with_encode(false).with_format(Format::Rfc1738),
            "k =a b,,c,d&+,ü()~*,,-1",
        ),
        (
            comma().with_comma_compact_nulls(true),
            "k%20=a%20b,,c%2Cd%26%2520,%C3%BC%28%29~%2A,-1",
        ),
    ] {
        assert_eq!(
            encode(&list("k "), &options).unwrap(),
            expected,
            "{options:?}"
        );
    }

    // A custom encoder is still given every retained item, and what it returns is kept as before.
    let custom = comma().with_encoder(Some(EncodeTokenEncoder::new(|token, _, _| match token {
        EncodeToken::Key(key) => key.to_owned(),
        EncodeToken::Value(value) => format!("<{value:?}>"),
        EncodeToken::TextValue(text) => text.to_owned(),
    })));
    let strings = Value::Object(
        [(
            "k".to_owned(),
            Value::Array(vec![
                Value::String("x y".to_owned()),
                Value::String(String::new()),
            ]),
        )]
        .into(),
    );
    assert_eq!(
        encode(&strings, &custom).unwrap(),
        "k=%3CString%28%22x%20y%22%29%3E,%3CString%28%22%22%29%3E"
    );
}

#[test]
fn comma_items_read_back_as_the_strings_that_were_written() {
    // Empty items, separators, a `+` and bytes that need escaping, next to each other.
    let strings = ["", "a b", "c,d&e=f", "+%20", "ü()~*", ""];
    let items = strings.map(|text| Value::String(text.to_owned()));
    let value = Value::Object([("k".to_owned(), Value::Array(items.clone().into()))].into());
    for format in [Format::Rfc3986, Format::Rfc1738, Format::Whatwg] {
        for charset in [Charset::Utf8, Charset::Iso88591] {
            let options = EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_format(format)
                .with_charset(charset);
            let written = encode(&value, &options).unwrap();
            let read = DecodeOptions::new().with_comma(true).with_charset(charset);
            assert_eq!(
                decode(&written, &read).unwrap().get("k"),
                Some(&Value::Array(items.clone().into())),
                "{written}"
            );
        }
    }
}
