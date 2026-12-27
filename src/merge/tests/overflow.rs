use super::{DecodeOptions, Node, merge, scalar};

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
