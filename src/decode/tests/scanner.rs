use super::{
    Charset, DecodeDecoder, DecodeOptions, Delimiter, Regex, ScannedPart, Value, decode,
    dot_to_bracket_top_level, parse_query_string_values, split_key_into_segments,
};
use crate::options::DecodeKind;

#[test]
fn split_key_into_segments_handles_dots_and_unterminated_groups() {
    assert_eq!(
        split_key_into_segments("user.email.name", true, 5, false).unwrap(),
        vec!["user".to_owned(), "[email]".to_owned(), "[name]".to_owned()]
    );
    assert_eq!(
        split_key_into_segments("a[b][c][d]", false, 2, false).unwrap(),
        vec![
            "a".to_owned(),
            "[b]".to_owned(),
            "[c]".to_owned(),
            "[[d]]".to_owned()
        ]
    );
    assert_eq!(
        split_key_into_segments("[", false, 5, false).unwrap(),
        vec!["[[]".to_owned()]
    );
    assert_eq!(
        split_key_into_segments("a[b[c]", false, 5, true).unwrap(),
        vec!["a".to_owned(), "[[b[c]]".to_owned()]
    );
    assert_eq!(
        split_key_into_segments("a.b", true, 0, false).unwrap(),
        vec!["a[b]".to_owned()]
    );
}

#[test]
fn dot_to_bracket_top_level_preserves_degenerate_dots() {
    assert_eq!(dot_to_bracket_top_level("a..b"), "a.[b]");
    assert_eq!(dot_to_bracket_top_level("a.[b]"), "a.[b]");
    assert_eq!(dot_to_bracket_top_level("a[.].c"), "a[.][c]");
}

#[test]
fn dot_before_bracket_preserves_literal_dot_in_parent_key() {
    let decoded = decode("a.[b]=x", &DecodeOptions::new().with_allow_dots(true)).unwrap();

    assert_eq!(
        decoded.get("a."),
        Some(&Value::Object(
            [("b".to_owned(), Value::String("x".to_owned()))].into()
        ))
    );
}

#[test]
fn parse_query_string_values_rejects_empty_string_delimiter() {
    let error = parse_query_string_values(
        "a=1",
        &DecodeOptions::new().with_delimiter(Delimiter::String(String::new())),
    )
    .unwrap_err();

    assert!(matches!(error, crate::error::DecodeError::EmptyDelimiter));
}

#[test]
fn parse_query_string_values_preserves_bracket_equals_split_precedence() {
    let decoded = decode("=x]=y", &DecodeOptions::new()).unwrap();
    assert_eq!(decoded.get("=x]"), Some(&Value::String("y".to_owned())));
}

#[test]
fn scanned_part_metadata_matches_split_suffix_and_sentinel_expectations() {
    let structured = ScannedPart::new("a%5D=x");
    assert_eq!(structured.split_pos, Some(4));
    assert!(!structured.has_bracket_suffix_assignment);
    assert!(!structured.is_charset_sentinel);
    assert_eq!(structured.sentinel_charset, None);

    let bracket_suffix = ScannedPart::new("tags[]=a,b");
    assert_eq!(bracket_suffix.split_pos, Some(6));
    assert!(bracket_suffix.has_bracket_suffix_assignment);
    assert!(!bracket_suffix.is_charset_sentinel);

    let utf8 = ScannedPart::new("utf8=%E2%9C%93");
    assert!(utf8.is_charset_sentinel);
    assert_eq!(utf8.sentinel_charset, Some(Charset::Utf8));
}

#[test]
fn scanned_part_metadata_tracks_default_fast_path_flags() {
    let flat = ScannedPart::new("k1=value");
    assert!(!flat.key_has_escape_or_plus);
    assert!(!flat.key_has_percent);
    assert!(!flat.key_has_open_bracket);
    assert!(!flat.key_has_dot);
    assert!(!flat.value_has_escape_or_plus);
    assert!(!flat.value_has_numeric_entity_candidate);
    assert_eq!(flat.value_comma_count, 0);

    let encoded = ScannedPart::new("a%2Eb=a,b%20c");
    assert!(encoded.key_has_escape_or_plus);
    assert!(encoded.key_has_percent);
    assert!(!encoded.key_has_open_bracket);
    assert!(!encoded.key_has_dot);
    assert!(encoded.value_has_escape_or_plus);
    assert!(!encoded.value_has_numeric_entity_candidate);
    assert_eq!(encoded.value_comma_count, 1);

    let numeric_entity = ScannedPart::new("a=%26%239786%3B");
    assert!(numeric_entity.value_has_escape_or_plus);
    assert!(numeric_entity.value_has_numeric_entity_candidate);

    let repartitioned = ScannedPart::new("a+%5D=x");
    assert!(repartitioned.key_has_escape_or_plus);

    let hash_numeric_entity = ScannedPart::new("a=#123");
    assert!(hash_numeric_entity.value_has_numeric_entity_candidate);
}

#[test]
fn parse_query_string_values_skip_adjacent_empty_segments_for_string_and_regex_delimiters() {
    let string_parsed = parse_query_string_values("a=1&&b=2&&", &DecodeOptions::new()).unwrap();
    assert_eq!(
        super::finalize_flat(string_parsed.values, &DecodeOptions::new()).unwrap(),
        [
            ("a".to_owned(), Value::String("1".to_owned())),
            ("b".to_owned(), Value::String("2".to_owned()))
        ]
        .into()
    );

    let regex_options =
        DecodeOptions::new().with_delimiter(Delimiter::Regex(Regex::new("[;,]").unwrap()));
    let regex_parsed = parse_query_string_values("a=1;b=2,,c=3;;", &regex_options).unwrap();
    assert_eq!(
        super::finalize_flat(regex_parsed.values, &regex_options).unwrap(),
        [
            ("a".to_owned(), Value::String("1".to_owned())),
            ("b".to_owned(), Value::String("2".to_owned())),
            ("c".to_owned(), Value::String("3".to_owned()))
        ]
        .into()
    );
}

#[test]
fn zero_width_regex_boundaries_keep_raw_decoder_slices_aligned_and_stop_at_the_limit() {
    // The decoder sees raw slices even though the delimiter is matched on bracket-normalized
    // text. A zero-width match at either end must not shift those offsets.
    let raw = DecodeOptions::new()
        .with_delimiter(Delimiter::Regex(Regex::new("^|&|$").unwrap()))
        .with_parameter_limit(2)
        .with_throw_on_limit_exceeded(true)
        .with_decoder(Some(DecodeDecoder::new(|input, _charset, _kind| {
            input.to_owned()
        })));
    let parsed = parse_query_string_values("a%5Bb%5D=1&c=%5Dd", &raw).unwrap();
    assert_eq!(
        super::finalize_flat(parsed.values, &raw).unwrap(),
        [
            ("a%5Bb%5D".to_owned(), Value::String("1".to_owned())),
            ("c".to_owned(), Value::String("%5Dd".to_owned())),
        ]
        .into()
    );

    // The split is lazy: a long tail past the limit is never split into parts.
    let input = format!("abc{}", "d".repeat(1 << 20));
    let empty = Delimiter::Regex(Regex::new("(?:)").unwrap());
    let soft = DecodeOptions::new()
        .with_delimiter(empty.clone())
        .with_parameter_limit(3);
    let parsed = parse_query_string_values(&input, &soft).unwrap();
    assert_eq!(
        super::finalize_flat(parsed.values, &soft).unwrap(),
        [
            ("a".to_owned(), Value::String(String::new())),
            ("b".to_owned(), Value::String(String::new())),
            ("c".to_owned(), Value::String(String::new())),
        ]
        .into()
    );
    let strict = soft.with_throw_on_limit_exceeded(true);
    assert!(matches!(
        parse_query_string_values(&input, &strict),
        Err(crate::DecodeError::ParameterLimitExceeded { limit: 3 })
    ));
}

#[test]
fn charset_detection_and_regex_custom_paths_cover_remaining_scanner_edges() {
    let custom_regex = DecodeOptions::new()
        .with_delimiter(Delimiter::Regex(Regex::new("[&;]").unwrap()))
        .with_decoder(Some(DecodeDecoder::new(
            |input, _charset, kind| match kind {
                DecodeKind::Key => input.to_owned(),
                DecodeKind::Value => input.to_ascii_uppercase(),
            },
        )));
    let parsed = parse_query_string_values("name=one;other=two", &custom_regex).unwrap();
    assert_eq!(
        super::finalize_flat(parsed.values, &custom_regex).unwrap(),
        [
            ("name".to_owned(), Value::String("ONE".to_owned())),
            ("other".to_owned(), Value::String("TWO".to_owned())),
        ]
        .into()
    );

    let empty_delimiter = parse_query_string_values(
        "utf8=%E2%9C%93",
        &DecodeOptions::new()
            .with_charset_sentinel(true)
            .with_delimiter(Delimiter::String(String::new())),
    )
    .unwrap_err();
    assert!(matches!(
        empty_delimiter,
        crate::error::DecodeError::EmptyDelimiter
    ));

    let trailing_single = decode(
        "utf8=%E2%9C%93&a=1&",
        &DecodeOptions::new()
            .with_charset(Charset::Iso88591)
            .with_charset_sentinel(true),
    )
    .unwrap();
    assert_eq!(
        trailing_single.get("a"),
        Some(&Value::String("1".to_owned()))
    );

    let trailing_multi = decode(
        "a=1&&",
        &DecodeOptions::new()
            .with_charset_sentinel(true)
            .with_delimiter(Delimiter::String("&&".to_owned())),
    )
    .unwrap();
    assert_eq!(
        trailing_multi.get("a"),
        Some(&Value::String("1".to_owned()))
    );
}

#[test]
fn raw_parse_marks_only_potentially_structured_inputs_for_follow_up_scan() {
    let flat = parse_query_string_values("a=1&b=2", &DecodeOptions::new()).unwrap();
    assert!(!flat.has_any_structured_syntax);

    let bracketed = parse_query_string_values("a[b]=1&c=2", &DecodeOptions::new()).unwrap();
    assert!(bracketed.has_any_structured_syntax);

    let dotted =
        parse_query_string_values("a.b=1", &DecodeOptions::new().with_allow_dots(true)).unwrap();
    assert!(dotted.has_any_structured_syntax);

    let encoded_dot =
        parse_query_string_values("a%2Eb=1", &DecodeOptions::new().with_allow_dots(true)).unwrap();
    assert!(encoded_dot.has_any_structured_syntax);
}

#[test]
fn one_byte_literal_delimiter_scanner_matches_public_decode_behavior() {
    let decoded = decode("a=1&b=2&&c=3", &DecodeOptions::new()).unwrap();
    assert_eq!(
        decoded,
        [
            ("a".to_owned(), Value::String("1".to_owned())),
            ("b".to_owned(), Value::String("2".to_owned())),
            ("c".to_owned(), Value::String("3".to_owned())),
        ]
        .into()
    );
}

#[test]
fn multi_byte_literal_delimiter_scanner_preserves_split_precedence_and_sentinels() {
    let options = DecodeOptions::new()
        .with_delimiter(Delimiter::String("&&".to_owned()))
        .with_charset(Charset::Iso88591)
        .with_charset_sentinel(true);

    let decoded = decode("utf8=%E2%9C%93&&a%5D=x&&b=2", &options).unwrap();
    assert_eq!(
        decoded,
        [
            ("a]".to_owned(), Value::String("x".to_owned())),
            ("b".to_owned(), Value::String("2".to_owned())),
        ]
        .into()
    );
}

#[test]
fn bracket_suffix_comma_values_become_nested_arrays() {
    let decoded = decode("tags[]=a,b", &DecodeOptions::new().with_comma(true)).unwrap();
    assert_eq!(
        decoded.get("tags"),
        Some(&Value::Array(vec![Value::Array(vec![
            Value::String("a".to_owned()),
            Value::String("b".to_owned()),
        ])]))
    );

    // U3 (25257d9): `[]=` inside a value must NOT trigger bracket-suffix wrapping.
    let raw_part_marker = decode("a[b]=1,2[]=", &DecodeOptions::new().with_comma(true)).unwrap();
    assert_eq!(
        raw_part_marker.get("a"),
        Some(&Value::Object(
            [(
                "b".to_owned(),
                Value::Array(vec![
                    Value::String("1".to_owned()),
                    Value::String("2[]=".to_owned()),
                ]),
            )]
            .into()
        ))
    );
}

#[test]
fn empty_bracket_assignment_anchors_strictly_at_key_value_split() {
    // Literal and percent-encoded empty-bracket forms at key/value split point.
    for part in [
        "a[]=1",
        "a%5B%5D=1",
        "a%5b%5d=1",
        "a%5B]=1",
        "a%5b]=1",
        "a[%5D=1",
        "a[%5d=1",
        "[]=1",
    ] {
        assert!(
            ScannedPart::new(part).has_bracket_suffix_assignment,
            "expected bracket suffix assignment for {part:?}"
        );
    }

    // A key that ends in `[]` is an empty-bracket key whether or not it has a value, so a bare
    // `a[]` combines duplicates like `a[]=` does (Node `qs` 6.17.2).
    for part in ["a[]", "a%5B%5D", "[]", "a%5b%5D"] {
        assert!(
            ScannedPart::new(part).has_bracket_suffix_assignment,
            "expected bracket suffix assignment for {part:?}"
        );
    }

    // `[]=` inside values MUST NOT match.
    for part in ["a[b]=2[]=3", "a[b]=1,2[]=3", "a[b]=%5B%5D=x"] {
        assert!(
            !ScannedPart::new(part).has_bracket_suffix_assignment,
            "did not expect bracket suffix assignment for {part:?}"
        );
    }

    // HPP duplicate bypass protection: value containing `[]=` respects Duplicates::First/Last.
    let first = decode(
        "a[b]=1&a[b]=2[]=3",
        &DecodeOptions::new().with_duplicates(crate::Duplicates::First),
    )
    .unwrap();
    assert_eq!(
        first.get("a"),
        Some(&Value::Object(
            [("b".to_owned(), Value::String("1".to_owned()))].into()
        ))
    );
    let last = decode(
        "a[b]=1&a[b]=2[]=3",
        &DecodeOptions::new().with_duplicates(crate::Duplicates::Last),
    )
    .unwrap();
    assert_eq!(
        last.get("a"),
        Some(&Value::Object(
            [("b".to_owned(), Value::String("2[]=3".to_owned()))].into()
        ))
    );

    // Mixed-encoded empty-bracket keys combine even with parse_lists = false and Duplicates::First.
    let mixed = decode(
        "a%5B]=1&a[%5d=2",
        &DecodeOptions::new()
            .with_parse_lists(false)
            .with_duplicates(crate::Duplicates::First),
    )
    .unwrap();
    assert_eq!(
        mixed.get("a"),
        Some(&Value::Object(
            [(
                "0".to_owned(),
                Value::Array(vec![
                    Value::String("1".to_owned()),
                    Value::String("2".to_owned()),
                ]),
            )]
            .into()
        ))
    );
}

#[test]
fn single_byte_plain_fast_path_preserves_featureful_fallback_behavior() {
    let encoded_dot = decode("a%2Eb=1", &DecodeOptions::new().with_allow_dots(true)).unwrap();
    assert_eq!(
        encoded_dot.get("a"),
        Some(&Value::Object(
            [("b".to_owned(), Value::String("1".to_owned()))].into()
        ))
    );

    let plus = decode("a+b=c+d", &DecodeOptions::new()).unwrap();
    assert_eq!(plus.get("a b"), Some(&Value::String("c d".to_owned())));

    let comma = decode("a=1,2", &DecodeOptions::new().with_comma(true)).unwrap();
    assert_eq!(
        comma.get("a"),
        Some(&Value::Array(vec![
            Value::String("1".to_owned()),
            Value::String("2".to_owned()),
        ]))
    );

    let sentinel = decode(
        "utf8=foo&a=1",
        &DecodeOptions::new()
            .with_charset(Charset::Utf8)
            .with_charset_sentinel(true),
    )
    .unwrap();
    assert_eq!(
        sentinel,
        [("a".to_owned(), Value::String("1".to_owned()))].into()
    );
}

#[test]
fn regex_custom_parser_and_multi_byte_sentinel_scan_cover_remaining_paths() {
    let regex_options = DecodeOptions::new()
        .with_delimiter(Delimiter::Regex(Regex::new("[;|]").unwrap()))
        .with_decoder(Some(super::DecodeDecoder::new(
            |input, _charset, kind| match kind {
                DecodeKind::Value => input.to_ascii_uppercase(),
                DecodeKind::Key => input.to_owned(),
            },
        )));
    let parsed = parse_query_string_values("a=one;b=two", &regex_options).unwrap();
    assert_eq!(
        super::finalize_flat(parsed.values, &regex_options).unwrap(),
        [
            ("a".to_owned(), Value::String("ONE".to_owned())),
            ("b".to_owned(), Value::String("TWO".to_owned())),
        ]
        .into()
    );

    let multi_byte_options = DecodeOptions::new()
        .with_delimiter(Delimiter::String("&&".to_owned()))
        .with_charset(Charset::Iso88591)
        .with_charset_sentinel(true);
    let parsed = parse_query_string_values("a=1&&b=2", &multi_byte_options).unwrap();
    assert_eq!(
        super::finalize_flat(parsed.values, &multi_byte_options).unwrap(),
        [
            ("a".to_owned(), Value::String("1".to_owned())),
            ("b".to_owned(), Value::String("2".to_owned())),
        ]
        .into()
    );
}

#[test]
fn parameter_limit_is_exact_however_the_delimiters_are_counted() {
    // One-byte delimiters are counted in chunks of 255 bytes before anything walks them.
    for delimiters in [1, 2, 254, 255, 256, 509, 510, 511, 1200] {
        let parts = delimiters + 1;
        let keyed = (0..parts)
            .map(|index| format!("k{index}=v"))
            .collect::<Vec<_>>()
            .join("&");
        let empty = "&".repeat(delimiters);
        for limit in [3, delimiters, parts, parts + 1] {
            for (input, filled) in [(&keyed, true), (&empty, false)] {
                let soft = DecodeOptions::new().with_parameter_limit(limit);
                let kept = if filled { parts.min(limit) } else { 0 };
                assert_eq!(
                    decode(input, &soft).unwrap().len(),
                    kept,
                    "{delimiters} {limit} {filled}"
                );
                let strict = decode(input, &soft.clone().with_throw_on_limit_exceeded(true));
                assert_eq!(
                    strict.err().and_then(|error| error.parameter_limit()),
                    (parts > limit).then_some(limit),
                    "{delimiters} {limit} {filled}"
                );
            }
        }
    }
}

#[test]
fn parameter_limit_counts_the_matches_of_a_delimiter_that_overlaps_itself() {
    // `&&&` holds one `&&`, not two, so this is three parts: `a=1`, `&b=2` and `c=3`.
    let options = DecodeOptions::new()
        .with_delimiter(Delimiter::String("&&".to_owned()))
        .with_throw_on_limit_exceeded(true);
    let decoded = decode("a=1&&&b=2&&c=3", &options.clone().with_parameter_limit(3)).unwrap();
    assert_eq!(
        decoded.keys().collect::<Vec<_>>(),
        ["a", "&b", "c"],
        "{decoded:?}"
    );
    let error = decode("a=1&&&b=2&&c=3", &options.with_parameter_limit(2)).unwrap_err();
    assert_eq!(error.parameter_limit(), Some(2));
}

#[test]
fn parameter_limit_applies_before_any_callback_or_later_sentinel() {
    // The later parts and the sentinel sit several chunks past the limit.
    let filler = (0..200)
        .map(|index| format!("k{index}=v"))
        .collect::<Vec<_>>()
        .join("&");
    let input = format!("a=%E4&{filler}&utf8=%26%2310003%3B");
    let options = DecodeOptions::new()
        .with_parameter_limit(150)
        .with_charset_sentinel(true);
    let decoded = decode(&input, &options).unwrap();
    // The ISO-8859-1 sentinel is past the limit, so `%E4` stays a malformed UTF-8 escape.
    assert_eq!(decoded.get("a"), Some(&Value::String("%E4".to_owned())));
    assert_eq!(decoded.len(), 150);

    let strict = options
        .with_throw_on_limit_exceeded(true)
        .with_decoder(Some(DecodeDecoder::new(|_, _, _| {
            panic!("the limit is checked before any part is decoded")
        })));
    assert_eq!(
        decode(&input, &strict).unwrap_err().parameter_limit(),
        Some(150)
    );
}

#[test]
fn spellings_fold_whichever_way_the_bracket_key_is_written() {
    // Folding is only set up when one quick look finds a `[` or a `%`, and then the whole pair.
    for input in [
        "a=1&a[]=2&a=3",
        "x[y]=1&a=1&a[]=2&a=3",
        "a=1&a%5B%5D=2&a=3",
        "x=%20&a=1&a%5b%5d=2&a=3",
        "x[y]=%20&a=1&a[%5D=2&a=3",
        "x=%2B&a=1&a%5B]=2&a=3",
    ] {
        let decoded = decode(input, &DecodeOptions::new()).unwrap();
        let expected = Value::Array(
            ["1", "2", "3"]
                .map(|text| Value::String(text.to_owned()))
                .into(),
        );
        assert_eq!(decoded.get("a"), Some(&expected), "{input}");
    }
}
