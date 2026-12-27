use qs_rust::{DecodeDecoder, DecodeOptions, Delimiter, Duplicates, Value, decode};
use serde_json::json;

use crate::helpers::{assert_decodes, to_json};

// Upstream 33059e1 (after 6.17.2); expected values are Node qs 6.17.2's. Cases that need options added
// after 6.17.2, decoder-returned containers, Symbol keys or JavaScript prototype keys are not ported.
mod plain_and_bracket_spellings_of_one_key {
    use super::*;
    use qs_rust::{DecodeError, DecodeKind};

    #[test]
    fn the_spellings_combine_in_order() {
        let defaults = DecodeOptions::new();
        assert_decodes(
            "a[]=x&a[]=z&a=y",
            &defaults,
            json!({ "a": ["x", "z", "y"] }),
        );
        assert_decodes(
            "a[]=x&a=y",
            &DecodeOptions::new().with_depth(0),
            json!({ "a[]": "x", "a": "y" }),
        );
        assert_decodes(
            "a[]&a=x",
            &DecodeOptions::new().with_allow_empty_lists(true),
            json!({ "a": ["x"] }),
        );
        assert_decodes("a[0]=x&a[0][]=y", &defaults, json!({ "a": ["x", ["y"]] }));
        assert_decodes("a[]=x&a[][]=y", &defaults, json!({ "a": ["x", "y"] }));
        assert_decodes(
            "a[][b]=x&a[][b][]=y",
            &defaults,
            json!({ "a": [{ "b": ["x", "y"] }] }),
        );
        assert_decodes(
            "a[]x=v0&a[1]=v1&a[]x[]=v2",
            &defaults,
            json!({ "a": ["v0", "v1", "v2"] }),
        );
    }

    #[test]
    fn a_named_sibling_turns_the_list_into_an_object() {
        let expected = json!({ "a": { "0": "x", "1": "y", "b": "z" } });
        assert_decodes("a[]=x&a=y&a[b]=z", &DecodeOptions::new(), expected.clone());
        assert_decodes(
            "a[]=x&a=y&a.b=z",
            &DecodeOptions::new().with_allow_dots(true),
            expected,
        );
    }

    #[test]
    fn a_comma_group_past_the_limit_then_a_duplicate_then_a_bracket_value() {
        assert_decodes(
            "a=x,y&a=z&a[]=w",
            &DecodeOptions::new().with_comma(true).with_list_limit(1),
            json!({ "a": { "0": "x", "1": "y", "2": "z", "3": "w" } }),
        );
    }

    #[test]
    fn a_key_the_decoder_renames_joins_the_other_spellings() {
        let options =
            DecodeOptions::new().with_decoder(Some(DecodeDecoder::new(|input, _, kind| {
                if kind == DecodeKind::Key && input == "a[]" {
                    "b".to_owned()
                } else {
                    input.to_owned()
                }
            })));
        assert_decodes("a[]=1&b=2&b[]=3", &options, json!({ "b": ["1", "2", "3"] }));
    }

    #[test]
    fn strict_depth_still_fails_for_another_key() {
        let error = decode(
            "a[]=x&a=y&b[c][d]=1",
            &DecodeOptions::new().with_depth(1).with_strict_depth(true),
        )
        .unwrap_err();
        assert!(
            matches!(error, DecodeError::DepthExceeded { depth: 1 }),
            "{error:?}"
        );
    }
}

mod bracket_spelling_order_0ca5fa89 {
    use qs_rust::DecodeError;

    use super::*;

    #[test]
    fn interleaves_plain_and_bracket_values_in_arrival_order() {
        let default = DecodeOptions::new();
        assert_decodes("a=1&a[]=2&a=3", &default, json!({"a": ["1", "2", "3"]}));
        assert_decodes("a[]=1&a=2&a[]=3", &default, json!({"a": ["1", "2", "3"]}));
        assert_decodes(
            "a=1&a%5B%5D=2&a=3&a%5b%5d=4",
            &default,
            json!({"a": ["1", "2", "3", "4"]}),
        );
        assert_decodes("a&a[]=1&a", &default, json!({"a": ["", "1", ""]}));
        assert_decodes(
            "a&a[]=1&a",
            &DecodeOptions::new().with_strict_null_handling(true),
            json!({"a": [null, "1", null]}),
        );
        assert_decodes(
            "a[b]=x&a[b][]=y&a[b]=z",
            &default,
            json!({"a": {"b": ["x", "y", "z"]}}),
        );
        assert_decodes(
            "a.b=x&a.b[]=y&a.b=z",
            &DecodeOptions::new().with_allow_dots(true),
            json!({"a": {"b": ["x", "y", "z"]}}),
        );
        assert_decodes(
            "a%252ec=1&a%252Ec[]=2&a%252ec=3",
            &DecodeOptions::new().with_decode_dot_in_keys(true),
            json!({"a.c": ["1", "2", "3"]}),
        );
        // Non-ASCII digits and negative numbers are not ASCII `^\[\d+\]$`, so they fold.
        assert_decodes(
            "a[١]=x&a[١][]=y&a[١]=z",
            &default,
            json!({"a": {"١": ["x", "y", "z"]}}),
        );
        assert_decodes(
            "a[-1]=x&a[-1][]=y&a[-1]=z",
            &default,
            json!({"a": {"-1": ["x", "y", "z"]}}),
        );
        // With `allow_empty_lists`, two `a[]=` accumulate `["", ""]` (not the `""` sentinel),
        // so folding still applies in arrival order.
        assert_decodes(
            "a[]=&a=x&a[]=",
            &DecodeOptions::new().with_allow_empty_lists(true),
            json!({"a": ["", "x", ""]}),
        );
    }

    #[test]
    fn preserves_survivor_key_order_and_numeric_keys() {
        let default = DecodeOptions::new();

        let plain_first = decode("a=1&b=2&a[]=3", &default).unwrap();
        assert_eq!(
            plain_first.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert_eq!(
            to_json(&Value::Object(plain_first)),
            json!({"a": ["1", "3"], "b": "2"})
        );

        let bracket_first = decode("b=1&a[]=2&c=3&a=4", &default).unwrap();
        assert_eq!(
            bracket_first.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["b", "a", "c"]
        );
        assert_eq!(
            to_json(&Value::Object(bracket_first)),
            json!({"b": "1", "a": ["2", "4"], "c": "3"})
        );

        let simultaneous = decode("a=1&b[]=2&a[]=3&b=4", &default).unwrap();
        assert_eq!(
            simultaneous.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert_eq!(
            to_json(&Value::Object(simultaneous)),
            json!({"a": ["1", "3"], "b": ["2", "4"]})
        );

        assert_decodes(
            "5[]=x&b=1&5=y",
            &default,
            json!({"5": ["x", "y"], "b": "1"}),
        );
        assert_decodes(
            "5=x&b=1&5[]=y",
            &default,
            json!({"5": ["x", "y"], "b": "1"}),
        );
    }

    #[test]
    fn excludes_non_foldable_shapes_and_option_gates() {
        let default = DecodeOptions::new();

        // Bracketed ASCII digit indices do not fold.
        assert_decodes(
            "a[0]=x&a[0][]=y&a[0]=z",
            &default,
            json!({"a": [["x", "z", "y"]]}),
        );
        assert_decodes(
            "a[01]=x&a[01][]=y&a[01]=z",
            &default,
            json!({"a": {"01": ["x", "z", "y"]}}),
        );

        // Ancestor/descendant/sibling conflicts do not fold.
        assert_decodes(
            "a=1&a[]=2&a[b]=3",
            &default,
            json!({"a": {"0": "1", "1": "2", "b": "3"}}),
        );
        assert_decodes(
            "a=1&a[b]=2&a[b][]=3&a[b]=4",
            &default,
            json!({"a": {"0": "1", "1": {"b": ["2", "4"]}, "b": ["3"]}}),
        );
        assert_decodes(
            "a[][b]=1&a[][b][]=2&a[][b]=3",
            &default,
            json!({"a": [{"b": ["1", "3", "2"]}]}),
        );
        assert_decodes(
            "a=1&a[]=2&a=3&a[][]=4",
            &default,
            json!({"a": ["1", "3", "2", "4"]}),
        );
        assert_decodes(
            "a[]=1&a[][]=2&a[]=3",
            &default,
            json!({"a": ["1", "3", "2"]}),
        );
        assert_decodes(
            "a[b]=1&a[b][]=2&a[b][c]=3",
            &default,
            json!({"a": {"b": {"0": "1", "1": "2", "c": "3"}}}),
        );

        // `allow_empty_lists` guard.
        let empty_lists = DecodeOptions::new().with_allow_empty_lists(true);
        assert_decodes("a[]=&a=x", &empty_lists, json!({"a": ["x"]}));
        assert_decodes("a=x&a[]=", &empty_lists, json!({"a": ["x"]}));
        assert_decodes("a[]=&a[]=&a=x", &empty_lists, json!({"a": ["", "", "x"]}));
        assert_decodes(
            "a[]&a=x",
            &DecodeOptions::new()
                .with_allow_empty_lists(true)
                .with_strict_null_handling(true),
            json!({"a": ["x"]}),
        );
        assert_decodes("a[]&a=x", &empty_lists, json!({"a": ["x"]}));

        // Option gates.
        assert_decodes(
            "a=1&a[]=2&a=3",
            &DecodeOptions::new().with_duplicates(Duplicates::First),
            json!({"a": ["1", "2"]}),
        );
        assert_decodes(
            "a=1&a[]=2&a=3",
            &DecodeOptions::new().with_duplicates(Duplicates::Last),
            json!({"a": ["3", "2"]}),
        );
        assert_decodes(
            "a=1&a[]=2&a=3",
            &DecodeOptions::new().with_parse_lists(false),
            json!({"a": {"0": ["1", "2"], "1": "3"}}),
        );
        assert_decodes(
            "a=1&a[]=2&a=3",
            &DecodeOptions::new().with_depth(0),
            json!({"a": ["1", "3"], "a[]": "2"}),
        );

        // `strict_depth` error takes precedence over folding.
        let err = decode(
            "a=1&a[]=2&b[c][d]=3",
            &DecodeOptions::new().with_depth(1).with_strict_depth(true),
        )
        .unwrap_err();
        assert!(matches!(err, DecodeError::DepthExceeded { depth: 1 }));
    }

    #[test]
    fn handles_limits_comma_delimiters_sentinels_and_custom_decoders() {
        // Soft overflow and comma insulation (including promoting the direct accumulator before a
        // subsequent plain/[] folded pair).
        assert_decodes(
            "a=1,2&a[]=x&a=3",
            &DecodeOptions::new().with_comma(true).with_list_limit(1),
            json!({"a": {"0": "1", "1": "2", "2": "x", "3": "3"}}),
        );
        assert_decodes(
            "a=1,2&b=3&b[]=4&b=5",
            &DecodeOptions::new().with_comma(true).with_list_limit(1),
            json!({"a": {"0": "1", "1": "2"}, "b": {"0": "3", "1": "4", "2": "5"}}),
        );
        assert_decodes(
            "a[]=1,2&a=x&a[]=3,4",
            &DecodeOptions::new().with_comma(true),
            json!({"a": [["1", "2"], "x", ["3", "4"]]}),
        );
        assert_decodes(
            "a[]=x&a=y&a[]=z",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a": {"0": "x", "1": "y", "2": "z"}}),
        );
        assert!(matches!(
            decode(
                "a=x&a[]=y&a=z",
                &DecodeOptions::new()
                    .with_list_limit(2)
                    .with_throw_on_limit_exceeded(true),
            ),
            Err(DecodeError::ListLimitExceeded { limit: 2 })
        ));

        // Multi-byte string delimiter and regex delimiter (including M21 composition).
        assert_decodes(
            "a=1::a[]=2::a=3",
            &DecodeOptions::new().with_delimiter(Delimiter::String("::".to_owned())),
            json!({"a": ["1", "2", "3"]}),
        );
        let regex_limit = |limit: usize| {
            DecodeOptions::new()
                .with_delimiter(Delimiter::Regex(regex::Regex::new("^|&").unwrap()))
                .with_parameter_limit(limit)
                .with_throw_on_limit_exceeded(true)
        };
        assert_decodes(
            "a[]=x&a=y&a[]=z",
            &regex_limit(3),
            json!({"a": ["x", "y", "z"]}),
        );
        assert!(matches!(
            decode("a[]=x&a=y&a[]=z", &regex_limit(2)),
            Err(DecodeError::ParameterLimitExceeded { limit: 2 })
        ));

        // Charset sentinel stays excluded from folded values.
        assert_decodes(
            "utf8=%E2%9C%93&a=1&a[]=2&a=3",
            &DecodeOptions::new().with_charset_sentinel(true),
            json!({"a": ["1", "2", "3"]}),
        );

        // Custom renaming decoder: both plain-first and bracket-first.
        let renaming =
            DecodeOptions::new().with_decoder(Some(DecodeDecoder::new(|input, _, kind| {
                match (kind, input) {
                    (qs_rust::DecodeKind::Key, "foo") => "a".to_owned(),
                    (qs_rust::DecodeKind::Key, "bar") => "a[]".to_owned(),
                    _ => input.to_owned(),
                }
            })));
        assert_decodes(
            "foo=1&bar=2&foo=3",
            &renaming,
            json!({"a": ["1", "2", "3"]}),
        );
        assert_decodes(
            "bar=1&foo=2&bar=3",
            &renaming,
            json!({"a": ["1", "2", "3"]}),
        );
    }

    #[test]
    fn folds_proto_keys_as_ordinary_data_and_keeps_decode_pairs_unchanged() {
        // Unlike JavaScript, Rust maps have no prototype chain, so `__proto__` and keys containing
        // `__proto__` fold like any other ordinary key (intentional non-JS divergence).
        let default = DecodeOptions::new();
        assert_decodes(
            "__proto__[]=x&__proto__=y&__proto__[]=z",
            &default,
            json!({"__proto__": ["x", "y", "z"]}),
        );
        assert_decodes(
            "x__proto__y=1&x__proto__y[]=2&x__proto__y=3",
            &default,
            json!({"x__proto__y": ["1", "2", "3"]}),
        );

        // `decode_pairs` accepts already-separated `(key, Value)` pairs and preserves its existing
        // duplicate-grouping behaviour rather than query-string folding.
        let pairs_out = qs_rust::decode_pairs(
            vec![
                ("a".to_owned(), Value::String("x".to_owned())),
                ("a[]".to_owned(), Value::String("y".to_owned())),
                ("a".to_owned(), Value::String("z".to_owned())),
            ],
            &default,
        )
        .unwrap();
        assert_eq!(
            to_json(&Value::Object(pairs_out)),
            json!({"a": ["x", "z", "y"]})
        );
    }
}
