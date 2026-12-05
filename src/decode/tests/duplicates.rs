use super::{
    DecodeDecoder, DecodeOptions, Duplicates, Node, Value, combine_with_limit, decode,
    finalize_flat, parse_query_string_values, stores_concrete_value,
    stores_parsed_value_with_compaction,
};

#[test]
fn comma_values_over_limit_promote_to_object_instead_of_truncating() {
    let decoded = decode(
        "a=1,2,3,4",
        &DecodeOptions::new().with_comma(true).with_list_limit(3),
    )
    .unwrap();

    assert_eq!(
        decoded.get("a"),
        Some(&Value::Object(
            [
                ("0".to_owned(), Value::String("1".to_owned())),
                ("1".to_owned(), Value::String("2".to_owned())),
                ("2".to_owned(), Value::String("3".to_owned())),
                ("3".to_owned(), Value::String("4".to_owned())),
            ]
            .into()
        ))
    );
}

#[test]
fn combine_with_limit_flattens_overflow_appends_and_respects_throw_on_limit_exceeded() {
    let current = Node::OverflowObject {
        entries: [
            ("0".to_owned(), Node::scalar(Value::String("a".to_owned()))),
            ("1".to_owned(), Node::scalar(Value::String("b".to_owned()))),
        ]
        .into(),
        max_index: 1,
        generated_indices: None,
    };
    let next = Node::Array(vec![
        Node::scalar(Value::String("c".to_owned())),
        Node::scalar(Value::String("d".to_owned())),
    ]);

    let combined =
        combine_with_limit(current.clone(), next.clone(), &DecodeOptions::new()).unwrap();
    assert_eq!(
        combined,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), Node::scalar(Value::String("a".to_owned()))),
                ("1".to_owned(), Node::scalar(Value::String("b".to_owned()))),
                ("2".to_owned(), Node::scalar(Value::String("c".to_owned()))),
                ("3".to_owned(), Node::scalar(Value::String("d".to_owned()))),
            ]
            .into(),
            max_index: 3,
            generated_indices: None,
        }
    );

    let error = combine_with_limit(
        current,
        next,
        &DecodeOptions::new()
            .with_list_limit(3)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();
    assert!(error.is_list_limit_exceeded());
    assert_eq!(error.list_limit(), Some(3));
}

#[test]
fn list_limit_gate_still_counts_empty_key_pairs() {
    let decoded = decode("=&a[]=b&a[]=c", &DecodeOptions::new().with_list_limit(1)).unwrap();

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
fn combine_with_limit_skips_undefined_items_inside_overflow_appends() {
    let current = Node::OverflowObject {
        entries: [("0".to_owned(), Node::scalar(Value::String("a".to_owned())))].into(),
        max_index: 0,
        generated_indices: None,
    };
    let next = Node::Array(vec![
        Node::Undefined,
        Node::scalar(Value::String("b".to_owned())),
    ]);

    let combined = combine_with_limit(current, next, &DecodeOptions::new()).unwrap();
    assert_eq!(
        combined,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), Node::scalar(Value::String("a".to_owned()))),
                ("1".to_owned(), Node::scalar(Value::String("b".to_owned()))),
            ]
            .into(),
            max_index: 1,
            generated_indices: None,
        }
    );
}

#[test]
fn combine_with_limit_skips_occupied_keys_past_max_safe_index_and_records_provenance() {
    use std::collections::HashSet;

    use crate::internal::overflow::MAX_SAFE_ARRAY_INDEX;

    let max_safe = MAX_SAFE_ARRAY_INDEX;
    let current = Node::OverflowObject {
        entries: [
            (
                max_safe.to_string(),
                Node::scalar(Value::String("x".to_owned())),
            ),
            (
                (max_safe + 1).to_string(),
                Node::scalar(Value::String("kept".to_owned())),
            ),
        ]
        .into(),
        max_index: max_safe,
        generated_indices: None,
    };
    let combined = combine_with_limit(
        current,
        Node::scalar(Value::String("y".to_owned())),
        &DecodeOptions::new(),
    )
    .unwrap();
    assert_eq!(
        combined,
        Node::OverflowObject {
            entries: [
                (
                    max_safe.to_string(),
                    Node::scalar(Value::String("x".to_owned())),
                ),
                (
                    (max_safe + 1).to_string(),
                    Node::scalar(Value::String("kept".to_owned())),
                ),
                (
                    (max_safe + 2).to_string(),
                    Node::scalar(Value::String("y".to_owned())),
                ),
            ]
            .into(),
            max_index: max_safe + 2,
            generated_indices: Some(HashSet::from([max_safe + 2])),
        }
    );
}

#[test]
fn duplicate_first_and_last_keep_concrete_values_when_possible() {
    let first_options = DecodeOptions::new().with_duplicates(Duplicates::First);
    let first = parse_query_string_values("a=1&a=2", &first_options).unwrap();
    assert!(stores_concrete_value(&first.values, "a"));
    assert_eq!(
        finalize_flat(first.values, &first_options)
            .unwrap()
            .get("a"),
        Some(&Value::String("1".to_owned()))
    );

    let last_options = DecodeOptions::new().with_duplicates(Duplicates::Last);
    let last = parse_query_string_values("a=1&a=2", &last_options).unwrap();
    assert!(stores_concrete_value(&last.values, "a"));
    assert_eq!(
        finalize_flat(last.values, &last_options).unwrap().get("a"),
        Some(&Value::String("2".to_owned()))
    );
}

#[test]
fn bracket_notation_combines_regardless_of_duplicate_strategy() {
    let first_options = DecodeOptions::new().with_duplicates(Duplicates::First);
    let first = decode("a=1&a=2&b[]=1&b[]=2", &first_options).unwrap();
    assert_eq!(first.get("a"), Some(&Value::String("1".to_owned())));
    assert_eq!(
        first.get("b"),
        Some(&Value::Array(vec![
            Value::String("1".to_owned()),
            Value::String("2".to_owned()),
        ]))
    );

    let last_options = DecodeOptions::new().with_duplicates(Duplicates::Last);
    let last = decode("a=1&a=2&b%5B%5D=1&b%5B%5D=2", &last_options).unwrap();
    assert_eq!(last.get("a"), Some(&Value::String("2".to_owned())));
    assert_eq!(
        last.get("b"),
        Some(&Value::Array(vec![
            Value::String("1".to_owned()),
            Value::String("2".to_owned()),
        ]))
    );
}

#[test]
fn bracket_notation_combines_with_custom_decoders() {
    let options = DecodeOptions::new()
        .with_duplicates(Duplicates::Last)
        .with_decoder(Some(DecodeDecoder::new(|input, _, _| input.to_owned())));

    let decoded = decode("a=1&a=2&b[]=1&b[]=2", &options).unwrap();
    assert_eq!(decoded.get("a"), Some(&Value::String("2".to_owned())));
    assert_eq!(
        decoded.get("b"),
        Some(&Value::Array(vec![
            Value::String("1".to_owned()),
            Value::String("2".to_owned()),
        ]))
    );
}

#[test]
fn duplicate_combine_keeps_flat_concrete_values_until_promotion_is_required() {
    let options = DecodeOptions::new().with_duplicates(Duplicates::Combine);

    let unique = parse_query_string_values("a=1", &options).unwrap();
    assert!(stores_concrete_value(&unique.values, "a"));
    assert_eq!(
        finalize_flat(unique.values, &options).unwrap().get("a"),
        Some(&Value::String("1".to_owned()))
    );

    let combined = parse_query_string_values("a=1&a=2", &options).unwrap();
    assert!(stores_concrete_value(&combined.values, "a"));
    assert_eq!(
        finalize_flat(combined.values, &options).unwrap().get("a"),
        Some(&Value::Array(vec![
            Value::String("1".to_owned()),
            Value::String("2".to_owned()),
        ]))
    );
}

#[test]
fn duplicate_combine_keeps_concrete_array_scalar_mixes_under_limit_and_promotes_on_overflow() {
    let under_limit = DecodeOptions::new()
        .with_duplicates(Duplicates::Combine)
        .with_comma(true)
        .with_list_limit(4);
    let combined = parse_query_string_values("a=1,2&a=3", &under_limit).unwrap();
    assert!(stores_concrete_value(&combined.values, "a"));
    assert_eq!(
        finalize_flat(combined.values, &under_limit)
            .unwrap()
            .get("a"),
        Some(&Value::Array(vec![
            Value::String("1".to_owned()),
            Value::String("2".to_owned()),
            Value::String("3".to_owned()),
        ]))
    );

    let overflow = DecodeOptions::new()
        .with_duplicates(Duplicates::Combine)
        .with_comma(true)
        .with_list_limit(2);
    let promoted = parse_query_string_values("a=1,2&a=3", &overflow).unwrap();
    assert!(stores_parsed_value_with_compaction(&promoted.values, "a"));
    assert_eq!(
        finalize_flat(promoted.values, &overflow).unwrap().get("a"),
        Some(&Value::Object(
            [
                ("0".to_owned(), Value::String("1".to_owned())),
                ("1".to_owned(), Value::String("2".to_owned())),
                ("2".to_owned(), Value::String("3".to_owned())),
            ]
            .into()
        ))
    );
}

#[test]
fn bracketed_comma_group_overflows_when_outer_limit_is_zero() {
    let decoded = decode(
        "a[]=1,2",
        &DecodeOptions::new().with_comma(true).with_list_limit(0),
    )
    .unwrap();

    assert_eq!(
        decoded.get("a"),
        Some(&Value::Object(
            [(
                "0".to_owned(),
                Value::Array(vec![
                    Value::String("1".to_owned()),
                    Value::String("2".to_owned()),
                ]),
            )]
            .into(),
        ))
    );
}

#[test]
fn bracketed_comma_group_hard_limit_preserves_at_limit_shape() {
    let options = DecodeOptions::new()
        .with_comma(true)
        .with_list_limit(3)
        .with_throw_on_limit_exceeded(true);
    let error = decode("a[]=1,2,3,4", &options).unwrap_err();
    assert!(error.is_list_limit_exceeded());
    assert_eq!(error.list_limit(), Some(3));

    let decoded = decode("a[]=1,2,3", &options).unwrap();
    assert_eq!(
        decoded.get("a"),
        Some(&Value::Array(vec![Value::Array(
            ["1", "2", "3"]
                .into_iter()
                .map(|value| Value::String(value.to_owned()))
                .collect(),
        )]))
    );

    let soft = decode("a[]=1,2,3,4", &options.with_throw_on_limit_exceeded(false)).unwrap();
    assert_eq!(
        soft.get("a"),
        Some(&Value::Array(vec![Value::Array(
            ["1", "2", "3", "4"]
                .into_iter()
                .map(|value| Value::String(value.to_owned()))
                .collect(),
        )]))
    );
}

#[test]
fn mixed_scalar_and_indexed_list_growth_throws_cumulatively() {
    let error = decode(
        "a=x&a[0]=y",
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();

    assert!(error.is_list_limit_exceeded());
}

#[test]
fn mixed_indexed_and_append_list_growth_throws_cumulatively() {
    let error = decode(
        "a[0]=x&a[]=y",
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();

    assert!(error.is_list_limit_exceeded());
}

#[test]
fn mixed_indexed_and_scalar_list_growth_preserves_overflow_indices() {
    let decoded = decode("a[0]=x&a=y&a[]=z", &DecodeOptions::new().with_list_limit(1)).unwrap();

    assert_eq!(
        decoded.get("a"),
        Some(&Value::Object(
            [
                (
                    "0".to_owned(),
                    Value::Object(
                        [
                            ("0".to_owned(), Value::String("x".to_owned())),
                            ("1".to_owned(), Value::String("z".to_owned())),
                        ]
                        .into(),
                    ),
                ),
                ("1".to_owned(), Value::String("y".to_owned())),
            ]
            .into(),
        ))
    );
}

#[test]
fn sparse_overflow_allows_later_null_to_fill_omitted_index() {
    let decoded = decode(
        "a[1]=x&a=y&a[0]",
        &DecodeOptions::new()
            .with_list_limit(2)
            .with_strict_null_handling(true),
    )
    .unwrap();

    assert_eq!(
        decoded.get("a"),
        Some(&Value::Object(
            [
                ("0".to_owned(), Value::Null),
                ("1".to_owned(), Value::String("x".to_owned())),
                ("2".to_owned(), Value::String("y".to_owned())),
            ]
            .into(),
        ))
    );
}

#[test]
fn nested_mixed_list_growth_throws_cumulatively() {
    let error = decode(
        "a[b][0]=x&a[b][]=y",
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();

    assert!(error.is_list_limit_exceeded());
}

#[test]
fn right_hand_comma_overflow_matches_v6_17_1_combine_shapes() {
    let options = DecodeOptions::new().with_comma(true).with_list_limit(2);

    // a=x&a=b,c,d -> {"a": ["x", {"0": "b", "1": "c", "2": "d"}]}
    let right_overflow = decode("a=x&a=b,c,d", &options).unwrap();
    assert_eq!(
        right_overflow.get("a"),
        Some(&Value::Array(vec![
            Value::String("x".to_owned()),
            Value::Object(
                [
                    ("0".to_owned(), Value::String("b".to_owned())),
                    ("1".to_owned(), Value::String("c".to_owned())),
                    ("2".to_owned(), Value::String("d".to_owned())),
                ]
                .into(),
            ),
        ]))
    );

    // a=b,c,d&a=x -> {"a": {"0": "b", "1": "c", "2": "d", "3": "x"}}
    let left_overflow = decode("a=b,c,d&a=x", &options).unwrap();
    assert_eq!(
        left_overflow.get("a"),
        Some(&Value::Object(
            [
                ("0".to_owned(), Value::String("b".to_owned())),
                ("1".to_owned(), Value::String("c".to_owned())),
                ("2".to_owned(), Value::String("d".to_owned())),
                ("3".to_owned(), Value::String("x".to_owned())),
            ]
            .into(),
        ))
    );

    // a=b,c,d&a=e,f,g -> {"a": {"0": "b", "1": "c", "2": "d", "3": {"0": "e", "1": "f", "2": "g"}}}
    let both_overflow = decode("a=b,c,d&a=e,f,g", &options).unwrap();
    assert_eq!(
        both_overflow.get("a"),
        Some(&Value::Object(
            [
                ("0".to_owned(), Value::String("b".to_owned())),
                ("1".to_owned(), Value::String("c".to_owned())),
                ("2".to_owned(), Value::String("d".to_owned())),
                (
                    "3".to_owned(),
                    Value::Object(
                        [
                            ("0".to_owned(), Value::String("e".to_owned())),
                            ("1".to_owned(), Value::String("f".to_owned())),
                            ("2".to_owned(), Value::String("g".to_owned())),
                        ]
                        .into(),
                    ),
                ),
            ]
            .into(),
        ))
    );
}

#[test]
fn u16_zero_list_limit_and_duplicates_first_last_comma_semantics() {
    // Scalar fields & allow_empty_lists at list_limit = 0 succeed in strict mode.
    let zero_strict = DecodeOptions::new()
        .with_list_limit(0)
        .with_throw_on_limit_exceeded(true);
    assert_eq!(
        decode("a=b&c=d", &zero_strict).unwrap(),
        [
            ("a".to_owned(), Value::String("b".to_owned())),
            ("c".to_owned(), Value::String("d".to_owned())),
        ]
        .into()
    );
    assert_eq!(
        decode("a[]=", &zero_strict.clone().with_allow_empty_lists(true)).unwrap(),
        [("a".to_owned(), Value::Array(vec![]))].into()
    );

    // Actual arrays still throw at list_limit = 0.
    assert!(
        decode("a[]=", &zero_strict)
            .unwrap_err()
            .is_list_limit_exceeded()
    );
    assert!(
        decode("a[]=b", &zero_strict.clone().with_allow_empty_lists(true))
            .unwrap_err()
            .is_list_limit_exceeded()
    );
    assert!(
        decode("a[0]=b", &zero_strict)
            .unwrap_err()
            .is_list_limit_exceeded()
    );
    assert!(
        decode("a=b,c", &zero_strict.clone().with_comma(true))
            .unwrap_err()
            .is_list_limit_exceeded()
    );

    // Duplicates::First/Last do not count existing comma array against scalar duplicate.
    let first_strict = DecodeOptions::new()
        .with_comma(true)
        .with_list_limit(2)
        .with_duplicates(Duplicates::First)
        .with_throw_on_limit_exceeded(true);
    assert_eq!(
        decode("a=x,y&a=z", &first_strict).unwrap().get("a"),
        Some(&Value::Array(vec![
            Value::String("x".to_owned()),
            Value::String("y".to_owned()),
        ]))
    );

    let last_strict = first_strict.clone().with_duplicates(Duplicates::Last);
    assert_eq!(
        decode("a=x,y&a=z", &last_strict).unwrap().get("a"),
        Some(&Value::String("z".to_owned()))
    );

    // Incoming oversized comma group under Duplicates::First MUST still throw!
    assert!(
        decode("a=1&a=2,3,4", &first_strict)
            .unwrap_err()
            .is_list_limit_exceeded()
    );
}
