//! Structured node merge logic used during decode.

use std::collections::{HashSet, VecDeque};

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::Node;
use crate::internal::overflow::{
    array_to_numeric_object, finalize_list, finalize_list_occupied, max_numeric_index,
    next_free_index, parse_canonical_index, parse_generated_index, prune_generated_indices,
    record_generated_index, union_generated_indices,
};
use crate::options::DecodeOptions;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MergePhase {
    Start,
    MapIter,
    MapAwait,
    ArrayIter,
    ArrayAwait,
}

#[derive(Clone, Debug)]
enum MapMode {
    Plain,
    Conflict {
        max_index: u64,
    },
    Overflow {
        max_index: u64,
        generated_indices: Option<HashSet<u64>>,
    },
}

/// Merges two internal decode nodes according to the configured list and
/// duplicate semantics.
pub(crate) fn merge(
    target: Node,
    source: Node,
    options: &DecodeOptions,
) -> Result<Node, DecodeError> {
    let mut stack = vec![MergeFrame::start(target, source, options)];
    let mut last_result: Option<Node> = None;

    while let Some(frame) = stack.last_mut() {
        match frame.phase {
            MergePhase::Start => {
                let target = frame.target.take().expect("start frame target missing");
                let source = frame.source.take().expect("start frame source missing");

                if source.is_null_source() || source.is_undefined() {
                    finish_frame(&mut stack, &mut last_result, target);
                    continue;
                }

                if !source.is_map_like() {
                    match target {
                        Node::Array(target_items) => {
                            match merge_list_with_non_map(target_items, false, source, options)? {
                                ListNonMapOutcome::Finished(result) => {
                                    finish_frame(&mut stack, &mut last_result, result);
                                }
                                ListNonMapOutcome::ArrayIter {
                                    array_items,
                                    target_is_conflict,
                                    source_array,
                                } => {
                                    frame.array_items = array_items;
                                    frame.target_is_conflict_array = target_is_conflict;
                                    frame.source_array = source_array;
                                    frame.array_index = 0;
                                    frame.phase = MergePhase::ArrayIter;
                                }
                            }
                            continue;
                        }
                        Node::ConflictArray(target_items) => {
                            match merge_list_with_non_map(target_items, true, source, options)? {
                                ListNonMapOutcome::Finished(result) => {
                                    finish_frame(&mut stack, &mut last_result, result);
                                }
                                ListNonMapOutcome::ArrayIter {
                                    array_items,
                                    target_is_conflict,
                                    source_array,
                                } => {
                                    frame.array_items = array_items;
                                    frame.target_is_conflict_array = target_is_conflict;
                                    frame.source_array = source_array;
                                    frame.array_index = 0;
                                    frame.phase = MergePhase::ArrayIter;
                                }
                            }
                            continue;
                        }
                        Node::Object(mut entries) => match source {
                            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                                frame.map_result = entries;
                                frame.source_entries = array_to_entries(source_items);
                                frame.map_mode = MapMode::Plain;
                                frame.phase = MergePhase::MapIter;
                                continue;
                            }
                            other => {
                                if !options.strict_merge {
                                    if let Some(key) = legacy_scalar_merge_key(&other) {
                                        entries.insert(
                                            key,
                                            Node::scalar(crate::value::Value::Bool(true)),
                                        );
                                    } else if !is_empty_legacy_scalar(&other) {
                                        let result = limited_pair(
                                            Node::Object(entries),
                                            other,
                                            options,
                                            false,
                                        )?;
                                        finish_frame(&mut stack, &mut last_result, result);
                                        continue;
                                    }
                                    finish_frame(
                                        &mut stack,
                                        &mut last_result,
                                        Node::Object(entries),
                                    );
                                    continue;
                                }

                                let result =
                                    limited_pair(Node::Object(entries), other, options, true)?;
                                finish_frame(&mut stack, &mut last_result, result);
                                continue;
                            }
                        },
                        Node::ConflictObject {
                            mut entries,
                            mut max_index,
                        } => match source {
                            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                                frame.map_result = entries;
                                frame.source_entries = array_to_entries(source_items);
                                frame.map_mode = MapMode::Conflict { max_index };
                                frame.phase = MergePhase::MapIter;
                                continue;
                            }
                            other => {
                                if options.strict_merge {
                                    let (next, next_str) =
                                        next_free_index(&entries, max_index, options)?;
                                    if options.throw_on_limit_exceeded
                                        && next >= options.list_limit as u64
                                    {
                                        return Err(DecodeError::ListLimitExceeded {
                                            limit: options.list_limit,
                                        });
                                    }
                                    entries.insert(next_str, other);
                                    max_index = next;
                                    finish_frame(
                                        &mut stack,
                                        &mut last_result,
                                        Node::ConflictObject { entries, max_index },
                                    );
                                    continue;
                                }

                                if let Some(key) = legacy_scalar_merge_key(&other) {
                                    entries
                                        .insert(key, Node::scalar(crate::value::Value::Bool(true)));
                                } else if !is_empty_legacy_scalar(&other) {
                                    let result = limited_pair(
                                        Node::ConflictObject { entries, max_index },
                                        other,
                                        options,
                                        false,
                                    )?;
                                    finish_frame(&mut stack, &mut last_result, result);
                                    continue;
                                }
                                finish_frame(
                                    &mut stack,
                                    &mut last_result,
                                    Node::ConflictObject { entries, max_index },
                                );
                                continue;
                            }
                        },
                        Node::OverflowObject {
                            mut entries,
                            mut max_index,
                            mut generated_indices,
                        } => match source {
                            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                                let pruned_gen =
                                    prune_generated_indices(&entries, generated_indices);
                                frame.map_result = entries;
                                frame.source_entries = array_to_entries(source_items);
                                frame.map_mode = MapMode::Overflow {
                                    max_index,
                                    generated_indices: pruned_gen,
                                };
                                frame.phase = MergePhase::MapIter;
                                continue;
                            }
                            other => {
                                let (next, next_str) =
                                    next_free_index(&entries, max_index, options)?;
                                entries.insert(next_str, other);
                                max_index = next;
                                record_generated_index(&mut generated_indices, next);
                                finish_frame(
                                    &mut stack,
                                    &mut last_result,
                                    Node::OverflowObject {
                                        entries,
                                        max_index,
                                        generated_indices,
                                    },
                                );
                                continue;
                            }
                        },
                        Node::Undefined => {
                            finish_frame(&mut stack, &mut last_result, source);
                            continue;
                        }
                        other => match source {
                            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                                let mut merged =
                                    Vec::with_capacity(1usize.saturating_add(source_items.len()));
                                merged.push(other);
                                merged.extend(
                                    source_items.into_iter().filter(|item| !item.is_undefined()),
                                );
                                let result = finalize_list(merged, options)?;
                                finish_frame(&mut stack, &mut last_result, result);
                                continue;
                            }
                            source_other => {
                                let result = limited_pair(other, source_other, options, false)?;
                                finish_frame(&mut stack, &mut last_result, result);
                                continue;
                            }
                        },
                    }
                }

                match target {
                    Node::Undefined => {
                        finish_frame(&mut stack, &mut last_result, source);
                        continue;
                    }
                    Node::Array(target_items) => {
                        setup_list_plus_map(target_items, false, source, frame);
                    }
                    Node::ConflictArray(target_items) => {
                        setup_list_plus_map(target_items, true, source, frame);
                    }
                    Node::Object(_) | Node::OverflowObject { .. } | Node::ConflictObject { .. } => {
                        setup_map_plus_map(target, source, frame);
                    }
                    other => match source {
                        Node::OverflowObject {
                            entries,
                            max_index,
                            generated_indices,
                        } => {
                            let shifted = shift_overflow_for_scalar(
                                other,
                                entries,
                                max_index,
                                generated_indices,
                                options,
                            )?;
                            finish_frame(&mut stack, &mut last_result, shifted);
                            continue;
                        }
                        source_map => {
                            let result = finalize_list(vec![other, source_map], options)?;
                            finish_frame(&mut stack, &mut last_result, result);
                            continue;
                        }
                    },
                }
            }
            MergePhase::MapIter => {
                if let Some((key, value)) = frame.source_entries.pop_front() {
                    if let Some(index) = parse_canonical_index(&key) {
                        match &mut frame.map_mode {
                            MapMode::Overflow { max_index, .. }
                            | MapMode::Conflict { max_index } => {
                                if index > *max_index {
                                    *max_index = index;
                                }
                            }
                            MapMode::Plain => {}
                        }
                    }

                    if let Some((slot_index, _, existing)) = frame.map_result.get_full_mut(&key) {
                        let child_target = std::mem::replace(existing, Node::Undefined);
                        frame.pending_map_index = Some(slot_index);
                        frame.phase = MergePhase::MapAwait;
                        stack.push(MergeFrame::start(child_target, value, options));
                    } else {
                        frame.map_result.insert(key, value);
                    }
                    continue;
                }

                let entries = std::mem::take(&mut frame.map_result);
                let result = match std::mem::replace(&mut frame.map_mode, MapMode::Plain) {
                    MapMode::Plain => Node::Object(entries),
                    MapMode::Conflict { max_index } => Node::ConflictObject { entries, max_index },
                    MapMode::Overflow {
                        max_index,
                        generated_indices,
                    } => Node::OverflowObject {
                        entries,
                        max_index,
                        generated_indices,
                    },
                };
                finish_frame(&mut stack, &mut last_result, result);
            }
            MergePhase::MapAwait => {
                let child = last_result.take().expect("missing child merge result");
                let slot_index = frame.pending_map_index.take().expect("missing map slot");
                if let Some((_, value)) = frame.map_result.get_index_mut(slot_index) {
                    *value = child;
                }
                frame.phase = MergePhase::MapIter;
            }
            MergePhase::ArrayIter => {
                if frame.array_index >= frame.source_array.len() {
                    let result = if !options.parse_lists
                        && frame.array_items.iter().any(Node::is_undefined)
                    {
                        Node::Object(array_to_numeric_object(
                            std::mem::take(&mut frame.array_items),
                            false,
                        ))
                    } else {
                        finalize_list_occupied(
                            std::mem::take(&mut frame.array_items),
                            frame.target_is_conflict_array,
                            options,
                        )?
                    };
                    finish_frame(&mut stack, &mut last_result, result);
                    continue;
                }

                let index = frame.array_index;
                frame.array_index += 1;
                let item = std::mem::replace(&mut frame.source_array[index], Node::Undefined);
                if item.is_undefined() {
                    continue;
                }

                if index < frame.array_items.len() && !frame.array_items[index].is_undefined() {
                    if frame.array_items[index].is_container() && item.is_container() {
                        let child_target =
                            std::mem::replace(&mut frame.array_items[index], Node::Undefined);
                        frame.pending_array_index = Some(index);
                        frame.phase = MergePhase::ArrayAwait;
                        stack.push(MergeFrame::start(child_target, item, options));
                    } else {
                        frame.array_items.push(item);
                    }
                } else {
                    if index >= frame.array_items.len() {
                        frame.array_items.resize(index + 1, Node::Undefined);
                    }
                    frame.array_items[index] = item;
                }
            }
            MergePhase::ArrayAwait => {
                let child = last_result.take().expect("missing child array result");
                let index = frame
                    .pending_array_index
                    .take()
                    .expect("missing array slot");
                frame.array_items[index] = child;
                frame.phase = MergePhase::ArrayIter;
            }
        }
    }

    Ok(last_result.expect("merge root result missing"))
}

enum ListNonMapOutcome {
    Finished(Node),
    ArrayIter {
        array_items: Vec<Node>,
        target_is_conflict: bool,
        source_array: Vec<Node>,
    },
}

fn merge_list_with_non_map(
    target_items: Vec<Node>,
    target_is_conflict: bool,
    source: Node,
    options: &DecodeOptions,
) -> Result<ListNonMapOutcome, DecodeError> {
    match source {
        Node::Array(source_items) | Node::ConflictArray(source_items) => {
            Ok(ListNonMapOutcome::ArrayIter {
                array_items: target_items,
                target_is_conflict,
                source_array: source_items,
            })
        }
        other => {
            if !options.parse_lists && target_items.iter().any(Node::is_undefined) {
                let mut merged = target_items;
                merged.push(other);
                let entries = array_to_numeric_object(merged, false);
                return Ok(ListNonMapOutcome::Finished(Node::Object(entries)));
            }

            let next_index = target_items.len() as u64;
            let exceeds = target_items.len() >= options.list_limit
                && target_items
                    .iter()
                    .filter(|item| !item.is_undefined())
                    .count()
                    >= options.list_limit;
            if exceeds {
                if options.throw_on_limit_exceeded {
                    return Err(DecodeError::ListLimitExceeded {
                        limit: options.list_limit,
                    });
                }
                let mut merged = target_items;
                merged.push(other);
                let entries = array_to_numeric_object(merged, false);
                return Ok(ListNonMapOutcome::Finished(Node::OverflowObject {
                    entries,
                    max_index: next_index,
                    generated_indices: None,
                }));
            }

            let mut merged = target_items;
            merged.push(other);
            let result = if target_is_conflict {
                Node::ConflictArray(merged)
            } else {
                Node::Array(merged)
            };
            Ok(ListNonMapOutcome::Finished(result))
        }
    }
}

fn setup_list_plus_map(
    target_items: Vec<Node>,
    target_is_conflict: bool,
    source: Node,
    frame: &mut MergeFrame<'_>,
) {
    let target_len = target_items.len();
    let target_entries = array_to_numeric_object(target_items, false);
    match source {
        Node::OverflowObject {
            entries: source_entries,
            max_index: source_max,
            generated_indices: source_gen,
        } => {
            let pruned_gen = prune_generated_indices(&source_entries, source_gen);
            let seeded_max = max_numeric_index(&target_entries)
                .unwrap_or(0)
                .max(source_max);
            frame.map_result = target_entries;
            frame.source_entries = source_entries.into_iter().collect();
            frame.map_mode = MapMode::Overflow {
                max_index: seeded_max,
                generated_indices: pruned_gen,
            };
        }
        other_map => {
            frame.map_result = target_entries;
            frame.source_entries = map_entries(other_map);
            frame.map_mode = if target_is_conflict {
                MapMode::Conflict {
                    max_index: target_len.saturating_sub(1) as u64,
                }
            } else {
                MapMode::Plain
            };
        }
    }
    frame.phase = MergePhase::MapIter;
}

fn setup_map_plus_map(target: Node, source: Node, frame: &mut MergeFrame<'_>) {
    let (target_entries, target_mode) = unpack_map(target);
    let (source_entries, source_mode) = unpack_map(source);

    frame.map_mode = match (target_mode, source_mode) {
        (
            MapMode::Overflow {
                max_index: t_max,
                generated_indices: t_gen,
            },
            MapMode::Overflow {
                max_index: s_max,
                generated_indices: s_gen,
            },
        ) => MapMode::Overflow {
            max_index: t_max.max(s_max),
            generated_indices: union_generated_indices(
                prune_generated_indices(&target_entries, t_gen),
                prune_generated_indices(&source_entries, s_gen),
            ),
        },
        (
            MapMode::Overflow {
                max_index: t_max,
                generated_indices: t_gen,
            },
            _,
        ) => MapMode::Overflow {
            max_index: t_max,
            generated_indices: prune_generated_indices(&target_entries, t_gen),
        },
        (
            _,
            MapMode::Overflow {
                max_index: s_max,
                generated_indices: s_gen,
            },
        ) => MapMode::Overflow {
            max_index: max_numeric_index(&target_entries).unwrap_or(0).max(s_max),
            generated_indices: prune_generated_indices(&source_entries, s_gen),
        },
        (MapMode::Conflict { max_index: t_max }, _) => MapMode::Conflict { max_index: t_max },
        (MapMode::Plain, _) => MapMode::Plain,
    };

    frame.map_result = target_entries;
    frame.source_entries = source_entries.into_iter().collect();
    frame.phase = MergePhase::MapIter;
}

fn unpack_map(node: Node) -> (IndexMap<String, Node>, MapMode) {
    match node {
        Node::Object(entries) => (entries, MapMode::Plain),
        Node::ConflictObject { entries, max_index } => (entries, MapMode::Conflict { max_index }),
        Node::OverflowObject {
            entries,
            max_index,
            generated_indices,
        } => (
            entries,
            MapMode::Overflow {
                max_index,
                generated_indices,
            },
        ),
        _ => unreachable!("unpack_map called on non-map node"),
    }
}

fn shift_overflow_for_scalar(
    target: Node,
    entries: IndexMap<String, Node>,
    max_index: u64,
    generated_indices: Option<HashSet<u64>>,
    options: &DecodeOptions,
) -> Result<Node, DecodeError> {
    let source_entries: Vec<(String, Node)> = entries.into_iter().collect();
    let mut shiftable: Vec<(u64, usize)> = Vec::new();
    let mut explicit_keys: HashSet<&str> = HashSet::new();

    for (entry_pos, (key, _)) in source_entries.iter().enumerate() {
        if let Some(old_idx) = parse_canonical_index(key)
            .or_else(|| parse_generated_index(key, max_index, generated_indices.as_ref()))
        {
            shiftable.push((old_idx, entry_pos));
        } else {
            explicit_keys.insert(key.as_str());
        }
    }

    shiftable.sort_unstable();

    let mut dest_key_by_entry_pos: Vec<Option<String>> = vec![None; source_entries.len()];
    let mut last_assigned_dest: Option<u64> = None;
    let mut result_generated_indices: Option<HashSet<u64>> = None;
    let mut result_max = max_index
        .checked_add(1)
        .ok_or(DecodeError::ListLimitExceeded {
            limit: options.list_limit,
        })?;

    for (old_idx, entry_pos) in shiftable {
        let base = old_idx
            .checked_add(1)
            .ok_or(DecodeError::ListLimitExceeded {
                limit: options.list_limit,
            })?;
        let mut dest = if let Some(prev) = last_assigned_dest {
            let min_next = prev.checked_add(1).ok_or(DecodeError::ListLimitExceeded {
                limit: options.list_limit,
            })?;
            base.max(min_next)
        } else {
            base
        };

        let mut dest_str = dest.to_string();
        while explicit_keys.contains(dest_str.as_str()) {
            dest = dest.checked_add(1).ok_or(DecodeError::ListLimitExceeded {
                limit: options.list_limit,
            })?;
            dest_str = dest.to_string();
        }

        dest_key_by_entry_pos[entry_pos] = Some(dest_str);
        last_assigned_dest = Some(dest);
        record_generated_index(&mut result_generated_indices, dest);
        if dest > result_max {
            result_max = dest;
        }
    }

    let mut shifted = IndexMap::with_capacity(source_entries.len() + 1);
    shifted.insert("0".to_owned(), target);
    for (entry_pos, (key, value)) in source_entries.into_iter().enumerate() {
        let dest_key = dest_key_by_entry_pos[entry_pos].take().unwrap_or(key);
        shifted.insert(dest_key, value);
    }

    Ok(Node::OverflowObject {
        entries: shifted,
        max_index: result_max,
        generated_indices: result_generated_indices,
    })
}

fn limited_pair(
    first: Node,
    second: Node,
    options: &DecodeOptions,
    mark_conflict: bool,
) -> Result<Node, DecodeError> {
    if 2 > options.list_limit {
        if options.throw_on_limit_exceeded {
            return Err(DecodeError::ListLimitExceeded {
                limit: options.list_limit,
            });
        }
        let mut entries = IndexMap::with_capacity(2);
        entries.insert("0".to_owned(), first);
        entries.insert("1".to_owned(), second);
        return Ok(Node::OverflowObject {
            entries,
            max_index: 1,
            generated_indices: None,
        });
    }

    let pair = vec![first, second];
    Ok(if mark_conflict {
        Node::ConflictArray(pair)
    } else {
        Node::Array(pair)
    })
}

fn array_to_entries(items: Vec<Node>) -> VecDeque<(String, Node)> {
    items
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| (!item.is_undefined()).then(|| (index.to_string(), item)))
        .collect()
}

struct MergeFrame<'a> {
    phase: MergePhase,
    target: Option<Node>,
    source: Option<Node>,
    #[allow(dead_code)]
    options: &'a DecodeOptions,
    map_result: IndexMap<String, Node>,
    source_entries: VecDeque<(String, Node)>,
    map_mode: MapMode,
    pending_map_index: Option<usize>,
    array_items: Vec<Node>,
    target_is_conflict_array: bool,
    source_array: Vec<Node>,
    array_index: usize,
    pending_array_index: Option<usize>,
}

impl<'a> MergeFrame<'a> {
    fn start(target: Node, source: Node, options: &'a DecodeOptions) -> Self {
        Self {
            phase: MergePhase::Start,
            target: Some(target),
            source: Some(source),
            options,
            map_result: IndexMap::new(),
            source_entries: VecDeque::new(),
            map_mode: MapMode::Plain,
            pending_map_index: None,
            array_items: Vec::new(),
            target_is_conflict_array: false,
            source_array: Vec::new(),
            array_index: 0,
            pending_array_index: None,
        }
    }
}

fn finish_frame(stack: &mut Vec<MergeFrame<'_>>, last_result: &mut Option<Node>, result: Node) {
    stack.pop();
    *last_result = Some(result);
}

fn map_entries(node: Node) -> VecDeque<(String, Node)> {
    match node {
        Node::Object(entries)
        | Node::OverflowObject { entries, .. }
        | Node::ConflictObject { entries, .. } => entries.into_iter().collect(),
        _ => VecDeque::new(),
    }
}

fn legacy_scalar_merge_key(node: &Node) -> Option<String> {
    match node {
        Node::Value(crate::value::Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn is_empty_legacy_scalar(node: &Node) -> bool {
    matches!(node, Node::Value(crate::value::Value::String(text)) if text.is_empty())
}

#[cfg(test)]
mod tests;
