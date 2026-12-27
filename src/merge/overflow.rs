//! Overflow-object index ordering and scalar-first shifting helpers.

use std::collections::{HashSet, VecDeque};

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::Node;
use crate::internal::overflow::{
    parse_canonical_index, parse_generated_index, record_generated_index,
};

/// Entries in `Object.keys` order: array-index keys ascending, then the rest as inserted.
pub(super) fn js_ordered_entries(entries: IndexMap<String, Node>) -> VecDeque<(String, Node)> {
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

/// Places a plain value at index 0 of an overflow source.
///
/// A source that already holds `0` is an appended list, so its indices shift
/// by one. One without `0` (like `a[20]` past the limit) keeps the indices it
/// was given.
pub(super) fn shift_overflow_for_scalar(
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
