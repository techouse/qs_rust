//! Map, conflict-object, and overflow-map merge preparation helpers.

use std::collections::{HashSet, VecDeque};

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::{ListItems, Node};
use crate::internal::overflow::{
    max_numeric_index, next_free_index, numeric_object, prune_generated_indices,
    record_generated_index, union_generated_indices,
};
use crate::options::DecodeOptions;

use super::list::{array_to_entries, limited_pair};
use super::overflow::js_ordered_entries;

#[derive(Clone, Debug)]
pub(super) enum MapMode {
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

pub(super) struct MapIterSetup {
    pub(super) map_result: IndexMap<String, Node>,
    pub(super) source_entries: VecDeque<(String, Node)>,
    pub(super) map_mode: MapMode,
    pub(super) source_max: u64,
    pub(super) source_generated: Option<HashSet<u64>>,
}

impl MapIterSetup {
    fn new(
        map_result: IndexMap<String, Node>,
        source_entries: VecDeque<(String, Node)>,
        map_mode: MapMode,
    ) -> Self {
        Self {
            map_result,
            source_entries,
            map_mode,
            source_max: 0,
            source_generated: None,
        }
    }
}

pub(super) enum MapNonMapOutcome {
    Finished(Node),
    MapIter(MapIterSetup),
}

pub(super) fn merge_map_with_non_map(
    target: Node,
    source: Node,
    options: &DecodeOptions,
) -> Result<MapNonMapOutcome, DecodeError> {
    match target {
        Node::Object(mut entries) => match source {
            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                Ok(MapNonMapOutcome::MapIter(MapIterSetup::new(
                    entries,
                    array_to_entries(source_items),
                    MapMode::Plain,
                )))
            }
            other => {
                if options.strict_merge {
                    return Ok(MapNonMapOutcome::Finished(limited_pair(
                        Node::Object(entries),
                        other,
                        options,
                        true,
                    )?));
                }
                match legacy_scalar_merge_key(&other) {
                    LegacyKey::Key(key) => {
                        entries.insert(key, Node::scalar(crate::value::Value::Bool(true)));
                        Ok(MapNonMapOutcome::Finished(Node::Object(entries)))
                    }
                    LegacyKey::Skip => Ok(MapNonMapOutcome::Finished(Node::Object(entries))),
                    LegacyKey::Pair => Ok(MapNonMapOutcome::Finished(limited_pair(
                        Node::Object(entries),
                        other,
                        options,
                        false,
                    )?)),
                }
            }
        },
        Node::ConflictObject {
            mut entries,
            mut max_index,
        } => match source {
            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                Ok(MapNonMapOutcome::MapIter(MapIterSetup::new(
                    entries,
                    array_to_entries(source_items),
                    MapMode::Conflict { max_index },
                )))
            }
            other => {
                if options.strict_merge {
                    let (next, next_str) = next_free_index(&entries, max_index, options)?;
                    if options.throw_on_limit_exceeded && next >= options.list_limit as u64 {
                        return Err(DecodeError::ListLimitExceeded {
                            limit: options.list_limit,
                        });
                    }
                    entries.insert(next_str, other);
                    max_index = next;
                    return Ok(MapNonMapOutcome::Finished(Node::ConflictObject {
                        entries,
                        max_index,
                    }));
                }

                match legacy_scalar_merge_key(&other) {
                    LegacyKey::Key(key) => {
                        entries.insert(key, Node::scalar(crate::value::Value::Bool(true)));
                        Ok(MapNonMapOutcome::Finished(Node::ConflictObject {
                            entries,
                            max_index,
                        }))
                    }
                    LegacyKey::Skip => Ok(MapNonMapOutcome::Finished(Node::ConflictObject {
                        entries,
                        max_index,
                    })),
                    LegacyKey::Pair => Ok(MapNonMapOutcome::Finished(limited_pair(
                        Node::ConflictObject { entries, max_index },
                        other,
                        options,
                        false,
                    )?)),
                }
            }
        },
        Node::OverflowObject {
            mut entries,
            mut max_index,
            mut generated_indices,
            named,
        } => match source {
            Node::Array(source_items) | Node::ConflictArray(source_items) => {
                let pruned_gen = prune_generated_indices(&entries, generated_indices);
                let map_mode = if named {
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
                Ok(MapNonMapOutcome::MapIter(MapIterSetup::new(
                    entries,
                    array_to_entries(source_items),
                    map_mode,
                )))
            }
            other => {
                let (next, next_str) = next_free_index(&entries, max_index, options)?;
                entries.insert(next_str, other);
                max_index = next;
                record_generated_index(&mut generated_indices, next);
                Ok(MapNonMapOutcome::Finished(Node::OverflowObject {
                    entries,
                    max_index,
                    generated_indices,
                    named,
                }))
            }
        },
        _ => unreachable!("merge_map_with_non_map called on non-map target"),
    }
}

pub(super) fn setup_list_plus_map(
    target_items: ListItems,
    target_is_conflict: bool,
    source: Node,
) -> MapIterSetup {
    let target_len = target_items.len();
    let target_entries = numeric_object(target_items);
    match source {
        Node::OverflowObject {
            entries: source_entries,
            max_index: source_max,
            generated_indices: source_gen,
            ..
        } if !target_is_conflict => {
            // an array merged with an overflow object that stands for one is merged as lists are
            let source_generated = prune_generated_indices(&source_entries, source_gen);
            MapIterSetup {
                map_result: target_entries,
                source_entries: js_ordered_entries(source_entries),
                map_mode: MapMode::OverflowAppend {
                    max_index: target_len.saturating_sub(1) as u64,
                    generated_indices: None,
                },
                source_max,
                source_generated,
            }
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
            MapIterSetup::new(
                target_entries,
                source_entries.into_iter().collect(),
                MapMode::Overflow {
                    max_index: seeded_max,
                    generated_indices: pruned_gen,
                    named: false,
                },
            )
        }
        other_map => {
            let map_mode = if target_is_conflict {
                MapMode::Conflict {
                    max_index: target_len.saturating_sub(1) as u64,
                }
            } else {
                MapMode::Plain
            };
            MapIterSetup::new(target_entries, map_entries(other_map), map_mode)
        }
    }
}

pub(super) fn setup_map_plus_map(target: Node, source: Node) -> MapIterSetup {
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
        let map_mode = MapMode::OverflowAppend {
            max_index: *t_max,
            generated_indices: prune_generated_indices(&target_entries, t_gen.clone()),
        };
        let source_generated = prune_generated_indices(&source_entries, s_gen.clone());
        return MapIterSetup {
            map_result: target_entries,
            source_entries: js_ordered_entries(source_entries),
            map_mode,
            source_max: *s_max,
            source_generated,
        };
    }

    let map_mode = match (target_mode, source_mode) {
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

    MapIterSetup::new(
        target_entries,
        source_entries.into_iter().collect(),
        map_mode,
    )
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

pub(super) fn map_entries(node: Node) -> VecDeque<(String, Node)> {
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
        Node::Value(Value::F64(number)) => {
            LegacyKey::Key(crate::internal::js_number::format_f64(*number))
        }
        _ => LegacyKey::Pair,
    }
}
