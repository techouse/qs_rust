use std::rc::Rc;

use super::KeyPathNode;

#[test]
fn append_empty_reuses_the_same_underlying_node() {
    let root = KeyPathNode::from_raw("user.name");
    let same = root.append("");

    assert!(Rc::ptr_eq(&root.0, &same.0));
}

#[test]
fn append_preserves_materialized_path_segments() {
    let nested = KeyPathNode::from_raw("user.name")
        .append("[first.last]")
        .append("[0]");

    assert_eq!(nested.materialize(), "user.name[first.last][0]");
}

#[test]
fn append_and_component_helpers_preserve_materialized_segments() {
    let root = KeyPathNode::from_raw("user");
    // an empty component still adds its dot, as Node `qs` does (`a.` for `{ a: { '': 1 } }`)
    assert_eq!(root.append_dot_component("").materialize(), "user.");
    assert!(Rc::ptr_eq(&root.0, &root.clone().0));

    let dotted = root.append_dot_component("first%2Elast");
    assert_eq!(dotted.materialize(), "user.first%2Elast");

    let nested = root
        .append_bracketed_component("name")
        .append_empty_list_suffix();
    assert_eq!(nested.materialize(), "user[name][]");
}
