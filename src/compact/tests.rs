use super::{compact, node_to_object, node_to_value};
use crate::internal::node::Node;
use crate::value::Value;

fn scalar(value: &str) -> Node {
    Node::scalar(Value::String(value.to_owned()))
}

#[test]
fn compact_collapses_sparse_arrays_when_sparse_lists_are_disabled() {
    let compacted = compact(
        Node::array(vec![
            Node::Undefined,
            scalar("a"),
            Node::Undefined,
            scalar("b"),
        ]),
        false,
    );
    assert_eq!(
        node_to_value(compacted),
        Value::Array(vec![
            Value::String("a".to_owned()),
            Value::String("b".to_owned())
        ])
    );
}

#[test]
fn compact_preserves_sparse_offsets_as_nulls_when_sparse_lists_are_enabled() {
    let compacted = compact(
        Node::array(vec![
            Node::Undefined,
            scalar("a"),
            Node::Undefined,
            scalar("b"),
        ]),
        true,
    );
    assert_eq!(
        node_to_value(compacted),
        Value::Array(vec![
            Value::Null,
            Value::String("a".to_owned()),
            Value::Null,
            Value::String("b".to_owned()),
        ])
    );
}

#[test]
fn compact_removes_undefined_entries_from_objects_and_nested_lists() {
    let compacted = compact(
        Node::Object(
            [
                ("a".to_owned(), Node::Undefined),
                (
                    "b".to_owned(),
                    Node::array(vec![Node::Undefined, scalar("value")]),
                ),
            ]
            .into(),
        ),
        false,
    );

    assert_eq!(
        node_to_value(compacted),
        Value::Object(
            [(
                "b".to_owned(),
                Value::Array(vec![Value::String("value".to_owned())]),
            )]
            .into()
        )
    );
}

#[test]
fn compact_preserves_named_overflow_keys_while_dropping_undefined_children() {
    let compacted = compact(
        Node::OverflowObject {
            entries: [
                ("0".to_owned(), Node::Undefined),
                ("1".to_owned(), scalar("a")),
                ("name".to_owned(), scalar("b")),
            ]
            .into(),
            max_index: 1,
            generated_indices: None,
            named: false,
        },
        false,
    );

    assert_eq!(
        node_to_value(compacted),
        Value::Object(
            [
                ("1".to_owned(), Value::String("a".to_owned())),
                ("name".to_owned(), Value::String("b".to_owned())),
            ]
            .into()
        )
    );
}

#[test]
fn compact_invalidates_generated_provenance_for_removed_undefined_entries() {
    use std::collections::HashSet;

    use crate::internal::overflow::MAX_SAFE_ARRAY_INDEX;
    use crate::merge::merge;
    use crate::options::DecodeOptions;

    let max_safe = MAX_SAFE_ARRAY_INDEX;
    let gen_idx = max_safe + 1;
    let gen_key = gen_idx.to_string();

    let mut generated = HashSet::new();
    generated.insert(gen_idx);
    let seeded = Node::OverflowObject {
        entries: [
            ("0".to_owned(), scalar("h")),
            (max_safe.to_string(), scalar("x")),
            (gen_key.clone(), Node::Undefined),
        ]
        .into(),
        max_index: gen_idx,
        generated_indices: Some(generated),
        named: false,
    };

    // Explicitly assert BEFORE compact that the generated key and provenance exist.
    match &seeded {
        Node::OverflowObject {
            entries,
            generated_indices,
            ..
        } => {
            assert!(entries.contains_key(&gen_key));
            assert!(
                generated_indices
                    .as_ref()
                    .is_some_and(|set| set.contains(&gen_idx))
            );
        }
        other => panic!("expected OverflowObject before compact, got {other:?}"),
    }

    let compacted = compact(seeded, false);

    // Explicitly assert AFTER compact that the key is removed and its provenance is cleared.
    match &compacted {
        Node::OverflowObject {
            entries,
            generated_indices,
            ..
        } => {
            assert!(!entries.contains_key(&gen_key));
            assert!(
                generated_indices
                    .as_ref()
                    .is_none_or(|set| !set.contains(&gen_idx))
            );
        }
        other => panic!("expected OverflowObject after compact, got {other:?}"),
    }

    // Reinsert explicit key at `9007199254740992` and shift with scalar `"s"`.
    let with_explicit = merge(
        compacted,
        Node::Object([(gen_key.clone(), scalar("explicit"))].into()),
        &DecodeOptions::new(),
    )
    .unwrap();
    let shifted = merge(scalar("s"), with_explicit, &DecodeOptions::new()).unwrap();

    assert_eq!(
        node_to_value(shifted),
        Value::Object(
            [
                ("0".to_owned(), Value::String("s".to_owned())),
                ("1".to_owned(), Value::String("h".to_owned())),
                ((max_safe + 2).to_string(), Value::String("x".to_owned())),
                (gen_key, Value::String("explicit".to_owned())),
            ]
            .into()
        )
    );
}

#[test]
fn compact_keeps_conflict_cursors_and_live_overflow_provenance() {
    use std::collections::HashSet;

    use crate::internal::overflow::MAX_SAFE_ARRAY_INDEX;

    let conflict = Node::ConflictObject {
        entries: [
            ("0".to_owned(), scalar("keep")),
            ("1".to_owned(), Node::Undefined),
        ]
        .into(),
        max_index: 1,
    };
    assert_eq!(
        compact(conflict, false),
        Node::ConflictObject {
            entries: [("0".to_owned(), scalar("keep"))].into(),
            max_index: 1,
        }
    );

    let removed = MAX_SAFE_ARRAY_INDEX + 1;
    let live = removed + 1;
    let overflow = Node::OverflowObject {
        entries: [
            (removed.to_string(), Node::Undefined),
            (live.to_string(), scalar("keep")),
        ]
        .into(),
        max_index: live,
        generated_indices: Some(HashSet::from([removed, live])),
        named: false,
    };
    assert_eq!(
        compact(overflow, false),
        Node::OverflowObject {
            entries: [(live.to_string(), scalar("keep"))].into(),
            max_index: live,
            generated_indices: Some(HashSet::from([live])),
            named: false,
        }
    );
}

#[test]
fn node_conversion_helpers_cover_arrays_scalars_and_undefined_values() {
    assert_eq!(node_to_value(Node::Undefined), Value::Null);

    assert_eq!(
        node_to_object(Node::array(vec![scalar("a"), Node::Undefined])),
        [
            ("0".to_owned(), Value::String("a".to_owned())),
            ("1".to_owned(), Value::Null),
        ]
        .into()
    );

    assert_eq!(
        node_to_object(scalar("root")),
        [("0".to_owned(), Value::String("root".to_owned()))].into()
    );
}
