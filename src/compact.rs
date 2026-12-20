//! Compaction and public-value materialization for decode nodes.

use std::collections::{HashSet, VecDeque};

use indexmap::IndexMap;

use crate::internal::node::{ListItems, Node};
use crate::internal::overflow::parse_generated_index;
use crate::value::{Object, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CompactPhase {
    Start,
    ObjectIter,
    ObjectAwait,
    ArrayIter,
    ArrayAwait,
}

#[derive(Clone, Debug)]
enum CompactObjectKind {
    Plain,
    Overflow {
        max_index: u64,
        generated_indices: Option<HashSet<u64>>,
        named: bool,
    },
    Conflict {
        max_index: u64,
    },
}

/// Removes decode placeholders and normalizes sparse internal nodes.
pub(crate) fn compact(node: Node, allow_sparse_lists: bool) -> Node {
    let mut stack = vec![CompactFrame::start(node, allow_sparse_lists)];
    let mut last_result: Option<Node> = None;

    while let Some(frame) = stack.last_mut() {
        match frame.phase {
            CompactPhase::Start => {
                let node = frame.node.take().expect("compact start node missing");
                match node {
                    Node::Object(entries) => {
                        frame.source_entries = entries.into_iter().collect();
                        frame.object_kind = CompactObjectKind::Plain;
                        frame.phase = CompactPhase::ObjectIter;
                    }
                    Node::OverflowObject {
                        entries,
                        max_index,
                        generated_indices,
                        named,
                    } => {
                        frame.source_entries = entries.into_iter().collect();
                        frame.object_kind = CompactObjectKind::Overflow {
                            max_index,
                            generated_indices,
                            named,
                        };
                        frame.phase = CompactPhase::ObjectIter;
                    }
                    Node::ConflictObject { entries, max_index } => {
                        frame.source_entries = entries.into_iter().collect();
                        frame.object_kind = CompactObjectKind::Conflict { max_index };
                        frame.phase = CompactPhase::ObjectIter;
                    }
                    Node::Array(items) => {
                        frame.array_source = compact_source(items, frame.allow_sparse_lists);
                        frame.is_conflict_array = false;
                        frame.phase = CompactPhase::ArrayIter;
                    }
                    Node::ConflictArray(items) => {
                        frame.array_source = compact_source(items, frame.allow_sparse_lists);
                        frame.is_conflict_array = true;
                        frame.phase = CompactPhase::ArrayIter;
                    }
                    other => finish_compact_frame(&mut stack, &mut last_result, other),
                }
            }
            CompactPhase::ObjectIter => {
                if let Some((key, value)) = frame.source_entries.pop_front() {
                    let allow_sparse_lists = frame.allow_sparse_lists;
                    frame.pending_key = Some(key);
                    frame.phase = CompactPhase::ObjectAwait;
                    let next = CompactFrame::start(value, allow_sparse_lists);
                    stack.push(next);
                } else {
                    let entries = std::mem::take(&mut frame.object_result);
                    let result =
                        match std::mem::replace(&mut frame.object_kind, CompactObjectKind::Plain) {
                            CompactObjectKind::Plain => Node::Object(entries),
                            CompactObjectKind::Overflow {
                                max_index,
                                generated_indices,
                                named,
                            } => Node::OverflowObject {
                                entries,
                                max_index,
                                generated_indices,
                                named,
                            },
                            CompactObjectKind::Conflict { max_index } => {
                                Node::ConflictObject { entries, max_index }
                            }
                        };
                    finish_compact_frame(&mut stack, &mut last_result, result);
                }
            }
            CompactPhase::ObjectAwait => {
                let key = frame.pending_key.take().expect("pending key missing");
                let child = last_result.take().expect("missing compact child result");
                if child.is_undefined() {
                    if let CompactObjectKind::Overflow {
                        max_index,
                        generated_indices,
                        ..
                    } = &mut frame.object_kind
                        && let Some(idx) =
                            parse_generated_index(&key, *max_index, generated_indices.as_ref())
                        && let Some(set) = generated_indices.as_mut()
                    {
                        set.remove(&idx);
                        if set.is_empty() {
                            *generated_indices = None;
                        }
                    }
                } else {
                    frame.object_result.insert(key, child);
                }
                frame.phase = CompactPhase::ObjectIter;
            }
            CompactPhase::ArrayIter => {
                if frame.array_index >= frame.array_source.len() {
                    let items = std::mem::take(&mut frame.array_result);
                    let result = if frame.is_conflict_array {
                        Node::conflict_array(items)
                    } else {
                        Node::array(items)
                    };
                    finish_compact_frame(&mut stack, &mut last_result, result);
                    continue;
                }

                let item =
                    std::mem::replace(&mut frame.array_source[frame.array_index], Node::Undefined);
                frame.array_index += 1;
                let allow_sparse_lists = frame.allow_sparse_lists;
                frame.phase = CompactPhase::ArrayAwait;
                let next = CompactFrame::start(item, allow_sparse_lists);
                stack.push(next);
            }
            CompactPhase::ArrayAwait => {
                let child = last_result
                    .take()
                    .expect("missing compact array child result");
                if child.is_undefined() {
                    if frame.allow_sparse_lists {
                        frame.array_result.push(Node::Value(Value::Null));
                    }
                } else {
                    frame.array_result.push(child);
                }
                frame.phase = CompactPhase::ArrayIter;
            }
        }
    }

    last_result.expect("compact root result missing")
}

/// The slots compaction has to visit: the holes only matter when they are kept.
fn compact_source(items: ListItems, allow_sparse_lists: bool) -> Vec<Node> {
    if allow_sparse_lists {
        items.into_vec()
    } else {
        items
            .into_present()
            .into_iter()
            .map(|(_, item)| item)
            .collect()
    }
}

/// Converts an internal node tree into the public ordered object shape used by
/// [`crate::decode()`].
pub(crate) fn node_to_object(node: Node) -> Object {
    match node_to_value(node) {
        Value::Object(entries) => entries,
        Value::Array(values) => {
            let mut object = Object::with_capacity(values.len());
            for (index, value) in values.into_iter().enumerate() {
                object.insert(index.to_string(), value);
            }
            object
        }
        other => {
            let mut object = Object::new();
            object.insert("0".to_owned(), other);
            object
        }
    }
}

/// Converts an internal node tree into the public [`Value`] representation.
pub(crate) fn node_to_value(node: Node) -> Value {
    let mut stack = vec![ValueFrame::start(node)];
    let mut last_result: Option<Value> = None;

    while let Some(frame) = stack.last_mut() {
        match frame.phase {
            CompactPhase::Start => {
                let node = frame.node.take().expect("value start node missing");
                match node {
                    Node::Value(value) => finish_value_frame(&mut stack, &mut last_result, value),
                    Node::Undefined => {
                        finish_value_frame(&mut stack, &mut last_result, Value::Null)
                    }
                    Node::Object(entries)
                    | Node::OverflowObject { entries, .. }
                    | Node::ConflictObject { entries, .. } => {
                        frame.source_entries = entries.into_iter().collect();
                        frame.phase = CompactPhase::ObjectIter;
                    }
                    Node::Array(items) | Node::ConflictArray(items) => {
                        frame.array_source = items.into_vec();
                        frame.phase = CompactPhase::ArrayIter;
                    }
                }
            }
            CompactPhase::ObjectIter => {
                if let Some((key, value)) = frame.source_entries.pop_front() {
                    frame.pending_key = Some(key);
                    frame.phase = CompactPhase::ObjectAwait;
                    let next = ValueFrame::start(value);
                    stack.push(next);
                } else {
                    let result = Value::Object(std::mem::take(&mut frame.object_result_value));
                    finish_value_frame(&mut stack, &mut last_result, result);
                }
            }
            CompactPhase::ObjectAwait => {
                let key = frame.pending_key.take().expect("value pending key missing");
                let child = last_result.take().expect("missing value child result");
                frame.object_result_value.insert(key, child);
                frame.phase = CompactPhase::ObjectIter;
            }
            CompactPhase::ArrayIter => {
                if frame.array_index >= frame.array_source.len() {
                    let result = Value::Array(std::mem::take(&mut frame.array_result_value));
                    finish_value_frame(&mut stack, &mut last_result, result);
                    continue;
                }

                let item =
                    std::mem::replace(&mut frame.array_source[frame.array_index], Node::Undefined);
                frame.array_index += 1;
                frame.phase = CompactPhase::ArrayAwait;
                let next = ValueFrame::start(item);
                stack.push(next);
            }
            CompactPhase::ArrayAwait => {
                let child = last_result
                    .take()
                    .expect("missing value array child result");
                frame.array_result_value.push(child);
                frame.phase = CompactPhase::ArrayIter;
            }
        }
    }

    last_result.expect("value root result missing")
}

struct CompactFrame {
    phase: CompactPhase,
    node: Option<Node>,
    allow_sparse_lists: bool,
    source_entries: VecDeque<(String, Node)>,
    object_result: IndexMap<String, Node>,
    pending_key: Option<String>,
    array_source: Vec<Node>,
    array_result: Vec<Node>,
    array_index: usize,
    object_kind: CompactObjectKind,
    is_conflict_array: bool,
}

impl CompactFrame {
    fn start(node: Node, allow_sparse_lists: bool) -> Self {
        Self {
            phase: CompactPhase::Start,
            node: Some(node),
            allow_sparse_lists,
            source_entries: VecDeque::new(),
            object_result: IndexMap::new(),
            pending_key: None,
            array_source: Vec::new(),
            array_result: Vec::new(),
            array_index: 0,
            object_kind: CompactObjectKind::Plain,
            is_conflict_array: false,
        }
    }
}

struct ValueFrame {
    phase: CompactPhase,
    node: Option<Node>,
    source_entries: VecDeque<(String, Node)>,
    object_result_value: Object,
    pending_key: Option<String>,
    array_source: Vec<Node>,
    array_result_value: Vec<Value>,
    array_index: usize,
}

impl ValueFrame {
    fn start(node: Node) -> Self {
        Self {
            phase: CompactPhase::Start,
            node: Some(node),
            source_entries: VecDeque::new(),
            object_result_value: Object::new(),
            pending_key: None,
            array_source: Vec::new(),
            array_result_value: Vec::new(),
            array_index: 0,
        }
    }
}

fn finish_compact_frame(
    stack: &mut Vec<CompactFrame>,
    last_result: &mut Option<Node>,
    result: Node,
) {
    stack.pop();
    *last_result = Some(result);
}

fn finish_value_frame(stack: &mut Vec<ValueFrame>, last_result: &mut Option<Value>, result: Value) {
    stack.pop();
    *last_result = Some(result);
}

#[cfg(test)]
mod tests;
