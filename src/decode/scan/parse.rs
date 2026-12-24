//! Scan entrypoints that choose the appropriate raw parsing strategy.

use crate::error::DecodeError;
use crate::options::{DecodeOptions, Delimiter, Duplicates};

use super::super::accumulate::{
    process_query_part_custom, process_query_part_default, process_scanned_part_custom,
    process_scanned_part_default, process_scanned_part_default_accumulator,
};
use super::super::flat::{DefaultAccumulator, FlatValues, ParsedInput};
use super::super::fold::{ScanTracker, fold_bracket_spellings};
use super::metadata::ScannedPart;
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

    // Keep the common literal-delimiter path allocation-free. Count empty parts too,
    // and reject an excess before invoking user callbacks or interpreting any values.
    if let Delimiter::String(delimiter) = options.delimiter() {
        if delimiter.is_empty() {
            return Err(DecodeError::EmptyDelimiter);
        }
        if !splits_through_encoded_brackets(input, options) {
            let limit = options.parameter_limit;
            let prefix = if limit > input.len() || has_fewer_delimiters(input, delimiter, limit) {
                input
            } else if let Some((end, _)) = input.match_indices(delimiter.as_str()).nth(limit - 1) {
                if options.throw_on_limit_exceeded {
                    return Err(DecodeError::ParameterLimitExceeded { limit });
                }
                &input[..end]
            } else {
                input
            };
            return parse_string_query_string_values(prefix, delimiter, options);
        }
    }
    parse_bounded_parts(input, options)
}

/// Whether `delimiter` is one byte that occurs fewer than `limit` times. That is the usual case,
/// and counting settles it far more cheaply than walking the matches. The count stops within one
/// chunk of reaching the limit, however long the input is. A longer delimiter is left to the walk.
fn has_fewer_delimiters(input: &str, delimiter: &str, limit: usize) -> bool {
    let &[byte] = delimiter.as_bytes() else {
        return false;
    };
    let mut count = 0;
    // A chunk of 255 bytes holds at most 255 matches, so it can be counted in a `u8`, which the
    // compiler turns into much faster code than a `usize` count.
    input.as_bytes().chunks(usize::from(u8::MAX)).all(|chunk| {
        count += usize::from(
            chunk
                .iter()
                .map(|&found| u8::from(found == byte))
                .sum::<u8>(),
        );
        count < limit
    })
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

fn should_track_bracket_folding(input: &str, options: &DecodeOptions) -> bool {
    options.duplicates == Duplicates::Combine
        && options.parse_lists
        && (options.decoder().is_some()
            // One byte is much quicker to look for than a pair, and most queries have neither.
            || (input.as_bytes().contains(&b'[') && input.contains("[]"))
            || (input.as_bytes().contains(&b'%') && contains_encoded_bracket(input.as_bytes())))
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

fn split_parts<'a>(
    input: &'a str,
    delimiter: &'a Delimiter,
) -> Box<dyn Iterator<Item = &'a str> + 'a> {
    match delimiter {
        Delimiter::String(text) => Box::new(input.split(text.as_str())),
        Delimiter::Regex(regex) => Box::new(js_regex_split(input, regex)),
    }
}

/// Handles zero-width boundary matches like JavaScript `String.prototype.split` with a RegExp: an
/// empty match at the start of the current part or at the end of the input is not a split point,
/// so a delimiter that can match the empty string (`^|&`, `&|$`, `(?:)`) adds no empty part at
/// either end and takes no slot from `parameter_limit`. A consuming match splits wherever it falls,
/// so empty fields between two consuming matches (`a=1&&b=2` with `[&]`) or after a trailing one
/// (`a=1&`) are kept. One pass over the matches, no allocation, and lazy, so `take` stops the
/// search. Capture groups are not spliced into the parts, unlike JavaScript.
fn js_regex_split<'a>(
    input: &'a str,
    regex: &'a regex::Regex,
) -> impl Iterator<Item = &'a str> + 'a {
    let mut matches = regex.find_iter(input);
    let mut start = 0usize;
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        for found in matches.by_ref() {
            if found.start() >= input.len() {
                break;
            }
            if found.end() == start {
                continue;
            }
            let part = &input[start..found.start()];
            start = found.end();
            return Some(part);
        }
        done = true;
        Some(&input[start..])
    })
}

/// Match delimiters on the bracket-normalized text, but retain raw callback slices.
/// Node compares raw and normalized part counts *after* applying the split limit.
fn parse_bounded_parts(input: &str, options: &DecodeOptions) -> Result<ParsedInput, DecodeError> {
    let normalized =
        splits_through_encoded_brackets(input, options).then(|| normalize_encoded_brackets(input));
    let text = normalized.as_deref().unwrap_or(input);
    let limit = options.parameter_limit;
    let split_limit = limit.saturating_add(usize::from(options.throw_on_limit_exceeded));
    let parts: Vec<_> = split_parts(text, options.delimiter())
        .take(split_limit)
        .collect();
    if parts.len() > limit {
        return Err(DecodeError::ParameterLimitExceeded { limit });
    }

    let literal_equals = normalized.as_ref().map(|_| {
        split_parts(input, options.delimiter())
            .take(split_limit)
            .map(|part| part.contains("]="))
            .collect::<Vec<_>>()
    });
    let sentinel = options
        .charset_sentinel
        .then(|| parts.iter().position(|part| part.starts_with("utf8=")))
        .flatten();
    let effective_charset = sentinel
        .and_then(|index| ScannedPart::new(parts[index]).sentinel_charset)
        .unwrap_or(options.charset);
    // Only the first literal utf8= part is the sentinel. Later occurrences are data.
    let without_sentinel;
    let options = if options.charset_sentinel {
        without_sentinel = options.clone().with_charset_sentinel(false);
        &without_sentinel
    } else {
        options
    };

    let mut values = FlatValues::parsed();
    let mut tracker = ScanTracker::new(should_track_bracket_folding(input, options));
    // Split slices arrive in order. Advance across each raw byte at most once, including
    // any encoded brackets consumed by the delimiter. No per-escape index is needed.
    let mut raw_position = 0;
    let mut normalized_position = 0;
    let mut raw_offset = |end| {
        while normalized_position < end {
            let bytes = &input.as_bytes()[raw_position..];
            raw_position += if matches!(bytes, [b'%', b'5', b'B' | b'b' | b'D' | b'd', ..]) {
                3
            } else {
                1
            };
            normalized_position += 1;
        }
        raw_position
    };
    for (index, &part) in parts.iter().enumerate() {
        if part.is_empty() || sentinel == Some(index) {
            continue;
        }
        if let Some(raw) = &literal_equals {
            let literal = raw.len() != parts.len() || raw[index];
            let part = if options.decoder().is_some() {
                // Each normalized bracket before a boundary replaced three ASCII bytes by one.
                let start = part.as_ptr() as usize - text.as_ptr() as usize;
                &input[raw_offset(start)..raw_offset(start + part.len())]
            } else {
                part
            };
            let scanned = ScannedPart::with_literal_bracket_equals(part, literal);
            let process = if options.decoder().is_none() {
                process_scanned_part_default
            } else {
                process_scanned_part_custom
            };
            process(
                scanned,
                effective_charset,
                options,
                &mut values,
                &mut tracker,
            )?;
        } else {
            let process = if options.decoder().is_none() {
                process_query_part_default
            } else {
                process_query_part_custom
            };
            process(part, effective_charset, options, &mut values, &mut tracker)?;
        }
    }
    if let Some(log) = tracker.fold_log
        && log.has_pair()
    {
        fold_bracket_spellings(&mut values, log, options)?;
    }
    Ok(ParsedInput {
        values,
        has_any_structured_syntax: tracker.has_any_structured_syntax,
    })
}

fn parse_string_query_string_values(
    input: &str,
    delimiter: &str,
    options: &DecodeOptions,
) -> Result<ParsedInput, DecodeError> {
    // The prefix has already been limited. Scan the two sides of the first sentinel
    // directly (excluding the sentinel and its adjacent delimiter), keeping the byte
    // scanner and its flat accumulator for ordinary queries.
    let mut segments = [input, ""];
    let mut effective_charset = options.charset;
    let without_sentinel;
    let options = if options.charset_sentinel {
        if let Some(part) = input
            .split(delimiter)
            .find(|part| part.starts_with("utf8="))
        {
            effective_charset = ScannedPart::new(part)
                .sentinel_charset
                .unwrap_or(options.charset);
            let start = part.as_ptr() as usize - input.as_ptr() as usize;
            let before = start
                .checked_sub(delimiter.len())
                .map_or("", |end| &input[..end]);
            let after = input
                .get(start + part.len() + delimiter.len()..)
                .unwrap_or("");
            segments = [before, after];
        }
        without_sentinel = options.clone().with_charset_sentinel(false);
        &without_sentinel
    } else {
        options
    };
    let mut tracker = ScanTracker::new(should_track_bracket_folding(input, options));
    let segments = segments.into_iter().filter(|s| !s.is_empty());
    if options.decoder().is_none() {
        let mut values = if delimiter.len() == 1 {
            DefaultAccumulator::direct_with_capacity(estimate_part_capacity(
                input,
                delimiter.as_bytes()[0],
                options.parameter_limit,
            ))
        } else {
            DefaultAccumulator::direct()
        };
        for input in segments {
            if delimiter.len() == 1 {
                scan_default_parts_by_byte_delimiter(
                    input,
                    delimiter.as_bytes()[0],
                    effective_charset,
                    options,
                    &mut values,
                    &mut tracker,
                )?;
            } else {
                scan_string_parts(input, delimiter, |part| {
                    process_scanned_part_default_accumulator(
                        part,
                        effective_charset,
                        options,
                        &mut values,
                        &mut tracker,
                    )
                })?;
            }
        }
        let mut flat_values = values.into_flat_values();
        if let Some(log) = tracker.fold_log
            && log.has_pair()
        {
            fold_bracket_spellings(&mut flat_values, log, options)?;
        }
        return Ok(ParsedInput {
            values: flat_values,
            has_any_structured_syntax: tracker.has_any_structured_syntax,
        });
    }

    let mut values = FlatValues::parsed();
    for input in segments {
        scan_string_parts(input, delimiter, |part| {
            process_scanned_part_custom(part, effective_charset, options, &mut values, &mut tracker)
        })?;
    }
    if let Some(log) = tracker.fold_log
        && log.has_pair()
    {
        fold_bracket_spellings(&mut values, log, options)?;
    }
    Ok(ParsedInput {
        values,
        has_any_structured_syntax: tracker.has_any_structured_syntax,
    })
}
