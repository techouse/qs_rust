use super::super::map_entries;
use super::{DecodeOptions, Node, Value, boolean, merge, scalar};

#[test]
fn merge_short_circuits_null_sources_and_undefined_targets() {
    let target = Node::Object([("field".to_owned(), scalar("value"))].into());
    // `null` is a value to merge (6.17.2): strict merge pairs it with the object,
    // and the legacy merge leaves the object as it is.
    assert_eq!(
        merge(
            target.clone(),
            Node::scalar(Value::Null),
            &DecodeOptions::new()
        )
        .unwrap(),
        Node::conflict_array(vec![target.clone(), Node::scalar(Value::Null)])
    );
    assert_eq!(
        merge(
            target.clone(),
            Node::scalar(Value::Null),
            &DecodeOptions::new().with_strict_merge(false)
        )
        .unwrap(),
        target
    );
    assert_eq!(
        merge(target.clone(), Node::Undefined, &DecodeOptions::new()).unwrap(),
        target
    );

    let source = Node::Object([("field".to_owned(), scalar("value"))].into());
    assert_eq!(
        merge(Node::Undefined, source.clone(), &DecodeOptions::new()).unwrap(),
        source
    );
    assert_eq!(
        merge(Node::Undefined, scalar("value"), &DecodeOptions::new()).unwrap(),
        scalar("value")
    );
}

#[test]
fn merge_object_with_array_merges_existing_numeric_children() {
    let merged = merge(
        Node::Object(
            [(
                "0".to_owned(),
                Node::Object([("left".to_owned(), scalar("a"))].into()),
            )]
            .into(),
        ),
        Node::array(vec![
            Node::Object([("right".to_owned(), scalar("b"))].into()),
            Node::Undefined,
            scalar("c"),
        ]),
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::Object(
            [
                (
                    "0".to_owned(),
                    Node::Object(
                        [
                            ("left".to_owned(), scalar("a")),
                            ("right".to_owned(), scalar("b")),
                        ]
                        .into(),
                    ),
                ),
                ("2".to_owned(), scalar("c")),
            ]
            .into()
        )
    );
}

#[test]
fn merge_scalar_and_object_source_wraps_into_array() {
    let source = Node::Object([("field".to_owned(), scalar("value"))].into());
    let merged = merge(scalar("a"), source.clone(), &DecodeOptions::new()).unwrap();
    assert_eq!(
        merged,
        Node::conflict_array(vec![scalar("a"), source.clone()])
    );

    let merged = merge(
        scalar("a"),
        source.clone(),
        &DecodeOptions::new().with_strict_merge(false),
    )
    .unwrap();
    assert_eq!(merged, Node::array(vec![scalar("a"), source]));
}

#[test]
fn merge_strict_merge_false_adds_string_scalar_as_object_key() {
    let target = Node::Object([("b".to_owned(), scalar("c"))].into());

    let merged = merge(
        target,
        scalar("d"),
        &DecodeOptions::new().with_strict_merge(false),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::Object(
            [
                ("b".to_owned(), scalar("c")),
                ("d".to_owned(), boolean(true))
            ]
            .into()
        )
    );
}

#[test]
fn merge_strict_merge_false_ignores_empty_string_scalar() {
    let target = Node::Object([("b".to_owned(), scalar("c"))].into());

    let merged = merge(
        target.clone(),
        scalar(""),
        &DecodeOptions::new().with_strict_merge(false),
    )
    .unwrap();

    assert_eq!(merged, target);
}

#[test]
fn merge_strict_merge_true_wraps_object_scalar_conflicts() {
    let target = Node::Object([("b".to_owned(), scalar("c"))].into());

    let merged = merge(target.clone(), scalar("d"), &DecodeOptions::new()).unwrap();

    assert_eq!(merged, Node::conflict_array(vec![target, scalar("d")]));
}

#[test]
fn merge_helpers_recognize_containers_and_extract_entries() {
    assert!(Node::Object([("field".to_owned(), scalar("value"))].into()).is_container());
    assert!(Node::array(vec![scalar("value")]).is_container());
    assert!(Node::conflict_array(vec![scalar("value")]).is_container());
    assert!(!scalar("value").is_container());
    assert!(!Node::Undefined.is_container());

    let object_entries = map_entries(Node::Object([("field".to_owned(), scalar("value"))].into()));
    assert_eq!(
        object_entries.into_iter().collect::<Vec<_>>(),
        vec![("field".to_owned(), scalar("value"))]
    );

    let overflow_entries = map_entries(Node::OverflowObject {
        entries: [("1".to_owned(), scalar("value"))].into(),
        max_index: 1,
        generated_indices: None,
        named: false,
    });
    assert_eq!(
        overflow_entries.into_iter().collect::<Vec<_>>(),
        vec![("1".to_owned(), scalar("value"))]
    );

    let conflict_entries = map_entries(Node::ConflictObject {
        entries: [("2".to_owned(), scalar("value"))].into(),
        max_index: 2,
    });
    assert_eq!(
        conflict_entries.into_iter().collect::<Vec<_>>(),
        vec![("2".to_owned(), scalar("value"))]
    );

    assert!(map_entries(Node::Undefined).is_empty());
}

#[test]
fn merge_object_targets_ignore_undefined_sources() {
    let target = Node::Object([("field".to_owned(), scalar("value"))].into());

    let merged = merge(target.clone(), Node::Undefined, &DecodeOptions::new()).unwrap();
    assert_eq!(merged, target);
}

#[test]
fn merge_array_targets_promote_to_objects_for_plain_map_sources() {
    let merged = merge(
        Node::array(vec![scalar("a")]),
        Node::Object([("field".to_owned(), scalar("b"))].into()),
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::Object(
            [
                ("0".to_owned(), scalar("a")),
                ("field".to_owned(), scalar("b")),
            ]
            .into()
        )
    );
}

#[test]
fn merge_primitive_and_object_source_over_limit_promotes_to_overflow_object() {
    let source = Node::Object([("field".to_owned(), scalar("value"))].into());
    let merged = merge(
        scalar("root"),
        source.clone(),
        &DecodeOptions::new().with_list_limit(1),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [("0".to_owned(), scalar("root")), ("1".to_owned(), source)].into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_treats_falsy_primitive_sources_as_values_to_merge() {
    let opts = DecodeOptions::new();
    let target = scalar("kept");

    // only `undefined` is the absence of a value (6.17.2)
    assert_eq!(
        merge(target.clone(), Node::Undefined, &opts).unwrap(),
        target
    );

    for falsy in [
        Node::scalar(Value::Null),
        Node::scalar(Value::Bool(false)),
        Node::scalar(Value::I64(0)),
        Node::scalar(Value::U64(0)),
        Node::scalar(Value::F64(0.0)),
        Node::scalar(Value::F64(-0.0)),
        scalar(""),
    ] {
        assert_eq!(
            merge(target.clone(), falsy.clone(), &opts).unwrap(),
            Node::array(vec![target.clone(), falsy])
        );
    }

    let Node::Array(pair) =
        merge(target.clone(), Node::scalar(Value::F64(f64::NAN)), &opts).unwrap()
    else {
        panic!("expected a pair");
    };
    assert!(
        matches!(pair.into_vec().as_slice(), [_, Node::Value(Value::F64(nan))] if nan.is_nan())
    );

    // Empty arrays, objects, and byte slices are merged as well.
    assert_eq!(
        merge(target.clone(), Node::array(Vec::new()), &opts).unwrap(),
        Node::array(vec![target.clone()])
    );
    assert_eq!(
        merge(
            target.clone(),
            Node::Object(indexmap::IndexMap::new()),
            &opts
        )
        .unwrap(),
        Node::conflict_array(vec![
            target.clone(),
            Node::Object(indexmap::IndexMap::new()),
        ])
    );
    assert_eq!(
        merge(
            target.clone(),
            Node::scalar(Value::Bytes(Vec::new())),
            &opts
        )
        .unwrap(),
        Node::array(vec![target, Node::scalar(Value::Bytes(Vec::new()))])
    );
}
