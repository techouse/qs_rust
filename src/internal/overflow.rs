//! Helpers for transitioning between dense arrays and overflow objects.
//!
//! # Canonical Numeric Index Domain (Decision D9)
//!
//! Canonical bracket, overflow, and conflict indices are strictly non-negative
//! ASCII decimal integers without leading zeros in
//! `0..=MAX_SAFE_ARRAY_INDEX` (`0..=2^53 - 1`, i.e., `9_007_199_254_740_991`).
//!
//! - **Why `2^53 - 1`?** JavaScript `Number` loses unit precision at `2^53`
//!   (`9007199254740992 + 1 === 9007199254740992`), which causes upstream Node
//!   `qs` to silently overwrite index `2^53` on overflow append/shift. Capping
//!   canonical parsing at `2^53 - 1` aligns all sibling ports (`qs_rust`,
//!   `qs-kotlin`, `qs.dart`, `qs.py`) on the exact lossless IEEE-754 integer
//!   domain while keeping numeric-looking keys `>= 2^53` as ordinary string
//!   object keys.
//! - **Bounded parsing:** [`parse_canonical_index`] validates ASCII digits and
//!   length `<= 16` before parsing `u64`, and [`parse_bounded_canonical_u64`]
//!   bounds digit length to the active overflow `max_index` width so oversized
//!   explicit string keys never trigger unbounded integer conversions.
//! - **Generated-index provenance & monotonic shifting:** Overflow appends and
//!   scalar-first shifts use checked `u64` arithmetic. Whenever an append or
//!   shift generates a synthetic index `> MAX_SAFE_ARRAY_INDEX`, its value is
//!   tracked lazily in `generated_indices` (pruned if overwritten or removed)
//!   so subsequent shifts move generated slots monotonically while leaving
//!   explicit non-canonical string keys untouched. Both [`next_free_index`] and
//!   `merge::shift_overflow_for_scalar` skip any occupied explicit string key so
//!   collisions never overwrite user data.

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::{ListItems, Node};
use crate::options::DecodeOptions;

/// Maximum canonical numeric array/overflow/conflict index (`2^53 - 1`),
/// matching JavaScript's lossless safe integer domain.
pub(crate) const MAX_SAFE_ARRAY_INDEX: u64 = 9_007_199_254_740_991;

pub(crate) fn parse_canonical_index(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 16 {
        return None;
    }
    if bytes.len() == 1 {
        return bytes[0]
            .is_ascii_digit()
            .then(|| u64::from(bytes[0] - b'0'));
    }
    if bytes[0] == b'0' || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }

    let index = text.parse::<u64>().ok()?;
    (index <= MAX_SAFE_ARRAY_INDEX).then_some(index)
}

pub(crate) fn decimal_digit_len(value: u64) -> usize {
    if value == 0 {
        return 1;
    }
    let mut current = value;
    let mut len = 0usize;
    while current > 0 {
        current /= 10;
        len += 1;
    }
    len
}

pub(crate) fn parse_bounded_canonical_u64(text: &str, max_digits: usize) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > max_digits {
        return None;
    }
    if bytes.len() == 1 {
        return bytes[0]
            .is_ascii_digit()
            .then(|| u64::from(bytes[0] - b'0'));
    }
    if bytes[0] == b'0' || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    text.parse::<u64>().ok()
}

pub(crate) fn parse_generated_index(
    key: &str,
    max_index: u64,
    generated_indices: Option<&HashSet<u64>>,
) -> Option<u64> {
    let generated = generated_indices?;
    if generated.is_empty() {
        return None;
    }
    let max_digits = decimal_digit_len(max_index);
    let idx = parse_bounded_canonical_u64(key, max_digits)?;
    generated.contains(&idx).then_some(idx)
}

pub(crate) fn record_generated_index(generated_indices: &mut Option<HashSet<u64>>, index: u64) {
    if index > MAX_SAFE_ARRAY_INDEX {
        generated_indices
            .get_or_insert_with(HashSet::new)
            .insert(index);
    }
}

pub(crate) fn prune_generated_indices(
    entries: &IndexMap<String, Node>,
    generated_indices: Option<HashSet<u64>>,
) -> Option<HashSet<u64>> {
    let mut generated = generated_indices?;
    generated.retain(|index| entries.contains_key(&index.to_string()));
    (!generated.is_empty()).then_some(generated)
}

pub(crate) fn union_generated_indices(
    left: Option<HashSet<u64>>,
    right: Option<HashSet<u64>>,
) -> Option<HashSet<u64>> {
    match (left, right) {
        (None, None) => None,
        (Some(set), None) | (None, Some(set)) => (!set.is_empty()).then_some(set),
        (Some(mut a), Some(b)) => {
            a.extend(b);
            (!a.is_empty()).then_some(a)
        }
    }
}

pub(crate) fn next_free_index(
    entries: &IndexMap<String, Node>,
    max_index: u64,
    options: &DecodeOptions,
) -> Result<(u64, String), DecodeError> {
    let mut next = max_index
        .checked_add(1)
        .ok_or(DecodeError::ListLimitExceeded {
            limit: options.list_limit,
        })?;
    loop {
        let next_str = next.to_string();
        if !entries.contains_key(&next_str) {
            return Ok((next, next_str));
        }
        next = next.checked_add(1).ok_or(DecodeError::ListLimitExceeded {
            limit: options.list_limit,
        })?;
    }
}

pub(crate) fn max_numeric_index(entries: &IndexMap<String, Node>) -> Option<u64> {
    entries
        .keys()
        .filter_map(|key| parse_canonical_index(key))
        .max()
}

pub(crate) fn array_to_numeric_object(
    items: Vec<Node>,
    keep_undefined: bool,
) -> IndexMap<String, Node> {
    let mut entries = IndexMap::with_capacity(items.len());
    for (index, value) in items.into_iter().enumerate() {
        if !keep_undefined && value.is_undefined() {
            continue;
        }
        entries.insert(index.to_string(), value);
    }
    entries
}

/// A list's elements keyed by their indices, holes left out.
pub(crate) fn numeric_object(items: ListItems) -> IndexMap<String, Node> {
    items
        .into_present()
        .into_iter()
        .map(|(index, item)| (index.to_string(), item))
        .collect()
}

pub(crate) fn overflow_from_items(items: Vec<Node>) -> Node {
    let max_index = items.len().saturating_sub(1) as u64;
    let entries = array_to_numeric_object(items, false);

    Node::OverflowObject {
        entries,
        max_index,
        generated_indices: None,
        named: false,
    }
}

pub(crate) fn list_limit_overflow(
    item_count: u64,
    options: &DecodeOptions,
) -> Result<bool, DecodeError> {
    if item_count <= options.list_limit as u64 {
        return Ok(false);
    }

    if options.throw_on_limit_exceeded {
        return Err(DecodeError::ListLimitExceeded {
            limit: options.list_limit,
        });
    }

    Ok(true)
}

pub(crate) fn finalize_list(
    items: Vec<Node>,
    options: &DecodeOptions,
) -> Result<Node, DecodeError> {
    if list_limit_overflow(items.len() as u64, options)? {
        Ok(overflow_from_items(items))
    } else {
        Ok(Node::array(items))
    }
}

pub(crate) fn finalize_list_occupied(
    mut items: ListItems,
    is_conflict: bool,
    options: &DecodeOptions,
) -> Result<Node, DecodeError> {
    if items.len() > options.list_limit && list_limit_overflow(items.occupied() as u64, options)? {
        Ok(Node::OverflowObject {
            max_index: items.len().saturating_sub(1) as u64,
            entries: numeric_object(items),
            generated_indices: None,
            named: false,
        })
    } else if is_conflict {
        Ok(Node::ConflictArray(items))
    } else {
        Ok(Node::Array(items))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{
        MAX_SAFE_ARRAY_INDEX, decimal_digit_len, parse_bounded_canonical_u64, parse_generated_index,
    };

    #[test]
    fn bounded_index_parser_checks_ascii_digits_width_and_u64_range() {
        assert_eq!(decimal_digit_len(0), 1);
        assert_eq!(parse_bounded_canonical_u64("0", 1), Some(0));
        assert_eq!(parse_bounded_canonical_u64("9", 1), Some(9));
        assert_eq!(
            parse_bounded_canonical_u64("18446744073709551615", 20),
            Some(u64::MAX)
        );
        for (key, max_digits) in [
            ("", 1),
            ("x", 1),
            ("09", 2),
            ("１", 3),
            ("1x", 2),
            ("123", 2),
            ("18446744073709551616", 20),
        ] {
            assert_eq!(parse_bounded_canonical_u64(key, max_digits), None, "{key}");
        }
    }

    #[test]
    fn generated_index_parser_ignores_explicit_keys_without_provenance() {
        let generated_index = MAX_SAFE_ARRAY_INDEX + 1;
        let max_index = generated_index + 1;
        let key = generated_index.to_string();
        assert_eq!(parse_generated_index(&key, max_index, None), None);
        assert_eq!(
            parse_generated_index(&key, max_index, Some(&HashSet::new())),
            None
        );
        let generated = HashSet::from([generated_index]);
        assert_eq!(
            parse_generated_index(&key, max_index, Some(&generated)),
            Some(generated_index)
        );
        assert_eq!(
            parse_generated_index(&max_index.to_string(), max_index, Some(&generated)),
            None
        );
    }
}
