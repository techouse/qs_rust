use super::{DecodeOptions, Node, Value, boolean, merge, scalar};

#[test]
fn merge_two_element_colliding_pairs_enforce_list_limit_and_conflict_marking() {
    let target = Node::Object([("field".to_owned(), scalar("value"))].into());

    // Object + scalar at list_limit 1 throws in strict mode and overflows (non-conflict) in soft mode.
    let err = merge(
        target.clone(),
        scalar("tail"),
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();
    assert!(err.is_list_limit_exceeded());

    let soft = merge(
        target.clone(),
        scalar("tail"),
        &DecodeOptions::new().with_list_limit(1),
    )
    .unwrap();
    assert_eq!(
        soft,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), target.clone()),
                ("1".to_owned(), scalar("tail"))
            ]
            .into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        }
    );

    // At list_limit >= 2, object + scalar creates a ConflictArray.
    let conflict = merge(
        target.clone(),
        scalar("tail"),
        &DecodeOptions::new().with_list_limit(2),
    )
    .unwrap();
    assert_eq!(conflict, Node::conflict_array(vec![target, scalar("tail")]));

    // Primitive + primitive also enforces list_limit (U2).
    let prim_err = merge(
        scalar("x"),
        scalar("y"),
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();
    assert!(prim_err.is_list_limit_exceeded());

    let prim_soft = merge(
        scalar("x"),
        scalar("y"),
        &DecodeOptions::new().with_list_limit(1),
    )
    .unwrap();
    assert_eq!(
        prim_soft,
        Node::OverflowObject {
            entries: [("0".to_owned(), scalar("x")), ("1".to_owned(), scalar("y"))].into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_conflict_lifecycle_and_overflow_precedence() {
    let opts = DecodeOptions::new();
    let step1 = merge(
        Node::Object([("z".to_owned(), scalar("o"))].into()),
        scalar("p"),
        &opts,
    )
    .unwrap();
    assert!(matches!(step1, Node::ConflictArray(_)));

    let step2 = merge(
        step1,
        Node::Object([("y".to_owned(), scalar("q"))].into()),
        &opts,
    )
    .unwrap();
    assert!(matches!(step2, Node::ConflictObject { max_index: 1, .. }));

    let step3 = merge(step2.clone(), scalar("r"), &opts).unwrap();
    assert_eq!(
        step3,
        Node::ConflictObject {
            entries: [
                (
                    "0".to_owned(),
                    Node::Object([("z".to_owned(), scalar("o"))].into())
                ),
                ("1".to_owned(), scalar("p")),
                ("y".to_owned(), scalar("q")),
                ("2".to_owned(), scalar("r")),
            ]
            .into(),
            max_index: 2,
        }
    );

    // Strict limit rejects nextConflict >= list_limit.
    let err = merge(
        step2.clone(),
        scalar("r"),
        &DecodeOptions::new()
            .with_list_limit(2)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();
    assert!(err.is_list_limit_exceeded());

    let overflow = Node::OverflowObject {
        entries: [("21".to_owned(), scalar("overflow"))].into(),
        max_index: 21,
        generated_indices: None,
        named: false,
    };
    let promoted = merge(step2, overflow, &opts).unwrap();
    assert_eq!(
        merge(promoted, scalar("tail"), &opts).unwrap(),
        Node::OverflowObject {
            entries: [
                (
                    "0".to_owned(),
                    Node::Object([("z".to_owned(), scalar("o"))].into()),
                ),
                ("1".to_owned(), scalar("p")),
                ("y".to_owned(), scalar("q")),
                ("21".to_owned(), scalar("overflow")),
                ("22".to_owned(), scalar("tail")),
            ]
            .into(),
            max_index: 22,
            generated_indices: None,
            named: true,
        }
    );
}

#[test]
fn conflict_map_keeps_its_cursor_after_array_and_legacy_scalar_merges() {
    let options = DecodeOptions::new();
    let conflict = Node::ConflictObject {
        entries: [
            ("0".to_owned(), scalar("start")),
            ("2".to_owned(), scalar("existing")),
        ]
        .into(),
        max_index: 2,
    };
    let merged = merge(
        conflict,
        Node::conflict_array(vec![Node::Undefined, scalar("middle")]),
        &options,
    )
    .unwrap();
    let legacy = options.clone().with_strict_merge(false);
    let merged = merge(merged, scalar("named"), &legacy).unwrap();
    let merged = merge(
        merged,
        Node::Object([("extra".to_owned(), scalar("plain map"))].into()),
        &options,
    )
    .unwrap();
    assert_eq!(
        merge(merged, scalar("tail"), &options).unwrap(),
        Node::ConflictObject {
            entries: [
                ("0".to_owned(), scalar("start")),
                ("2".to_owned(), scalar("existing")),
                ("1".to_owned(), scalar("middle")),
                ("named".to_owned(), boolean(true)),
                ("extra".to_owned(), scalar("plain map")),
                ("3".to_owned(), scalar("tail")),
            ]
            .into(),
            max_index: 3,
        }
    );
}

#[test]
fn legacy_null_or_empty_scalar_leaves_a_conflict_map_and_its_cursor_alone() {
    // Node 6.17.2 `utils.merge` without `strictMerge` skips a `null` or `''` source for an object
    // target (the `source !== null && source !== ''` guard) and keeps the target's markers. A
    // conflict map only exists after a strict merge, so this needs a direct merge.
    let legacy = DecodeOptions::new().with_strict_merge(false);
    let conflict = Node::ConflictObject {
        entries: [
            ("0".to_owned(), scalar("start")),
            ("named".to_owned(), scalar("x")),
        ]
        .into(),
        max_index: 0,
    };
    for skipped in [Node::scalar(Value::Null), scalar("")] {
        let merged = merge(conflict.clone(), skipped, &legacy).unwrap();
        assert_eq!(merged, conflict);
        // still a conflict map with its cursor: the next strict conflict goes to index 1
        assert_eq!(
            merge(merged, scalar("tail"), &DecodeOptions::new()).unwrap(),
            Node::ConflictObject {
                entries: [
                    ("0".to_owned(), scalar("start")),
                    ("named".to_owned(), scalar("x")),
                    ("1".to_owned(), scalar("tail")),
                ]
                .into(),
                max_index: 1,
            }
        );
    }
}

#[test]
fn legacy_merge_keeps_scalars_without_string_keys_as_array_members() {
    let options = DecodeOptions::new().with_strict_merge(false);
    let bytes = Node::scalar(Value::Bytes(vec![0x80]));
    let entries = indexmap::IndexMap::from([("field".to_owned(), scalar("value"))]);
    for target in [
        Node::Object(entries.clone()),
        Node::ConflictObject {
            entries,
            max_index: 2,
        },
    ] {
        assert_eq!(
            merge(target.clone(), bytes.clone(), &options).unwrap(),
            Node::array(vec![target, bytes.clone()])
        );
    }
}

#[test]
fn filling_a_conflict_list_hole_keeps_the_conflict_list_kind() {
    let original = Node::Object([("field".to_owned(), scalar("value"))].into());
    let target = Node::conflict_array(vec![original.clone(), Node::Undefined]);
    let source = Node::array(vec![Node::Undefined, scalar("filled")]);
    let options = DecodeOptions::new().with_list_limit(2);
    assert_eq!(
        merge(target, source, &options).unwrap(),
        Node::conflict_array(vec![original, scalar("filled")])
    );
}
