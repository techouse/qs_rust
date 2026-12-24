//! Comma-list encoding helpers.

use std::borrow::Cow;

use crate::error::EncodeError;
use crate::key_path::KeyPathNode;
use crate::options::{EncodeFilter, EncodeOptions};
use crate::value::Value;

use super::comma_array_indices;
use super::filter::{EncodeInput, apply_filter_result};
use super::scalar::{
    append_string_or_raw, encoded_scalar_text, filter_prefix, finalize_empty_list_key,
    finalize_key_only_fragment, finalize_key_path,
};

pub(super) fn encode_comma_array(
    items: &[Value],
    path: &KeyPathNode,
    options: &EncodeOptions,
    depth: usize,
) -> Result<Vec<String>, EncodeError> {
    if items.is_empty() {
        return Ok(if options.allow_empty_lists {
            vec![finalize_empty_list_key(path.materialize(), options)]
        } else {
            Vec::new()
        });
    }

    let mut joined = String::new();
    let mut count = 0;
    let mut dropped_null = false;
    let mut null_like = false;
    let mut empty_string = false;
    let prefix = matches!(options.filter, Some(EncodeFilter::Function(_)))
        .then(|| filter_prefix(path.materialize(), options));
    let mut append = |item: &Value| -> Result<(), EncodeError> {
        let input = if let Some(prefix) = &prefix {
            apply_filter_result(EncodeInput::Borrowed(item), prefix, options)
        } else {
            EncodeInput::Borrowed(item)
        };
        let Some(value) = input.as_value() else {
            return Ok(());
        };
        if let (Some(limit), Value::Array(nested)) = (options.max_depth, value) {
            check_nested_depth(nested, depth, limit)?;
        }
        // A serializer can change its answer. Resolve the item once, including nullness.
        // Without a custom encoder a string is its own text, so it is not copied first.
        let text = match value {
            Value::String(string) if options.encoder.is_none() => {
                Some(Cow::Borrowed(string.as_str()))
            }
            _ => encoded_scalar_text(value, options).map(Cow::Owned),
        };
        if text.is_none() && options.comma_compact_nulls {
            dropped_null = true;
            return Ok(());
        }
        if count > 0 {
            joined.push(',');
        }
        count += 1;
        null_like = text.is_none();
        empty_string = matches!(value, Value::String(s) if s.is_empty());
        if let Some(text) = text {
            append_string_or_raw(&text, options, &mut joined);
        }
        Ok(())
    };

    if matches!(options.filter, Some(EncodeFilter::Whitelist(_))) {
        for index in comma_array_indices(items, options) {
            if let Some(item) = items.get(index) {
                append(item)?;
            }
        }
    } else {
        for item in items {
            append(item)?;
        }
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    let key_path = if options.comma_round_trip && count == 1 {
        path.append_empty_list_suffix()
    } else {
        path.clone()
    };
    // Preserve the compact-null convention for one empty survivor only.
    if count == 1 && (null_like || (dropped_null && empty_string)) {
        if options.skip_nulls {
            return Ok(Vec::new());
        }
        if options.strict_null_handling {
            return Ok(vec![finalize_key_only_fragment(
                key_path.materialize(),
                options,
            )]);
        }
    }
    let key = finalize_key_path(key_path.materialize(), options);
    Ok(vec![format!("{key}={joined}")])
}

// A flat comma list is one value at its key's depth. Each nested array adds a level.
// Check before handing a nested array to a custom encoder as a typed token.
fn check_nested_depth(items: &[Value], depth: usize, limit: usize) -> Result<(), EncodeError> {
    let mut stack = vec![items.iter()];
    while !stack.is_empty() {
        if stack.len() > limit.saturating_sub(depth) {
            return Err(EncodeError::DepthExceeded { depth: limit });
        }
        match stack.last_mut().and_then(Iterator::next) {
            Some(Value::Array(children)) => stack.push(children.iter()),
            Some(_) => {}
            None => {
                stack.pop();
            }
        }
    }
    Ok(())
}
