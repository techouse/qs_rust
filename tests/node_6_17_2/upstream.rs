use std::sync::{Arc, Mutex};

use qs_rust::{
    Charset, DecodeDecoder, DecodeOptions, EncodeFilter, EncodeOptions, EncodeToken,
    EncodeTokenEncoder, FilterResult, FunctionFilter, ListFormat, Value, WhitelistSelector, decode,
    decode_pairs, encode,
};
use serde_json::json;

use crate::helpers::{assert_decodes, assert_encodes, assert_list_limit_error, to_json};

/// `decode_pairs` is the structured-input entry point: it takes owned `Value`s, skips the raw
/// query-string rules, and merges the pairs the way `decode` merges parsed parts.
mod structured_input {
    use super::*;

    fn pairs(entries: Vec<(&str, Value)>) -> Vec<(String, Value)> {
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect()
    }

    fn text(value: &str) -> Value {
        Value::String(value.to_owned())
    }

    #[test]
    fn a_comma_string_is_one_value_and_is_never_split() {
        // Node splits a comma value of an object input past `arrayLimit` into an object; a Rust
        // `Value` is already structured, so a string stays a string whatever the options say.
        let options = DecodeOptions::new().with_comma(true).with_list_limit(2);
        let decoded = decode_pairs(pairs(vec![("a", text("b,c,d,e"))]), &options).unwrap();
        assert_eq!(decoded.get("a"), Some(&text("b,c,d,e")));
    }

    #[test]
    fn an_opaque_value_sharing_a_key_with_a_bracket_key_stays_a_value() {
        let bytes = Value::Bytes(vec![1, 2, 3]);
        let options = DecodeOptions::new();

        let first = decode_pairs(
            pairs(vec![("a", bytes.clone()), ("a[b]", text("c"))]),
            &options,
        )
        .unwrap();
        assert_eq!(
            first.get("a"),
            Some(&Value::Array(vec![
                bytes.clone(),
                Value::Object([("b".to_owned(), text("c"))].into()),
            ]))
        );

        let second = decode_pairs(
            pairs(vec![("a[b]", text("c")), ("a", bytes.clone())]),
            &options,
        )
        .unwrap();
        assert_eq!(
            second.get("a"),
            Some(&Value::Array(vec![
                Value::Object([("b".to_owned(), text("c"))].into()),
                bytes,
            ]))
        );
    }

    #[test]
    fn falsy_values_are_merged_like_any_other() {
        let options = DecodeOptions::new();
        for falsy in [Value::Null, Value::Bool(false), Value::I64(0), text("")] {
            let decoded = decode_pairs(
                pairs(vec![("m[a]", text("1")), ("m", falsy.clone())]),
                &options,
            )
            .unwrap();
            assert_eq!(
                decoded.get("m"),
                Some(&Value::Array(vec![
                    Value::Object([("a".to_owned(), text("1"))].into()),
                    falsy,
                ]))
            );
        }
    }
}

#[test]
fn structured_null_is_an_element_unless_strict_null_handling_marks_an_empty_list() {
    for strict in [false, true] {
        let options = DecodeOptions::new()
            .with_allow_empty_lists(true)
            .with_strict_null_handling(strict);
        let pair = || ("a[]".to_owned(), Value::Null);
        let result = decode_pairs([pair()], &options).unwrap();
        assert_eq!(
            to_json(&Value::Object(result)),
            if strict {
                json!({"a":[]})
            } else {
                json!({"a":[null]})
            }
        );
        let result = decode_pairs(
            [("a".to_owned(), Value::String("x".into())), pair()],
            &options,
        )
        .unwrap();
        assert_eq!(
            to_json(&Value::Object(result)),
            if strict {
                json!({"a":["x"]})
            } else {
                json!({"a":["x",null]})
            }
        );
        let limited = decode_pairs(
            [pair()],
            &options
                .with_list_limit(0)
                .with_throw_on_limit_exceeded(true),
        );
        if strict {
            assert_eq!(limited.unwrap()["a"], Value::Array(vec![]));
        } else {
            assert!(limited.unwrap_err().is_list_limit_exceeded());
        }
    }
}

/// More cases from the `qs` 6.17.2 test suite: empty values, `+`, and `arrayLimit` boundaries.
mod upstream_cases {
    use super::*;

    #[test]
    fn empty_and_nested_values_keep_the_object_they_collide_with() {
        assert_decodes(
            "a[b][c]=1&a[b]=",
            &DecodeOptions::new(),
            json!({"a":{"b":[{"c":"1"},""]}}),
        );
        assert_decodes(
            "a[a]=x&a.a=",
            &DecodeOptions::new().with_allow_dots(true),
            json!({"a":{"a":["x",""]}}),
        );
        assert_decodes(
            "m[a]=1&m=",
            &DecodeOptions::new(),
            json!({"m":[{"a":"1"},""]}),
        );
        assert_decodes(
            "a[y]=v0&a=v1&a[2]=v2&a[]=v3",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":[{"y":"v0"},"v3"],"1":"v1","2":"v2"}}),
        );
        assert_decodes(
            "a[y]=v0&a=v1&a[2]=v2",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":{"y":"v0"},"1":"v1","2":"v2"}}),
        );
        assert_decodes(
            "a=v1&a[y]=v0&a[]=v3",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"v1","1":{"y":"v0"},"2":"v3"}}),
        );
    }

    #[test]
    fn a_plus_is_a_space_in_keys_and_values() {
        assert_decodes("a+b=c+d", &DecodeOptions::new(), json!({"a b":"c d"}));
        assert_decodes("a%2Bb=c%2Bd", &DecodeOptions::new(), json!({"a+b":"c+d"}));
        assert_decodes(
            "a[b+c]=d+e",
            &DecodeOptions::new(),
            json!({"a":{"b c":"d e"}}),
        );
        assert_decodes(
            "a=b+c&a=d+e",
            &DecodeOptions::new(),
            json!({"a":["b c","d e"]}),
        );
        assert_decodes(
            "a+b=c%2Bd",
            &DecodeOptions::new().with_charset(Charset::Iso88591),
            json!({"a b":"c+d"}),
        );
        assert_decodes(
            "a%20b=c+d",
            &DecodeOptions::new().with_charset(Charset::Iso88591),
            json!({"a b":"c d"}),
        );
    }

    #[test]
    fn list_limit_boundaries() {
        assert_decodes(
            "a[0]=x&a[1]=y",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a":{"0":"x","1":"y"}}),
        );
        assert_decodes(
            "a[0]=x&a[1]=y",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":["x","y"]}),
        );
        assert_decodes(
            "a[1]=x",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a":{"1":"x"}}),
        );
        assert_decodes(
            "a[0]=x",
            &DecodeOptions::new().with_list_limit(0),
            json!({"a":{"0":"x"}}),
        );
        assert_decodes(
            "a=x&a=y",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a":{"0":"x","1":"y"}}),
        );
        assert_decodes(
            "a=x&a=y",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":["x","y"]}),
        );
        assert_decodes(
            "a=x&a=y",
            &DecodeOptions::new().with_list_limit(0),
            json!({"a":{"0":"x","1":"y"}}),
        );
        assert_list_limit_error(
            "a[]=x&a[]=y",
            &DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        );
        assert_list_limit_error(
            "a=x&a=y",
            &DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        );
        assert_decodes(
            "a=x&a=y",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
            json!({"a":["x","y"]}),
        );
        assert_list_limit_error(
            "a=x,y,z",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_comma(true)
                .with_throw_on_limit_exceeded(true),
        );
        assert_decodes(
            "a=x,y",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_comma(true)
                .with_throw_on_limit_exceeded(true),
            json!({"a":["x","y"]}),
        );
    }
}

/// Hazards that independent reviews of other ports turned up, checked against `qs` 6.17.2.
mod cross_port_hazards {
    use super::*;

    fn comma() -> EncodeOptions {
        EncodeOptions::new().with_list_format(ListFormat::Comma)
    }

    fn replace_strings() -> EncodeFilter {
        EncodeFilter::Function(FunctionFilter::new(|_, value| match value {
            Value::String(_) => FilterResult::Replace(Value::String("new value&b=evil".to_owned())),
            _ => FilterResult::Keep,
        }))
    }

    #[test]
    fn a_comma_filter_replacement_is_encoded() {
        for encode_values_only in [false, true] {
            let options = comma()
                .with_filter(Some(replace_strings()))
                .with_encode_values_only(encode_values_only);
            assert_encodes(json!({"a": ["x"]}), &options, "a=new%20value%26b%3Devil");
            // Rust filters each element, where Node filters the joined text once.
            assert_encodes(
                json!({"a": ["x", "y"]}),
                &options,
                "a=new%20value%26b%3Devil,new%20value%26b%3Devil",
            );
        }
    }

    #[test]
    fn nested_comma_lists_are_joined_then_encoded() {
        assert_encodes(json!({"a": [["x", "y"], "z"]}), &comma(), "a=x%2Cy,z");
        assert_encodes(json!({"a": [["x", []], "y", [[]]]}), &comma(), "a=x%2C,y,");
        assert_encodes(
            json!({"a": [["x", null, ["p q"]], "z"]}),
            &comma().with_encode_values_only(true),
            "a=x%2C%2Cp%20q,z",
        );
    }

    #[test]
    fn a_deeply_nested_comma_list_does_not_exhaust_the_stack() {
        let mut list = Value::String("x".to_owned());
        for _ in 0..5_000 {
            list = Value::Array(vec![list]);
        }
        let root = Value::Object([("a".to_owned(), list)].into());

        let encoded = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(128 * 1024)
                .spawn_scoped(scope, || encode(&root, &comma()).unwrap())
                .unwrap()
                .join()
                .unwrap()
        });

        assert_eq!(encoded, "a=x");
    }

    #[test]
    fn empty_brackets_after_an_overflowed_index_fill_the_free_slots_in_order() {
        for strict_merge in [true, false] {
            let options = DecodeOptions::new()
                .with_list_limit(2)
                .with_strict_merge(strict_merge);
            assert_decodes(
                "a[1]=x&a[]=A&a[]=B&a[]=C",
                &options,
                json!({"a": {"0": "A", "1": "x", "2": "B", "3": "C"}}),
            );
            assert_decodes(
                "a[2]=x&a[]=A&a[]=B&a[]=C",
                &options,
                json!({"a": {"0": "A", "1": "B", "2": "x", "3": "C"}}),
            );
        }
    }

    #[test]
    fn sparse_lists_leave_no_internal_values_behind() {
        let options = DecodeOptions::new()
            .with_list_limit(1_000)
            .with_decoder(Some(DecodeDecoder::new(|input, _, _| input.to_owned())));
        assert_decodes(
            "a[500]=y&a[2]=x&b[0][900]=z",
            &options,
            json!({"a": ["x", "y"], "b": [["z"]]}),
        );

        let decoded = decode("a[3]=x", &options.with_allow_sparse_lists(true)).unwrap();
        let hole = Value::Null;
        assert_eq!(
            decoded.get("a"),
            Some(&Value::Array(vec![
                hole.clone(),
                hole.clone(),
                hole,
                Value::String("x".to_owned()),
            ]))
        );
    }

    #[test]
    fn a_comma_encoder_sees_each_element_with_its_own_type() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let capture = Arc::clone(&seen);
        let encoder = EncodeTokenEncoder::new(move |token, _, _| match token {
            EncodeToken::Key(key) => key.to_owned(),
            EncodeToken::Value(value) => {
                capture.lock().unwrap().push(value.clone());
                "v".to_owned()
            }
            EncodeToken::TextValue(text) => panic!("unexpected text token {text:?}"),
        });
        let elements = vec![
            Value::I64(1),
            Value::Bool(true),
            Value::Null,
            Value::Array(vec![Value::F64(1.5)]),
        ];
        let root = Value::Object([("a".to_owned(), Value::Array(elements.clone()))].into());

        encode(&root, &comma().with_encoder(Some(encoder))).unwrap();

        let mut expected = elements;
        expected.remove(2);
        assert_eq!(*seen.lock().unwrap(), expected);
    }

    #[test]
    fn an_empty_result_has_no_prefix_or_sentinel() {
        let options = EncodeOptions::new()
            .with_add_query_prefix(true)
            .with_charset_sentinel(true);

        for value in [json!({}), json!([]), json!({"a": []}), json!({"a": {}})] {
            assert_encodes(value, &options, "");
        }
        let skipping = options.clone().with_skip_nulls(true);
        assert_encodes(json!({"a": null}), &skipping, "");
        assert_encodes(json!({"a": {"b": {"c": null}}}), &skipping, "");
        for list_format in [ListFormat::Comma, ListFormat::Repeat, ListFormat::Indices] {
            let skipping = skipping.clone().with_list_format(list_format);
            assert_encodes(json!({"a": [null]}), &skipping, "");
        }

        let unlisted = options
            .clone()
            .with_whitelist(Some(vec![WhitelistSelector::Key("nope".to_owned())]));
        assert_encodes(json!({"a": 1}), &unlisted, "");

        let omit_below_root = FunctionFilter::new(|prefix, _| {
            if prefix.is_empty() {
                FilterResult::Keep
            } else {
                FilterResult::Omit
            }
        });
        assert_encodes(
            json!({"a": 1, "b": [2]}),
            &options.with_filter(Some(EncodeFilter::Function(omit_below_root))),
            "",
        );
    }
}
