//! Duplicate-combine helpers for flat decode accumulation.

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::Node;
use crate::internal::overflow::{
    array_to_numeric_object, finalize_list, list_limit_overflow, next_free_index,
    parse_canonical_index, record_generated_index,
};
use crate::options::DecodeOptions;
use crate::value::Value;

pub(in crate::decode) fn combine_with_limit(
    current: Node,
    next: Node,
    options: &DecodeOptions,
) -> Result<Node, DecodeError> {
    let limit_error = || DecodeError::ListLimitExceeded {
        limit: options.list_limit,
    };

    // `[]` around a list keeps that list, holes and all, without writing the holes out.
    if let (Node::Array(current_items), Node::Array(next_items) | Node::ConflictArray(next_items)) =
        (&current, &next)
        && current_items.len() == 0
        && !list_limit_overflow(next_items.len() as u64, options)?
    {
        return Ok(match next {
            Node::ConflictArray(items) => Node::Array(items),
            other => other,
        });
    }

    if let Node::OverflowObject {
        mut entries,
        mut max_index,
        mut generated_indices,
        named,
    } = current
    {
        if options.throw_on_limit_exceeded {
            return Err(limit_error());
        }
        if let Node::OverflowObject {
            entries: next_entries,
            max_index: next_max,
            ..
        } = next
        {
            let offset = max_index.checked_add(1).ok_or_else(limit_error)?;
            max_index = append_overflow(
                &mut entries,
                &mut generated_indices,
                offset,
                next_entries,
                next_max,
                options,
            )?;
            return Ok(Node::OverflowObject {
                entries,
                max_index,
                generated_indices,
                named,
            });
        }

        let mut next_items = Vec::new();
        flatten_for_combine(next, &mut next_items);
        max_index
            .checked_add(1)
            .and_then(|len| len.checked_add(next_items.len() as u64))
            .ok_or_else(limit_error)?;

        for item in next_items {
            if item.is_undefined() {
                continue;
            }
            let (next_idx, next_str) = next_free_index(&entries, max_index, options)?;
            entries.insert(next_str, item);
            max_index = next_idx;
            record_generated_index(&mut generated_indices, next_idx);
        }
        return Ok(Node::OverflowObject {
            entries,
            max_index,
            generated_indices,
            named,
        });
    }

    // Take the current list's own buffer, so appending a duplicate costs the values appended and not
    // a copy of everything already collected.
    let mut combined = into_combine_list(current);

    if let Node::OverflowObject {
        entries: next_entries,
        max_index: next_max,
        ..
    } = next
    {
        let offset = combined.len() as u64;
        let mut entries = array_to_numeric_object(combined, false);
        let mut generated_indices = None;
        let max_index = append_overflow(
            &mut entries,
            &mut generated_indices,
            offset,
            next_entries,
            next_max,
            options,
        )?;
        return Ok(Node::OverflowObject {
            entries,
            max_index,
            generated_indices,
            named: false,
        });
    }

    flatten_for_combine(next, &mut combined);
    finalize_list(combined, options)
}

/// Appends an overflow object's values after `offset`, as `concat` spreads a list.
fn append_overflow(
    entries: &mut IndexMap<String, Node>,
    generated_indices: &mut Option<HashSet<u64>>,
    offset: u64,
    source: IndexMap<String, Node>,
    source_max: u64,
    options: &DecodeOptions,
) -> Result<u64, DecodeError> {
    let limit_error = || DecodeError::ListLimitExceeded {
        limit: options.list_limit,
    };
    let mut indexed: Vec<(u64, Node)> = Vec::with_capacity(source.len());
    for (key, value) in source {
        match parse_canonical_index(&key) {
            Some(index) => indexed.push((index, value)),
            None => {
                entries.entry(key).or_insert(value);
            }
        }
    }
    indexed.sort_by_key(|(index, _)| *index);
    for (index, value) in indexed {
        let dest = offset.checked_add(index).ok_or_else(limit_error)?;
        entries.insert(dest.to_string(), value);
        record_generated_index(generated_indices, dest);
    }
    offset.checked_add(source_max).ok_or_else(limit_error)
}

fn into_combine_list(node: Node) -> Vec<Node> {
    match node {
        Node::Array(items) | Node::ConflictArray(items) => items.into_vec(),
        other => vec![other],
    }
}

fn flatten_for_combine(node: Node, output: &mut Vec<Node>) {
    match node {
        Node::Array(items) | Node::ConflictArray(items) => output.extend(items.into_vec()),
        other => output.push(other),
    }
}

/// Combines `next` into `current` in place, or leaves `current` untouched and returns `false` when
/// the result would pass `list_limit`.
pub(super) fn try_combine_direct_values(
    current: &mut Value,
    next: &Value,
    options: &DecodeOptions,
) -> Result<bool, DecodeError> {
    if list_limit_overflow(combined_len(current) + combined_len(next), options)? {
        return Ok(false);
    }

    if !matches!(current, Value::Array(_)) {
        let first = std::mem::replace(current, Value::Null);
        *current = Value::Array(vec![first]);
    }
    let Value::Array(items) = current else {
        unreachable!("current was just made a list")
    };
    match next {
        Value::Array(values) => items.extend_from_slice(values),
        other => items.push(other.clone()),
    }
    Ok(true)
}

fn combined_len(value: &Value) -> u64 {
    match value {
        Value::Array(items) => items.len() as u64,
        _ => 1,
    }
}
