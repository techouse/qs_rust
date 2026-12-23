use super::{map_entries, merge};
use crate::internal::node::{ListItems, Node};
use crate::internal::overflow::MAX_SAFE_ARRAY_INDEX;
use crate::options::DecodeOptions;
use crate::value::Value;

fn scalar(value: &str) -> Node {
    Node::scalar(Value::String(value.to_owned()))
}

fn boolean(value: bool) -> Node {
    Node::scalar(Value::Bool(value))
}

#[test]
fn merge_overflow_object_into_primitive_shifts_indices() {
    let overflow = Node::OverflowObject {
        entries: [("0".to_owned(), scalar("b")), ("1".to_owned(), scalar("c"))].into(),
        max_index: 1,
        generated_indices: None,
        named: false,
    };

    let merged = merge(scalar("a"), overflow, &DecodeOptions::new()).unwrap();
    assert_eq!(
        merged,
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
}

#[test]
fn merge_scalar_targets_shift_canonical_overflow_keys_but_preserve_noncanonical_ones() {
    let overflow = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("b")),
            ("01".to_owned(), scalar("legacy")),
        ]
        .into(),
        max_index: 1,
        generated_indices: None,
        named: false,
    };

    let merged = merge(scalar("a"), overflow, &DecodeOptions::new()).unwrap();
    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("a")),
                ("1".to_owned(), scalar("b")),
                ("01".to_owned(), scalar("legacy")),
            ]
            .into(),
            max_index: 2,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_overflow_preserves_noncanonical_keys_without_advancing_max_index() {
    let target = Node::Object([("010".to_owned(), scalar("x"))].into());
    let overflow = Node::OverflowObject {
        entries: [("0".to_owned(), scalar("a")), ("1".to_owned(), scalar("b"))].into(),
        max_index: 1,
        generated_indices: None,
        named: false,
    };

    let merged = merge(target, overflow, &DecodeOptions::new()).unwrap();
    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [
                ("010".to_owned(), scalar("x")),
                ("0".to_owned(), scalar("a")),
                ("1".to_owned(), scalar("b")),
            ]
            .into(),
            max_index: 1,
            generated_indices: None,
            named: true,
        }
    );
}

#[test]
fn merge_array_map_like_children_reuses_undefined_holes_before_appending() {
    let merged = merge(
        Node::array(vec![
            Node::Object([("left".to_owned(), scalar("a"))].into()),
            Node::Undefined,
        ]),
        Node::array(vec![
            Node::Undefined,
            Node::Object([("right".to_owned(), scalar("b"))].into()),
        ]),
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::array(vec![
            Node::Object([("left".to_owned(), scalar("a"))].into()),
            Node::Object([("right".to_owned(), scalar("b"))].into()),
        ])
    );
}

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
fn merge_sparse_arrays_can_fall_back_to_numeric_objects_when_lists_are_disabled() {
    let merged = merge(
        Node::array(vec![scalar("keep"), Node::Undefined]),
        Node::array(vec![Node::Undefined]),
        &DecodeOptions::new().with_parse_lists(false),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::Object([("0".to_owned(), scalar("keep"))].into())
    );
}

#[test]
fn merge_arrays_append_non_undefined_values_and_scalars() {
    let merged_arrays = merge(
        Node::array(vec![scalar("a")]),
        Node::array(vec![Node::Undefined, scalar("b")]),
        &DecodeOptions::new(),
    )
    .unwrap();
    assert_eq!(merged_arrays, Node::array(vec![scalar("a"), scalar("b")]));

    let merged_scalar = merge(
        Node::array(vec![scalar("a")]),
        scalar("b"),
        &DecodeOptions::new(),
    )
    .unwrap();
    assert_eq!(merged_scalar, Node::array(vec![scalar("a"), scalar("b")]));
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
fn merge_overflow_objects_append_arrays_and_scalars() {
    let overflow = Node::OverflowObject {
        entries: [("0".to_owned(), scalar("a"))].into(),
        max_index: 0,
        generated_indices: None,
        named: false,
    };
    let merged_array = merge(
        overflow.clone(),
        Node::array(vec![Node::Undefined, scalar("b")]),
        &DecodeOptions::new(),
    )
    .unwrap();
    assert_eq!(
        merged_array,
        Node::OverflowObject {
            entries: [("0".to_owned(), scalar("a")), ("1".to_owned(), scalar("b"))].into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        }
    );

    let merged_scalar = merge(overflow, scalar("c"), &DecodeOptions::new()).unwrap();
    assert_eq!(
        merged_scalar,
        Node::OverflowObject {
            entries: [("0".to_owned(), scalar("a")), ("1".to_owned(), scalar("c"))].into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_array_into_overflow_object_merges_colliding_numeric_keys() {
    let merged = merge(
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("a")),
                ("1".to_owned(), scalar("tail")),
            ]
            .into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        },
        Node::array(vec![scalar("b")]),
        &DecodeOptions::new().with_list_limit(1),
    )
    .unwrap();

    // an overflow object stands for a list, so a taken index appends after the highest
    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("a")),
                ("1".to_owned(), scalar("tail")),
                ("2".to_owned(), scalar("b")),
            ]
            .into(),
            max_index: 2,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_arrays_into_overflow_sources_track_max_indices() {
    let merged = merge(
        Node::array(vec![scalar("a")]),
        Node::OverflowObject {
            entries: [("2".to_owned(), scalar("c"))].into(),
            max_index: 2,
            generated_indices: None,
            named: false,
        },
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [("0".to_owned(), scalar("a")), ("2".to_owned(), scalar("c"))].into(),
            max_index: 2,
            generated_indices: None,
            named: false,
        }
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
fn merge_arrays_with_holes_append_scalar_sources_before_sparse_fallback() {
    let merged = merge(
        Node::array(vec![Node::Undefined]),
        scalar("value"),
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(merged, Node::array(vec![Node::Undefined, scalar("value")]));
}

#[test]
fn merge_object_targets_ignore_undefined_sources() {
    let target = Node::Object([("field".to_owned(), scalar("value"))].into());

    let merged = merge(target.clone(), Node::Undefined, &DecodeOptions::new()).unwrap();
    assert_eq!(merged, target);
}

#[test]
fn merge_overflow_targets_ignore_undefined_sources() {
    let target = Node::OverflowObject {
        entries: [("2".to_owned(), scalar("value"))].into(),
        max_index: 2,
        generated_indices: None,
        named: false,
    };

    let merged = merge(target.clone(), Node::Undefined, &DecodeOptions::new()).unwrap();
    assert_eq!(merged, target);
}

#[test]
fn merge_scalar_targets_preserve_sparse_array_holes_for_limit_and_index_parity() {
    let merged = merge(
        scalar("root"),
        Node::array(vec![Node::Undefined, scalar("leaf")]),
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::array(vec![scalar("root"), Node::Undefined, scalar("leaf")])
    );
}

#[test]
fn merge_overflow_objects_with_plain_objects_track_max_indices_and_collisions() {
    let merged = merge(
        Node::OverflowObject {
            entries: [
                (
                    "0".to_owned(),
                    Node::Object([("left".to_owned(), scalar("a"))].into()),
                ),
                ("legacy".to_owned(), scalar("stale")),
            ]
            .into(),
            max_index: 0,
            generated_indices: None,
            named: false,
        },
        Node::Object(
            [
                ("1".to_owned(), scalar("b")),
                ("010".to_owned(), scalar("zero-ten")),
                (
                    "0".to_owned(),
                    Node::Object([("right".to_owned(), scalar("c"))].into()),
                ),
            ]
            .into(),
        ),
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [
                (
                    "0".to_owned(),
                    Node::Object(
                        [
                            ("left".to_owned(), scalar("a")),
                            ("right".to_owned(), scalar("c")),
                        ]
                        .into(),
                    ),
                ),
                ("legacy".to_owned(), scalar("stale")),
                ("1".to_owned(), scalar("b")),
                ("010".to_owned(), scalar("zero-ten")),
            ]
            .into(),
            max_index: 1,
            generated_indices: None,
            named: true,
        }
    );
}

#[test]
fn merge_overflow_objects_preserve_noncanonical_keys_from_other_overflows() {
    let merged = merge(
        Node::OverflowObject {
            entries: [("0".to_owned(), scalar("a"))].into(),
            max_index: 0,
            generated_indices: None,
            named: false,
        },
        Node::OverflowObject {
            entries: [
                ("5".to_owned(), scalar("b")),
                ("05".to_owned(), scalar("c")),
            ]
            .into(),
            max_index: 5,
            generated_indices: None,
            named: false,
        },
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("a")),
                ("5".to_owned(), scalar("b")),
                ("05".to_owned(), scalar("c")),
            ]
            .into(),
            max_index: 5,
            generated_indices: None,
            named: true,
        }
    );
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
fn merge_empty_array_targets_keep_overflow_metadata_when_sources_are_overflow_maps() {
    let merged = merge(
        Node::array(Vec::new()),
        Node::OverflowObject {
            entries: [("2".to_owned(), scalar("c"))].into(),
            max_index: 2,
            generated_indices: None,
            named: false,
        },
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [("2".to_owned(), scalar("c"))].into(),
            max_index: 2,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_map_like_arrays_append_new_items_after_skipping_undefined_entries() {
    let merged = merge(
        Node::array(vec![Node::Object(
            [("left".to_owned(), scalar("a"))].into(),
        )]),
        Node::array(vec![
            Node::Undefined,
            Node::Object([("right".to_owned(), scalar("b"))].into()),
        ]),
        &DecodeOptions::new(),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::array(vec![
            Node::Object([("left".to_owned(), scalar("a"))].into()),
            Node::Object([("right".to_owned(), scalar("b"))].into()),
        ])
    );
}

#[test]
fn merge_map_like_arrays_can_fall_back_to_numeric_objects_when_holes_remain() {
    let merged = merge(
        Node::array(vec![
            Node::Object([("left".to_owned(), scalar("a"))].into()),
            Node::Undefined,
        ]),
        Node::array(vec![Node::Undefined, Node::Undefined]),
        &DecodeOptions::new().with_parse_lists(false),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::Object(
            [(
                "0".to_owned(),
                Node::Object([("left".to_owned(), scalar("a"))].into())
            )]
            .into()
        )
    );
}

#[test]
fn merge_array_and_scalar_over_limit_promotes_to_overflow_object() {
    let merged = merge(
        Node::array(vec![scalar("a")]),
        scalar("b"),
        &DecodeOptions::new().with_list_limit(1),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [("0".to_owned(), scalar("a")), ("1".to_owned(), scalar("b"))].into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_array_and_scalar_over_limit_throws_in_strict_mode() {
    let error = merge(
        Node::array(vec![scalar("a")]),
        scalar("b"),
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();

    assert!(error.is_list_limit_exceeded());
}

#[test]
fn sparse_list_limit_counts_appends_filled_holes_and_merged_children() {
    let soft = DecodeOptions::new().with_list_limit(4);
    let target = Node::array(vec![
        Node::Object([("left".to_owned(), scalar("a"))].into()),
        Node::Undefined,
        Node::Undefined,
        scalar("original"),
    ]);
    let appended = merge(target, scalar("appended"), &soft).unwrap();
    let filled = merge(
        appended,
        Node::array(vec![
            Node::Object([("right".to_owned(), scalar("b"))].into()),
            scalar("filled"),
        ]),
        &soft,
    )
    .unwrap();
    let child = Node::Object(
        [
            ("left".to_owned(), scalar("a")),
            ("right".to_owned(), scalar("b")),
        ]
        .into(),
    );
    assert_eq!(
        filled,
        Node::array(vec![
            child.clone(),
            scalar("filled"),
            Node::Undefined,
            scalar("original"),
            scalar("appended"),
        ])
    );
    let strict = soft.clone().with_throw_on_limit_exceeded(true);
    assert!(
        merge(filled.clone(), scalar("tail"), &strict)
            .unwrap_err()
            .is_list_limit_exceeded()
    );
    assert_eq!(
        merge(filled, scalar("tail"), &soft).unwrap(),
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), child),
                ("1".to_owned(), scalar("filled")),
                ("3".to_owned(), scalar("original")),
                ("4".to_owned(), scalar("appended")),
                ("5".to_owned(), scalar("tail")),
            ]
            .into(),
            max_index: 5,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_arrays_over_limit_promote_to_overflow_object() {
    let merged = merge(
        Node::array(vec![scalar("a")]),
        Node::array(vec![scalar("b")]),
        &DecodeOptions::new().with_list_limit(1),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::OverflowObject {
            entries: [("0".to_owned(), scalar("a")), ("1".to_owned(), scalar("b"))].into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        }
    );
}

#[test]
fn merge_map_like_arrays_enforce_limit_after_child_merges() {
    let merged = merge(
        Node::array(vec![Node::Object(
            [("left".to_owned(), scalar("a"))].into(),
        )]),
        Node::array(vec![
            Node::Undefined,
            Node::Object([("right".to_owned(), scalar("b"))].into()),
        ]),
        &DecodeOptions::new().with_list_limit(1),
    )
    .unwrap();

    assert!(matches!(
        merged,
        Node::OverflowObject {
            entries,
            max_index: 1,
            generated_indices: None, named: false,
        } if entries.len() == 2
            && matches!(entries.get("0"), Some(Node::Object(values)) if values.contains_key("left"))
            && matches!(entries.get("1"), Some(Node::Object(values)) if values.contains_key("right"))
    ));
}

#[test]
fn merge_primitive_and_array_source_over_limit_throws_in_strict_mode() {
    let error = merge(
        scalar("root"),
        Node::array(vec![scalar("leaf")]),
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap_err();

    assert!(error.is_list_limit_exceeded());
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

#[test]
fn merged_overflow_maps_keep_generated_indices_from_both_inputs() {
    use std::collections::HashSet;

    let first = MAX_SAFE_ARRAY_INDEX + 1;
    let second = first + 1;
    let options = DecodeOptions::new();
    let left = Node::OverflowObject {
        entries: [(first.to_string(), scalar("left"))].into(),
        max_index: first,
        generated_indices: Some(HashSet::from([first])),
        named: false,
    };
    let right = Node::OverflowObject {
        entries: [(second.to_string(), scalar("right"))].into(),
        max_index: second,
        generated_indices: Some(HashSet::from([second])),
        named: false,
    };
    let merged = merge(left, right, &options).unwrap();
    // without an index 0 the source keeps its indices (6.17.2)
    let shifted = merge(scalar("prefix"), merged, &options).unwrap();
    assert_eq!(
        shifted,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("prefix")),
                (first.to_string(), scalar("left")),
                (second.to_string(), scalar("right")),
            ]
            .into(),
            max_index: second,
            generated_indices: Some(HashSet::from([first, second])),
            named: false,
        }
    );
}

#[test]
fn plain_map_merges_preserve_generated_slots_and_explicit_keys() {
    use std::collections::HashSet;

    let base = MAX_SAFE_ARRAY_INDEX;
    let options = DecodeOptions::new();
    let target = Node::OverflowObject {
        entries: [
            (base.to_string(), scalar("canonical")),
            ((base + 1).to_string(), scalar("explicit")),
        ]
        .into(),
        max_index: base,
        generated_indices: None,
        named: false,
    };
    let target = merge(target, scalar("generated"), &options).unwrap();
    let target = merge(
        target,
        Node::Object([((base + 2).to_string(), scalar("merged"))].into()),
        &options,
    )
    .unwrap();
    let target = merge(
        target,
        Node::Object([((base + 3).to_string(), scalar("reserved"))].into()),
        &options,
    )
    .unwrap();
    // without an index 0 the source keeps its indices (6.17.2)
    assert_eq!(
        merge(scalar("prefix"), target, &options).unwrap(),
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("prefix")),
                (base.to_string(), scalar("canonical")),
                ((base + 1).to_string(), scalar("explicit")),
                (
                    (base + 2).to_string(),
                    Node::array(vec![scalar("generated"), scalar("merged")]),
                ),
                ((base + 3).to_string(), scalar("reserved")),
            ]
            .into(),
            max_index: base + 2,
            generated_indices: Some(HashSet::from([base + 2])),
            named: true,
        }
    );
}

#[test]
fn overflow_at_the_last_u64_slot_returns_a_limit_error() {
    use std::collections::HashSet;

    let max = u64::MAX;
    let options = DecodeOptions::new();
    let full = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("h")),
            (max.to_string(), scalar("last")),
        ]
        .into(),
        max_index: max,
        generated_indices: Some(HashSet::from([max])),
        named: false,
    };
    let occupied = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("h")),
            ((max - 1).to_string(), scalar("generated")),
            (max.to_string(), scalar("explicit")),
        ]
        .into(),
        max_index: max - 1,
        generated_indices: Some(HashSet::from([max - 1])),
        named: false,
    };
    for overflow in [full, occupied] {
        assert!(
            merge(overflow.clone(), scalar("tail"), &options)
                .unwrap_err()
                .is_list_limit_exceeded()
        );
        assert!(
            merge(scalar("prefix"), overflow, &options)
                .unwrap_err()
                .is_list_limit_exceeded()
        );
    }
}

#[test]
fn merge_d9_overflow_occupied_key_append_then_shift_and_4301_digit_keys() {
    use std::collections::HashSet;

    let opts = DecodeOptions::new();
    let max_safe_key = MAX_SAFE_ARRAY_INDEX.to_string();
    let next1 = (MAX_SAFE_ARRAY_INDEX + 1).to_string();
    let next2 = (MAX_SAFE_ARRAY_INDEX + 2).to_string();
    let next3 = (MAX_SAFE_ARRAY_INDEX + 3).to_string();

    // Explicit key before shift: preserved verbatim while canonical key skips over it.
    let ov_explicit = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("h")),
            (max_safe_key.clone(), scalar("x")),
            (next1.clone(), scalar("kept")),
        ]
        .into(),
        max_index: MAX_SAFE_ARRAY_INDEX,
        generated_indices: None,
        named: false,
    };
    let shifted_explicit = merge(scalar("s"), ov_explicit, &opts).unwrap();
    assert_eq!(
        shifted_explicit,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("s")),
                ("1".to_owned(), scalar("h")),
                (next2.clone(), scalar("x")),
                (next1.clone(), scalar("kept")),
            ]
            .into(),
            max_index: MAX_SAFE_ARRAY_INDEX + 2,
            generated_indices: Some(HashSet::from([MAX_SAFE_ARRAY_INDEX + 2])),
            named: false,
        }
    );

    // Append-then-shift: exact order preserved, zero swaps.
    let ov_base = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("h")),
            (max_safe_key.clone(), scalar("x")),
        ]
        .into(),
        max_index: MAX_SAFE_ARRAY_INDEX,
        generated_indices: None,
        named: false,
    };
    let ov_appended = merge(ov_base, scalar("y"), &opts).unwrap();
    assert_eq!(
        ov_appended,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("h")),
                (max_safe_key.clone(), scalar("x")),
                (next1.clone(), scalar("y")),
            ]
            .into(),
            max_index: MAX_SAFE_ARRAY_INDEX + 1,
            generated_indices: Some(HashSet::from([MAX_SAFE_ARRAY_INDEX + 1])),
            named: false,
        }
    );
    let shifted_appended = merge(scalar("s"), ov_appended, &opts).unwrap();
    assert_eq!(
        shifted_appended,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("s")),
                ("1".to_owned(), scalar("h")),
                (next1.clone(), scalar("x")),
                (next2.clone(), scalar("y")),
            ]
            .into(),
            max_index: MAX_SAFE_ARRAY_INDEX + 2,
            generated_indices: Some(HashSet::from([
                MAX_SAFE_ARRAY_INDEX + 1,
                MAX_SAFE_ARRAY_INDEX + 2,
            ])),
            named: false,
        }
    );

    // Explicit key + append + shift.
    let ov_exp_append = merge(
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("h")),
                (max_safe_key.clone(), scalar("x")),
                (next1.clone(), scalar("kept")),
            ]
            .into(),
            max_index: MAX_SAFE_ARRAY_INDEX,
            generated_indices: None,
            named: false,
        },
        scalar("y"),
        &opts,
    )
    .unwrap();
    let shifted_exp_append = merge(scalar("s"), ov_exp_append, &opts).unwrap();
    let Node::OverflowObject { entries, .. } = &shifted_exp_append else {
        panic!("expected an overflow object");
    };
    assert_eq!(
        entries.keys().map(String::as_str).collect::<Vec<_>>(),
        ["0", "1", next2.as_str(), next1.as_str(), next3.as_str()]
    );
    assert_eq!(
        shifted_exp_append,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("s")),
                ("1".to_owned(), scalar("h")),
                (next2.clone(), scalar("x")),
                (next1.clone(), scalar("kept")),
                (next3.clone(), scalar("y")),
            ]
            .into(),
            max_index: MAX_SAFE_ARRAY_INDEX + 3,
            generated_indices: Some(HashSet::from([
                MAX_SAFE_ARRAY_INDEX + 2,
                MAX_SAFE_ARRAY_INDEX + 3,
            ])),
            named: false,
        }
    );

    // Mixed overflow map with 4,301-digit explicit key + append + shift.
    let huge_key = format!("1{}", "0".repeat(4300));
    let ov_huge = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("h")),
            (max_safe_key, scalar("x")),
            (huge_key.clone(), scalar("big")),
        ]
        .into(),
        max_index: MAX_SAFE_ARRAY_INDEX,
        generated_indices: None,
        named: false,
    };
    let ov_huge_appended = merge(ov_huge, scalar("y"), &opts).unwrap();
    let ov_huge_shifted = merge(scalar("s"), ov_huge_appended, &opts).unwrap();
    assert_eq!(
        ov_huge_shifted,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("s")),
                ("1".to_owned(), scalar("h")),
                (next1, scalar("x")),
                (huge_key, scalar("big")),
                (next2, scalar("y")),
            ]
            .into(),
            max_index: MAX_SAFE_ARRAY_INDEX + 2,
            generated_indices: Some(HashSet::from([
                MAX_SAFE_ARRAY_INDEX + 1,
                MAX_SAFE_ARRAY_INDEX + 2,
            ])),
            named: false,
        }
    );

    // Lazy last_assigned_dest allows a valid final shift destination at u64::MAX without premature overflow.
    let near_u64_max = u64::MAX - 1;
    let ov_near_max = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("h")),
            (near_u64_max.to_string(), scalar("edge")),
        ]
        .into(),
        max_index: near_u64_max,
        generated_indices: Some(HashSet::from([near_u64_max])),
        named: false,
    };
    let shifted_to_max = merge(scalar("s"), ov_near_max, &opts).unwrap();
    assert_eq!(
        shifted_to_max,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("s")),
                ("1".to_owned(), scalar("h")),
                (u64::MAX.to_string(), scalar("edge")),
            ]
            .into(),
            max_index: u64::MAX,
            generated_indices: Some(HashSet::from([u64::MAX])),
            named: false,
        }
    );

    // Checked u64 overflow returns ListLimitExceeded instead of saturating or panicking.
    let err = merge(shifted_to_max, scalar("overflow"), &opts).unwrap_err();
    assert!(err.is_list_limit_exceeded());
}

#[test]
fn merge_sparse_arrays_keep_object_fallback_when_list_parsing_is_disabled() {
    let merged = merge(
        Node::array(vec![Node::Undefined]),
        scalar("value"),
        &DecodeOptions::new()
            .with_parse_lists(false)
            .with_list_limit(0)
            .with_throw_on_limit_exceeded(true),
    )
    .unwrap();

    assert_eq!(
        merged,
        Node::Object([("1".to_owned(), scalar("value"))].into())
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

#[test]
fn d9_consecutive_scalar_first_shifts_preserve_provenance_across_occupied_keys() {
    let opts = DecodeOptions::new();
    let base = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("h")),
            ("9007199254740991".to_owned(), scalar("x")),
            ("9007199254740992".to_owned(), scalar("e1")),
            ("9007199254740993".to_owned(), scalar("e2")),
        ]
        .into(),
        max_index: 9_007_199_254_740_991,
        generated_indices: None,
        named: false,
    };

    let appended1 = merge(base, scalar("y"), &opts).unwrap();
    let appended2 = merge(appended1, scalar("z"), &opts).unwrap();
    let shift1 = merge(scalar("s1"), appended2, &opts).unwrap();
    assert_eq!(
        shift1,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("s1")),
                ("1".to_owned(), scalar("h")),
                ("9007199254740994".to_owned(), scalar("x")),
                ("9007199254740992".to_owned(), scalar("e1")),
                ("9007199254740993".to_owned(), scalar("e2")),
                ("9007199254740995".to_owned(), scalar("y")),
                ("9007199254740996".to_owned(), scalar("z")),
            ]
            .into(),
            max_index: 9_007_199_254_740_996,
            generated_indices: Some(
                [
                    9_007_199_254_740_994,
                    9_007_199_254_740_995,
                    9_007_199_254_740_996,
                ]
                .into_iter()
                .collect(),
            ),
            named: false,
        }
    );

    let shift2 = merge(scalar("s2"), shift1, &opts).unwrap();
    assert_eq!(
        shift2,
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), scalar("s2")),
                ("1".to_owned(), scalar("s1")),
                ("2".to_owned(), scalar("h")),
                ("9007199254740995".to_owned(), scalar("x")),
                ("9007199254740992".to_owned(), scalar("e1")),
                ("9007199254740993".to_owned(), scalar("e2")),
                ("9007199254740996".to_owned(), scalar("y")),
                ("9007199254740997".to_owned(), scalar("z")),
            ]
            .into(),
            max_index: 9_007_199_254_740_997,
            generated_indices: Some(
                [
                    9_007_199_254_740_995,
                    9_007_199_254_740_996,
                    9_007_199_254_740_997,
                ]
                .into_iter()
                .collect(),
            ),
            named: false,
        }
    );
}

/// A list `index + 1` slots long, so `usize::MAX - 1` makes one that cannot grow. The arithmetic
/// is the same at every pointer width, so this covers 32-bit targets on any host.
fn list_ending_at(index: usize) -> Node {
    Node::Array(ListItems::single(index, scalar("x")))
}

fn assert_list_cannot_grow(target: Node, source: Node) {
    let options = DecodeOptions::new().with_list_limit(usize::MAX);
    let error = merge(target, source, &options).unwrap_err();
    assert_eq!(error.list_limit(), Some(usize::MAX));
}

#[test]
fn appending_to_a_list_of_usize_max_slots_is_a_limit_error() {
    assert_list_cannot_grow(list_ending_at(usize::MAX - 1), scalar("y"));
}

#[test]
fn prepending_to_a_list_of_usize_max_slots_is_a_limit_error() {
    assert_list_cannot_grow(scalar("y"), list_ending_at(usize::MAX - 1));
}

#[test]
fn merging_a_taken_index_of_a_list_of_usize_max_slots_is_a_limit_error() {
    assert_list_cannot_grow(
        list_ending_at(usize::MAX - 1),
        list_ending_at(usize::MAX - 1),
    );
}

#[test]
fn a_list_can_still_grow_to_usize_max_slots() {
    let options = DecodeOptions::new().with_list_limit(usize::MAX);
    for (target, source) in [
        (list_ending_at(usize::MAX - 2), scalar("y")),
        (scalar("y"), list_ending_at(usize::MAX - 2)),
    ] {
        let Node::Array(items) = merge(target, source, &options).unwrap() else {
            panic!("expected a list");
        };
        assert_eq!(items.len(), usize::MAX);
    }
}

#[test]
fn every_append_to_a_list_of_usize_max_slots_is_checked() {
    for options in [
        // Keys make no lists, so a list with holes becomes an object.
        DecodeOptions::new()
            .with_list_limit(usize::MAX)
            .with_parse_lists(false),
        // The list is already past the limit, so it becomes an overflow object.
        DecodeOptions::new().with_list_limit(1),
    ] {
        let error = merge(list_ending_at(usize::MAX - 1), scalar("y"), &options).unwrap_err();
        assert_eq!(error.list_limit(), Some(options.list_limit()));
    }
}
