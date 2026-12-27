use super::{
    DirectBuiltValue, build_custom_value, build_default_value, build_direct_value,
    parse_list_value, parse_list_value_default_scanned,
};
use crate::decode::flat::{DefaultStorageMode, ParsedFlatValue};
use crate::decode::scan::ScannedPart;
use crate::internal::node::Node;
use crate::options::{Charset, DecodeOptions};
use crate::value::Value;
use crate::{DecodeDecoder, DecodeKind};

fn scalar(value: &str) -> Node {
    Node::scalar(Value::String(value.to_owned()))
}

#[test]
fn list_builders_cover_limit_overflow_and_segment_decoding() {
    let overflow = build_custom_value(
        Some("a,b,c"),
        ScannedPart::new("a=a,b,c"),
        Charset::Utf8,
        &DecodeOptions::new().with_comma(true).with_list_limit(2),
        0,
        None,
    )
    .unwrap()
    .into_node();
    assert_eq!(
        overflow,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("a")),
                ("1".to_owned(), scalar("b")),
                ("2".to_owned(), scalar("c")),
            ]
            .into(),
            max_index: 2,
            generated_indices: None,
            named: false,
        }
    );

    let error = parse_list_value(
        "tail",
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
        1,
    )
    .unwrap_err();
    assert!(error.is_list_limit_exceeded());
    assert_eq!(error.list_limit(), Some(1));

    let scanned = parse_list_value_default_scanned(
        "%26%2365%3B,b%20c",
        ScannedPart::new("a=%26%2365%3B,b%20c"),
        Charset::Iso88591,
        &DecodeOptions::new()
            .with_comma(true)
            .with_interpret_numeric_entities(true),
        0,
    )
    .unwrap();
    assert!(matches!(
        scanned,
        ParsedFlatValue::Concrete(Value::Array(values))
            if values == vec![
                Value::String("A".to_owned()),
                Value::String("b c".to_owned()),
            ]
    ));

    let error = parse_list_value_default_scanned(
        "tail",
        ScannedPart::new("a=tail"),
        Charset::Utf8,
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
        1,
    )
    .unwrap_err();
    assert!(error.is_list_limit_exceeded());
    assert_eq!(error.list_limit(), Some(1));
}

#[test]
fn direct_and_custom_builders_cover_suffix_and_null_paths() {
    let default_value = build_default_value(
        Some("plain"),
        ScannedPart::new("a=plain"),
        Charset::Utf8,
        &DecodeOptions::new(),
        0,
        DefaultStorageMode::ForceParsed,
        None,
    )
    .unwrap();
    assert!(matches!(default_value, ParsedFlatValue::Parsed { .. }));

    let direct_value = build_direct_value(
        None,
        ScannedPart::new("a"),
        Charset::Utf8,
        &DecodeOptions::new().with_strict_null_handling(true),
        0,
        None,
    )
    .unwrap();
    assert!(matches!(
        direct_value,
        DirectBuiltValue::Concrete(Value::Null)
    ));

    let custom_null = build_custom_value(
        None,
        ScannedPart::new("a"),
        Charset::Utf8,
        &DecodeOptions::new().with_strict_null_handling(true),
        0,
        None,
    )
    .unwrap();
    assert_eq!(custom_null.into_node(), Node::Value(Value::Null));

    let custom_empty = build_custom_value(
        None,
        ScannedPart::new("a"),
        Charset::Utf8,
        &DecodeOptions::new(),
        0,
        None,
    )
    .unwrap();
    assert_eq!(custom_empty.into_node(), scalar(""));

    let custom_wrapped = build_custom_value(
        Some("1,2"),
        ScannedPart::new("tags[]=1,2"),
        Charset::Utf8,
        &DecodeOptions::new().with_comma(true),
        0,
        None,
    )
    .unwrap();
    assert!(matches!(
        custom_wrapped,
        ParsedFlatValue::Parsed {
            node: Node::Array(items),
            needs_compaction: true,
        } if matches!(items.clone().into_vec().as_slice(), [Node::Array(_)])
    ));
}

#[test]
fn builder_limit_and_custom_array_decode_edges_are_covered() {
    let error = parse_list_value(
        "a,b",
        &DecodeOptions::new()
            .with_comma(true)
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
        0,
    )
    .unwrap_err();
    assert!(error.is_list_limit_exceeded());
    assert_eq!(error.list_limit(), Some(1));

    let decoded_array = build_custom_value(
        Some("a,b"),
        ScannedPart::new("tags=a,b"),
        Charset::Utf8,
        &DecodeOptions::new()
            .with_comma(true)
            .with_decoder(Some(DecodeDecoder::new(
                |input, _charset, kind| match kind {
                    DecodeKind::Key => input.to_owned(),
                    DecodeKind::Value => input.to_ascii_uppercase(),
                },
            ))),
        0,
        None,
    )
    .unwrap();
    assert_eq!(
        decoded_array.into_node(),
        Node::array(vec![scalar("A"), scalar("B")])
    );
}

#[test]
fn bracketed_comma_groups_overflow_at_zero_outer_items() {
    let overflow = build_custom_value(
        Some("1,2"),
        ScannedPart::new("a[]=1,2"),
        Charset::Utf8,
        &DecodeOptions::new().with_comma(true).with_list_limit(0),
        0,
        None,
    )
    .unwrap()
    .into_node();

    assert!(matches!(
        overflow,
        Node::OverflowObject {
            entries,
            max_index: 0,
            generated_indices: None, named: false,
        } if matches!(entries.get("0"), Some(Node::Array(inner)) if inner.len() == 2)
    ));
}

#[test]
fn build_helpers_accept_zero_current_length_at_zero_limit_and_enforce_u64_lengths() {
    let zero_strict = DecodeOptions::new()
        .with_list_limit(0)
        .with_throw_on_limit_exceeded(true);

    // U16(a): scalar values with current_list_length == 0 succeed even at list_limit == 0.
    assert_eq!(
        parse_list_value("scalar", &zero_strict, 0).unwrap(),
        scalar("scalar")
    );
    assert!(matches!(
        parse_list_value_default_scanned(
            "scalar",
            ScannedPart::new("a=scalar"),
            Charset::Utf8,
            &zero_strict,
            0,
        )
        .unwrap(),
        ParsedFlatValue::Concrete(Value::String(ref text)) if text == "scalar"
    ));

    // Exact u64 lengths above 32-bit usize::MAX and at 2^53 - 1 + 1 reject strictly without truncation.
    let strict_options = DecodeOptions::new()
        .with_list_limit(20)
        .with_throw_on_limit_exceeded(true);
    for large_len in [
        (usize::MAX as u64).saturating_add(1),
        4_294_967_296u64,
        9_007_199_254_740_992u64,
    ] {
        assert!(
            parse_list_value("tail", &strict_options, large_len)
                .unwrap_err()
                .is_list_limit_exceeded()
        );
        assert!(
            parse_list_value_default_scanned(
                "tail",
                ScannedPart::new("a=tail"),
                Charset::Utf8,
                &strict_options,
                large_len,
            )
            .unwrap_err()
            .is_list_limit_exceeded()
        );
        assert!(
            build_direct_value(
                Some("tail"),
                ScannedPart::new("a=tail"),
                Charset::Utf8,
                &strict_options,
                large_len,
                None,
            )
            .unwrap_err()
            .is_list_limit_exceeded()
        );
        assert!(
            build_custom_value(
                Some("tail"),
                ScannedPart::new("a=tail"),
                Charset::Utf8,
                &strict_options,
                large_len,
                None,
            )
            .unwrap_err()
            .is_list_limit_exceeded()
        );
    }
}
