//! Array and list-target merge helpers.

use std::collections::VecDeque;

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::{ListItems, Node};
use crate::internal::overflow::numeric_object;
use crate::options::DecodeOptions;

pub(super) enum ListNonMapOutcome {
    Finished(Node),
    ArrayIter {
        array_items: ListItems,
        source_array: Vec<(usize, Node)>,
    },
}

pub(super) fn merge_list_with_non_map(
    mut target_items: ListItems,
    target_is_conflict: bool,
    source: Node,
    options: &DecodeOptions,
) -> Result<ListNonMapOutcome, DecodeError> {
    match source {
        Node::Array(source_items) | Node::ConflictArray(source_items) => {
            Ok(ListNonMapOutcome::ArrayIter {
                array_items: target_items,
                source_array: source_items.into_present(),
            })
        }
        other => {
            if !options.parse_lists && target_items.occupied() < target_items.len() {
                target_items
                    .push(other)
                    .ok_or_else(|| list_too_long(options))?;
                let entries = numeric_object(target_items);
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
                target_items
                    .push(other)
                    .ok_or_else(|| list_too_long(options))?;
                let entries = numeric_object(target_items);
                return Ok(ListNonMapOutcome::Finished(Node::OverflowObject {
                    entries,
                    max_index: next_index,
                    generated_indices: None,
                    named: false,
                }));
            }

            target_items
                .push(other)
                .ok_or_else(|| list_too_long(options))?;
            let result = if target_is_conflict {
                Node::ConflictArray(target_items)
            } else {
                Node::Array(target_items)
            };
            Ok(ListNonMapOutcome::Finished(result))
        }
    }
}

/// The error for a list that would need more than `usize::MAX` slots, which takes a `list_limit` at
/// or near `usize::MAX`. As when overflow indices run out, `throw_on_limit_exceeded` does not apply.
pub(super) fn list_too_long(options: &DecodeOptions) -> DecodeError {
    DecodeError::ListLimitExceeded {
        limit: options.list_limit,
    }
}

pub(super) fn limited_pair(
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

pub(super) fn array_to_entries(items: ListItems) -> VecDeque<(String, Node)> {
    items
        .into_present()
        .into_iter()
        .map(|(index, item)| (index.to_string(), item))
        .collect()
}
