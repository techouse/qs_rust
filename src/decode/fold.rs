//! Arrival-order folding for paired plain and trailing-`[]` spellings.
//!
//! Ports upstream Node `qs` commit `0ca5fa89e37c973dfbabb3697bd01b8f9cd25b30`
//! (post-v6.17.2). Unlike JavaScript, Rust maps treat `"__proto__"` and keys
//! containing `"__proto__"` as ordinary data, so Node's JS-only prototype
//! substring exclusion is omitted.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::error::DecodeError;
use crate::internal::node::Node;
use crate::options::DecodeOptions;
use crate::value::Value;

use super::accumulate::combine_with_limit;
use super::flat::{FlatValues, ParsedFlatValue};
use super::keys::split_key_into_segments;

/// Per-query scan counters and optional arrival log threaded through the
/// flat query-string scanner.
pub(in crate::decode) struct ScanTracker {
    pub(in crate::decode) token_count: usize,
    pub(in crate::decode) has_any_structured_syntax: bool,
    pub(in crate::decode) fold_log: Option<BracketSpellingLog>,
}

impl ScanTracker {
    pub(in crate::decode) fn new(track_fold: bool) -> Self {
        Self {
            token_count: 0,
            has_any_structured_syntax: false,
            fold_log: track_fold.then(BracketSpellingLog::new),
        }
    }
}

/// Arrival-order log of canonical decoded `(key, pre_overflow_value)` entries
/// captured while scanning a query string with `Duplicates::Combine` and
/// `parse_lists == true`.
pub(in crate::decode) struct BracketSpellingLog {
    entries: Vec<(String, ParsedFlatValue)>,
    has_bracket_key: bool,
    has_pair: bool,
}

impl BracketSpellingLog {
    pub(in crate::decode) fn new() -> Self {
        Self {
            entries: Vec::new(),
            has_bracket_key: false,
            has_pair: false,
        }
    }

    pub(in crate::decode) fn record(&mut self, key: String, value: ParsedFlatValue) {
        self.entries.push((key, value));
    }

    pub(in crate::decode) fn note_last_new_key(&mut self, contains_key: impl FnOnce(&str) -> bool) {
        if self.has_pair {
            return;
        }
        let (key, _) = self
            .entries
            .last()
            .expect("note_last_new_key must be called right after record");
        if let Some(base) = key.strip_suffix("[]") {
            self.has_bracket_key = true;
            self.has_pair = contains_key(base);
        } else if self.has_bracket_key {
            let mut bracket = String::with_capacity(key.len() + 2);
            bracket.push_str(key);
            bracket.push_str("[]");
            self.has_pair = contains_key(&bracket);
        }
    }

    pub(in crate::decode) fn has_pair(&self) -> bool {
        self.has_pair
    }
}

struct KeyTreeNode {
    ends: usize,
    passes: usize,
    next: HashMap<String, usize>,
}

fn is_bracketed_ascii_digits(segment: &str) -> bool {
    segment
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .is_some_and(|inner| !inner.is_empty() && inner.bytes().all(|byte| byte.is_ascii_digit()))
}

fn is_empty_list_sentinel(value: &ParsedFlatValue, options: &DecodeOptions) -> bool {
    if !options.allow_empty_lists {
        return false;
    }
    match value {
        ParsedFlatValue::Concrete(Value::String(text))
        | ParsedFlatValue::Parsed {
            node: Node::Value(Value::String(text)),
            ..
        } => text.is_empty(),
        ParsedFlatValue::Concrete(Value::Null)
        | ParsedFlatValue::Parsed {
            node: Node::Value(Value::Null),
            ..
        } => options.strict_null_handling,
        _ => false,
    }
}

/// Rebuilds eligible paired plain and trailing-`[]` spellings in arrival order
/// under whichever spelling appeared first, preserving linear $O(n)$ cost via
/// an iterative arena-indexed trie and a single-pass ordered map rebuild.
pub(in crate::decode) fn fold_bracket_spellings(
    values: &mut FlatValues,
    log: BracketSpellingLog,
    options: &DecodeOptions,
) -> Result<(), DecodeError> {
    let entries = values.ensure_parsed();
    let mut bases = Vec::new();
    for key in entries.keys() {
        if let Some(base) = key.strip_suffix("[]")
            && !base.is_empty()
            && !base.ends_with("[]")
            && entries.contains_key(base)
        {
            bases.push(base.to_owned());
        }
    }
    if bases.is_empty() {
        return Ok(());
    }

    let mut segments_of: HashMap<String, Vec<String>> = HashMap::with_capacity(entries.len());
    let mut trie = vec![KeyTreeNode {
        ends: 0,
        passes: 0,
        next: HashMap::new(),
    }];

    for key in entries.keys() {
        let Ok(segments) =
            split_key_into_segments(key, options.allow_dots, options.depth, options.strict_depth)
        else {
            // `strict_depth` errored here; leave `values` untouched so the
            // structured key pass reports the error in original key order.
            return Ok(());
        };
        let mut node_idx = 0usize;
        for seg in &segments {
            let next_idx = if let Some(&existing) = trie[node_idx].next.get(seg.as_str()) {
                existing
            } else {
                let new_idx = trie.len();
                trie.push(KeyTreeNode {
                    ends: 0,
                    passes: 0,
                    next: HashMap::new(),
                });
                trie[node_idx].next.insert(seg.clone(), new_idx);
                new_idx
            };
            node_idx = next_idx;
            trie[node_idx].passes += 1;
        }
        trie[node_idx].ends += 1;
        segments_of.insert(key.clone(), segments);
    }

    let mut vals_by_group: HashMap<String, Vec<ParsedFlatValue>> = HashMap::new();
    for base in bases {
        let bracket_key = format!("{base}[]");
        let base_segments = &segments_of[&base];
        let bracket_segments = &segments_of[&bracket_key];
        let mut foldable = bracket_segments.len() == base_segments.len() + 1
            && bracket_segments.last().map(String::as_str) == Some("[]")
            && !is_bracketed_ascii_digits(
                base_segments
                    .last()
                    .expect("non-empty base key always produces at least one segment"),
            );
        let mut node_idx = 0usize;
        if foldable {
            for (index, seg) in base_segments.iter().enumerate() {
                if seg == "[]" || (index > 0 && trie[node_idx].ends != 0) {
                    foldable = false;
                    break;
                }
                node_idx = trie[node_idx].next[seg.as_str()];
            }
        }
        if foldable
            && trie[node_idx].passes == 2
            && !is_empty_list_sentinel(&entries[&bracket_key], options)
        {
            vals_by_group.insert(base, Vec::new());
        }
    }
    if vals_by_group.is_empty() {
        return Ok(());
    }

    let mut first_by_group: Vec<(String, String)> = Vec::with_capacity(vals_by_group.len());
    for (entry_key, entry_value) in log.entries {
        let group = entry_key.strip_suffix("[]").unwrap_or(&entry_key);
        let Some(group_vals) = vals_by_group.get_mut(group) else {
            continue;
        };
        if group_vals.is_empty() {
            first_by_group.push((group.to_owned(), entry_key));
        }
        group_vals.push(entry_value);
    }

    let mut replacements: HashMap<String, ParsedFlatValue> =
        HashMap::with_capacity(first_by_group.len());
    let mut removed: HashSet<String> = HashSet::with_capacity(first_by_group.len());

    for (group, survivor) in first_by_group {
        let mut vals = vals_by_group
            .remove(&group)
            .expect("folded group must exist in vals_by_group")
            .into_iter();
        let mut folded = vals
            .next()
            .expect("folded group must have at least two entries")
            .into_node();
        for next_val in vals {
            folded = combine_with_limit(folded, next_val.into_node(), options)?;
        }
        let other_key = if survivor == group {
            format!("{group}[]")
        } else {
            group
        };
        replacements.insert(survivor, ParsedFlatValue::parsed(folded, true));
        removed.insert(other_key);
    }

    // Single-pass O(n) rebuild preserves each survivor's original position while
    // omitting removed companion spellings without O(k^2) `shift_remove`.
    let old_entries = std::mem::take(entries);
    let mut rebuilt = IndexMap::with_capacity(old_entries.len().saturating_sub(removed.len()));
    for (key, value) in old_entries {
        if removed.contains(&key) {
            continue;
        }
        if let Some(folded) = replacements.remove(&key) {
            rebuilt.insert(key, folded);
        } else {
            rebuilt.insert(key, value);
        }
    }
    *entries = rebuilt;

    Ok(())
}
