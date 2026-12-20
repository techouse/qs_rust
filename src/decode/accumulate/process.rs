//! Part-processing orchestration for flat decode accumulation.

use indexmap::map::Entry;

use crate::error::DecodeError;
use crate::internal::overflow::list_limit_overflow;
use crate::options::{Charset, DecodeKind, DecodeOptions, Duplicates};

use super::super::flat::{
    DefaultAccumulator, DefaultStorageMode, DirectInsertOutcome, FlatValues, ParsedFlatValue,
    value_list_length_for_combine,
};
use super::super::fold::ScanTracker;
use super::super::keys::key_might_be_structured;
use super::super::scalar::{decode_component, decode_scalar_with_known_flags};
use super::super::scan::ScannedPart;
use super::build::{
    DirectBuiltValue, build_custom_value, build_default_value, build_direct_value,
    build_plain_value,
};
use super::combine::try_combine_direct_values;
use super::insert::{
    insert_default_value_with_duplicates, insert_occupied_value_with_duplicates, insert_value,
    insert_value_with_duplicates,
};

pub(in crate::decode) fn process_query_part_default(
    part: &str,
    effective_charset: Charset,
    options: &DecodeOptions,
    values: &mut FlatValues,
    tracker: &mut ScanTracker,
) -> Result<(), DecodeError> {
    process_scanned_part_default_with_mode(
        ScannedPart::new(part),
        effective_charset,
        options,
        values,
        tracker,
        DefaultStorageMode::ForceParsed,
    )
}

pub(in crate::decode) fn process_query_part_custom(
    part: &str,
    effective_charset: Charset,
    options: &DecodeOptions,
    values: &mut FlatValues,
    tracker: &mut ScanTracker,
) -> Result<(), DecodeError> {
    process_scanned_part_custom(
        ScannedPart::new(part),
        effective_charset,
        options,
        values,
        tracker,
    )
}

pub(in crate::decode) fn process_scanned_part_default(
    part: ScannedPart<'_>,
    effective_charset: Charset,
    options: &DecodeOptions,
    values: &mut FlatValues,
    tracker: &mut ScanTracker,
) -> Result<(), DecodeError> {
    process_scanned_part_default_with_mode(
        part,
        effective_charset,
        options,
        values,
        tracker,
        DefaultStorageMode::ForceParsed,
    )
}

pub(in crate::decode) fn process_scanned_part_default_accumulator(
    part: ScannedPart<'_>,
    effective_charset: Charset,
    options: &DecodeOptions,
    values: &mut DefaultAccumulator,
    tracker: &mut ScanTracker,
) -> Result<(), DecodeError> {
    if !advance_token_count(&mut tracker.token_count, options)?
        || (options.charset_sentinel && part.is_charset_sentinel)
    {
        return Ok(());
    }

    let (raw_key, raw_value) = part.raw_parts();
    let decoded_key = if part.key_has_escape_or_plus {
        decode_scalar_with_known_flags(raw_key, effective_charset, true)
    } else {
        raw_key.to_owned()
    };
    let decoded_key = single_spelling_for_dot_escapes(decoded_key, options);
    if decoded_key.is_empty() {
        return Ok(());
    }
    update_structured_syntax_flag(
        part,
        &decoded_key,
        options,
        &mut tracker.has_any_structured_syntax,
    );
    let duplicates = effective_duplicates_for_part(part, options);

    match values {
        DefaultAccumulator::Direct(_) => {
            let mut was_vacant = false;
            let action = {
                let DefaultAccumulator::Direct(entries) = values else {
                    unreachable!("direct accumulator should still be direct")
                };

                match entries.entry(decoded_key) {
                    Entry::Vacant(entry) => {
                        let built = build_direct_value(
                            raw_value,
                            part,
                            effective_charset,
                            options,
                            0,
                            tracker
                                .fold_log
                                .as_mut()
                                .map(|log| (entry.key().as_str(), log)),
                        )?;
                        was_vacant = true;
                        match built {
                            DirectBuiltValue::Concrete(value) => {
                                entry.insert(value);
                                DirectInsertOutcome::Done
                            }
                            DirectBuiltValue::Promote(value) => {
                                DirectInsertOutcome::PromoteInsert {
                                    key: entry.key().clone(),
                                    value,
                                    via_duplicates: false,
                                }
                            }
                        }
                    }
                    Entry::Occupied(mut entry) => match duplicates {
                        Duplicates::First => {
                            validate_incoming_comma_limit(part.value_comma_count, options)?;
                            DirectInsertOutcome::Done
                        }
                        Duplicates::Last => {
                            match build_direct_value(
                                raw_value,
                                part,
                                effective_charset,
                                options,
                                0,
                                None,
                            )? {
                                DirectBuiltValue::Concrete(value) => {
                                    *entry.get_mut() = value;
                                    DirectInsertOutcome::Done
                                }
                                DirectBuiltValue::Promote(value) => {
                                    DirectInsertOutcome::PromoteInsert {
                                        key: entry.key().clone(),
                                        value,
                                        via_duplicates: true,
                                    }
                                }
                            }
                        }
                        Duplicates::Combine => {
                            let current_length = value_list_length_for_combine(entry.get());
                            match build_direct_value(
                                raw_value,
                                part,
                                effective_charset,
                                options,
                                current_length,
                                tracker
                                    .fold_log
                                    .as_mut()
                                    .map(|log| (entry.key().as_str(), log)),
                            )? {
                                DirectBuiltValue::Concrete(value) => {
                                    if try_combine_direct_values(entry.get_mut(), &value, options)?
                                    {
                                        DirectInsertOutcome::Done
                                    } else {
                                        DirectInsertOutcome::PromoteInsert {
                                            key: entry.key().clone(),
                                            value: ParsedFlatValue::concrete(value),
                                            via_duplicates: true,
                                        }
                                    }
                                }
                                DirectBuiltValue::Promote(value) => {
                                    DirectInsertOutcome::PromoteInsert {
                                        key: entry.key().clone(),
                                        value,
                                        via_duplicates: true,
                                    }
                                }
                            }
                        }
                    },
                }
            };

            match action {
                DirectInsertOutcome::Done => {}
                DirectInsertOutcome::PromoteInsert {
                    key,
                    value,
                    via_duplicates,
                } => {
                    let entries = values.ensure_parsed();
                    if via_duplicates {
                        insert_value_with_duplicates(
                            entries.entry(key),
                            value,
                            options,
                            duplicates,
                        )?;
                    } else {
                        entries.insert(key, value);
                    }
                }
            }
            if was_vacant && let Some(log) = tracker.fold_log.as_mut() {
                log.note_last_new_key(|key| values.contains_key(key));
            }
            Ok(())
        }
        DefaultAccumulator::Parsed(entries) => {
            let was_vacant = !entries.contains_key(&decoded_key);
            let current_length = if matches!(duplicates, Duplicates::Combine) {
                entries
                    .get(&decoded_key)
                    .map_or(0, ParsedFlatValue::list_length_for_combine)
            } else {
                0
            };
            let value = build_default_value(
                raw_value,
                part,
                effective_charset,
                options,
                current_length,
                DefaultStorageMode::PreferConcrete,
                tracker
                    .fold_log
                    .as_mut()
                    .map(|log| (decoded_key.as_str(), log)),
            )?;
            insert_value_with_duplicates(entries.entry(decoded_key), value, options, duplicates)?;
            if was_vacant && let Some(log) = tracker.fold_log.as_mut() {
                log.note_last_new_key(|key| entries.contains_key(key));
            }
            Ok(())
        }
    }
}

pub(in crate::decode) fn process_plain_part_default(
    part: &str,
    split_pos: Option<usize>,
    options: &DecodeOptions,
    values: &mut DefaultAccumulator,
    tracker: &mut ScanTracker,
) -> Result<(), DecodeError> {
    if !advance_token_count(&mut tracker.token_count, options)? {
        return Ok(());
    }

    let (raw_key, raw_value) = match split_pos {
        Some(pos) => (&part[..pos], Some(&part[pos + 1..])),
        None => (part, None),
    };

    if options.charset_sentinel && raw_key.eq_ignore_ascii_case("utf8") {
        return Ok(());
    }

    if raw_key.is_empty() {
        return Ok(());
    }

    let decoded_key = raw_key.to_owned();

    match values {
        DefaultAccumulator::Direct(_) => {
            let mut was_vacant = false;
            let action = {
                let DefaultAccumulator::Direct(entries) = values else {
                    unreachable!("direct accumulator should still be direct")
                };

                match entries.entry(decoded_key) {
                    Entry::Vacant(entry) => {
                        let value = build_plain_value(raw_value, options);
                        if let Some(log) = tracker.fold_log.as_mut() {
                            log.record(
                                entry.key().clone(),
                                ParsedFlatValue::concrete(value.clone()),
                            );
                        }
                        entry.insert(value);
                        was_vacant = true;
                        DirectInsertOutcome::Done
                    }
                    Entry::Occupied(mut entry) => match options.duplicates {
                        Duplicates::First => {
                            validate_incoming_comma_limit_str(raw_value, options)?;
                            DirectInsertOutcome::Done
                        }
                        Duplicates::Last => {
                            *entry.get_mut() = build_plain_value(raw_value, options);
                            DirectInsertOutcome::Done
                        }
                        Duplicates::Combine => {
                            let value = build_plain_value(raw_value, options);
                            if let Some(log) = tracker.fold_log.as_mut() {
                                log.record(
                                    entry.key().clone(),
                                    ParsedFlatValue::concrete(value.clone()),
                                );
                            }
                            if try_combine_direct_values(entry.get_mut(), &value, options)? {
                                DirectInsertOutcome::Done
                            } else {
                                DirectInsertOutcome::PromoteInsert {
                                    key: entry.key().clone(),
                                    value: ParsedFlatValue::concrete(value),
                                    via_duplicates: true,
                                }
                            }
                        }
                    },
                }
            };

            match action {
                DirectInsertOutcome::Done => {}
                DirectInsertOutcome::PromoteInsert {
                    key,
                    value,
                    via_duplicates,
                } => {
                    let entries = values.ensure_parsed();
                    if via_duplicates {
                        insert_value(entries.entry(key), value, options)?;
                    } else {
                        entries.insert(key, value);
                    }
                }
            }
            if was_vacant && let Some(log) = tracker.fold_log.as_mut() {
                log.note_last_new_key(|key| values.contains_key(key));
            }
            Ok(())
        }
        DefaultAccumulator::Parsed(entries) => {
            if matches!(options.duplicates, Duplicates::First) && entries.contains_key(&decoded_key)
            {
                validate_incoming_comma_limit_str(raw_value, options)?;
                return Ok(());
            }
            let was_vacant = !entries.contains_key(&decoded_key);
            let value = build_plain_value(raw_value, options);
            if let Some(log) = tracker.fold_log.as_mut() {
                log.record(
                    decoded_key.clone(),
                    ParsedFlatValue::concrete(value.clone()),
                );
            }
            insert_value(
                entries.entry(decoded_key),
                ParsedFlatValue::concrete(value),
                options,
            )?;
            if was_vacant && let Some(log) = tracker.fold_log.as_mut() {
                log.note_last_new_key(|key| entries.contains_key(key));
            }
            Ok(())
        }
    }
}

fn process_scanned_part_default_with_mode(
    part: ScannedPart<'_>,
    effective_charset: Charset,
    options: &DecodeOptions,
    values: &mut FlatValues,
    tracker: &mut ScanTracker,
    mode: DefaultStorageMode,
) -> Result<(), DecodeError> {
    if !advance_token_count(&mut tracker.token_count, options)?
        || (options.charset_sentinel && part.is_charset_sentinel)
    {
        return Ok(());
    }

    let (raw_key, raw_value) = part.raw_parts();
    let decoded_key = if part.key_has_escape_or_plus {
        decode_scalar_with_known_flags(raw_key, effective_charset, true)
    } else {
        raw_key.to_owned()
    };
    let decoded_key = single_spelling_for_dot_escapes(decoded_key, options);
    if decoded_key.is_empty() {
        return Ok(());
    }
    update_structured_syntax_flag(
        part,
        &decoded_key,
        options,
        &mut tracker.has_any_structured_syntax,
    );
    let duplicates = effective_duplicates_for_part(part, options);

    if matches!(mode, DefaultStorageMode::PreferConcrete)
        && matches!(values, FlatValues::Concrete(_))
    {
        let mut was_vacant = false;
        let (key, value, via_duplicates) = {
            let FlatValues::Concrete(entries) = values else {
                unreachable!("prefer-concrete fast path should start on concrete storage")
            };

            match entries.entry(decoded_key) {
                Entry::Vacant(entry) => {
                    let value = build_default_value(
                        raw_value,
                        part,
                        effective_charset,
                        options,
                        0,
                        mode,
                        tracker
                            .fold_log
                            .as_mut()
                            .map(|log| (entry.key().as_str(), log)),
                    )?;
                    was_vacant = true;
                    match value {
                        ParsedFlatValue::Concrete(value) => {
                            entry.insert(value);
                            if let Some(log) = tracker.fold_log.as_mut() {
                                log.note_last_new_key(|key| entries.contains_key(key));
                            }
                            return Ok(());
                        }
                        parsed => (entry.key().clone(), parsed, false),
                    }
                }
                Entry::Occupied(mut entry) => match duplicates {
                    Duplicates::First => {
                        validate_incoming_comma_limit(part.value_comma_count, options)?;
                        return Ok(());
                    }
                    Duplicates::Last => {
                        let value = build_default_value(
                            raw_value,
                            part,
                            effective_charset,
                            options,
                            0,
                            mode,
                            None,
                        )?;
                        match value {
                            ParsedFlatValue::Concrete(value) => {
                                *entry.get_mut() = value;
                                return Ok(());
                            }
                            parsed => (entry.key().clone(), parsed, true),
                        }
                    }
                    Duplicates::Combine => {
                        let current_length = value_list_length_for_combine(entry.get());
                        let value = build_default_value(
                            raw_value,
                            part,
                            effective_charset,
                            options,
                            current_length,
                            mode,
                            tracker
                                .fold_log
                                .as_mut()
                                .map(|log| (entry.key().as_str(), log)),
                        )?;
                        (entry.key().clone(), value, true)
                    }
                },
            }
        };

        let entries = values.ensure_parsed();
        if via_duplicates {
            insert_value_with_duplicates(entries.entry(key), value, options, duplicates)?;
        } else {
            entries.insert(key, value);
        }
        if was_vacant && let Some(log) = tracker.fold_log.as_mut() {
            log.note_last_new_key(|key| entries.contains_key(key));
        }
        return Ok(());
    }

    let was_vacant = !values.contains_key(&decoded_key);
    let current_length = if matches!(duplicates, Duplicates::Combine) {
        values.get_list_length_for_combine(&decoded_key)
    } else {
        0
    };
    let value = build_default_value(
        raw_value,
        part,
        effective_charset,
        options,
        current_length,
        mode,
        tracker
            .fold_log
            .as_mut()
            .map(|log| (decoded_key.as_str(), log)),
    )?;
    insert_default_value_with_duplicates(values, decoded_key, value, options, duplicates)?;
    if was_vacant && let Some(log) = tracker.fold_log.as_mut() {
        log.note_last_new_key(|key| values.contains_key(key));
    }

    Ok(())
}

pub(in crate::decode) fn process_scanned_part_custom(
    part: ScannedPart<'_>,
    effective_charset: Charset,
    options: &DecodeOptions,
    values: &mut FlatValues,
    tracker: &mut ScanTracker,
) -> Result<(), DecodeError> {
    if !advance_token_count(&mut tracker.token_count, options)?
        || (options.charset_sentinel && part.is_charset_sentinel)
    {
        return Ok(());
    }

    let (raw_key, raw_value) = part.raw_parts();
    let decoded_key = decode_component(raw_key, effective_charset, DecodeKind::Key, options);
    let decoded_key = single_spelling_for_dot_escapes(decoded_key, options);
    if decoded_key.is_empty() {
        return Ok(());
    }
    if !tracker.has_any_structured_syntax && key_might_be_structured(&decoded_key, options) {
        tracker.has_any_structured_syntax = true;
    }
    let duplicates = effective_duplicates_for_part(part, options);

    let mut was_vacant = false;
    match values.ensure_parsed().entry(decoded_key) {
        Entry::Occupied(mut entry) => {
            if matches!(duplicates, Duplicates::First) {
                validate_incoming_comma_limit(part.value_comma_count, options)?;
                return Ok(());
            }

            let current_length = if matches!(duplicates, Duplicates::Combine) {
                entry.get().list_length_for_combine()
            } else {
                0
            };
            let value = build_custom_value(
                raw_value,
                part,
                effective_charset,
                options,
                current_length,
                tracker
                    .fold_log
                    .as_mut()
                    .map(|log| (entry.key().as_str(), log)),
            )?;
            insert_occupied_value_with_duplicates(&mut entry, value, options, duplicates)?;
        }
        Entry::Vacant(entry) => {
            let value = build_custom_value(
                raw_value,
                part,
                effective_charset,
                options,
                0,
                tracker
                    .fold_log
                    .as_mut()
                    .map(|log| (entry.key().as_str(), log)),
            )?;
            entry.insert(value);
            was_vacant = true;
        }
    }
    if was_vacant && let Some(log) = tracker.fold_log.as_mut() {
        log.note_last_new_key(|key| values.contains_key(key));
    }

    Ok(())
}

/// With `decode_dot_in_keys`, `%2e` and `%2E` in a decoded key spell the same dot, so they are
/// the same key for `duplicates`; give them one spelling, as Node `qs` does.
fn single_spelling_for_dot_escapes(key: String, options: &DecodeOptions) -> String {
    if options.decode_dot_in_keys && key.contains("%2e") {
        key.replace("%2e", "%2E")
    } else {
        key
    }
}

fn validate_incoming_comma_limit(
    value_comma_count: usize,
    options: &DecodeOptions,
) -> Result<(), DecodeError> {
    if options.comma && options.throw_on_limit_exceeded && value_comma_count > 0 {
        list_limit_overflow((value_comma_count as u64).saturating_add(1), options)?;
    }
    Ok(())
}

fn validate_incoming_comma_limit_str(
    raw_value: Option<&str>,
    options: &DecodeOptions,
) -> Result<(), DecodeError> {
    if !options.comma || !options.throw_on_limit_exceeded {
        return Ok(());
    }
    let Some(value) = raw_value else {
        return Ok(());
    };
    if value.is_empty() {
        return Ok(());
    }
    let mut comma_count = 0u64;
    for byte in value.bytes() {
        if byte == b',' {
            comma_count = comma_count.saturating_add(1);
            if comma_count >= options.list_limit as u64 {
                return Err(DecodeError::ListLimitExceeded {
                    limit: options.list_limit,
                });
            }
        }
    }
    Ok(())
}

fn effective_duplicates_for_part(part: ScannedPart<'_>, options: &DecodeOptions) -> Duplicates {
    if part.has_bracket_suffix_assignment {
        Duplicates::Combine
    } else {
        options.duplicates
    }
}

fn advance_token_count(
    token_count: &mut usize,
    options: &DecodeOptions,
) -> Result<bool, DecodeError> {
    *token_count += 1;
    if options.throw_on_limit_exceeded && *token_count > options.parameter_limit {
        return Err(DecodeError::ParameterLimitExceeded {
            limit: options.parameter_limit,
        });
    }
    Ok(*token_count <= options.parameter_limit)
}

fn update_structured_syntax_flag(
    part: ScannedPart<'_>,
    decoded_key: &str,
    options: &DecodeOptions,
    has_any_structured_syntax: &mut bool,
) {
    if *has_any_structured_syntax {
        return;
    }

    if part.key_has_open_bracket || (options.allow_dots && part.key_has_dot) {
        *has_any_structured_syntax = true;
        return;
    }

    if part.key_has_percent {
        *has_any_structured_syntax = key_might_be_structured(decoded_key, options);
    }
}

#[cfg(test)]
mod tests;
