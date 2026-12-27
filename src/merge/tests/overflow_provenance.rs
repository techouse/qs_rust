use super::{DecodeOptions, Node, merge, scalar};
use crate::internal::overflow::MAX_SAFE_ARRAY_INDEX;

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
