mod support;

use std::sync::Arc;
use std::thread;

use qs_rust::{
    Charset, DecodeError, DecodeOptions, Delimiter, Duplicates, EncodeError, EncodeFilter,
    EncodeOptions, FilterResult, Format, FunctionFilter, ListFormat, Value, WhitelistSelector,
    decode, decode_pairs, encode,
};

#[cfg(feature = "serde")]
use qs_rust::{from_str, to_string};

use crate::support::{
    cases::csharp_internal::{decode_option_invariants, encode_option_invariants},
    imported_case_name,
};

fn s(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn obj(entries: Vec<(&str, Value)>) -> Value {
    Value::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

#[test]
fn dotted_root_primitive_keys_round_trip() {
    let original = obj(vec![("a.b.c", s("x y")), ("d.e", s("z"))]);
    let encoded = encode(
        &original,
        &EncodeOptions::new().with_encode_dot_in_keys(true),
    )
    .unwrap();
    assert_eq!(encoded, "a%252Eb%252Ec=x%20y&d%252Ee=z");

    let decoded = decode(
        &encoded,
        &DecodeOptions::new().with_decode_dot_in_keys(true),
    )
    .unwrap();
    assert_eq!(Value::Object(decoded), original);
}

#[test]
fn dotted_root_keys_remain_escaped_with_function_filters() {
    let encoded = encode(
        &obj(vec![("a.b", s("source"))]),
        &EncodeOptions::new()
            .with_encode_dot_in_keys(true)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _| {
                    if prefix == "a%252Eb" {
                        FilterResult::Replace(s("changed"))
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();
    assert_eq!(encoded, "a%252Eb=changed");
}

#[test]
fn decode_pairs_uses_structured_merge_not_raw_string_rules() {
    let decoded = decode_pairs(
        vec![
            ("a[b]".to_owned(), s("1")),
            ("a[b]".to_owned(), s("2")),
            ("a".to_owned(), Value::Null),
        ],
        &DecodeOptions::new(),
    )
    .unwrap();

    // `null` is a value to merge (6.17.2), so strict merge pairs it with the object
    assert_eq!(
        decoded.get("a"),
        Some(&Value::Array(vec![
            obj(vec![("b", Value::Array(vec![s("1"), s("2")]))]),
            Value::Null,
        ])),
    );
}

#[test]
fn csharp_decode_pairs_skip_empty_keys_and_preserve_object_leaves() {
    let decoded = decode_pairs(
        vec![
            (String::new(), s("ignored")),
            ("root".to_owned(), obj(vec![("inner", s("value"))])),
        ],
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        decoded,
        [("root".to_owned(), obj(vec![("inner", s("value"))]),)].into()
    );
}

#[test]
fn csharp_decode_pairs_respect_duplicate_strategies_and_normalized_collisions() {
    let first = decode_pairs(
        vec![("a".to_owned(), s("1")), ("a".to_owned(), s("2"))],
        &DecodeOptions::new().with_duplicates(Duplicates::First),
    )
    .unwrap();
    assert_eq!(first.get("a"), Some(&s("1")));

    let last = decode_pairs(
        vec![("a".to_owned(), s("1")), ("a".to_owned(), s("2"))],
        &DecodeOptions::new().with_duplicates(Duplicates::Last),
    )
    .unwrap();
    assert_eq!(last.get("a"), Some(&s("2")));

    let combined = decode_pairs(
        vec![("a.b".to_owned(), s("3")), ("a[b]".to_owned(), s("4"))],
        &DecodeOptions::new()
            .with_allow_dots(true)
            .with_duplicates(Duplicates::Combine),
    )
    .unwrap();
    assert_eq!(
        combined.get("a"),
        Some(&obj(vec![("b", Value::Array(vec![s("3"), s("4")]))]))
    );
}

#[test]
fn csharp_decode_pairs_handle_percent_encoded_dot_segments_and_limit_errors() {
    let decoded = decode_pairs(
        vec![("a[%2E]".to_owned(), s("x"))],
        &DecodeOptions::new()
            .with_allow_dots(true)
            .with_decode_dot_in_keys(true),
    )
    .unwrap();
    assert_eq!(decoded.get("a"), Some(&obj(vec![(".", s("x"))])));

    let error = decode_pairs(
        vec![
            ("a".to_owned(), s("1")),
            ("a".to_owned(), s("2")),
            ("a".to_owned(), s("3")),
            ("a".to_owned(), s("4")),
        ],
        &DecodeOptions::new()
            .with_duplicates(Duplicates::Combine)
            .with_list_limit(3)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();
    assert!(matches!(error, DecodeError::ListLimitExceeded { limit: 3 }));
}

#[test]
fn csharp_decode_validation_rejects_zero_parameter_limit() {
    let error = decode("a=1", &DecodeOptions::new().with_parameter_limit(0)).unwrap_err();
    assert!(matches!(error, DecodeError::InvalidParameterLimit));
}

#[test]
fn kotlin_model_defaults_match_the_public_baseline() {
    let decode_defaults = DecodeOptions::new();
    assert!(!decode_defaults.allow_dots());
    assert!(!decode_defaults.decode_dot_in_keys());
    assert_eq!(decode_defaults.list_limit(), 20);
    assert_eq!(decode_defaults.charset(), Charset::Utf8);
    assert_eq!(decode_defaults.parameter_limit(), 1000);
    assert_eq!(decode_defaults.duplicates(), Duplicates::Combine);
    assert!(decode_defaults.strict_merge());
    assert!(
        !decode_defaults
            .clone()
            .with_strict_merge(false)
            .strict_merge()
    );

    let encode_defaults = EncodeOptions::new();
    assert!(encode_defaults.encode());
    assert_eq!(encode_defaults.delimiter(), "&");
    assert_eq!(encode_defaults.list_format(), ListFormat::Indices);
    assert_eq!(encode_defaults.charset(), Charset::Utf8);
    assert!(!encode_defaults.allow_dots());
    assert!(!encode_defaults.encode_dot_in_keys());
}

#[test]
fn option_getters_report_node_defaults_and_builder_values() {
    // Defaults are those of Node qs 6.17.2 (`lib/parse.js` and `lib/stringify.js` `defaults`):
    // allowEmptyArrays, allowSparse, charsetSentinel, comma, ignoreQueryPrefix,
    // interpretNumericEntities, strictDepth and strictNullHandling false, depth 5, parseArrays
    // true; stringify format RFC3986.
    let decode_defaults = DecodeOptions::new();
    assert!(!decode_defaults.allow_empty_lists());
    assert!(!decode_defaults.allow_sparse_lists());
    assert!(!decode_defaults.charset_sentinel());
    assert!(!decode_defaults.comma());
    assert_eq!(decode_defaults.depth(), 5);
    assert!(!decode_defaults.ignore_query_prefix());
    assert!(!decode_defaults.interpret_numeric_entities());
    assert!(decode_defaults.parse_lists());
    assert!(!decode_defaults.strict_depth());
    assert!(!decode_defaults.strict_null_handling());

    let decode_set = DecodeOptions::new()
        .with_allow_empty_lists(true)
        .with_allow_sparse_lists(true)
        .with_charset_sentinel(true)
        .with_comma(true)
        .with_depth(2)
        .with_ignore_query_prefix(true)
        .with_interpret_numeric_entities(true)
        .with_parse_lists(false)
        .with_strict_depth(true)
        .with_strict_null_handling(true);
    assert!(decode_set.allow_empty_lists());
    assert!(decode_set.allow_sparse_lists());
    assert!(decode_set.charset_sentinel());
    assert!(decode_set.comma());
    assert_eq!(decode_set.depth(), 2);
    assert!(decode_set.ignore_query_prefix());
    assert!(decode_set.interpret_numeric_entities());
    assert!(!decode_set.parse_lists());
    assert!(decode_set.strict_depth());
    assert!(decode_set.strict_null_handling());

    let encode_defaults = EncodeOptions::new();
    assert_eq!(encode_defaults.format(), Format::Rfc3986);
    assert!(!encode_defaults.charset_sentinel());
    assert!(!encode_defaults.allow_empty_lists());
    assert!(!encode_defaults.strict_null_handling());

    let encode_set = EncodeOptions::new()
        .with_format(Format::Rfc1738)
        .with_charset_sentinel(true)
        .with_allow_empty_lists(true)
        .with_strict_null_handling(true);
    assert_eq!(encode_set.format(), Format::Rfc1738);
    assert!(encode_set.charset_sentinel());
    assert!(encode_set.allow_empty_lists());
    assert!(encode_set.strict_null_handling());
}

#[test]
fn kotlin_literal_delimiter_guardrails_reject_empty_strings() {
    let decode_error = decode(
        "a=1",
        &DecodeOptions::new().with_delimiter(Delimiter::String(String::new())),
    )
    .unwrap_err();
    assert!(matches!(decode_error, DecodeError::EmptyDelimiter));

    let encode_error = encode(
        &obj(vec![("a", s("1"))]),
        &EncodeOptions::new().with_delimiter(""),
    )
    .unwrap_err();
    assert!(encode_error.is_empty_delimiter());
}

#[test]
fn deep_decode_and_encode_do_not_recurse() {
    let depth = 3000usize;
    let mut query = String::from("leaf=value");
    for _ in 0..depth {
        query = format!("a[{query}]");
    }

    let long_query = query.replace("=value", "=x");
    let _ = decode(&long_query, &DecodeOptions::new().with_depth(depth + 1)).unwrap();

    let mut value = Value::String("x".to_owned());
    for _ in 0..depth {
        value = obj(vec![("a", value)]);
    }

    let root = obj(vec![("root", value)]);
    let encoded = encode(&root, &EncodeOptions::new()).unwrap();
    assert!(encoded.starts_with("root%5Ba%5D"));
}

#[test]
fn bytes_are_encoded_as_percent_escaped_raw_bytes() {
    let value = obj(vec![("data", Value::Bytes(vec![0x41, 0x20, 0xFF]))]);
    let encoded = encode(
        &value,
        &EncodeOptions::new().with_charset(Charset::Iso88591),
    )
    .unwrap();

    assert_eq!(encoded, "data=A%20%FF");
}

#[test]
fn csharp_byte_array_regressions_cover_default_and_encode_false_paths() {
    let default_encoded = encode(
        &obj(vec![("b", Value::Bytes(b"hi".to_vec()))]),
        &EncodeOptions::new(),
    )
    .unwrap();
    assert_eq!(default_encoded, "b=hi");

    let latin1_scalar = encode(
        &obj(vec![("b", Value::Bytes(vec![0xE4]))]),
        &EncodeOptions::new()
            .with_encode(false)
            .with_charset(Charset::Iso88591),
    )
    .unwrap();
    assert_eq!(latin1_scalar, "b=\u{00E4}");

    let latin1_comma = encode(
        &obj(vec![(
            "b",
            Value::Array(vec![Value::Bytes(vec![0xE4]), Value::Bytes(vec![0xF6])]),
        )]),
        &EncodeOptions::new()
            .with_encode(false)
            .with_charset(Charset::Iso88591)
            .with_list_format(ListFormat::Comma),
    )
    .unwrap();
    assert_eq!(latin1_comma, "b=\u{00E4},\u{00F6}");
}

#[test]
fn csharp_swift_and_dart_undefined_examples_map_to_filter_result_omit() {
    let encoded = encode(
        &obj(vec![
            ("a", Value::Null),
            ("b", s("drop-me")),
            ("c", s("keep-me")),
        ]),
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _| {
                    if prefix.ends_with("b") {
                        FilterResult::Omit
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "a=&c=keep-me");
}

#[test]
fn iterable_whitelist_out_of_range_indices_are_omitted() {
    let encoded = encode(
        &obj(vec![("a", Value::Array(vec![s("x"), s("y"), s("z")]))]),
        &EncodeOptions::new()
            .with_encode(false)
            .with_whitelist(Some(vec![
                WhitelistSelector::Key("a".to_owned()),
                WhitelistSelector::Index(1),
                WhitelistSelector::Index(5),
            ])),
    )
    .unwrap();

    assert_eq!(encoded, "a[1]=y");
}

#[test]
fn csharp_option_invariants_hold_for_decode_and_encode_builders() {
    for case in decode_option_invariants() {
        assert_eq!(
            case.options.allow_dots(),
            case.expect_allow_dots,
            "{}: unexpected allow_dots",
            imported_case_name(&case.meta)
        );
        assert_eq!(
            case.options.decode_dot_in_keys(),
            case.expect_decode_dot_in_keys,
            "{}: unexpected decode_dot_in_keys",
            imported_case_name(&case.meta)
        );
    }

    for case in encode_option_invariants() {
        assert_eq!(
            case.options.allow_dots(),
            case.expect_allow_dots,
            "{}: unexpected allow_dots",
            imported_case_name(&case.meta)
        );
        assert_eq!(
            case.options.encode_dot_in_keys(),
            case.expect_encode_dot_in_keys,
            "{}: unexpected encode_dot_in_keys",
            imported_case_name(&case.meta)
        );
    }
}

#[test]
fn swift_model_coverage_decode_error_helpers_expose_stable_metadata() {
    let parameter = DecodeError::ParameterLimitExceeded { limit: 2 };
    assert!(parameter.is_parameter_limit_exceeded());
    assert_eq!(parameter.parameter_limit(), Some(2));
    assert!(!parameter.is_list_limit_exceeded());
    assert!(!parameter.is_depth_exceeded());
    assert!(parameter.to_string().contains("2"));

    let list = DecodeError::ListLimitExceeded { limit: 4 };
    assert!(list.is_list_limit_exceeded());
    assert_eq!(list.list_limit(), Some(4));
    assert_eq!(list.parameter_limit(), None);

    let depth = DecodeError::DepthExceeded { depth: 7 };
    assert!(depth.is_depth_exceeded());
    assert_eq!(depth.depth_limit(), Some(7));
    assert_eq!(depth.list_limit(), None);
}

#[test]
fn swift_model_coverage_encode_error_helpers_expose_stable_metadata() {
    let empty = EncodeError::EmptyDelimiter;
    assert!(empty.is_empty_delimiter());
    assert!(!empty.is_encode_dot_in_keys_requires_allow_dots());
    assert!(empty.to_string().contains("delimiter"));

    let dots = EncodeError::EncodeDotInKeysRequiresAllowDots;
    assert!(dots.is_encode_dot_in_keys_requires_allow_dots());
    assert!(!dots.is_empty_delimiter());
}

#[test]
fn swift_encode_false_invalid_utf8_bytes_remain_visible() {
    let invalid = vec![0xC3, 0x28];
    let expected = String::from_utf8_lossy(&invalid).into_owned();

    let plain = encode(
        &obj(vec![("a", Value::Bytes(invalid.clone()))]),
        &EncodeOptions::new().with_encode(false),
    )
    .unwrap();
    assert_eq!(plain, format!("a={expected}"));

    let comma = encode(
        &obj(vec![("a", Value::Array(vec![Value::Bytes(invalid)]))]),
        &EncodeOptions::new()
            .with_encode(false)
            .with_list_format(ListFormat::Comma),
    )
    .unwrap();
    assert_eq!(comma, format!("a={expected}"));
}

#[test]
fn python_thread_safety_regression_shares_immutable_options_across_threads() {
    let decode_options = Arc::new(
        DecodeOptions::new()
            .with_comma(true)
            .with_allow_dots(true)
            .with_list_limit(6),
    );
    let encode_options = Arc::new(
        EncodeOptions::new()
            .with_allow_dots(true)
            .with_list_format(qs_rust::ListFormat::Comma),
    );
    let value = Arc::new(obj(vec![
        ("letters", Value::Array(vec![s("a"), s("b")])),
        ("user", obj(vec![("name", s("alice"))])),
    ]));

    thread::scope(|scope| {
        for _ in 0..8 {
            let decode_options = Arc::clone(&decode_options);
            let encode_options = Arc::clone(&encode_options);
            let value = Arc::clone(&value);

            scope.spawn(move || {
                for _ in 0..128 {
                    let decoded = decode("letters=a,b&user.name=alice", &decode_options).unwrap();
                    assert_eq!(
                        decoded.get("letters"),
                        Some(&Value::Array(vec![s("a"), s("b")])),
                    );

                    let encoded = encode(&value, &encode_options).unwrap();
                    assert_eq!(encoded, "letters=a,b&user.name=alice");
                }
            });
        }
    });
}

#[cfg(feature = "serde")]
#[test]
fn serde_feature_uses_the_dynamic_semantic_core() {
    #[derive(Debug, PartialEq, serde::Deserialize, serde::Serialize)]
    struct User {
        name: String,
    }

    #[derive(Debug, PartialEq, serde::Deserialize, serde::Serialize)]
    struct Payload {
        user: User,
        tags: Vec<String>,
    }

    let decoded: Payload =
        from_str("user[name]=alice&tags[]=x&tags[]=y", &DecodeOptions::new()).unwrap();
    assert_eq!(
        decoded,
        Payload {
            user: User {
                name: "alice".to_owned(),
            },
            tags: vec!["x".to_owned(), "y".to_owned()],
        }
    );

    let encoded = to_string(
        &decoded,
        &EncodeOptions::new().with_list_format(ListFormat::Brackets),
    )
    .unwrap();
    assert_eq!(encoded, "user%5Bname%5D=alice&tags%5B%5D=x&tags%5B%5D=y");
}

#[test]
fn d9_complete_boundary_acceptance_matrix() {
    let opts = DecodeOptions::new();
    let huge_digits = format!("1{}", "0".repeat(4300));
    let native_usize_max = usize::MAX.to_string();

    // Overflow boundaries (<= MAX_SAFE_ARRAY_INDEX = 2^53 - 1)
    let overflow_boundaries: [&str; 4] =
        ["2147483647", "2147483648", "4294967295", "9007199254740991"];
    for boundary in overflow_boundaries {
        let n: u64 = boundary.parse().unwrap();
        let n1 = (n + 1).to_string();
        let n2 = (n + 2).to_string();

        // Duplicate-combine: a[N]=x&a=y&a=z -> {"a": {"0": "y", "1": "z", "N": "x"}}
        let dup = decode(&format!("a[{boundary}]=x&a=y&a=z"), &opts).unwrap();
        assert_eq!(
            dup.get("a"),
            Some(&obj(vec![(boundary, s("x")), ("0", s("y")), ("1", s("z"))])),
            "duplicate-combine mismatch at boundary {boundary}"
        );

        // Forward append: a[N]=x&a=y -> {"a": {"N": "x", "N+1": "y"}}
        let fwd = decode(&format!("a[{boundary}]=x&a=y"), &opts).unwrap();
        assert_eq!(
            fwd.get("a"),
            Some(&obj(vec![(boundary, s("x")), (&n1, s("y"))])),
            "forward append mismatch at boundary {boundary}"
        );

        // Reverse: a=y&a[N]=x -> {"a": {"0": "y", "N": "x"}}; a source without index 0 keeps its
        // indices (6.17.2)
        let rev = decode(&format!("a=y&a[{boundary}]=x"), &opts).unwrap();
        assert_eq!(
            rev.get("a"),
            Some(&obj(vec![("0", s("y")), (boundary, s("x"))])),
            "reverse placement mismatch at boundary {boundary}"
        );

        // A list that already holds index 0 merges the overflow object like a list: index N
        // is free, so it keeps its place.
        let rev_list = decode(&format!("a=y&a[0]=w&a[{boundary}]=x"), &opts).unwrap();
        assert_eq!(
            rev_list.get("a"),
            Some(&obj(vec![("0", s("y")), ("1", s("w")), (boundary, s("x"))])),
            "list merge mismatch at boundary {boundary}"
        );

        // 2x sequential scalar append: a[N]=x&a=y&[a]=z -> {"a": {"N": "x", "N+1": "y", "N+2": "z"}}
        let two_x = decode(&format!("a[{boundary}]=x&a=y&[a]=z"), &opts).unwrap();
        assert_eq!(
            two_x.get("a"),
            Some(&obj(vec![(boundary, s("x")), (&n1, s("y")), (&n2, s("z"))])),
            "2x append mismatch at boundary {boundary}"
        );
    }

    // Plain-key boundaries (>= 2^53), plus native usize::MAX when > 2^53 - 1
    let mut plain_boundaries: Vec<&str> = vec![
        "9007199254740992",
        "9007199254740993",
        "18446744073709551615",
        huge_digits.as_str(),
    ];
    if (usize::MAX as u64) > 9_007_199_254_740_991 {
        plain_boundaries.push(native_usize_max.as_str());
    }
    for boundary in plain_boundaries {
        // Duplicate-combine: a[N]=x&a=y&a=z -> {"a": {"N": "x", "0": "y", "1": "z"}}
        let dup = decode(&format!("a[{boundary}]=x&a=y&a=z"), &opts).unwrap();
        assert_eq!(
            dup.get("a"),
            Some(&obj(vec![(boundary, s("x")), ("0", s("y")), ("1", s("z"))])),
            "duplicate-combine mismatch at plain boundary len={}",
            boundary.len()
        );

        // Forward: a[N]=x&a=y -> [{"N": "x"}, "y"]
        let fwd = decode(&format!("a[{boundary}]=x&a=y"), &opts).unwrap();
        assert_eq!(
            fwd.get("a"),
            Some(&Value::Array(vec![obj(vec![(boundary, s("x"))]), s("y")])),
            "forward mismatch at plain boundary len={}",
            boundary.len()
        );

        // Reverse: a=y&a[N]=x -> ["y", {"N": "x"}]
        let rev = decode(&format!("a=y&a[{boundary}]=x"), &opts).unwrap();
        assert_eq!(
            rev.get("a"),
            Some(&Value::Array(vec![s("y"), obj(vec![(boundary, s("x"))])])),
            "reverse mismatch at plain boundary len={}",
            boundary.len()
        );

        // 2x sequential append: a[N]=x&a=y&[a]=z -> [{"N": "x"}, "y", "z"]
        let two_x = decode(&format!("a[{boundary}]=x&a=y&[a]=z"), &opts).unwrap();
        assert_eq!(
            two_x.get("a"),
            Some(&Value::Array(vec![
                obj(vec![(boundary, s("x"))]),
                s("y"),
                s("z"),
            ])),
            "2x append mismatch at plain boundary len={}",
            boundary.len()
        );
    }

    // Occupied-key before/after append and shift fixtures
    let exp_before = decode("a[9007199254740991]=x&a[9007199254740992]=kept&a=y", &opts).unwrap();
    assert_eq!(
        exp_before.get("a"),
        Some(&obj(vec![
            ("9007199254740991", s("x")),
            ("9007199254740992", s("kept")),
            ("9007199254740993", s("y")),
        ]))
    );

    let exp_after_append =
        decode("a[9007199254740991]=x&a=y&a[9007199254740992]=kept", &opts).unwrap();
    assert_eq!(
        exp_after_append.get("a"),
        Some(&obj(vec![
            ("9007199254740991", s("x")),
            ("9007199254740992", Value::Array(vec![s("y"), s("kept")])),
        ]))
    );

    // no index 0 in the source, so `x` keeps its index (6.17.2) and `kept` is a distinct key
    let exp_after_shift =
        decode("a=y&a[9007199254740991]=x&a[9007199254740992]=kept", &opts).unwrap();
    assert_eq!(
        exp_after_shift.get("a"),
        Some(&obj(vec![
            ("0", s("y")),
            ("9007199254740991", s("x")),
            ("9007199254740992", s("kept")),
        ]))
    );

    // Consecutive appends and occupied-key collision skipping above 2^53 - 1
    let multi_skip = decode(
        "a[9007199254740991]=x&a[9007199254740992]=e1&a[9007199254740993]=e2&a=y&[a]=z",
        &opts,
    )
    .unwrap();
    assert_eq!(
        multi_skip.get("a"),
        Some(&obj(vec![
            ("9007199254740991", s("x")),
            ("9007199254740992", s("e1")),
            ("9007199254740993", s("e2")),
            ("9007199254740994", s("y")),
            ("9007199254740995", s("z")),
        ]))
    );

    // Soft nested non-[]= comma overflow vs []= inner array retention
    let soft_comma = DecodeOptions::new().with_comma(true).with_list_limit(2);
    assert_eq!(
        decode("a[b]=u,v,w", &soft_comma).unwrap().get("a"),
        Some(&obj(vec![(
            "b",
            obj(vec![("0", s("u")), ("1", s("v")), ("2", s("w"))])
        )]))
    );
    assert_eq!(
        decode("a[b][]=u,v,w", &soft_comma).unwrap().get("a"),
        Some(&obj(vec![(
            "b",
            Value::Array(vec![Value::Array(vec![s("u"), s("v"), s("w")])])
        )]))
    );
}

#[test]
fn v6_17_1_u6_u7_u12_u17_u18_u20_u21_u24_regressions() {
    // U6: allowDots only rewrites depth-0 dots; stray `]` clamps at depth 0.
    let dots = DecodeOptions::new().with_allow_dots(true);
    assert_eq!(
        decode("outer[a.b]=1", &dots).unwrap().get("outer"),
        Some(&obj(vec![("a.b", s("1"))]))
    );
    assert_eq!(
        decode("a].b=c", &dots).unwrap().get("a]"),
        Some(&obj(vec![("b", s("c"))]))
    );
    assert_eq!(
        decode("a]].b[c.d]=e", &dots).unwrap().get("a]]"),
        Some(&obj(vec![("b", obj(vec![("c.d", s("e"))]))]))
    );

    // U7: %-free decode fast path (both UTF-8 and ISO-8859-1).
    for charset in [Charset::Utf8, Charset::Iso88591] {
        let decoded = decode(
            "a+b=c+d&plain=value",
            &DecodeOptions::new().with_charset(charset),
        )
        .unwrap();
        assert_eq!(decoded.get("a b"), Some(&s("c d")));
        assert_eq!(decoded.get("plain"), Some(&s("value")));
    }

    // U12: `]=` split precedence cases & bracketed vs unbracketed comma distinction.
    assert_eq!(
        decode("a=b[c]=d", &DecodeOptions::new())
            .unwrap()
            .get("a=b"),
        Some(&obj(vec![("c", s("d"))]))
    );
    // Node `qs` 6.17.2: an encoded `%5D=` after the first `=` no longer ends the key unless a
    // bracket group opened before that `=`.
    assert_eq!(
        decode("q=%5B1%5D=2", &DecodeOptions::new())
            .unwrap()
            .get("q"),
        Some(&s("[1]=2"))
    );
    assert_eq!(
        decode("role=guest%5Bx%5Dy%5D=z", &DecodeOptions::new())
            .unwrap()
            .get("role"),
        Some(&s("guest[x]y]=z"))
    );
    assert_eq!(
        decode("role=guest%5D=admin", &DecodeOptions::new())
            .unwrap()
            .get("role"),
        Some(&s("guest]=admin"))
    );
    assert_eq!(
        decode("a[]=b,c&a[]=d", &DecodeOptions::new().with_comma(true))
            .unwrap()
            .get("a"),
        Some(&Value::Array(vec![
            Value::Array(vec![s("b"), s("c")]),
            s("d"),
        ]))
    );
    assert_eq!(
        decode("a=b,c&a=d", &DecodeOptions::new().with_comma(true))
            .unwrap()
            .get("a"),
        Some(&Value::Array(vec![s("b"), s("c"), s("d")]))
    );

    // U17: interpret_numeric_entities preserves comma arrays, empty strings, decoded commas,
    // sentinel-selected Latin-1, and comma-overflow containers (both default and custom decoders).
    let latin1_entities = DecodeOptions::new()
        .with_comma(true)
        .with_charset(Charset::Iso88591)
        .with_interpret_numeric_entities(true);
    assert_eq!(
        decode("a=%26%239786%3B,,%26%2344%3B", &latin1_entities)
            .unwrap()
            .get("a"),
        Some(&Value::Array(vec![s("☺"), s(""), s(",")]))
    );
    assert_eq!(
        decode(
            "utf8=%26%2310003%3B&a=%26%239786%3B,%26%23128512%3B",
            &DecodeOptions::new()
                .with_comma(true)
                .with_charset_sentinel(true)
                .with_interpret_numeric_entities(true),
        )
        .unwrap()
        .get("a"),
        Some(&Value::Array(vec![s("☺"), s("😀")]))
    );
    let comma_overflow_opts = latin1_entities.clone().with_list_limit(2);
    let overflow_query = "a=%26%239786%3B,c%20d,e%2Bf";
    let expected_overflow = obj(vec![("0", s("☺")), ("1", s("c d")), ("2", s("e+f"))]);
    assert_eq!(
        decode(overflow_query, &comma_overflow_opts)
            .unwrap()
            .get("a"),
        Some(&expected_overflow)
    );
    let custom_comma_overflow =
        comma_overflow_opts.with_decoder(Some(qs_rust::DecodeDecoder::new(|raw, _, _| {
            raw.replace("%26%239786%3B", "&#9786;")
                .replace("%20", " ")
                .replace("%2B", "+")
        })));
    assert_eq!(
        decode(overflow_query, &custom_comma_overflow)
            .unwrap()
            .get("a"),
        Some(&expected_overflow)
    );

    // U18: case-insensitive %2e / %2E with decode_dot_in_keys in parent and child keys.
    let dot_keys = DecodeOptions::new().with_decode_dot_in_keys(true);
    assert_eq!(
        decode("a%252eb.c%252Ed=1", &dot_keys).unwrap().get("a.b"),
        Some(&obj(vec![("c.d", s("1"))]))
    );

    // U20: depth: 0 keeps keys flat except one wrapping [...] pair.
    let depth0 = DecodeOptions::new().with_depth(0);
    assert_eq!(decode("[a]=b", &depth0).unwrap().get("a"), Some(&s("b")));
    assert_eq!(decode("[]=x", &depth0).unwrap().get("0"), Some(&s("x")));
    assert_eq!(
        decode("[[toString]]=foo", &depth0)
            .unwrap()
            .get("[toString]"),
        Some(&s("foo"))
    );
    assert_eq!(
        decode("x[toString]=foo", &depth0)
            .unwrap()
            .get("x[toString]"),
        Some(&s("foo"))
    );
    assert_eq!(
        decode("[abc=v", &depth0).unwrap().get("[abc"),
        Some(&s("v"))
    );
    assert_eq!(
        decode("[a]b=foo", &depth0).unwrap().get("[a]b"),
        Some(&s("foo"))
    );
    assert_eq!(
        decode("a%5Bb%5D=c", &depth0).unwrap().get("a[b]"),
        Some(&s("c"))
    );

    // U21: unified sparse+dense list merges with occupied-slot counting.
    let default_opts = DecodeOptions::new();
    assert_eq!(
        decode("a[]=x&a[2]=z&a[1]=y", &default_opts)
            .unwrap()
            .get("a"),
        Some(&Value::Array(vec![s("x"), s("y"), s("z")]))
    );
    assert_eq!(
        decode("a[]=new&a[19]=19&a[0]=0", &default_opts)
            .unwrap()
            .get("a"),
        Some(&Value::Array(vec![s("new"), s("19"), s("0")]))
    );
    assert_eq!(
        decode("a[19]=x&a=y", &default_opts).unwrap().get("a"),
        Some(&Value::Array(vec![s("x"), s("y")]))
    );
    assert_eq!(
        decode("a[1][0]=x&a[1][1]=y", &default_opts)
            .unwrap()
            .get("a"),
        Some(&Value::Array(vec![Value::Array(vec![s("x"), s("y")])]))
    );
    assert_eq!(
        decode(
            "a[1]=x&a[]=y&a[]=z",
            &DecodeOptions::new().with_list_limit(2)
        )
        .unwrap()
        .get("a"),
        Some(&obj(vec![("0", s("y")), ("1", s("x")), ("2", s("z"))]))
    );
    assert!(
        decode(
            "a[1]=x&a[]=y&a[]=z",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
        )
        .unwrap_err()
        .is_list_limit_exceeded()
    );

    // U24: astral entities (0x10000..=0x10FFFF) and leading zeros end-to-end.
    let entity_opts = DecodeOptions::new()
        .with_charset(Charset::Iso88591)
        .with_interpret_numeric_entities(true);
    let entities = decode(
        "a=%26%2365536%3B&b=%26%23128512%3B&c=%26%231114111%3B&d=%26%23000065%3B&e=%26%230000%3B",
        &entity_opts,
    )
    .unwrap();
    assert_eq!(entities.get("a"), Some(&s("\u{10000}")));
    assert_eq!(entities.get("b"), Some(&s("😀")));
    assert_eq!(entities.get("c"), Some(&s("\u{10FFFF}")));
    assert_eq!(entities.get("d"), Some(&s("A")));
    assert_eq!(entities.get("e"), Some(&s("\0")));
}

#[test]
fn top_level_numeric_overflow_retains_subsequent_flat_fields_in_decode_and_decode_pairs() {
    let opts = DecodeOptions::new();
    let decoded = decode("[21]=a&b=x&22=y", &opts).unwrap();
    assert_eq!(decoded.get("21"), Some(&s("a")));
    assert_eq!(decoded.get("b"), Some(&s("x")));
    assert_eq!(decoded.get("22"), Some(&s("y")));

    let pairs = decode_pairs(
        vec![
            ("[21]".to_owned(), s("a")),
            ("b".to_owned(), s("x")),
            ("22".to_owned(), s("y")),
        ],
        &opts,
    )
    .unwrap();
    assert_eq!(pairs.get("21"), Some(&s("a")));
    assert_eq!(pairs.get("b"), Some(&s("x")));
    assert_eq!(pairs.get("22"), Some(&s("y")));
}

#[test]
fn sparse_combine_and_scalar_first_sparse_merges_match_node_v6_17_2() {
    // Sparse elements count as the elements they are (6.17.2): two elements fit a limit of two,
    // so the strict limit does not trip and the empty-bracket sparse child keeps slot "1".
    for strict in [false, true] {
        let decoded = decode(
            "a[q][1]=v&a[0]=x&a[0][1]=z&a[][1]=",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(strict),
        )
        .unwrap();
        assert_eq!(
            decoded.get("a"),
            Some(&obj(vec![
                ("q", Value::Array(vec![s("v")])),
                ("0", Value::Array(vec![s("x"), s("z")])),
                ("1", s("")),
            ]))
        );
    }

    // Stage 7 Finding 2: a[][1]=w preserves slot 1 through [] combine so a[1]=z appends after x.
    assert_eq!(
        decode("a[][1]=w&a[2]=x&a[1]=z", &DecodeOptions::new())
            .unwrap()
            .get("a"),
        Some(&Value::Array(vec![s("w"), s("x"), s("z")]))
    );

    // Stage 7 Finding 3: scalar-first sparse comma merge preserves slot 2 before [a]=q,x,y.
    let comma_opts = DecodeOptions::new().with_comma(true).with_list_limit(2);
    let comma = decode("a=&a[1][1]=q,x,y&[a]=q,x,y", &comma_opts).unwrap();
    assert_eq!(
        comma.get("a"),
        Some(&obj(vec![
            ("0", s("")),
            ("1", s("x")),
            (
                "2",
                Value::Array(vec![obj(vec![("0", s("q")), ("1", s("x")), ("2", s("y"))])])
            ),
            ("3", s("q")),
            ("4", s("y")),
        ]))
    );
}

/// Index `4294967294` is the last slot of a list `usize::MAX` long on a 32-bit target, where a
/// 64-bit target still has room.
#[cfg(target_pointer_width = "32")]
#[test]
fn growing_a_list_past_usize_max_is_a_limit_error_on_32_bit() {
    let options = DecodeOptions::new().with_list_limit(usize::MAX);
    for query in ["a[4294967294]=x&a=y", "a=y&a[4294967294]=x"] {
        let error = decode(query, &options).unwrap_err();
        assert_eq!(error.list_limit(), Some(usize::MAX), "{query}");
    }

    for (query, expected) in [
        ("a[4294967293]=x&a=y", ["x", "y"]),
        ("a=y&a[4294967293]=x", ["y", "x"]),
    ] {
        let decoded = decode(query, &options).unwrap();
        let expected = expected.map(|item| Value::String(item.to_owned()));
        assert_eq!(
            decoded.get("a"),
            Some(&Value::Array(expected.to_vec())),
            "{query}"
        );
    }
}
