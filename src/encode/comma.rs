//! Comma-list encoding helpers.

use crate::key_path::KeyPathNode;
use crate::options::{EncodeFilter, EncodeOptions};
use crate::value::Value;

use super::comma_array_indices;
use super::filter::{EncodeInput, apply_filter_result};
use super::scalar::{
    encode_string_or_raw, encoded_scalar_text, filter_prefix, finalize_empty_list_key,
    finalize_key_only_fragment, finalize_key_path,
};

pub(super) fn encode_comma_array(
    items: &[Value],
    path: &KeyPathNode,
    options: &EncodeOptions,
) -> Vec<String> {
    if items.is_empty() {
        return if options.allow_empty_lists {
            vec![finalize_empty_list_key(path.materialize(), options)]
        } else {
            Vec::new()
        };
    }

    let mut joined = String::new();
    let mut count = 0;
    let mut dropped_null = false;
    let mut null_like = false;
    let mut empty_string = false;
    let prefix = matches!(options.filter, Some(EncodeFilter::Function(_)))
        .then(|| filter_prefix(path.materialize(), options));
    let mut append = |item: &Value| {
        let input = if let Some(prefix) = &prefix {
            apply_filter_result(EncodeInput::Borrowed(item), prefix, options)
        } else {
            EncodeInput::Borrowed(item)
        };
        let Some(value) = input.as_value() else {
            return;
        };
        // A serializer can change its answer. Resolve the item once, including nullness.
        let text = encoded_scalar_text(value, options);
        if text.is_none() && options.comma_compact_nulls {
            dropped_null = true;
            return;
        }
        if count > 0 {
            joined.push(',');
        }
        count += 1;
        null_like = text.is_none();
        empty_string = matches!(value, Value::String(s) if s.is_empty());
        if let Some(text) = text {
            joined.push_str(&encode_string_or_raw(&text, options));
        }
    };

    if matches!(options.filter, Some(EncodeFilter::Whitelist(_))) {
        for index in comma_array_indices(items, options) {
            if let Some(item) = items.get(index) {
                append(item);
            }
        }
    } else {
        for item in items {
            append(item);
        }
    }
    if count == 0 {
        return Vec::new();
    }
    let key_path = if options.comma_round_trip && count == 1 {
        path.append_empty_list_suffix()
    } else {
        path.clone()
    };
    // Preserve the compact-null convention for one empty survivor only.
    if count == 1 && (null_like || (dropped_null && empty_string)) {
        if options.skip_nulls {
            return Vec::new();
        }
        if options.strict_null_handling {
            return vec![finalize_key_only_fragment(key_path.materialize(), options)];
        }
    }
    let key = finalize_key_path(key_path.materialize(), options);
    vec![format!("{key}={joined}")]
}
