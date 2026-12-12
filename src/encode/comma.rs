//! Comma-list encoding helpers.

use crate::key_path::KeyPathNode;
use crate::options::{EncodeOptions, EncodeToken};
use crate::value::Value;

use super::filter::{EncodeInput, apply_filter_result};
use super::scalar::{
    encode_string_or_raw, encoded_scalar_text, filter_prefix, finalize_empty_list_key,
    finalize_key_only_fragment, finalize_key_path, plain_string_for_comma, scalar_is_null_like,
};
use super::{array_child_path, comma_array_indices};

pub(super) fn encode_comma_array(
    items: &[Value],
    path: &KeyPathNode,
    options: &EncodeOptions,
) -> Vec<String> {
    let mut elements = Vec::new();
    let mut encoded_elements = Vec::new();
    let mut only_null = false;
    let mut dropped_null = false;
    for item in items {
        if scalar_is_null_like(item, options) && options.comma_compact_nulls {
            dropped_null = true;
            continue;
        }
        let plain = plain_string_for_comma(item, options);
        encoded_elements.push(encode_comma_value_item(item, &plain, options));
        only_null = items.len() == 1 && scalar_is_null_like(item, options);
        elements.push(plain);
    }

    if elements.is_empty() {
        if items.is_empty() {
            if options.allow_empty_lists {
                return vec![finalize_empty_list_key(path.materialize(), options)];
            }
            return Vec::new();
        }
        return Vec::new();
    }

    let key_path = if options.comma_round_trip && elements.len() == 1 {
        path.append_empty_list_suffix()
    } else {
        path.clone()
    };
    let key = finalize_key_path(key_path.materialize(), options);
    // A list holding one null is a null value; one holding `""` is the empty string (6.17.2).
    // Compacting nulls away from a list that ends up empty keeps it a null value.
    if only_null || (dropped_null && encoded_elements.iter().all(String::is_empty)) {
        if options.skip_nulls {
            return Vec::new();
        }
        if options.strict_null_handling {
            return vec![finalize_key_only_fragment(key_path.materialize(), options)];
        }
        return vec![format!("{key}=")];
    }

    // Each element is encoded on its own and the separator is a literal comma.
    let value = encoded_elements.join(",");
    vec![format!("{key}={value}")]
}

pub(super) fn encode_comma_array_controlled(
    items: &[Value],
    path: &KeyPathNode,
    options: &EncodeOptions,
) -> Vec<String> {
    let indices = comma_array_indices(items, options);

    if items.is_empty() {
        if options.allow_empty_lists {
            return vec![finalize_empty_list_key(path.materialize(), options)];
        }
        return Vec::new();
    }

    let mut kept_items = 0usize;
    let mut elements = Vec::new();
    let mut encoded_elements = Vec::new();
    let mut only_null = false;
    let mut dropped_null = false;

    for index in indices {
        let Some(item) = items.get(index) else {
            continue;
        };

        let item_path = array_child_path(path, index, options);
        let prefix = filter_prefix(item_path.materialize(), options);
        let input = apply_filter_result(EncodeInput::Borrowed(item), &prefix, options);
        let Some(value) = input.as_value() else {
            continue;
        };

        kept_items += 1;
        if scalar_is_null_like(value, options) && options.comma_compact_nulls {
            dropped_null = true;
            continue;
        }

        let plain = plain_string_for_comma(value, options);
        encoded_elements.push(encode_comma_value_item(value, &plain, options));
        only_null = kept_items == 1 && scalar_is_null_like(value, options);
        elements.push(plain);
    }

    if kept_items == 0 {
        return Vec::new();
    }

    if elements.is_empty() {
        return Vec::new();
    }

    let key_path = if options.comma_round_trip && elements.len() == 1 {
        path.append_empty_list_suffix()
    } else {
        path.clone()
    };
    let key = finalize_key_path(key_path.materialize(), options);
    // A list holding one null is a null value; one holding `""` is the empty string (6.17.2).
    // Compacting nulls away from a list that ends up empty keeps it a null value.
    if only_null || (dropped_null && encoded_elements.iter().all(String::is_empty)) {
        if options.skip_nulls {
            return Vec::new();
        }
        if options.strict_null_handling {
            return vec![finalize_key_only_fragment(key_path.materialize(), options)];
        }
        return vec![format!("{key}=")];
    }

    // Each element is encoded on its own and the separator is a literal comma.
    let value = encoded_elements.join(",");
    vec![format!("{key}={value}")]
}

fn encode_comma_value_item(value: &Value, plain: &str, options: &EncodeOptions) -> String {
    if scalar_is_null_like(value, options) {
        return String::new();
    }

    if matches!(value, Value::Temporal(_)) {
        return encode_string_or_raw(
            &encoded_scalar_text(value, options)
                .expect("temporal comma item should resolve before encoding"),
            options,
        );
    }

    if let Some(encoder) = options.encoder.as_ref() {
        return encode_string_or_raw(
            &encoder.encode(EncodeToken::Value(value), options.charset, options.format),
            options,
        );
    }

    encode_string_or_raw(plain, options)
}
