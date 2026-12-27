//! Guards for the list representation.

use crate::value::Value;

use super::{ListItems, Node, Slots};

fn text(value: &str) -> Node {
    Node::scalar(Value::String(value.to_owned()))
}

fn is_sparse(list: &ListItems) -> bool {
    matches!(list.slots, Slots::Sparse { .. })
}

#[test]
fn a_far_index_costs_one_element_not_one_slot_per_index() {
    let mut list = ListItems::single(1_000_000_000, text("x"));
    assert!(is_sparse(&list));
    assert_eq!(list.len(), 1_000_000_001);
    assert_eq!(list.occupied(), 1);
    assert_eq!(list.get(1_000_000_000), Some(&text("x")));
    assert_eq!(list.get(5), None);
    assert_eq!(list.into_present(), vec![(1_000_000_000, text("x"))]);
}

#[test]
fn a_list_written_far_past_its_end_becomes_sparse_and_keeps_its_elements() {
    let mut list = ListItems::new(vec![text("a"), Node::Undefined, text("c")]);
    assert_eq!(list.occupied(), 2);

    assert_eq!(list.place(500, text("z")), Node::Undefined);
    assert!(is_sparse(&list));
    assert_eq!(list.len(), 501);
    assert_eq!(list.occupied(), 3);

    // taking an element for a child merge and putting it back
    assert_eq!(list.place(2, Node::Undefined), text("c"));
    assert_eq!(list.occupied(), 2);
    assert_eq!(list.place(2, text("c2")), Node::Undefined);
    list.push(text("end")).unwrap();
    assert_eq!(list.len(), 502);
    assert_eq!(
        list.into_present(),
        vec![
            (0, text("a")),
            (2, text("c2")),
            (500, text("z")),
            (501, text("end")),
        ]
    );
}

#[test]
fn nearby_writes_stay_dense() {
    let mut list = ListItems::default();
    for index in (0..200).step_by(7) {
        list.place(index, text("x"));
    }
    assert!(!is_sparse(&list));
}

#[test]
fn sparse_and_dense_lists_with_the_same_slots_are_equal() {
    let sparse = ListItems::single(100, text("x"));
    let mut slots = vec![Node::Undefined; 100];
    slots.push(text("x"));
    let dense = ListItems::new(slots.clone());

    assert!(is_sparse(&sparse));
    assert_eq!(sparse, dense);
    assert_eq!(sparse.clone().into_vec(), slots);
    assert_ne!(sparse, ListItems::single(99, text("x")));

    let prefixed = ListItems::prepend(text("first"), sparse).unwrap();
    assert_eq!(prefixed.len(), 102);
    assert_eq!(
        prefixed.into_present(),
        vec![(0, text("first")), (101, text("x"))]
    );
}

#[test]
fn geometric_writes_promote_even_if_the_gap_never_exceeds_the_length() {
    for initial in [30, 31] {
        let mut list = ListItems::single(initial, text("x"));
        for _ in 1..13 {
            let gap = list.len() - (31 - initial);
            list.place(list.len() + gap, text("x"));
        }
        assert!(is_sparse(&list));
        assert_eq!(list.occupied(), 13);
        let entries = list.into_present();
        assert_eq!(entries[0].0, initial);
        assert_eq!(entries[12].0, if initial == 31 { 135_166 } else { 126_975 });
    }
}
