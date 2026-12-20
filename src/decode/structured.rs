//! Structured decode handoff from flat pairs into merge/compact processing.

use indexmap::IndexMap;

use crate::compact::{compact, node_to_object};
use crate::error::DecodeError;
use crate::internal::node::Node;
use crate::internal::overflow::parse_canonical_index;
use crate::merge::merge;
use crate::options::DecodeOptions;
use crate::structured_scan::StructuredKeyScan;
use crate::value::Object;

use super::flat::{FlatValues, ParsedFlatValue};
use super::keys::parse_keys;

const MAX_JS_ARRAY_INDEX: u64 = u32::MAX as u64 - 1;

/// Orders flat keys the same way JavaScript's `Object.keys(tempObj)` does:
/// canonical array indices `0..=4_294_967_294` ascending, then remaining keys in insertion order.
fn js_ordered_flat_entries(
    entries: IndexMap<String, ParsedFlatValue>,
) -> Vec<(String, ParsedFlatValue)> {
    let mut indexed: Vec<(u64, String, ParsedFlatValue)> = Vec::new();
    let mut others: Vec<(String, ParsedFlatValue)> = Vec::with_capacity(entries.len());
    let mut ordered = true;
    let mut previous = 0u64;

    for (key, value) in entries {
        match parse_canonical_index(&key).filter(|index| *index <= MAX_JS_ARRAY_INDEX) {
            Some(index) => {
                ordered &= others.is_empty() && (indexed.is_empty() || index >= previous);
                previous = index;
                indexed.push((index, key, value));
            }
            None => others.push((key, value)),
        }
    }

    if indexed.is_empty() {
        return others;
    }

    if !ordered {
        indexed.sort_by_key(|(index, _, _)| *index);
    }

    let mut result = Vec::with_capacity(indexed.len() + others.len());
    result.extend(indexed.into_iter().map(|(_, key, value)| (key, value)));
    result.extend(others);
    result
}

/// Rebuilds structured objects from the flat pair map once structured key
/// syntax has been confirmed.
pub(super) fn decode_from_pairs_map(
    temp_values: FlatValues,
    options: &DecodeOptions,
    structured_scan: &StructuredKeyScan,
) -> Result<Object, DecodeError> {
    let mut root = Node::Object(IndexMap::new());

    for (key, parsed_value) in js_ordered_flat_entries(temp_values.into_parsed_map()) {
        let value = parsed_value.into_node();
        if let Node::Object(entries) = &mut root
            && !structured_scan.contains_structured_key(&key)
            && !structured_scan.contains_structured_root(&key)
        {
            if let Some((_, _, existing)) = entries.get_full_mut(&key) {
                let current = std::mem::replace(existing, Node::Undefined);
                *existing = merge(current, value, options)?;
            } else {
                entries.insert(key, value);
            }
            continue;
        }

        if let Some(parsed) = parse_keys(&key, value, options)? {
            root = merge(root, parsed, options)?;
        }
    }

    let compacted = compact(root, options.allow_sparse_lists);
    Ok(node_to_object(compacted))
}
