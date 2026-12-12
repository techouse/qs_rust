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

    let mut combined = Vec::new();
    flatten_for_combine(current, &mut combined);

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

fn flatten_for_combine(node: Node, output: &mut Vec<Node>) {
    match node {
        Node::Array(items) | Node::ConflictArray(items) => output.extend(items.into_vec()),
        other => output.push(other),
    }
}

pub(super) fn try_combine_direct_values(
    current: &Value,
    next: &Value,
    options: &DecodeOptions,
) -> Result<Option<Value>, DecodeError> {
    let mut combined = Vec::new();
    flatten_value_for_combine(current.clone(), &mut combined);
    flatten_value_for_combine(next.clone(), &mut combined);

    if list_limit_overflow(combined.len() as u64, options)? {
        Ok(None)
    } else {
        Ok(Some(Value::Array(combined)))
    }
}

fn flatten_value_for_combine(value: Value, output: &mut Vec<Value>) {
    match value {
        Value::Array(items) => output.extend(items),
        other => output.push(other),
    }
}
