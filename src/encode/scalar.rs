//! Scalar formatting and percent-encoding helpers for encode.

use crate::internal::js_number::format_f64;
use crate::options::{Charset, EncodeOptions, EncodeToken, Format};
use crate::temporal::TemporalValue;
use crate::value::Value;

pub(super) fn encode_scalar_leaf(
    node: &Value,
    key: &str,
    options: &EncodeOptions,
) -> Option<String> {
    let temporal = match node {
        Value::Temporal(value) => plain_temporal_text(value, options),
        _ => None,
    };
    if matches!(node, Value::Null | Value::Temporal(_)) && temporal.is_none() {
        if options.skip_nulls {
            return None;
        }
        if options.strict_null_handling {
            return Some(finalize_key_only_fragment(key, options));
        }
        return Some(format!("{}=", finalize_key_path(key, options)));
    }

    let key = finalize_key_path(key, options);
    let text = match temporal {
        Some(text) => encoded_text_token(&text, options),
        None => value_token_text(node, options),
    };
    let value = encode_string_or_raw(&text, options);
    Some(format!("{key}={value}"))
}

pub(super) fn finalize_key_path(key: &str, options: &EncodeOptions) -> String {
    let key = key_token_text(key, options);
    format_key_text(&key, options)
}

pub(super) fn finalize_empty_list_key(key: &str, options: &EncodeOptions) -> String {
    let encoded = if options.encode && !options.encode_values_only {
        let token = key_token_text(key, options);
        encode_with_charset(&token, options.charset, options.format)
    } else {
        key.to_owned()
    };
    let mut formatted = apply_format(encoded, options.format);
    formatted.push_str("[]");
    formatted
}

pub(super) fn finalize_key_only_fragment(key: &str, options: &EncodeOptions) -> String {
    encode_key_only_fragment(&key_token_text(key, options), options)
}

pub(super) fn filter_prefix(key: &str, options: &EncodeOptions) -> String {
    format_key_text(key, options)
}

pub(super) fn encode_string_or_raw(text: &str, options: &EncodeOptions) -> String {
    if options.encode {
        encode_with_charset(text, options.charset, options.format)
    } else {
        // text that is not encoded is taken as already encoded, so `%20` is a space to the format
        apply_format(text.to_owned(), options.format)
    }
}

/// [`encode_string_or_raw`] onto the end of a string that is being built. The usual case, UTF-8
/// percent-encoding, writes there directly.
pub(super) fn append_string_or_raw(text: &str, options: &EncodeOptions, output: &mut String) {
    if options.encode && matches!(options.charset, Charset::Utf8) {
        append_encoded_bytes(text.as_bytes(), options.format, output);
    } else {
        output.push_str(&encode_string_or_raw(text, options));
    }
}

pub(super) fn encode_key_only_fragment(key: &str, options: &EncodeOptions) -> String {
    format_key_text(key, options)
}

fn apply_format(text: String, format: Format) -> String {
    match format {
        Format::Rfc3986 => text,
        Format::Rfc1738 | Format::Whatwg => {
            if text.contains("%20") {
                text.replace("%20", "+")
            } else {
                text
            }
        }
    }
}

pub(super) fn format_key_text(text: &str, options: &EncodeOptions) -> String {
    if options.encode && !options.encode_values_only {
        encode_with_charset(text, options.charset, options.format)
    } else {
        apply_format(text.to_owned(), options.format)
    }
}

pub(super) fn encode_with_charset(text: &str, charset: Charset, format: Format) -> String {
    match charset {
        Charset::Utf8 => percent_encode_bytes(text.as_bytes(), format),
        Charset::Iso88591 => percent_encode_latin1(text, format),
    }
}

/// Encodes the way Node `qs` does for `iso-8859-1`: JavaScript's `escape`, with `+` written as
/// `%2B` and every code point outside Latin-1 written as one numeric entity. `escape` is
/// used for the RFC formats. WHATWG retains the crate’s Latin-1 form encoding (D7).
pub(super) fn percent_encode_latin1(text: &str, format: Format) -> String {
    let mut output = String::with_capacity(text.len());
    for ch in text.chars() {
        let code = ch as u32;
        let Ok(byte) = u8::try_from(code) else {
            let numeric = format!("&#{code};");
            output.push_str(&percent_encode_bytes(numeric.as_bytes(), Format::Rfc3986));
            continue;
        };
        if matches!(format, Format::Whatwg) {
            append_encoded_byte(byte, format, &mut output);
        } else if byte.is_ascii_alphanumeric()
            || matches!(byte, b'@' | b'*' | b'_' | b'-' | b'.' | b'/')
        {
            output.push(byte as char);
        } else if byte == b' ' && !matches!(format, Format::Rfc3986) {
            output.push('+');
        } else {
            output.push('%');
            output.push(HEX[(byte >> 4) as usize] as char);
            output.push(HEX[(byte & 0x0F) as usize] as char);
        }
    }
    output
}

pub(super) fn percent_encode_bytes(bytes: &[u8], format: Format) -> String {
    let mut output = String::with_capacity(bytes.len() * 3);
    append_encoded_bytes(bytes, format, &mut output);
    output
}

fn append_encoded_bytes(bytes: &[u8], format: Format, output: &mut String) {
    output.reserve(bytes.len());
    for &byte in bytes {
        append_encoded_byte(byte, format, output);
    }
}

fn append_encoded_byte(byte: u8, format: Format, output: &mut String) {
    let is_safe = byte.is_ascii_alphanumeric()
        || matches!(byte, b'-' | b'.' | b'_')
        || (byte == b'~' && !matches!(format, Format::Whatwg))
        || (matches!(format, Format::Rfc1738) && matches!(byte, b'(' | b')'))
        || (matches!(format, Format::Whatwg) && byte == b'*');
    if is_safe {
        output.push(byte as char);
        return;
    }

    if matches!(format, Format::Rfc1738 | Format::Whatwg) && byte == b' ' {
        output.push('+');
        return;
    }

    output.push('%');
    output.push(HEX[(byte >> 4) as usize] as char);
    output.push(HEX[(byte & 0x0F) as usize] as char);
}

fn decode_bytes(bytes: &[u8], charset: Charset) -> String {
    match charset {
        Charset::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Charset::Iso88591 => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

pub(super) fn plain_string_for_comma(value: &Value, options: &EncodeOptions) -> String {
    match value {
        Value::Array(values) => join_nested_list(values, options),
        Value::Object(_) => "[object Object]".to_owned(),
        _ => plain_scalar_text(value, options).unwrap_or_default(),
    }
}

/// Joins a list with `,` the way JavaScript stringifies nested arrays, without recursing, so a
/// deeply nested list cannot exhaust the stack.
fn join_nested_list(values: &[Value], options: &EncodeOptions) -> String {
    let mut output = String::new();
    let mut stack = vec![values.iter().enumerate()];

    while let Some(items) = stack.last_mut() {
        let Some((index, value)) = items.next() else {
            stack.pop();
            continue;
        };
        if index > 0 {
            output.push(',');
        }
        match value {
            Value::Array(nested) => stack.push(nested.iter().enumerate()),
            _ => output.push_str(&plain_string_for_comma(value, options)),
        }
    }

    output
}

pub(super) fn encoded_scalar_text(value: &Value, options: &EncodeOptions) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Temporal(temporal) => {
            let text = plain_temporal_text(temporal, options)?;
            Some(encoded_text_token(&text, options))
        }
        _ => Some(value_token_text(value, options)),
    }
}

pub(super) fn encoded_dot_escape(_options: &EncodeOptions) -> &'static str {
    "%2E"
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn key_token_text(key: &str, options: &EncodeOptions) -> String {
    if options.encode_values_only {
        return key.to_owned();
    }

    if let Some(encoder) = options.encoder.as_ref() {
        return encoder.encode(EncodeToken::Key(key), options.charset, options.format);
    }

    key.to_owned()
}

pub(super) fn plain_scalar_text(value: &Value, options: &EncodeOptions) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Bool(boolean) => Some(boolean.to_string()),
        Value::I64(number) => Some(number.to_string()),
        Value::U64(number) => Some(number.to_string()),
        Value::F64(number) => Some(format_f64(*number)),
        Value::String(text) => Some(text.clone()),
        Value::Temporal(temporal) => plain_temporal_text(temporal, options),
        Value::Bytes(bytes) => Some(decode_bytes(bytes, options.charset)),
        Value::Array(values) => Some(join_nested_list(values, options)),
        Value::Object(_) => Some("[object Object]".to_owned()),
    }
}

fn plain_temporal_text(value: &TemporalValue, options: &EncodeOptions) -> Option<String> {
    options.temporal_serializer().map_or_else(
        || Some(value.to_string()),
        |serializer| serializer.serialize(value),
    )
}

fn encoded_text_token(text: &str, options: &EncodeOptions) -> String {
    if let Some(encoder) = options.encoder.as_ref() {
        return encoder.encode(
            EncodeToken::TextValue(text),
            options.charset,
            options.format,
        );
    }

    text.to_owned()
}

fn value_token_text(value: &Value, options: &EncodeOptions) -> String {
    if let Some(encoder) = options.encoder.as_ref() {
        return encoder.encode(EncodeToken::Value(value), options.charset, options.format);
    }

    plain_scalar_text(value, options).unwrap_or_default()
}
