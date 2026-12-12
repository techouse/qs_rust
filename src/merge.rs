//! Structured node merge logic used during decode.

use std::collections::{HashSet, VecDeque};

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::{ListItems, Node};
use crate::internal::overflow::{
    array_to_numeric_object, finalize_list_occupied, max_numeric_index, next_free_index,
    parse_canonical_index, parse_generated_index, prune_generated_indices, record_generated_index,
    union_generated_indices,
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
        named: bool,
    },
    /// Merges a list (or an overflow object standing for one) into an overflow
    /// object the way lists merge: a free index takes the value, two containers
    /// at one index merge, and any other collision appends after the highest.
    OverflowAppend {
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

                if source.is_undefined() {
                    finish_frame(&mut stack, &mut last_result, target);
                    continue;
                }

                if !source.is_map_like() {
                    let target_is_conflict = matches!(&target, Node::ConflictArray(_));
                    match target {
                        Node::Array(target_items) | Node::ConflictArray(target_items) => {
                            match merge_list_with_non_map(
                                target_items,
                                target_is_conflict,
                                source,
                                options,
                            )? {
                                ListNonMapOutcome::Finished(result) => {
                                    finish_frame(&mut stack, &mut last_result, result);
                                }
                                ListNonMapOutcome::ArrayIter {
                                    array_items,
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
                                frame.source_entries = array_to_entries(source_items.into_vec());
                                frame.map_mode = MapMode::Plain;
                                frame.phase = MergePhase::MapIter;
                                continue;
                            }
                            other => {
                                if options.strict_merge {
                                    let result =
                                        limited_pair(Node::Object(entries), other, options, true)?;
                                    finish_frame(&mut stack, &mut last_result, result);
                                    continue;
                                }
                                match legacy_scalar_merge_key(&other) {
                                    LegacyKey::Key(key) => {
                                        entries.insert(
                                            key,
                                            Node::scalar(crate::value::Value::Bool(true)),
                                        );
                                        finish_frame(
                                            &mut stack,
                                            &mut last_result,
                                            Node::Object(entries),
                                        );
                                    }
                                    LegacyKey::Skip => {
                                        finish_frame(
                                            &mut stack,
                                            &mut last_result,
                                            Node::Object(entries),
                                        );
                                    }
                                    LegacyKey::Pair => {
                                        let result = limited_pair(
                                            Node::Object(entries),
                                            other,
                                            options,
                                            false,
                                        )?;
                                        finish_frame(&mut stack, &mut last_result, result);
                                    }
                                }
                                continue;
                            }
                        },
                        Node::ConflictObject {
                            mut entries,
                            mut max_index,
                        } => match source {
                            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                                frame.map_result = entries;
                                frame.source_entries = array_to_entries(source_items.into_vec());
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

                                match legacy_scalar_merge_key(&other) {
                                    LegacyKey::Key(key) => {
                                        entries.insert(
                                            key,
                                            Node::scalar(crate::value::Value::Bool(true)),
                                        );
                                        finish_frame(
                                            &mut stack,
                                            &mut last_result,
                                            Node::ConflictObject { entries, max_index },
                                        );
                                    }
                                    LegacyKey::Skip => {
                                        finish_frame(
                                            &mut stack,
                                            &mut last_result,
                                            Node::ConflictObject { entries, max_index },
                                        );
                                    }
                                    LegacyKey::Pair => {
                                        let result = limited_pair(
                                            Node::ConflictObject { entries, max_index },
                                            other,
                                            options,
                                            false,
                                        )?;
                                        finish_frame(&mut stack, &mut last_result, result);
                                    }
                                }
                                continue;
                            }
                        },
                        Node::OverflowObject {
                            mut entries,
                            mut max_index,
                            mut generated_indices,
                            named,
                        } => match source {
                            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                                let pruned_gen =
                                    prune_generated_indices(&entries, generated_indices);
                                frame.map_result = entries;
                                frame.source_entries = array_to_entries(source_items.into_vec());
                                frame.map_mode = if named {
                                    MapMode::Overflow {
                                        max_index,
                                        generated_indices: pruned_gen,
                                        named,
                                    }
                                } else {
                                    MapMode::OverflowAppend {
                                        max_index,
                                        generated_indices: pruned_gen,
                                    }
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
                                        named,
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
                                merged.extend(source_items.into_vec());
                                let result =
                                    finalize_list_occupied(ListItems::new(merged), false, options)?;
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
                            named,
                        } => {
                            let shifted = shift_overflow_for_scalar(
                                other,
                                entries,
                                max_index,
                                generated_indices,
                                named,
                                options.list_limit,
                            )?;
                            finish_frame(&mut stack, &mut last_result, shifted);
                            continue;
                        }
                        source_map => {
                            let result =
                                limited_pair(other, source_map, options, options.strict_merge)?;
                            finish_frame(&mut stack, &mut last_result, result);
                            continue;
                        }
                    },
                }
            }
            MergePhase::MapIter => {
                if let Some((key, value)) = frame.source_entries.pop_front() {
                    if let MapMode::OverflowAppend {
                        max_index,
                        generated_indices,
                    } = &mut frame.map_mode
                    {
                        let existing_slot = frame.map_result.get_index_of(&key);
                        let Some(slot_index) = existing_slot else {
                            match parse_canonical_index(&key).or_else(|| {
                                parse_generated_index(
                                    &key,
                                    frame.source_max,
                                    frame.source_generated.as_ref(),
                                )
                            }) {
                                Some(index) => {
                                    *max_index = (*max_index).max(index);
                                    record_generated_index(generated_indices, index);
                                }
                                None => frame.append_named = true,
                            }
                            frame.map_result.insert(key, value);
                            continue;
                        };
                        let both_containers = value.is_container()
                            && frame
                                .map_result
                                .get_index(slot_index)
                                .is_some_and(|(_, existing)| existing.is_container());
                        if both_containers {
                            let existing = frame
                                .map_result
                                .get_index_mut(slot_index)
                                .map(|(_, existing)| std::mem::replace(existing, Node::Undefined))
                                .expect("append slot vanished");
                            frame.pending_map_index = Some(slot_index);
                            frame.phase = MergePhase::MapAwait;
                            stack.push(MergeFrame::start(existing, value, options));
                        } else {
                            let (next, next_str) =
                                next_free_index(&frame.map_result, *max_index, options)?;
                            frame.map_result.insert(next_str, value);
                            *max_index = next;
                            record_generated_index(generated_indices, next);
                        }
                        continue;
                    }

                    if let Some(index) = parse_canonical_index(&key) {
                        match &mut frame.map_mode {
                            MapMode::Overflow { max_index, .. }
                            | MapMode::Conflict { max_index } => {
                                if index > *max_index {
                                    *max_index = index;
                                }
                            }
                            MapMode::Plain | MapMode::OverflowAppend { .. } => {}
                        }
                    }
                    if let MapMode::Overflow { named, .. } = &mut frame.map_mode {
                        *named = true;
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
                        named,
                    } => Node::OverflowObject {
                        entries,
                        max_index,
                        generated_indices,
                        named,
                    },
                    MapMode::OverflowAppend {
                        max_index,
                        generated_indices,
                    } => Node::OverflowObject {
                        entries,
                        max_index,
                        generated_indices,
                        named: frame.append_named,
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
                        && frame.array_items.occupied() < frame.array_items.len()
                    {
                        Node::Object(array_to_numeric_object(
                            std::mem::take(&mut frame.array_items).into_vec(),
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

                let existing = frame.array_items.as_slice().get(index);
                if let Some(existing) = existing.filter(|node| !node.is_undefined()) {
                    if existing.is_container() && item.is_container() {
                        let child_target = frame.array_items.place(index, Node::Undefined);
                        frame.pending_array_index = Some(index);
                        frame.phase = MergePhase::ArrayAwait;
                        stack.push(MergeFrame::start(child_target, item, options));
                    } else {
                        frame.array_items.push(item);
                    }
                } else {
                    frame.array_items.place(index, item);
                }
            }
            MergePhase::ArrayAwait => {
                let child = last_result.take().expect("missing child array result");
                let index = frame
                    .pending_array_index
                    .take()
                    .expect("missing array slot");
                frame.array_items.place(index, child);
                frame.phase = MergePhase::ArrayIter;
            }
        }
    }

    Ok(last_result.expect("merge root result missing"))
}

enum ListNonMapOutcome {
    Finished(Node),
    ArrayIter {
        array_items: ListItems,
        source_array: Vec<Node>,
    },
}

fn merge_list_with_non_map(
    mut target_items: ListItems,
    target_is_conflict: bool,
    source: Node,
    options: &DecodeOptions,
) -> Result<ListNonMapOutcome, DecodeError> {
    match source {
        Node::Array(source_items) | Node::ConflictArray(source_items) => {
            Ok(ListNonMapOutcome::ArrayIter {
                array_items: target_items,
                source_array: source_items.into_vec(),
            })
        }
        other => {
            if !options.parse_lists && target_items.occupied() < target_items.len() {
                target_items.push(other);
                let entries = array_to_numeric_object(target_items.into_vec(), false);
                return Ok(ListNonMapOutcome::Finished(Node::Object(entries)));
            }

            let next_index = target_items.len() as u64;
            let exceeds = target_items.len() >= options.list_limit
                && target_items.occupied() >= options.list_limit;
            if exceeds {
                if options.throw_on_limit_exceeded {
                    return Err(DecodeError::ListLimitExceeded {
                        limit: options.list_limit,
                    });
                }
                target_items.push(other);
                let entries = array_to_numeric_object(target_items.into_vec(), false);
                return Ok(ListNonMapOutcome::Finished(Node::OverflowObject {
                    entries,
                    max_index: next_index,
                    generated_indices: None,
                    named: false,
                }));
            }

            target_items.push(other);
            let result = if target_is_conflict {
                Node::ConflictArray(target_items)
            } else {
                Node::Array(target_items)
            };
            Ok(ListNonMapOutcome::Finished(result))
        }
    }
}

fn setup_list_plus_map(
    target_items: ListItems,
    target_is_conflict: bool,
    source: Node,
    frame: &mut MergeFrame<'_>,
) {
    let target_len = target_items.len();
    let target_entries = array_to_numeric_object(target_items.into_vec(), false);
    match source {
        Node::OverflowObject {
            entries: source_entries,
            max_index: source_max,
            generated_indices: source_gen,
            ..
        } if !target_is_conflict => {
            // an array merged with an overflow object that stands for one is merged as lists are
            frame.map_result = target_entries;
            frame.map_mode = MapMode::OverflowAppend {
                max_index: target_len.saturating_sub(1) as u64,
                generated_indices: None,
            };
            frame.source_max = source_max;
            frame.source_generated = prune_generated_indices(&source_entries, source_gen);
            frame.source_entries = js_ordered_entries(source_entries);
        }
        Node::OverflowObject {
            entries: source_entries,
            max_index: source_max,
            generated_indices: source_gen,
            ..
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
                named: false,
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

    // a list-like overflow object (no named key) merges another overflow object like a list
    if let (
        MapMode::Overflow {
            max_index: t_max,
            generated_indices: t_gen,
            named: false,
        },
        MapMode::Overflow {
            max_index: s_max,
            generated_indices: s_gen,
            ..
        },
    ) = (&target_mode, &source_mode)
    {
        frame.map_mode = MapMode::OverflowAppend {
            max_index: *t_max,
            generated_indices: prune_generated_indices(&target_entries, t_gen.clone()),
        };
        frame.source_max = *s_max;
        frame.source_generated = prune_generated_indices(&source_entries, s_gen.clone());
        frame.map_result = target_entries;
        frame.source_entries = js_ordered_entries(source_entries);
        frame.phase = MergePhase::MapIter;
        return;
    }

    frame.map_mode = match (target_mode, source_mode) {
        (
            MapMode::Overflow {
                max_index: t_max,
                generated_indices: t_gen,
                named,
            },
            MapMode::Overflow {
                max_index: s_max,
                generated_indices: s_gen,
                ..
            },
        ) => MapMode::Overflow {
            max_index: t_max.max(s_max),
            generated_indices: union_generated_indices(
                prune_generated_indices(&target_entries, t_gen),
                prune_generated_indices(&source_entries, s_gen),
            ),
            named,
        },
        (
            MapMode::Overflow {
                max_index: t_max,
                generated_indices: t_gen,
                named,
            },
            _,
        ) => MapMode::Overflow {
            max_index: t_max,
            // Merging into an existing map only inserts entries or updates their values.
            generated_indices: t_gen,
            named,
        },
        (
            _,
            MapMode::Overflow {
                max_index: s_max,
                generated_indices: s_gen,
                ..
            },
        ) => MapMode::Overflow {
            max_index: max_numeric_index(&target_entries).unwrap_or(0).max(s_max),
            generated_indices: prune_generated_indices(&source_entries, s_gen),
            named: false,
        },
        (MapMode::Conflict { max_index: t_max }, _) => MapMode::Conflict { max_index: t_max },
        (MapMode::Plain, _) => MapMode::Plain,
        (MapMode::OverflowAppend { .. }, _) => unreachable!("unpack_map never yields an append"),
    };

    frame.map_result = target_entries;
    frame.source_entries = source_entries.into_iter().collect();
    frame.phase = MergePhase::MapIter;
}

/// Entries in `Object.keys` order: array-index keys ascending, then the rest as inserted.
fn js_ordered_entries(entries: IndexMap<String, Node>) -> VecDeque<(String, Node)> {
    const MAX_ARRAY_INDEX: u64 = u32::MAX as u64 - 1;
    let mut indexed: Vec<(u64, String, Node)> = Vec::new();
    let mut others: Vec<(String, Node)> = Vec::new();
    let mut ordered = true;
    let mut previous = 0u64;
    for (key, value) in entries {
        match parse_canonical_index(&key).filter(|index| *index <= MAX_ARRAY_INDEX) {
            Some(index) => {
                ordered &= others.is_empty() && (indexed.is_empty() || index >= previous);
                previous = index;
                indexed.push((index, key, value));
            }
            None => others.push((key, value)),
        }
    }
    if !ordered {
        indexed.sort_by_key(|(index, _, _)| *index);
    }
    indexed
        .into_iter()
        .map(|(_, key, value)| (key, value))
        .chain(others)
        .collect()
}

fn unpack_map(node: Node) -> (IndexMap<String, Node>, MapMode) {
    match node {
        Node::Object(entries) => (entries, MapMode::Plain),
        Node::ConflictObject { entries, max_index } => (entries, MapMode::Conflict { max_index }),
        Node::OverflowObject {
            entries,
            max_index,
            generated_indices,
            named,
        } => (
            entries,
            MapMode::Overflow {
                max_index,
                generated_indices,
                named,
            },
        ),
        _ => unreachable!("unpack_map called on non-map node"),
    }
}

/// Places a plain value at index 0 of an overflow source.
///
/// A source that already holds `0` is an appended list, so its indices shift
/// by one. One without `0` (like `a[20]` past the limit) keeps the indices it
/// was given.
fn shift_overflow_for_scalar(
    target: Node,
    entries: IndexMap<String, Node>,
    max_index: u64,
    generated_indices: Option<HashSet<u64>>,
    named: bool,
    limit: usize,
) -> Result<Node, DecodeError> {
    if !entries.contains_key("0") {
        let mut result = IndexMap::with_capacity(entries.len() + 1);
        result.insert("0".to_owned(), target);
        result.extend(entries);
        return Ok(Node::OverflowObject {
            entries: result,
            max_index,
            generated_indices,
            named,
        });
    }

    let mut shiftable: Vec<(u64, usize)> = Vec::new();
    let mut explicit_keys: HashSet<&str> = HashSet::new();

    for (entry_pos, key) in entries.keys().enumerate() {
        if let Some(old_idx) = parse_canonical_index(key)
            .or_else(|| parse_generated_index(key, max_index, generated_indices.as_ref()))
        {
            shiftable.push((old_idx, entry_pos));
        } else {
            explicit_keys.insert(key.as_str());
        }
    }

    shiftable.sort_unstable();

    let mut dest_key_by_entry_pos: Vec<Option<String>> = vec![None; entries.len()];
    let mut last_assigned_dest: Option<u64> = None;
    let mut result_generated_indices: Option<HashSet<u64>> = None;
    let Some(mut result_max) = max_index.checked_add(1) else {
        return Err(DecodeError::ListLimitExceeded { limit });
    };

    for (old_idx, entry_pos) in shiftable {
        let (dest, dest_str) =
            shifted_numeric_key(old_idx, last_assigned_dest, &explicit_keys, limit)?;
        dest_key_by_entry_pos[entry_pos] = Some(dest_str);
        last_assigned_dest = Some(dest);
        record_generated_index(&mut result_generated_indices, dest);
        result_max = result_max.max(dest);
    }

    let mut shifted = IndexMap::with_capacity(entries.len() + 1);
    shifted.insert("0".to_owned(), target);
    for (entry_pos, (key, value)) in entries.into_iter().enumerate() {
        let dest_key = dest_key_by_entry_pos[entry_pos].take().unwrap_or(key);
        shifted.insert(dest_key, value);
    }

    Ok(Node::OverflowObject {
        entries: shifted,
        max_index: result_max,
        generated_indices: result_generated_indices,
        named,
    })
}

fn shifted_numeric_key(
    source_index: u64,
    previous_dest: Option<u64>,
    explicit_keys: &HashSet<&str>,
    limit: usize,
) -> Result<(u64, String), DecodeError> {
    let start = source_index.max(previous_dest.unwrap_or(0));
    let limit_error = || DecodeError::ListLimitExceeded { limit };
    let mut dest = start.checked_add(1).ok_or_else(limit_error)?;
    loop {
        let key = dest.to_string();
        if !explicit_keys.contains(key.as_str()) {
            return Ok((dest, key));
        }
        dest = dest.checked_add(1).ok_or_else(limit_error)?;
    }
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
            named: false,
        });
    }

    let pair = vec![first, second];
    Ok(if mark_conflict {
        Node::conflict_array(pair)
    } else {
        Node::array(pair)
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
    array_items: ListItems,
    target_is_conflict_array: bool,
    source_array: Vec<Node>,
    array_index: usize,
    pending_array_index: Option<usize>,
    append_named: bool,
    source_max: u64,
    source_generated: Option<HashSet<u64>>,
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
            array_items: ListItems::default(),
            target_is_conflict_array: false,
            source_array: Vec::new(),
            array_index: 0,
            pending_array_index: None,
            append_named: false,
            source_max: 0,
            source_generated: None,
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

/// How a plain value merges into an object when `strictMerge` is off.
enum LegacyKey {
    /// The value's text becomes a key set to `true`.
    Key(String),
    /// `null` and `''` leave the object as it is.
    Skip,
    /// An opaque value (a date, bytes) makes a pair with the object.
    Pair,
}

fn legacy_scalar_merge_key(node: &Node) -> LegacyKey {
    use crate::value::Value;
    match node {
        Node::Value(Value::Null) => LegacyKey::Skip,
        Node::Value(Value::String(text)) if text.is_empty() => LegacyKey::Skip,
        Node::Value(Value::String(text)) => LegacyKey::Key(text.clone()),
        Node::Value(Value::Bool(flag)) => LegacyKey::Key(flag.to_string()),
        Node::Value(Value::I64(number)) => LegacyKey::Key(number.to_string()),
        Node::Value(Value::U64(number)) => LegacyKey::Key(number.to_string()),
        Node::Value(Value::F64(number)) => LegacyKey::Key(js_number_text(*number)),
        _ => LegacyKey::Pair,
    }
}

/// The text JavaScript gives a number used as a property key.
fn js_number_text(number: f64) -> String {
    if number.is_nan() {
        "NaN".to_owned()
    } else if number.is_infinite() {
        if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .to_owned()
    } else if number == 0.0 {
        "0".to_owned()
    } else if number == number.trunc() && number.abs() < 1e21 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}

#[cfg(test)]
mod tests;
