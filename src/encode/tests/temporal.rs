use super::{
    DateTimeValue, EncodeFilter, EncodeOptions, EncodeToken, EncodeTokenEncoder, FilterResult,
    FunctionFilter, KeyPathNode, ListFormat, TemporalSerializer, TemporalValue, Value, encode,
    encode_comma_array,
};

fn temporal_value() -> Value {
    Value::Temporal(TemporalValue::from(
        DateTimeValue::new(2024, 1, 2, 3, 4, 5, 0, Some(0)).unwrap(),
    ))
}

#[test]
fn temporal_values_encode_in_root_nested_indexed_and_comma_positions() {
    assert_eq!(
        encode(&temporal_value(), &EncodeOptions::new().with_encode(false)).unwrap(),
        ""
    );

    assert_eq!(
        encode(
            &Value::Object([("at".to_owned(), temporal_value())].into()),
            &EncodeOptions::new().with_encode(false),
        )
        .unwrap(),
        "at=2024-01-02T03:04:05Z"
    );

    assert_eq!(
        encode(
            &Value::Object([("at".to_owned(), Value::Array(vec![temporal_value()]))].into()),
            &EncodeOptions::new().with_encode(false),
        )
        .unwrap(),
        "at[0]=2024-01-02T03:04:05Z"
    );

    assert_eq!(
        encode(
            &Value::Object(
                [(
                    "at".to_owned(),
                    Value::Array(vec![temporal_value(), temporal_value()]),
                )]
                .into(),
            ),
            &EncodeOptions::new()
                .with_encode(false)
                .with_list_format(ListFormat::Comma),
        )
        .unwrap(),
        "at=2024-01-02T03:04:05Z,2024-01-02T03:04:05Z"
    );
}

#[test]
fn temporal_serializer_none_follows_null_handling_rules() {
    let options =
        EncodeOptions::new().with_temporal_serializer(Some(TemporalSerializer::new(|_value| None)));
    assert_eq!(
        encode(
            &Value::Object([("at".to_owned(), temporal_value())].into()),
            &options.clone().with_encode(false),
        )
        .unwrap(),
        "at="
    );

    assert_eq!(
        encode(
            &Value::Object([("at".to_owned(), temporal_value())].into()),
            &options
                .clone()
                .with_encode(false)
                .with_strict_null_handling(true),
        )
        .unwrap(),
        "at"
    );

    assert_eq!(
        encode(
            &Value::Object([("at".to_owned(), temporal_value())].into()),
            &options.clone().with_skip_nulls(true),
        )
        .unwrap(),
        ""
    );

    assert_eq!(
        encode(
            &Value::Object([("at".to_owned(), Value::Array(vec![temporal_value()]))].into()),
            &options
                .with_encode(false)
                .with_list_format(ListFormat::Comma)
                .with_comma_compact_nulls(true),
        )
        .unwrap(),
        ""
    );
}

#[test]
fn temporal_serializer_none_omits_nested_and_indexed_values_when_skip_nulls() {
    let options = EncodeOptions::new()
        .with_encode(false)
        .with_skip_nulls(true)
        .with_temporal_serializer(Some(TemporalSerializer::new(|_value| None)));

    assert_eq!(
        encode(
            &Value::Object(
                [(
                    "outer".to_owned(),
                    Value::Object([("at".to_owned(), temporal_value())].into()),
                )]
                .into(),
            ),
            &options,
        )
        .unwrap(),
        ""
    );

    assert_eq!(
        encode(
            &Value::Object(
                [(
                    "at".to_owned(),
                    Value::Array(vec![temporal_value(), Value::String("kept".to_owned())]),
                )]
                .into()
            ),
            &options,
        )
        .unwrap(),
        "at[1]=kept"
    );
}

#[test]
fn temporal_serializer_none_preserves_or_compacts_mixed_comma_lists() {
    let value = Value::Object(
        [(
            "at".to_owned(),
            Value::Array(vec![
                temporal_value(),
                Value::String("kept".to_owned()),
                temporal_value(),
            ]),
        )]
        .into(),
    );
    let options = EncodeOptions::new()
        .with_encode(false)
        .with_list_format(ListFormat::Comma)
        .with_temporal_serializer(Some(TemporalSerializer::new(|_value| None)));

    assert_eq!(encode(&value, &options).unwrap(), "at=,kept,");
    assert_eq!(
        encode(&value, &options.clone().with_comma_compact_nulls(true)).unwrap(),
        "at=kept"
    );
}

#[test]
fn temporal_serializer_runs_before_the_generic_value_encoder() {
    let encoded = encode(
        &Value::Object([("at".to_owned(), temporal_value())].into()),
        &EncodeOptions::new()
            .with_encode(false)
            .with_temporal_serializer(Some(TemporalSerializer::new(|value| {
                Some(format!("t:{value}"))
            })))
            .with_encoder(Some(EncodeTokenEncoder::new(|token, _, _| match token {
                EncodeToken::Key(key) => key.to_owned(),
                EncodeToken::TextValue(text) => format!("<{text}>"),
                EncodeToken::Value(_) => "unexpected".to_owned(),
            }))),
    )
    .unwrap();

    assert_eq!(encoded, "at=<t:2024-01-02T03:04:05Z>");
}

#[test]
fn function_filters_can_replace_values_with_temporals() {
    let encoded = encode(
        &Value::Object([("at".to_owned(), Value::String("replace".to_owned()))].into()),
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _value| {
                    if prefix == "at" {
                        FilterResult::Replace(temporal_value())
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "at=2024-01-02T03:04:05Z");
}

#[test]
fn filter_replaced_temporals_that_serialize_to_none_follow_null_rules() {
    let options = EncodeOptions::new()
        .with_encode(false)
        .with_temporal_serializer(Some(TemporalSerializer::new(|_value| None)))
        .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
            |prefix, _value| {
                if prefix == "at" {
                    FilterResult::Replace(temporal_value())
                } else {
                    FilterResult::Keep
                }
            },
        ))));

    let value = Value::Object([("at".to_owned(), Value::String("replace".to_owned()))].into());

    assert_eq!(
        encode(&value, &options.clone().with_strict_null_handling(true)).unwrap(),
        "at"
    );
    assert_eq!(encode(&value, &options.with_skip_nulls(true)).unwrap(), "");
}

#[test]
fn encode_values_only_comma_lists_apply_temporal_text_per_element() {
    let parts = encode_comma_array(
        &[temporal_value(), temporal_value()],
        &KeyPathNode::from_raw("at"),
        &EncodeOptions::new()
            .with_list_format(ListFormat::Comma)
            .with_encode(false)
            .with_encode_values_only(true)
            .with_temporal_serializer(Some(TemporalSerializer::new(|value| {
                Some(format!("wrapped:{value}"))
            }))),
    );

    assert_eq!(
        parts,
        vec!["at=wrapped:2024-01-02T03:04:05Z,wrapped:2024-01-02T03:04:05Z".to_owned(),]
    );
}

#[test]
fn temporal_values_in_nested_comma_lists_use_the_serializer() {
    // Node `qs` 6.17.2 serializes the Dates inside a nested array the same way as the Dates at the
    // top of the list, then encodes each element and joins them with a literal comma.
    let value = Value::Object(
        [(
            "at".to_owned(),
            Value::Array(vec![
                Value::Array(vec![temporal_value(), Value::String("p q".to_owned())]),
                temporal_value(),
            ]),
        )]
        .into(),
    );
    let options = EncodeOptions::new()
        .with_list_format(ListFormat::Comma)
        .with_temporal_serializer(Some(TemporalSerializer::new(|_value| {
            Some("when it was".to_owned())
        })));

    assert_eq!(
        encode(&value, &options).unwrap(),
        "at=when%20it%20was%2Cp%20q,when%20it%20was"
    );
}

#[test]
fn each_temporal_is_resolved_once_even_when_the_serializer_changes_its_answer() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    for filtered in [false, true] {
        for values_only in [false, true] {
            for (value, expected) in [
                (Value::Array(vec![temporal_value()]), "at=t1"),
                (temporal_value(), "at=t1"),
                (
                    Value::Array(vec![
                        temporal_value(),
                        Value::Array(vec![temporal_value()]),
                        temporal_value(),
                        temporal_value(),
                    ]),
                    "at=t1,t2,t3,",
                ),
            ] {
                let calls = Arc::new(AtomicUsize::new(0));
                let count = calls.clone();
                let mut options = EncodeOptions::new()
                    .with_list_format(ListFormat::Comma)
                    .with_encode_values_only(values_only)
                    .with_temporal_serializer(Some(TemporalSerializer::new(move |_| {
                        let n = count.fetch_add(1, Ordering::Relaxed) + 1;
                        (n != 4).then(|| format!("t{n}"))
                    })));
                if filtered {
                    options = options.with_filter(Some(EncodeFilter::Function(
                        FunctionFilter::new(|_, _| FilterResult::Keep),
                    )));
                }
                let input = Value::Object([("at".into(), value)].into());
                assert_eq!(encode(&input, &options).unwrap(), expected);
                assert_eq!(
                    calls.load(Ordering::Relaxed),
                    expected.matches(',').count() + 1
                );
            }
        }
    }
}

#[test]
fn comma_encoder_gets_typed_values_and_serialized_text_before_the_key() {
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let options = EncodeOptions::new()
        .with_list_format(ListFormat::Comma)
        .with_temporal_serializer(Some(TemporalSerializer::new(|_| Some("today".into()))))
        .with_encoder(Some(EncodeTokenEncoder::new(move |token, _, _| {
            let text = match token {
                EncodeToken::Value(Value::I64(1)) => "one",
                EncodeToken::TextValue("today") => "date",
                EncodeToken::Key("a") => "a",
                other => panic!("unexpected {other:?}"),
            };
            seen.lock().unwrap().push(text);
            text.into()
        })));
    let input = Value::Object(
        [(
            "a".into(),
            Value::Array(vec![Value::I64(1), Value::Null, temporal_value()]),
        )]
        .into(),
    );
    assert_eq!(encode(&input, &options).unwrap(), "a=one,,date");
    assert_eq!(*calls.lock().unwrap(), ["one", "date", "a"]);
}
