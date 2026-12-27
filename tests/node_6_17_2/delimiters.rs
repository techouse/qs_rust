use qs_rust::{Charset, DecodeOptions, Delimiter, decode};
use serde_json::json;

use crate::helpers::assert_decodes;

/// A regex delimiter that can match the empty string. JavaScript `String.prototype.split` never
/// splits on an empty match at the start of the current part or at the end of the input, so such
/// a match adds no empty part at either end and takes no slot from `parameterLimit`. Empty fields
/// between two consuming matches still count. Expectations come from `qs@6.17.2` with the same
/// RegExp as `delimiter`.
mod zero_width_regex_delimiters {
    use super::*;
    use qs_rust::DecodeError;

    fn options(pattern: &str, limit: usize, strict: bool) -> DecodeOptions {
        DecodeOptions::new()
            .with_delimiter(Delimiter::Regex(regex::Regex::new(pattern).unwrap()))
            .with_parameter_limit(limit)
            .with_throw_on_limit_exceeded(strict)
    }

    #[track_caller]
    fn assert_limit_exceeded(query: &str, options: &DecodeOptions, limit: usize) {
        match decode(query, options) {
            Err(DecodeError::ParameterLimitExceeded { limit: actual }) => {
                assert_eq!(actual, limit, "decode({query:?})");
            }
            other => panic!("decode({query:?}) should exceed the limit, got {other:?}"),
        }
    }

    #[test]
    fn a_leading_zero_width_match_takes_no_slot() {
        let both = json!({"a": "1", "b": "2"});
        assert_decodes("a=1&b=2", &options("^|&", 2, true), both.clone());
        assert_decodes("a=1&b=2", &options("^|&", 2, false), both);
        assert_decodes("a=1&b=2", &options("^|&", 1, false), json!({"a": "1"}));
        assert_limit_exceeded("a=1&b=2", &options("^|&", 1, true), 1);
    }

    #[test]
    fn a_trailing_zero_width_match_takes_no_slot() {
        assert_decodes(
            "a=1&b=2",
            &options("&|$", 2, true),
            json!({"a": "1", "b": "2"}),
        );
        assert_decodes("a=1&b=2", &options("&|$", 1, false), json!({"a": "1"}));
        assert_limit_exceeded("a=1&b=2", &options("&|$", 1, true), 1);
    }

    #[test]
    fn an_alternation_anchored_at_both_ends_takes_no_slot() {
        let both = json!({"a": "1", "b": "2"});
        assert_decodes("a=1&b=2", &options("^|&|$", 2, true), both.clone());
        assert_decodes("a=1&b=2", &options("^|&|$", 1, false), json!({"a": "1"}));
        assert_limit_exceeded("a=1&b=2", &options("^|&|$", 1, true), 1);
        // A consuming match at either end still leaves a genuine empty field.
        assert_decodes("a=1&b=2&", &options("^|&|$", 3, true), both.clone());
        // At the start the first alternative wins: `^` is rejected as an empty match, so the
        // leading `&` stays in the first part, as in JavaScript.
        let leading = json!({"&a": "1", "b": "2"});
        assert_decodes("&a=1&b=2", &options("^|&|$", 3, true), leading.clone());
        assert_decodes("&a=1&b=2", &options("^|&|$", 2, true), leading);
    }

    #[test]
    fn an_empty_pattern_splits_between_characters_only() {
        assert_decodes("ab", &options("(?:)", 1, false), json!({"a": ""}));
        assert_decodes("ab", &options("(?:)", 2, true), json!({"a": "", "b": ""}));
        assert_limit_exceeded("ab", &options("(?:)", 1, true), 1);
        assert_decodes("a", &options("(?:)", 1, true), json!({"a": ""}));
    }

    #[test]
    fn empty_fields_between_consuming_matches_still_count() {
        let both = json!({"a": "1", "b": "2"});
        assert_decodes("a=1&&b=2", &options("[&]", 2, false), json!({"a": "1"}));
        assert_limit_exceeded("a=1&&b=2", &options("[&]", 2, true), 2);
        assert_decodes("a=1&&b=2", &options("[&]", 3, true), both.clone());
        assert_decodes("a=1&&b=2", &options("^|&", 3, true), both.clone());
        assert_limit_exceeded("a=1&&b=2", &options("^|&", 2, true), 2);
        assert_decodes("a=1&&b=2&&", &options("^|&|$", 5, true), both.clone());
        assert_limit_exceeded("a=1&&b=2&&", &options("^|&|$", 4, true), 4);
        assert_decodes("a=1;;b=2", &options("^|;|$", 3, true), both);
    }

    #[test]
    fn a_leading_zero_width_match_does_not_displace_the_charset_sentinel() {
        // The sentinel is the second real part. Counting a synthetic leading part would push it
        // past the limit and decode `a` as UTF-8 instead of ISO-8859-1.
        for strict in [false, true] {
            assert_decodes(
                "a=%C3%A9&utf8=%26%2310003%3B",
                &options("^|&", 2, strict).with_charset_sentinel(true),
                json!({"a": "Ã©"}),
            );
        }
        assert_decodes(
            "a=%C3%A9&utf8=%26%2310003%3B",
            &options("&|$", 2, true).with_charset_sentinel(true),
            json!({"a": "Ã©"}),
        );
        assert_decodes(
            "utf8=%26%2310003%3B&a=%C3%A9",
            &options("^|&|$", 2, true).with_charset_sentinel(true),
            json!({"a": "Ã©"}),
        );
        // The other direction: a UTF-8 sentinel selects UTF-8 over an ISO-8859-1 default, so
        // `%E9` is not a valid sequence and stays escaped.
        assert_decodes(
            "a=%E9&utf8=%E2%9C%93",
            &options("^|&", 2, false)
                .with_charset_sentinel(true)
                .with_charset(Charset::Iso88591),
            json!({"a": "%E9"}),
        );
    }

    #[test]
    fn zero_width_matches_fall_on_character_boundaries_in_multibyte_input() {
        assert_decodes("é€", &options("(?:)", 2, true), json!({"é": "", "€": ""}));
        assert_decodes("é€", &options("(?:)", 1, false), json!({"é": ""}));
        assert_limit_exceeded("é€", &options("(?:)", 1, true), 1);
        assert_decodes(
            "ä=ö&ü=ß",
            &options("^|&", 2, true),
            json!({"ä": "ö", "ü": "ß"}),
        );
        assert_decodes("ä=ö&ü=ß", &options("&|$", 1, false), json!({"ä": "ö"}));
    }

    #[test]
    fn raw_and_bracket_normalized_splits_stay_aligned() {
        assert_decodes(
            "a%5Bb%5D=1&c%5B%5D=2",
            &options("^|&", 2, true),
            json!({"a": {"b": "1"}, "c": ["2"]}),
        );
        assert_decodes(
            "a%5Bb%5D=1&c%5B%5D=2",
            &options("^|&", 1, false),
            json!({"a": {"b": "1"}}),
        );
        // Only the raw part's literal `]=` moves the key end past the first `=`.
        let expected = json!({"a=b]": "c", "d": {"e": "f"}});
        assert_decodes(
            "a=b]=c&d%5Be%5D=f",
            &options("^|&", 2, true),
            expected.clone(),
        );
        assert_decodes("a=b]=c&d%5Be%5D=f", &options("&|$", 2, true), expected);
        assert_decodes(
            "x=%5D=y&a[b]=c]=d",
            &options("^|&|$", 2, true),
            json!({"x": "]=y", "a": {"b": "c]=d"}}),
        );
    }

    #[test]
    fn string_delimiters_and_consuming_regexes_are_unchanged() {
        let string = |text: &str, limit, strict| {
            DecodeOptions::new()
                .with_delimiter(Delimiter::String(text.to_owned()))
                .with_parameter_limit(limit)
                .with_throw_on_limit_exceeded(strict)
        };
        let both = json!({"a": "1", "b": "2"});
        assert_decodes("a=1&b=2", &string("&", 2, true), both.clone());
        assert_limit_exceeded("a=1&&b=2", &string("&", 2, true), 2);
        assert_decodes("a=1&&b=2", &string("&", 2, false), json!({"a": "1"}));
        assert_decodes("a=1;b=2;", &string("; ", 5, true), json!({"a": "1;b=2;"}));
        assert_limit_exceeded("a=1;b=2;", &string(";", 2, true), 2);
        assert_decodes("a=1;b=2;", &string(";", 3, true), both.clone());
        assert_decodes("a=1;b=2", &string(";", 1, false), json!({"a": "1"}));
        assert_decodes("a=1&b=2", &options("&", 2, true), both);
        assert_decodes("a=1&b=2", &options("&", 1, false), json!({"a": "1"}));
    }
}
