//! Duplicate-combine helpers for flat decode accumulation.

use crate::error::DecodeError;
use crate::internal::node::Node;
use crate::internal::overflow::{
    finalize_list, list_limit_overflow, next_free_index, record_generated_index,
};
use crate::options::DecodeOptions;
use crate::value::Value;

pub(in crate::decode) fn combine_with_limit(
    current: Node,
    next: Node,
    options: &DecodeOptions,
) -> Result<Node, DecodeError> {
    let mut next_items = Vec::new();
    flatten_for_combine(next, &mut next_items);

    if let Node::OverflowObject {
        mut entries,
        mut max_index,
        mut generated_indices,
    } = current
    {
        let current_len = max_index
            .checked_add(1)
            .ok_or(DecodeError::ListLimitExceeded {
                limit: options.list_limit,
            })?;
        let total_len = current_len.checked_add(next_items.len() as u64).ok_or(
            DecodeError::ListLimitExceeded {
                limit: options.list_limit,
            },
        )?;
        list_limit_overflow(total_len, options)?;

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
        });
    }

    let mut combined = Vec::new();
    flatten_for_combine(current, &mut combined);
    combined.extend(next_items);

    finalize_list(combined, options)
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
