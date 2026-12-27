use super::{DecodeOptions, Node, merge, scalar};
use crate::internal::node::ListItems;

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
