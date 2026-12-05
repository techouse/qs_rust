use super::{
    EncodeFilter, EncodeOptions, FilterResult, FunctionFilter, ListFormat, Value,
    WhitelistSelector, encode,
};

#[test]
fn function_filter_can_omit_or_replace_values() {
    let value = Value::Object(
        [
            ("keep".to_owned(), Value::String("x".to_owned())),
            ("drop".to_owned(), Value::String("y".to_owned())),
            ("rename".to_owned(), Value::String("z".to_owned())),
        ]
        .into(),
    );

    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, value| {
                    if prefix.ends_with("drop") {
                        FilterResult::Omit
                    } else if prefix.ends_with("rename") {
                        FilterResult::Replace(Value::String(format!(
                            "{}-mutated",
                            match value {
                                Value::String(text) => text,
                                _ => "",
                            }
                        )))
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "keep=x&rename=z-mutated");
}

#[test]
fn filter_result_omit_differs_from_replace_null() {
    let value = Value::Object(
        [
            ("keep".to_owned(), Value::String("x".to_owned())),
            ("omit".to_owned(), Value::String("y".to_owned())),
            ("nullify".to_owned(), Value::String("z".to_owned())),
        ]
        .into(),
    );

    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _| {
                    if prefix.ends_with("omit") {
                        FilterResult::Omit
                    } else if prefix.ends_with("nullify") {
                        FilterResult::Replace(Value::Null)
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "keep=x&nullify=");
}

#[test]
fn function_filter_omission_matches_list_format_semantics() {
    let value = Value::Object(
        [(
            "a".to_owned(),
            Value::Array(vec![
                Value::String("x".to_owned()),
                Value::String("y".to_owned()),
                Value::String("z".to_owned()),
            ]),
        )]
        .into(),
    );

    let filtered = |list_format| {
        encode(
            &value,
            &EncodeOptions::new()
                .with_encode(false)
                .with_list_format(list_format)
                .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                    |_, value| {
                        if matches!(value, Value::String(text) if text == "y") {
                            FilterResult::Omit
                        } else {
                            FilterResult::Keep
                        }
                    },
                )))),
        )
        .unwrap()
    };

    assert_eq!(filtered(ListFormat::Indices), "a[0]=x&a[2]=z");
    assert_eq!(filtered(ListFormat::Brackets), "a[]=x&a[]=z");
    assert_eq!(filtered(ListFormat::Repeat), "a=x&a=z");
    assert_eq!(filtered(ListFormat::Comma), "a=x,z");
}

#[test]
fn whitelist_out_of_range_indices_are_omitted() {
    let value = Value::Object(
        [(
            "a".to_owned(),
            Value::Array(vec![
                Value::String("x".to_owned()),
                Value::String("y".to_owned()),
            ]),
        )]
        .into(),
    );

    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_whitelist(Some(vec![
                WhitelistSelector::Key("a".to_owned()),
                WhitelistSelector::Index(0),
                WhitelistSelector::Index(4),
            ])),
    )
    .unwrap();

    assert_eq!(encoded, "a[0]=x");
}

#[test]
fn omitted_children_do_not_emit_empty_parent_containers() {
    let value = Value::Object(
        [(
            "outer".to_owned(),
            Value::Object([("secret".to_owned(), Value::String("x".to_owned()))].into()),
        )]
        .into(),
    );

    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _| {
                    if prefix.ends_with("[secret]") {
                        FilterResult::Omit
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "");
}

#[test]
fn root_function_filter_can_omit_entire_output() {
    let value = Value::Object([("a".to_owned(), Value::String("x".to_owned()))].into());

    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _| {
                    if prefix.is_empty() {
                        FilterResult::Omit
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "");
}

#[test]
fn root_function_filter_non_container_reuses_original_root() {
    let value = Value::Object([("a".to_owned(), Value::String("x".to_owned()))].into());
    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _| {
                    if prefix.is_empty() {
                        FilterResult::Replace(Value::String("not-a-container".to_owned()))
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "a=x");
}

#[test]
fn root_function_filter_can_replace_the_root_container() {
    let value = Value::Object([("a".to_owned(), Value::String("x".to_owned()))].into());
    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_encode(false)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                |prefix, _| {
                    if prefix.is_empty() {
                        FilterResult::Replace(Value::Object(
                            [("b".to_owned(), Value::String("y".to_owned()))].into(),
                        ))
                    } else {
                        FilterResult::Keep
                    }
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "b=y");
}

#[test]
fn u10_function_filter_receives_plain_dot_separators_under_encode_dot_in_keys() {
    use std::sync::{Arc, Mutex};

    let seen = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&seen);
    let value = Value::Object(
        [(
            "a.b".to_owned(),
            Value::Object(
                [(
                    "c.d".to_owned(),
                    Value::Object([("e.f".to_owned(), Value::String("x".to_owned()))].into()),
                )]
                .into(),
            ),
        )]
        .into(),
    );

    let encoded = encode(
        &value,
        &EncodeOptions::new()
            .with_allow_dots(true)
            .with_encode_dot_in_keys(true)
            .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                move |prefix, _| {
                    if !prefix.is_empty() {
                        capture.lock().unwrap().push(prefix.to_owned());
                    }
                    FilterResult::Keep
                },
            )))),
    )
    .unwrap();

    assert_eq!(encoded, "a%252Eb.c%252Ed.e%252Ef=x");
    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            "a%252Eb".to_owned(),
            "a%252Eb.c%252Ed".to_owned(),
            "a%252Eb.c%252Ed.e%252Ef".to_owned(),
        ]
    );
}

#[test]
fn u13_filtered_and_controlled_comma_paths_format_empty_list_keys() {
    let value = Value::Object([("a%20b".to_owned(), Value::Array(vec![]))].into());
    for list_format in [ListFormat::Indices, ListFormat::Comma] {
        let encoded = encode(
            &value,
            &EncodeOptions::new()
                .with_allow_empty_lists(true)
                .with_encode(false)
                .with_format(crate::Format::Whatwg)
                .with_list_format(list_format)
                .with_whitelist(Some(vec![WhitelistSelector::Key("a%20b".to_owned())])),
        )
        .unwrap();
        assert_eq!(encoded, "a+b[]");
    }
}

#[test]
fn u19_sort_orders_array_indices_for_non_comma_and_preserves_comma_order() {
    let items: Vec<Value> = (0..12).map(|i| Value::String(format!("v{i}"))).collect();
    let value = Value::Object([("a".to_owned(), Value::Array(items))].into());

    // Unfiltered arrays under SortMode::LexicographicAsc sort stringified indices: 0, 1, 10, 11, 2..9.
    assert_eq!(
        encode(
            &value,
            &EncodeOptions::new()
                .with_encode(false)
                .with_sort(crate::SortMode::LexicographicAsc),
        )
        .unwrap(),
        "a[0]=v0&a[1]=v1&a[10]=v10&a[11]=v11&a[2]=v2&a[3]=v3&a[4]=v4&a[5]=v5&a[6]=v6&a[7]=v7&a[8]=v8&a[9]=v9"
    );
    assert_eq!(
        encode(
            &value,
            &EncodeOptions::new()
                .with_encode(false)
                .with_list_format(ListFormat::Brackets)
                .with_sort(crate::SortMode::LexicographicAsc),
        )
        .unwrap(),
        "a[]=v0&a[]=v1&a[]=v10&a[]=v11&a[]=v2&a[]=v3&a[]=v4&a[]=v5&a[]=v6&a[]=v7&a[]=v8&a[]=v9"
    );
    assert_eq!(
        encode(
            &value,
            &EncodeOptions::new()
                .with_encode(false)
                .with_list_format(ListFormat::Repeat)
                .with_sort(crate::SortMode::LexicographicAsc),
        )
        .unwrap(),
        "a=v0&a=v1&a=v10&a=v11&a=v2&a=v3&a=v4&a=v5&a=v6&a=v7&a=v8&a=v9"
    );
    // Comma format preserves original array order.
    assert_eq!(
        encode(
            &value,
            &EncodeOptions::new()
                .with_encode(false)
                .with_list_format(ListFormat::Comma)
                .with_sort(crate::SortMode::LexicographicAsc),
        )
        .unwrap(),
        "a=v0,v1,v2,v3,v4,v5,v6,v7,v8,v9,v10,v11"
    );

    // Whitelisted array + nested object with SortMode::LexicographicAsc and custom Sorter.
    let nested = Value::Object(
        [
            (
                "b".to_owned(),
                Value::Object(
                    [
                        ("c".to_owned(), Value::String("1".to_owned())),
                        ("a".to_owned(), Value::String("2".to_owned())),
                    ]
                    .into(),
                ),
            ),
            (
                "a".to_owned(),
                Value::Array(vec![
                    Value::String("x".to_owned()),
                    Value::String("y".to_owned()),
                    Value::String("z".to_owned()),
                ]),
            ),
        ]
        .into(),
    );
    let whitelist = vec![
        WhitelistSelector::Key("b".to_owned()),
        WhitelistSelector::Key("a".to_owned()),
        WhitelistSelector::Key("c".to_owned()),
        WhitelistSelector::Index(2),
        WhitelistSelector::Index(0),
    ];
    assert_eq!(
        encode(
            &nested,
            &EncodeOptions::new()
                .with_encode(false)
                .with_whitelist(Some(whitelist.clone()))
                .with_sort(crate::SortMode::LexicographicAsc),
        )
        .unwrap(),
        "a[0]=x&a[2]=z&b[a]=2&b[c]=1"
    );
    assert_eq!(
        encode(
            &nested,
            &EncodeOptions::new()
                .with_encode(false)
                .with_whitelist(Some(whitelist))
                .with_sorter(Some(crate::Sorter::new(|l, r| r.cmp(l)))),
        )
        .unwrap(),
        "b[c]=1&b[a]=2&a[2]=z&a[0]=x"
    );

    // Comma format with whitelist preserves selector order (does not apply sort/sorter).
    let comma_whitelisted = Value::Object(
        [(
            "a".to_owned(),
            Value::Array(vec![
                Value::String("x".to_owned()),
                Value::String("y".to_owned()),
                Value::String("z".to_owned()),
            ]),
        )]
        .into(),
    );
    assert_eq!(
        encode(
            &comma_whitelisted,
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_whitelist(Some(vec![
                    WhitelistSelector::Key("a".to_owned()),
                    WhitelistSelector::Index(2),
                    WhitelistSelector::Index(0),
                ]))
                .with_sort(crate::SortMode::LexicographicAsc),
        )
        .unwrap(),
        "a=z%2Cx"
    );
}
