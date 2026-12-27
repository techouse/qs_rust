//! Iterative merge state machine used during structured decode.

use std::collections::{HashSet, VecDeque};

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::{ListItems, Node};
use crate::internal::overflow::{
    finalize_list_occupied, next_free_index, numeric_object, parse_canonical_index,
    parse_generated_index, record_generated_index,
};
use crate::options::DecodeOptions;

use super::list::{ListNonMapOutcome, limited_pair, list_too_long, merge_list_with_non_map};
use super::map::{
    MapIterSetup, MapMode, MapNonMapOutcome, merge_map_with_non_map, setup_list_plus_map,
    setup_map_plus_map,
};
use super::overflow::shift_overflow_for_scalar;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MergePhase {
    Start,
    MapIter,
    MapAwait,
    ArrayIter,
    ArrayAwait,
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
                                    frame.source_array = source_array.into_iter();
                                    frame.phase = MergePhase::ArrayIter;
                                }
                            }
                            continue;
                        }
                        Node::Object(_)
                        | Node::ConflictObject { .. }
                        | Node::OverflowObject { .. } => {
                            match merge_map_with_non_map(target, source, options)? {
                                MapNonMapOutcome::Finished(result) => {
                                    finish_frame(&mut stack, &mut last_result, result);
                                }
                                MapNonMapOutcome::MapIter(setup) => {
                                    frame.enter_map_iter(setup);
                                }
                            }
                            continue;
                        }
                        Node::Undefined => {
                            finish_frame(&mut stack, &mut last_result, source);
                            continue;
                        }
                        other => match source {
                            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                                let result = finalize_list_occupied(
                                    ListItems::prepend(other, source_items)
                                        .ok_or_else(|| list_too_long(options))?,
                                    false,
                                    options,
                                )?;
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
                        frame.enter_map_iter(setup_list_plus_map(target_items, false, source));
                    }
                    Node::ConflictArray(target_items) => {
                        frame.enter_map_iter(setup_list_plus_map(target_items, true, source));
                    }
                    Node::Object(_) | Node::OverflowObject { .. } | Node::ConflictObject { .. } => {
                        frame.enter_map_iter(setup_map_plus_map(target, source));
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
                let Some((index, item)) = frame.source_array.next() else {
                    let result = if !options.parse_lists
                        && frame.array_items.occupied() < frame.array_items.len()
                    {
                        Node::Object(numeric_object(std::mem::take(&mut frame.array_items)))
                    } else {
                        finalize_list_occupied(
                            std::mem::take(&mut frame.array_items),
                            frame.target_is_conflict_array,
                            options,
                        )?
                    };
                    finish_frame(&mut stack, &mut last_result, result);
                    continue;
                };

                let existing = frame.array_items.get(index);
                if let Some(existing) = existing.filter(|node| !node.is_undefined()) {
                    if existing.is_container() && item.is_container() {
                        let child_target = frame.array_items.place(index, Node::Undefined);
                        frame.pending_array_index = Some(index);
                        frame.phase = MergePhase::ArrayAwait;
                        stack.push(MergeFrame::start(child_target, item, options));
                    } else {
                        frame
                            .array_items
                            .push(item)
                            .ok_or_else(|| list_too_long(options))?;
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
    source_array: std::vec::IntoIter<(usize, Node)>,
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
            source_array: Vec::new().into_iter(),
            pending_array_index: None,
            append_named: false,
            source_max: 0,
            source_generated: None,
        }
    }

    fn enter_map_iter(&mut self, setup: MapIterSetup) {
        self.map_result = setup.map_result;
        self.source_entries = setup.source_entries;
        self.map_mode = setup.map_mode;
        self.source_max = setup.source_max;
        self.source_generated = setup.source_generated;
        self.phase = MergePhase::MapIter;
    }
}

fn finish_frame(stack: &mut Vec<MergeFrame<'_>>, last_result: &mut Option<Node>, result: Node) {
    stack.pop();
    *last_result = Some(result);
}
