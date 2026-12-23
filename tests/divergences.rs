use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use qs_rust::{
    Charset, DecodeDecoder, DecodeKind, DecodeOptions, Delimiter, EncodeFilter, EncodeOptions,
    FilterResult, FunctionFilter, ListFormat, Value, decode, encode,
};
use regex::Regex;

#[test]
fn node_compatible_parameter_counting_still_counts_sentinels_and_empty_keys() {
    let decoded = decode(
        "=&utf8=%E2%9C%93&a[]=b&a[]=c",
        &DecodeOptions::new()
            .with_charset_sentinel(true)
            .with_list_limit(1),
    )
    .unwrap();

    assert_eq!(
        decoded.get("a"),
        Some(&Value::Object(
            [
                ("0".to_owned(), Value::String("b".to_owned())),
                ("1".to_owned(), Value::String("c".to_owned())),
            ]
            .into()
        ))
    );
    assert!(!decoded.contains_key(""));
}

#[test]
fn shared_port_decode_decoder_is_key_aware_and_composes_with_dot_and_numeric_entities() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let options = DecodeOptions::new()
        .with_allow_dots(true)
        .with_decode_dot_in_keys(true)
        .with_charset(Charset::Iso88591)
        .with_interpret_numeric_entities(true)
        .with_decoder(Some(DecodeDecoder::new(move |input, charset, kind| {
            capture.lock().unwrap().push((kind, charset));
            match kind {
                DecodeKind::Key => input.to_owned(),
                DecodeKind::Value => input
                    .replace("%26", "&")
                    .replace("%23", "#")
                    .replace("%3B", ";"),
            }
        })));

    let decoded = decode("a%2Eb=%26%239786%3B", &options).unwrap();

    assert_eq!(
        decoded,
        [("a.b".to_owned(), Value::String("☺".to_owned()))].into()
    );

    let seen = seen.lock().unwrap();
    assert!(seen.contains(&(DecodeKind::Key, Charset::Iso88591)));
    assert!(seen.contains(&(DecodeKind::Value, Charset::Iso88591)));
}

#[test]
fn shared_port_encode_extensions_are_opt_in_and_do_not_change_default_node_mode() {
    let value = Value::Object(
        [(
            "a".to_owned(),
            Value::Array(vec![
                Value::Null,
                Value::String("x".to_owned()),
                Value::Null,
            ]),
        )]
        .into(),
    );

    let default_output = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_list_format(ListFormat::Comma),
    )
    .unwrap();
    let compacted = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_list_format(ListFormat::Comma)
            .with_comma_compact_nulls(true),
    )
    .unwrap();

    assert_eq!(default_output, "a=,x,");
    assert_eq!(compacted, "a=x");
}

#[test]
fn shared_port_function_filter_can_omit_branches_without_undefined_public_values() {
    let encoded = encode(
        &Value::Object(
            [
                ("keep".to_owned(), Value::String("x".to_owned())),
                ("drop".to_owned(), Value::String("y".to_owned())),
            ]
            .into(),
        ),
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _value| {
                    if prefix.ends_with("drop") {
                        FilterResult::Omit
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "keep=x");
}

#[test]
fn node_compatible_depth_zero_normalizes_dots_before_preserving_key() {
    let decoded = decode(
        "a.b=c",
        &DecodeOptions::new().with_allow_dots(true).with_depth(0),
    )
    .unwrap();

    assert_eq!(
        decoded,
        IndexMap::from([("a[b]".to_owned(), Value::String("c".to_owned()))])
    );
}

#[test]
fn wpt_url_empty_name_pairs_are_skipped_in_qs_mode() {
    let decoded = decode("=b", &DecodeOptions::new()).unwrap();

    assert!(
        decoded.is_empty(),
        "wpt/url/urlencoded-parser.any.js preserves the empty-name pair, but qs_rust intentionally skips it"
    );
}

#[test]
fn wpt_url_broken_utf8_does_not_use_whatwg_replacement_characters() {
    let replacement_cases = [
        ("%FF", "%FF"),
        ("%FE%FF", "%FE%FF"),
        ("%C2", "%C2"),
        ("%C2x", "%C2x"),
    ];

    for (query, expected_key) in replacement_cases {
        let decoded = decode(query, &DecodeOptions::new()).unwrap();
        assert_eq!(
            decoded,
            IndexMap::from([(expected_key.to_owned(), Value::String(String::new()))]),
            "wpt/url/urlencoded-parser.any.js would decode {query:?} with replacement characters"
        );
    }
}

#[test]
fn wpt_url_default_encode_mode_stays_in_rfc3986_space_mode() {
    let encoded = encode(
        &Value::Object(IndexMap::from([(
            "a".to_owned(),
            Value::String("b c".to_owned()),
        )])),
        &EncodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        encoded, "a=b%20c",
        "wpt/url/urlsearchparams-stringifier.any.js expects WHATWG/RFC1738-style '+' only when callers opt into that mode"
    );
}

#[test]
fn numeric_entities_past_the_code_point_range_are_replacement_characters_in_iso88591_mode() {
    // Decision A (Node `qs` 6.17.2) supersedes D4's "stay literal", and keeps D4's bounded digit
    // parsing: a 4,300-digit entity is read in linear time and ends as U+FFFD.
    let options = DecodeOptions::new()
        .with_charset(Charset::Iso88591)
        .with_interpret_numeric_entities(true);
    let huge_digits = format!("1{}", "0".repeat(4300));
    let query = format!("a=%26%231114112%3B&b=%26%23{huge_digits}%3B&c=%26%2355357%3B");
    let decoded = decode(&query, &options).unwrap();
    assert_eq!(
        decoded.get("a"),
        Some(&Value::String("\u{FFFD}".to_owned()))
    );
    assert_eq!(
        decoded.get("b"),
        Some(&Value::String("\u{FFFD}".to_owned()))
    );
    assert_eq!(
        decoded.get("c"),
        Some(&Value::String("\u{FFFD}".to_owned()))
    );
}

#[test]
fn d7_iso88591_whatwg_keeps_rust_latin1_byte_encoding_and_single_codepoint_entities() {
    let encoded = encode(
        &Value::Object(IndexMap::from([(
            "a".to_owned(),
            Value::String("*~()@/_ +é😀".to_owned()),
        )])),
        &EncodeOptions::new()
            .with_charset(Charset::Iso88591)
            .with_format(qs_rust::Format::Whatwg),
    )
    .unwrap();
    assert_eq!(encoded, "a=*%7E%28%29%40%2F_+%2B%E9%26%23128512%3B");
}

#[test]
fn d9_indices_at_or_above_two_to_the_53_stay_plain_string_keys() {
    let opts = DecodeOptions::new();

    // 2^53 stays a plain string key (avoiding JS IEEE-754 precision-loss overwrite).
    let at_two_53 = decode("a[9007199254740992]=x&a=y", &opts).unwrap();
    assert_eq!(
        at_two_53.get("a"),
        Some(&Value::Array(vec![
            Value::Object(IndexMap::from([(
                "9007199254740992".to_owned(),
                Value::String("x".to_owned()),
            )])),
            Value::String("y".to_owned()),
        ]))
    );

    // 2x sequential append past 2^53 - 1 retains all three values.
    let two_appends = decode("a[9007199254740991]=x&a=y&[a]=z", &opts).unwrap();
    assert_eq!(
        two_appends.get("a"),
        Some(&Value::Object(IndexMap::from([
            ("9007199254740991".to_owned(), Value::String("x".to_owned())),
            ("9007199254740992".to_owned(), Value::String("y".to_owned())),
            ("9007199254740993".to_owned(), Value::String("z".to_owned())),
        ])))
    );
}

#[test]
fn scalar_first_sparse_merge_counts_elements_not_holes_for_v6_17_2_parity() {
    // Matches Node qs v6.17.2: `[s].concat([<empty>, x])` holds two elements, which fit a
    // list_limit of 2 whether or not the limit is strict, and the hole is compacted away.
    for strict in [false, true] {
        let decoded = decode(
            "a=s&a[1]=x",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(strict),
        )
        .unwrap();
        assert_eq!(
            decoded.get("a"),
            Some(&Value::Array(vec![
                Value::String("s".to_owned()),
                Value::String("x".to_owned()),
            ]))
        );
    }

    // Three elements past a list_limit of 2 overflow, or throw when strict.
    let strict_err = decode(
        "a=s&a[1]=x&a[2]=y",
        &DecodeOptions::new()
            .with_list_limit(2)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();
    assert!(strict_err.is_list_limit_exceeded());
}

#[test]
fn rust_comma_whitelist_preserves_selector_order_without_sorting() {
    let encoded = encode(
        &Value::Object(IndexMap::from([(
            "a".to_owned(),
            Value::Array(vec![
                Value::String("x".to_owned()),
                Value::String("y".to_owned()),
                Value::String("z".to_owned()),
            ]),
        )])),
        &EncodeOptions::new()
            .with_list_format(ListFormat::Comma)
            .with_whitelist(Some(vec![
                qs_rust::WhitelistSelector::Key("a".to_owned()),
                qs_rust::WhitelistSelector::Index(2),
                qs_rust::WhitelistSelector::Index(0),
            ]))
            .with_sort(qs_rust::SortMode::LexicographicAsc),
    )
    .unwrap();
    assert_eq!(encoded, "a=z,x");
}

#[test]
fn rust_regex_delimiter_drops_what_capture_groups_match() {
    // Node's `split` keeps captured text as parts: `/(&)/` adds a key `&` and, being a third part,
    // throws at a parameter limit of 2. `/&|(;)/` throws a `TypeError` on this input.
    let expected = decode("a=1&b=2", &DecodeOptions::new()).unwrap();
    for pattern in ["(&)", "([&;])", "&|(;)"] {
        let options = DecodeOptions::new()
            .with_delimiter(Delimiter::Regex(Regex::new(pattern).unwrap()))
            .with_parameter_limit(2)
            .with_throw_on_limit_exceeded(true);
        assert_eq!(decode("a=1&b=2", &options).unwrap(), expected, "{pattern}");
    }
}
