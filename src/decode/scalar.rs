//! Scalar decoding and charset-sensitive text helpers.

use crate::internal::node::Node;
use crate::options::{Charset, DecodeKind, DecodeOptions};
use crate::value::Value;

use super::scan::hex_value;

pub(super) fn decode_scalar(value: &str, charset: Charset) -> String {
    decode_scalar_with_known_flags(value, charset, value.contains('+') || value.contains('%'))
}

pub(super) fn decode_scalar_with_known_flags(
    value: &str,
    charset: Charset,
    has_escape_or_plus: bool,
) -> String {
    if !has_escape_or_plus {
        return value.to_owned();
    }

    match charset {
        Charset::Utf8 => decode_scalar_utf8(value),
        Charset::Iso88591 => decode_scalar_latin1(value),
    }
}

fn decode_scalar_utf8(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut changed = false;
    let mut index = 0usize;

    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                output.push(b' ');
                changed = true;
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hi = hex_value(bytes[index + 1]);
                let lo = hex_value(bytes[index + 2]);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    output.push((hi << 4) | lo);
                    changed = true;
                    index += 3;
                    continue;
                }
                // Like `decodeURIComponent`, a `%` that does not start a full escape makes
                // the whole value undecoded (only `+` still becomes a space).
                return replace_plus_with_space(value);
            }
            b'%' => return replace_plus_with_space(value),
            byte => {
                output.push(byte);
                index += 1;
            }
        }
    }

    if !changed {
        return value.to_owned();
    }

    match String::from_utf8(output) {
        Ok(decoded) => decoded,
        Err(_) => replace_plus_with_space(value),
    }
}

fn decode_scalar_latin1(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = String::with_capacity(bytes.len());
    let mut changed = false;
    let mut index = 0usize;

    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                output.push(' ');
                changed = true;
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hi = hex_value(bytes[index + 1]);
                let lo = hex_value(bytes[index + 2]);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    output.push(char::from((hi << 4) | lo));
                    changed = true;
                    index += 3;
                    continue;
                }
                output.push('%');
                index += 1;
            }
            byte => {
                output.push(char::from(byte));
                index += 1;
            }
        }
    }

    if changed { output } else { value.to_owned() }
}

/// The text Node `qs` keeps when `decodeURIComponent` rejects a component.
///
/// `qs` turns `%5B` and `%5D` into brackets before it splits the query, and `+` into a space
/// when it decodes, so those two edits survive a failed decode.
fn replace_plus_with_space(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = String::with_capacity(value.len());
    let mut start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        let replacement = match bytes[index] {
            b'+' => Some((1, ' ')),
            b'%' if index + 2 < bytes.len() && bytes[index + 1] == b'5' => match bytes[index + 2] {
                b'B' | b'b' => Some((3, '[')),
                b'D' | b'd' => Some((3, ']')),
                _ => None,
            },
            _ => None,
        };
        match replacement {
            Some((width, character)) => {
                output.push_str(&value[start..index]);
                output.push(character);
                index += width;
                start = index;
            }
            None => index += 1,
        }
    }
    output.push_str(&value[start..]);
    output
}

pub(super) fn decode_component(
    value: &str,
    charset: Charset,
    kind: DecodeKind,
    options: &DecodeOptions,
) -> String {
    match options.decoder() {
        Some(decoder) => decoder.decode(value, charset, kind),
        None => decode_scalar(value, charset),
    }
}

pub(super) fn interpret_numeric_entities_in_node(node: Node) -> Node {
    match node {
        Node::Value(Value::String(text)) => {
            Node::scalar(Value::String(interpret_numeric_entities(&text)))
        }
        Node::Array(items) => Node::array(
            items
                .into_vec()
                .into_iter()
                .map(interpret_numeric_entities_in_node)
                .collect(),
        ),
        other => other,
    }
}

/// The code point written for a numeric entity that is not a character.
const REPLACEMENT: char = '\u{FFFD}';

/// Reads `&#<digits>;` (or `&#x<hex digits>;`) at `index` and returns its value and the index
/// after the `;`. The value saturates just above `char::MAX`, so a very long digit run is
/// read in linear time without overflow and still compares as out of range.
fn parse_numeric_entity(bytes: &[u8], index: usize) -> Option<(u32, usize)> {
    if bytes.get(index) != Some(&b'&') || bytes.get(index + 1) != Some(&b'#') {
        return None;
    }
    let mut scan = index + 2;
    let radix = if matches!(bytes.get(scan), Some(b'x' | b'X')) {
        scan += 1;
        16
    } else {
        10
    };
    let first_digit = scan;
    let mut value = 0u32;
    while let Some(digit) = bytes
        .get(scan)
        .and_then(|byte| char::from(*byte).to_digit(radix))
    {
        value = value
            .saturating_mul(radix)
            .saturating_add(digit)
            .min(u32::from(char::MAX) + 1);
        scan += 1;
    }
    (scan > first_digit && bytes.get(scan) == Some(&b';')).then_some((value, scan + 1))
}

/// Decodes `&#N;` entities the way Node `qs` does for `interpretNumericEntities`:
///
/// - a value above U+10FFFF, or a surrogate half with no partner, is U+FFFD;
/// - a high surrogate entity directly followed by a low surrogate entity is one code point
///   (older ISO-8859-1 output wrote an astral character as two entities);
/// - hexadecimal `&#xN;` is read as well, with the same rules.
pub(super) fn interpret_numeric_entities(input: &str) -> String {
    if !input.contains("&#") {
        return input.to_owned();
    }

    let bytes = input.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut copied = 0usize;
    let mut index = 0usize;

    while index < bytes.len() {
        let Some((value, mut end)) = parse_numeric_entity(bytes, index) else {
            index += 1;
            continue;
        };

        let decoded = if (0xD800..=0xDFFF).contains(&value) {
            let low = (value <= 0xDBFF)
                .then(|| parse_numeric_entity(bytes, end))
                .flatten()
                .filter(|(next, _)| (0xDC00..=0xDFFF).contains(next));
            match low {
                Some((next, next_end)) => {
                    end = next_end;
                    char::from_u32(0x1_0000 + ((value - 0xD800) << 10) + (next - 0xDC00))
                }
                None => None,
            }
        } else {
            char::from_u32(value)
        };

        output.push_str(&input[copied..index]);
        output.push(decoded.unwrap_or(REPLACEMENT));
        index = end;
        copied = end;
    }

    output.push_str(&input[copied..]);
    output
}
