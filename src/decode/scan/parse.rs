//! Scan entrypoints that choose the appropriate raw parsing strategy.

use crate::error::DecodeError;
use crate::options::{Charset, DecodeOptions, Delimiter};

use super::super::accumulate::{
    process_query_part_custom, process_query_part_default, process_scanned_part_custom,
    process_scanned_part_default, process_scanned_part_default_accumulator,
};
use super::super::flat::{DefaultAccumulator, FlatValues, ParsedInput};
use super::metadata::{ScannedPart, charset_sentinel};
use super::parts::{
    estimate_part_capacity, scan_default_parts_by_byte_delimiter, scan_string_parts,
};

pub(in crate::decode) fn parse_query_string_values(
    input: &str,
    options: &DecodeOptions,
) -> Result<ParsedInput, DecodeError> {
    let input = if options.ignore_query_prefix {
        input.strip_prefix('?').unwrap_or(input)
    } else {
        input
    };

    if splits_through_encoded_brackets(input, options) {
        return parse_normalized_query_string_values(input, options);
    }

    match options.delimiter() {
        Delimiter::String(text) => parse_string_query_string_values(input, text, options),
        Delimiter::Regex(regex) => parse_regex_query_string_values(input, regex, options),
    }
}

/// Node `qs` writes `%5B` and `%5D` as brackets before it splits the input, so a delimiter such
/// as `[` also matches the encoded bracket. Only a delimiter that can see a bracket, or one of the
/// characters that spell an encoded bracket, needs that treatment.
fn splits_through_encoded_brackets(input: &str, options: &DecodeOptions) -> bool {
    let affected = match options.delimiter() {
        Delimiter::String(text) => text
            .bytes()
            .any(|byte| matches!(byte, b'[' | b']' | b'%' | b'5' | b'B' | b'b' | b'D' | b'd')),
        Delimiter::Regex(_) => true,
    };
    affected && contains_encoded_bracket(input.as_bytes())
}

fn contains_encoded_bracket(bytes: &[u8]) -> bool {
    bytes.windows(3).any(|window| {
        window[0] == b'%' && window[1] == b'5' && matches!(window[2], b'B' | b'b' | b'D' | b'd')
    })
}

fn normalize_encoded_brackets(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut start = 0usize;
    let mut index = 0usize;
    while index + 3 <= bytes.len() {
        if bytes[index] == b'%' && bytes[index + 1] == b'5' {
            let bracket = match bytes[index + 2] {
                b'B' | b'b' => Some('['),
                b'D' | b'd' => Some(']'),
                _ => None,
            };
            if let Some(bracket) = bracket {
                output.push_str(&input[start..index]);
                output.push(bracket);
                index += 3;
                start = index;
                continue;
            }
        }
        index += 1;
    }
    output.push_str(&input[start..]);
    output
}

fn split_all_parts<'a>(
    input: &'a str,
    options: &DecodeOptions,
) -> Result<Vec<&'a str>, DecodeError> {
    match options.delimiter() {
        Delimiter::String(text) if text.is_empty() => Err(DecodeError::EmptyDelimiter),
        Delimiter::String(text) => Ok(input.split(text.as_str()).collect()),
        Delimiter::Regex(regex) => Ok(regex.split(input).collect()),
    }
}

/// Splits the bracket-normalized input the way Node `qs` does. The key/value split of each part
/// still has to know whether the *raw* part holds a literal `]=`.
fn parse_normalized_query_string_values(
    input: &str,
    options: &DecodeOptions,
) -> Result<ParsedInput, DecodeError> {
    let normalized = normalize_encoded_brackets(input);
    let parts = split_all_parts(&normalized, options)?;
    let raw_parts = split_all_parts(input, options)?;
    let same_shape = raw_parts.len() == parts.len();

    let effective_charset = if options.charset_sentinel {
        parts
            .iter()
            .filter(|part| !part.is_empty())
            .find_map(|part| charset_sentinel(part))
            .unwrap_or(options.charset)
    } else {
        options.charset
    };

    let mut values = FlatValues::parsed();
    let mut token_count = 0usize;
    let mut has_any_structured_syntax = false;
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        let literal_bracket_equals = !same_shape || raw_parts[index].contains("]=");
        let scanned = ScannedPart::with_literal_bracket_equals(part, literal_bracket_equals);
        if options.decoder().is_none() {
            process_scanned_part_default(
                scanned,
                effective_charset,
                options,
                &mut values,
                &mut token_count,
                &mut has_any_structured_syntax,
            )?;
        } else {
            process_scanned_part_custom(
                scanned,
                effective_charset,
                options,
                &mut values,
                &mut token_count,
                &mut has_any_structured_syntax,
            )?;
        }
    }

    Ok(ParsedInput {
        values,
        has_any_structured_syntax,
    })
}

fn parse_string_query_string_values(
    input: &str,
    delimiter: &str,
    options: &DecodeOptions,
) -> Result<ParsedInput, DecodeError> {
    if options.decoder().is_none() {
        let effective_charset = detect_charset_sentinel_in_input(input, options)?;
        let mut values = if delimiter.len() == 1 {
            DefaultAccumulator::direct_with_capacity(estimate_part_capacity(
                input,
                delimiter.as_bytes()[0],
                options.parameter_limit,
            ))
        } else {
            DefaultAccumulator::direct()
        };
        let mut token_count = 0usize;
        let mut has_any_structured_syntax = false;

        if delimiter.len() == 1 {
            scan_default_parts_by_byte_delimiter(
                input,
                delimiter.as_bytes()[0],
                effective_charset,
                options,
                &mut values,
                &mut token_count,
                &mut has_any_structured_syntax,
            )?;
        } else {
            scan_string_parts(input, delimiter, |part| {
                process_scanned_part_default_accumulator(
                    part,
                    effective_charset,
                    options,
                    &mut values,
                    &mut token_count,
                    &mut has_any_structured_syntax,
                )
            })?;
        }

        return Ok(ParsedInput {
            values: values.into_flat_values(),
            has_any_structured_syntax,
        });
    }

    let effective_charset = detect_charset_sentinel_in_input(input, options)?;
    let mut values = FlatValues::parsed();
    let mut token_count = 0usize;
    let mut has_any_structured_syntax = false;
    scan_string_parts(input, delimiter, |part| {
        process_scanned_part_custom(
            part,
            effective_charset,
            options,
            &mut values,
            &mut token_count,
            &mut has_any_structured_syntax,
        )
    })?;

    Ok(ParsedInput {
        values,
        has_any_structured_syntax,
    })
}

fn parse_regex_query_string_values(
    input: &str,
    regex: &regex::Regex,
    options: &DecodeOptions,
) -> Result<ParsedInput, DecodeError> {
    let effective_charset = detect_charset_sentinel_in_input(input, options)?;
    let mut values = FlatValues::parsed();
    let mut token_count = 0usize;
    let mut has_any_structured_syntax = false;

    if options.decoder().is_none() {
        for part in regex.split(input).filter(|part| !part.is_empty()) {
            process_query_part_default(
                part,
                effective_charset,
                options,
                &mut values,
                &mut token_count,
                &mut has_any_structured_syntax,
            )?;
        }
    } else {
        for part in regex.split(input).filter(|part| !part.is_empty()) {
            process_query_part_custom(
                part,
                effective_charset,
                options,
                &mut values,
                &mut token_count,
                &mut has_any_structured_syntax,
            )?;
        }
    }

    Ok(ParsedInput {
        values,
        has_any_structured_syntax,
    })
}

fn detect_charset_sentinel_in_input(
    input: &str,
    options: &DecodeOptions,
) -> Result<Charset, DecodeError> {
    if !options.charset_sentinel {
        return Ok(options.charset);
    }

    match options.delimiter() {
        Delimiter::String(text) => {
            Ok(find_charset_sentinel_in_string_parts(input, text)?.unwrap_or(options.charset))
        }
        Delimiter::Regex(regex) => Ok(regex
            .split(input)
            .filter(|part| !part.is_empty())
            .find_map(charset_sentinel)
            .unwrap_or(options.charset)),
    }
}

fn find_charset_sentinel_in_string_parts(
    input: &str,
    delimiter: &str,
) -> Result<Option<Charset>, DecodeError> {
    if delimiter.is_empty() {
        return Err(DecodeError::EmptyDelimiter);
    }

    if delimiter.len() == 1 {
        let delimiter = delimiter.as_bytes()[0];
        let mut start = 0usize;
        let bytes = input.as_bytes();

        for (index, byte) in bytes.iter().enumerate() {
            if *byte != delimiter {
                continue;
            }

            if index > start {
                let sentinel = ScannedPart::new(&input[start..index]).sentinel_charset;
                if sentinel.is_some() {
                    return Ok(sentinel);
                }
            }
            start = index + 1;
        }

        if start < input.len() {
            return Ok(ScannedPart::new(&input[start..]).sentinel_charset);
        }

        return Ok(None);
    }

    let mut start = 0usize;
    while start <= input.len() {
        let next = input[start..].find(delimiter);
        let end = next.map_or(input.len(), |index| start + index);

        if end > start {
            let sentinel = ScannedPart::new(&input[start..end]).sentinel_charset;
            if sentinel.is_some() {
                return Ok(sentinel);
            }
        }

        let Some(_) = next else {
            break;
        };
        start = end + delimiter.len();
    }

    Ok(None)
}
