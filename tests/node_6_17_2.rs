//! Regression tests for the behaviour of Node `qs` 6.17.2.
//!
//! Every expectation was recorded from `qs@6.17.2` itself, so none of these tests needs Node at
//! run time. The Node-backed parity suites cover the same ground against the installed fixture.

use std::sync::{Arc, Mutex};

use qs_rust::{
    Charset, DecodeDecoder, DecodeOptions, Delimiter, Duplicates, EncodeFilter, EncodeOptions,
    EncodeToken, EncodeTokenEncoder, FilterResult, Format, FunctionFilter, ListFormat, Value,
    WhitelistSelector, decode, decode_pairs, encode,
};
use serde_json::{Value as Json, json};

fn to_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(flag) => Json::Bool(*flag),
        Value::I64(number) => json!(number),
        Value::U64(number) => json!(number),
        Value::F64(number) => json!(number),
        Value::String(text) => Json::String(text.clone()),
        Value::Array(items) => Json::Array(items.iter().map(to_json).collect()),
        Value::Object(entries) => Json::Object(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), to_json(value)))
                .collect(),
        ),
        other => Json::String(format!("{other:?}")),
    }
}

#[track_caller]
fn assert_decodes(query: &str, options: &DecodeOptions, expected: Json) {
    let actual = decode(query, options)
        .unwrap_or_else(|error| panic!("decode({query:?}) failed unexpectedly: {error:?}"));
    assert_eq!(
        to_json(&Value::Object(actual)),
        expected,
        "decode({query:?})"
    );
}

fn to_value(json: &Json) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(flag) => Value::Bool(*flag),
        Json::Number(number) => number.as_i64().map_or_else(
            || Value::F64(number.as_f64().expect("a finite number")),
            Value::I64,
        ),
        Json::String(text) => Value::String(text.clone()),
        Json::Array(items) => Value::Array(items.iter().map(to_value).collect()),
        Json::Object(entries) => Value::Object(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), to_value(value)))
                .collect(),
        ),
    }
}

#[track_caller]
fn assert_encodes(value: Json, options: &EncodeOptions, expected: &str) {
    let actual = encode(&to_value(&value), options)
        .unwrap_or_else(|error| panic!("encode({value}) failed unexpectedly: {error:?}"));
    assert_eq!(actual, expected, "encode({value})");
}

#[track_caller]
fn assert_list_limit_error(query: &str, options: &DecodeOptions) {
    match decode(query, options) {
        Err(error) => assert!(
            error.is_list_limit_exceeded(),
            "decode({query:?}) failed with {error:?}"
        ),
        Ok(value) => panic!("decode({query:?}) should exceed the list limit, got {value:?}"),
    }
}

mod malformed_escapes {
    use super::*;

    #[test]
    fn a_malformed_percent_escape_leaves_the_whole_value_undecoded() {
        let options = DecodeOptions::new();
        assert_decodes("a=%20%", &options, json!({ "a": "%20%" }));
        assert_decodes("a=%20%zz", &options, json!({ "a": "%20%zz" }));
        assert_decodes("a=%4", &options, json!({ "a": "%4" }));
        assert_decodes("a=%C3%A9%", &options, json!({ "a": "%C3%A9%" }));
        assert_decodes("a=b+c%", &options, json!({ "a": "b c%" }));
        assert_decodes("%zz=1", &options, json!({ "%zz": "1" }));
    }

    #[test]
    fn well_formed_escapes_still_decode() {
        let options = DecodeOptions::new();
        assert_decodes("a=%20%C3%A9", &options, json!({ "a": " é" }));
        // invalid UTF-8 was already left undecoded
        assert_decodes("a=%FF%20", &options, json!({ "a": "%FF%20" }));
    }

    #[test]
    fn latin1_decoding_keeps_decoding_the_escapes_it_can() {
        let options = DecodeOptions::new().with_charset(Charset::Iso88591);
        assert_decodes("a=%20%zz%E9", &options, json!({ "a": " %zzé" }));
    }
}

mod key_value_split {
    use super::*;

    #[test]
    fn encoded_brackets_after_the_first_equals_stay_in_the_value() {
        let options = DecodeOptions::new();
        assert_decodes("q=%5B1%5D=2", &options, json!({ "q": "[1]=2" }));
        assert_decodes(
            "role=guest%5Bx%5Dy%5D=z",
            &options,
            json!({ "role": "guest[x]y]=z" }),
        );
        assert_decodes(
            "role=guest%5D=admin",
            &options,
            json!({ "role": "guest]=admin" }),
        );
        assert_decodes("q=x%5B%5D=1", &options, json!({ "q": "x[]=1" }));
        assert_decodes(
            "next=/search?filter%5Bname%5D=x",
            &options,
            json!({ "next": "/search?filter[name]=x" }),
        );
        assert_decodes(
            "a=%5Bx%5D=1&b=%5By%5D=2",
            &options,
            json!({ "a": "[x]=1", "b": "[y]=2" }),
        );
    }

    #[test]
    fn a_bracket_group_that_opens_before_the_first_equals_ends_the_key_at_its_close() {
        let options = DecodeOptions::new();
        assert_decodes("a[>=]=23", &options, json!({ "a": { ">=": "23" } }));
        assert_decodes("a%5B>=%5D=23", &options, json!({ "a": { ">=": "23" } }));
        assert_decodes("a[<=>]==23", &options, json!({ "a": { "<=>": "=23" } }));
        assert_decodes("a[==]=23", &options, json!({ "a": { "==": "23" } }));
        assert_decodes("a[b=c]=d", &options, json!({ "a": { "b=c": "d" } }));
        assert_decodes("a%5Bb=c%5D=d", &options, json!({ "a": { "b=c": "d" } }));
        assert_decodes("a[b]=c]=d", &options, json!({ "a": { "b": "c]=d" } }));
        assert_decodes("a[b]=c[d]=e", &options, json!({ "a": { "b": "c[d]=e" } }));
    }

    #[test]
    fn a_literal_bracket_equals_after_the_first_equals_still_moves_the_split() {
        let options = DecodeOptions::new();
        assert_decodes("a=b]=c", &options, json!({ "a=b]": "c" }));
        assert_decodes("a=b[c]=d", &options, json!({ "a=b": { "c": "d" } }));
        assert_decodes("a=%5Bx]=1", &options, json!({ "a=": { "x": "1" } }));
    }

    #[test]
    fn a_delimiter_that_matches_an_encoded_bracket_splits_there() {
        let options = DecodeOptions::new().with_delimiter(Delimiter::String("[".to_owned()));
        assert_decodes("a%5Bk=v]=w", &options, json!({ "a": "", "k=v]": "w" }));
        assert_decodes("a=1%5Bb=2", &options, json!({ "a": "1", "b": "2" }));
        let options = DecodeOptions::new().with_delimiter(Delimiter::String("]".to_owned()));
        assert_decodes("a=1%5Db=2", &options, json!({ "a": "1", "b": "2" }));
    }

    #[test]
    fn splitting_through_encoded_brackets_leaves_other_percent_5_escapes_alone() {
        let options = DecodeOptions::new().with_delimiter(Delimiter::String("[".to_owned()));
        assert_decodes("a=1%5Bb=%5A", &options, json!({ "a": "1", "b": "Z" }));
        assert_decodes("a=%5Z%5Bb=2", &options, json!({ "a": "%5Z", "b": "2" }));
    }

    #[test]
    fn a_failed_decode_still_turns_encoded_brackets_into_brackets() {
        let options = DecodeOptions::new();
        assert_decodes("a=%5Bx%5D%zz", &options, json!({ "a": "[x]%zz" }));
        assert_decodes("a=%FF%5b+x", &options, json!({ "a": "%FF[ x" }));
        assert_decodes("a%5Bb%5D%zz=1", &options, json!({ "a": { "b": "1" } }));
        assert_decodes("%5B%zz%5D=1", &options, json!({ "%zz": "1" }));
    }

    #[test]
    fn a_failed_decode_leaves_other_percent_5_escapes_as_written() {
        let options = DecodeOptions::new();
        assert_decodes("a=%5A%E0+x", &options, json!({ "a": "%5A%E0 x" }));
        assert_decodes("a=%5a%5b%zz", &options, json!({ "a": "%5a[%zz" }));
    }

    #[test]
    fn a_split_moved_to_a_later_bracket_equals_rescans_both_sides() {
        // Moving the split from the first `=` to the later `]=` puts bytes that were read as value into
        // the key, so `+`, `%` and `.` there must count as key syntax and the shorter value must be
        // scanned again for commas, escapes and numeric entities.
        let options = DecodeOptions::new();
        assert_decodes("a[b=c+d]=x", &options, json!({ "a": { "b=c d": "x" } }));
        assert_decodes("a[b=c%2Bd]=x", &options, json!({ "a": { "b=c+d": "x" } }));
        assert_decodes("a[b=c]=x+y", &options, json!({ "a": { "b=c": "x y" } }));
        assert_decodes("a[b=c]=x%20y", &options, json!({ "a": { "b=c": "x y" } }));

        let dots = DecodeOptions::new().with_allow_dots(true);
        assert_decodes("a.b[c=d]=x", &dots, json!({ "a": { "b": { "c=d": "x" } } }));
        assert_decodes("a.b=c]=x", &dots, json!({ "a": { "b=c": "x" } }));
        assert_decodes("a.b=c]=x", &options, json!({ "a.b=c]": "x" }));

        let comma = DecodeOptions::new().with_comma(true);
        assert_decodes("a[b=c]=x,y", &comma, json!({ "a": { "b=c": ["x", "y"] } }));
        assert_decodes("a[b=c]=x%2Cy", &comma, json!({ "a": { "b=c": "x,y" } }));

        let entities = DecodeOptions::new()
            .with_charset(Charset::Iso88591)
            .with_interpret_numeric_entities(true);
        assert_decodes(
            "a[b=c]=%26%239731%3B",
            &entities,
            json!({ "a": { "b=c": "\u{2603}" } }),
        );
    }
}

mod empty_bracket_keys {
    use super::*;

    #[test]
    fn a_bracket_key_without_a_value_combines_whatever_duplicates_says() {
        for duplicates in [Duplicates::First, Duplicates::Last] {
            let options = DecodeOptions::new().with_duplicates(duplicates);
            assert_decodes("b[]=1&b[]", &options, json!({ "b": ["1", ""] }));
            assert_decodes("[]=1&[]", &options, json!({ "0": "1", "1": "" }));
            assert_decodes("b%5B%5D=1&b%5B%5D", &options, json!({ "b": ["1", ""] }));
            assert_decodes("b[]&b[]=1", &options, json!({ "b": ["", "1"] }));
        }
        let strict_null = DecodeOptions::new()
            .with_duplicates(Duplicates::First)
            .with_strict_null_handling(true);
        assert_decodes("b[]=1&b[]", &strict_null, json!({ "b": ["1", null] }));
    }

    #[test]
    fn plain_keys_still_honour_duplicates() {
        let options = DecodeOptions::new().with_duplicates(Duplicates::First);
        assert_decodes("a=1&a", &options, json!({ "a": "1" }));
        let options = DecodeOptions::new().with_duplicates(Duplicates::Last);
        assert_decodes("a=1&a", &options, json!({ "a": "" }));
    }
}

mod dot_escape_duplicates {
    use super::*;

    fn dots() -> DecodeOptions {
        DecodeOptions::new().with_decode_dot_in_keys(true)
    }

    #[test]
    fn keys_that_differ_only_in_the_hex_case_of_a_decoded_dot_escape_are_one_key() {
        for (duplicates, expected) in [(Duplicates::Last, "y"), (Duplicates::First, "x")] {
            assert_decodes(
                "a%252eb=x&a%252Eb=y",
                &dots().with_duplicates(duplicates),
                json!({ "a.b": expected }),
            );
        }
        assert_decodes(
            "a%252eb&a%252Eb=y",
            &dots().with_duplicates(Duplicates::Last),
            json!({ "a.b": "y" }),
        );
        assert_decodes(
            "a.b%252ec=x&a.b%252Ec=y",
            &dots().with_duplicates(Duplicates::Last),
            json!({ "a": { "b.c": "y" } }),
        );
        assert_decodes(
            "a%2eb[c]=x&a%2Eb[c]=y",
            &dots().with_duplicates(Duplicates::First),
            json!({ "a": { "b": { "c": "x" } } }),
        );
    }

    #[test]
    fn combining_duplicates_sees_both_spellings_too() {
        assert_decodes("a%252eb=x&a%252Eb=y", &dots(), json!({ "a.b": ["x", "y"] }));
    }

    #[test]
    fn without_decode_dot_in_keys_the_spellings_stay_separate_keys() {
        let options = DecodeOptions::new().with_allow_dots(true);
        assert_decodes(
            "a%252eb=x&a%252Eb=y",
            &options,
            json!({ "a%2eb": "x", "a%2Eb": "y" }),
        );
    }
}

mod charset_sentinel {
    use super::*;

    #[test]
    fn the_sentinels_match_in_either_hex_case() {
        let options = DecodeOptions::new()
            .with_charset_sentinel(true)
            .with_charset(Charset::Iso88591);
        for sentinel in ["utf8=%e2%9c%93", "utf8=%E2%9C%93"] {
            assert_decodes(
                &format!("{sentinel}&a=%C3%B8"),
                &options,
                json!({ "a": "ø" }),
            );
        }
        let options = DecodeOptions::new().with_charset_sentinel(true);
        for sentinel in ["utf8=%26%2310003%3b", "utf8=%26%2310003%3B"] {
            assert_decodes(
                &format!("{sentinel}&a=%C3%B8"),
                &options,
                json!({ "a": "Ã¸" }),
            );
        }
    }
}

mod numeric_entities {
    use super::*;

    fn entities() -> DecodeOptions {
        DecodeOptions::new()
            .with_charset(Charset::Iso88591)
            .with_interpret_numeric_entities(true)
    }

    #[test]
    fn an_entity_above_the_code_point_range_is_the_replacement_character() {
        for entity in [
            "%26%231114112%3B",
            "%26%231114172%3B",
            "%26%234294967356%3B",
            "%26%2399999999999999999999%3B",
        ] {
            assert_decodes(
                &format!("foo={entity}"),
                &entities(),
                json!({ "foo": "\u{FFFD}" }),
            );
        }
    }

    #[test]
    fn a_very_long_digit_run_is_one_replacement_character() {
        let digits = "9".repeat(5000);
        assert_decodes(
            &format!("foo=a%26%23{digits}%3Bb"),
            &entities(),
            json!({ "foo": "a\u{FFFD}b" }),
        );
    }

    #[test]
    fn the_astral_range_still_decodes() {
        assert_decodes(
            "a=%26%2365536%3B&b=%26%23128512%3B&c=%26%231114111%3B&d=%26%2365535%3B",
            &entities(),
            json!({ "a": "\u{10000}", "b": "😀", "c": "\u{10FFFF}", "d": "\u{FFFF}" }),
        );
    }

    #[test]
    fn a_lone_surrogate_half_is_the_replacement_character() {
        let options = entities();
        for entity in [
            "%26%2355296%3B",
            "%26%2356319%3B",
            "%26%2356320%3B",
            "%26%2357343%3B",
        ] {
            assert_decodes(&format!("x={entity}"), &options, json!({ "x": "\u{FFFD}" }));
        }
        assert_decodes("x=a%26%2355357%3Bz", &options, json!({ "x": "a\u{FFFD}z" }));
        assert_decodes(
            "x=%26%2356832%3B%26%2355357%3B",
            &options,
            json!({ "x": "\u{FFFD}\u{FFFD}" }),
        );
        assert_decodes(
            "x=%26%2356320%3B%26%2356320%3B",
            &options,
            json!({ "x": "\u{FFFD}\u{FFFD}" }),
        );
        assert_decodes(
            "x=%26%2355357%3B%26%2355357%3B%26%2356832%3B",
            &options,
            json!({ "x": "\u{FFFD}😀" }),
        );
        assert_decodes(
            "x=%26%2355357%3B%26%2356832%3B%26%2356832%3B",
            &options,
            json!({ "x": "😀\u{FFFD}" }),
        );
        assert_decodes(
            "x=%26%2355357%3B%26%2365%3B",
            &options,
            json!({ "x": "\u{FFFD}A" }),
        );
        assert_decodes(
            "x=%26%2355357%3B%26%2356832%3B%26%2365%3B",
            &options,
            json!({ "x": "😀A" }),
        );
    }

    #[test]
    fn halves_in_separate_comma_separated_values_do_not_pair() {
        assert_decodes(
            "x=%26%2355357%3B,%26%2356832%3B",
            &entities().with_comma(true),
            json!({ "x": ["\u{FFFD}", "\u{FFFD}"] }),
        );
    }

    #[test]
    fn a_surrogate_pair_of_entities_decodes_wherever_it_appears() {
        let options = entities();
        assert_decodes(
            "foo=%26%2355357%3B%26%2356832%3B%26%2355357%3B%26%2356832%3B",
            &options,
            json!({ "foo": "😀😀" }),
        );
        assert_decodes(
            "foo=%26%2355357%3B%26%2356832%3Bx",
            &options,
            json!({ "foo": "😀x" }),
        );
        assert_decodes(
            "foo=x%26%2355357%3B%26%2356832%3B",
            &options,
            json!({ "foo": "x😀" }),
        );
        assert_decodes(
            "foo=a%26%2355357%3B%26%2356832%3Bb%26%2355296%3B%26%2357343%3Bc",
            &options,
            json!({ "foo": "a😀b\u{103FF}c" }),
        );
        assert_decodes(
            "x=%26%2356319%3B%26%2356320%3B",
            &options,
            json!({ "x": "\u{10FC00}" }),
        );
        assert_decodes(
            "foo=%26%2355357%3B%26%2356832%3B,%26%2355357%3B%26%2356832%3B",
            &options.with_comma(true),
            json!({ "foo": ["😀", "😀"] }),
        );
    }

    #[test]
    fn the_sentinel_that_selects_iso_8859_1_enables_the_same_rules() {
        assert_decodes(
            "utf8=%26%2310003%3B&x=%26%2355296%3B",
            &DecodeOptions::new()
                .with_charset_sentinel(true)
                .with_interpret_numeric_entities(true),
            json!({ "x": "\u{FFFD}" }),
        );
    }

    #[test]
    fn utf_8_still_leaves_entities_alone() {
        assert_decodes(
            "foo=%26%2355357%3B%26%231114112%3B",
            &DecodeOptions::new().with_interpret_numeric_entities(true),
            json!({ "foo": "&#55357;&#1114112;" }),
        );
    }
}

/// Merging after a list has grown past `arrayLimit`, plus the empty values and conflicts that
/// `merge` used to skip or mis-shape.
mod merging {
    use super::*;

    #[test]
    fn overflow_objects_keep_their_indices() {
        assert_decodes(
            "a[20]=x&a=y",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"20":"x","21":"y"}}),
        );
        assert_decodes(
            "a=y&a[20]=x",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"0":"y","20":"x"}}),
        );
        assert_decodes(
            "a=y&a[20]=x&a[]=z",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"0":"y","20":"x","21":"z"}}),
        );
        assert_decodes(
            "m=x&m[20]=y",
            &DecodeOptions::new().with_list_limit(5),
            json!({"m":{"0":"x","20":"y"}}),
        );
        assert_decodes(
            "m[20]=y&m=x",
            &DecodeOptions::new().with_list_limit(5),
            json!({"m":{"20":"y","21":"x"}}),
        );
        assert_decodes(
            "m=x&m[a]=1&m[20]=y",
            &DecodeOptions::new().with_list_limit(5),
            json!({"m":{"0":"x","1":{"a":"1"},"20":"y"}}),
        );
        assert_decodes(
            "a[6]=x&a[7]=y",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"6":"x","7":"y"}}),
        );
        assert_decodes(
            "a[6]=x&a[6]=y",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"6":["x","y"]}}),
        );
        assert_decodes(
            "a[6]=x&a[6][b]=y",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"6":"x","7":{"b":"y"}}}),
        );
    }

    #[test]
    fn lists_past_the_limit_merge_like_lists() {
        assert_decodes(
            "a[]=1&a[]=2&a[]=3&a[0]=z",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"1","1":"2","2":"3","3":"z"}}),
        );
        assert_decodes(
            "a[]=1&a[]=2&a[]=3&a[]=4&a[]=5",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"1","1":"2","2":"3","3":"4","4":"5"}}),
        );
        assert_decodes(
            "a[]=1&a[]=2&a[]=3&a[1][b]=z",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"1","1":"2","2":"3","3":{"b":"z"}}}),
        );
        assert_decodes(
            "a[0][b]=1&a[1][b]=2&a[2][b]=3&a[1][c]=z",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":{"b":"1"},"1":{"b":"2","c":"z"},"2":{"b":"3"}}}),
        );
        assert_decodes(
            "a[]=1&a[]=2&a[]=3&a[3]=z&a[3]=w",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"1","1":"2","2":"3","3":["z","w"]}}),
        );
        assert_decodes(
            "a=1&a=2&a=3&a[]=4",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"1","1":"2","2":"3","3":"4"}}),
        );
        assert_decodes(
            "a=1&a=2&a=3&a=4&a[]=5&a[]=6",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"1","1":"2","2":"3","3":"4","4":"5","5":"6"}}),
        );
        assert_decodes(
            "a[]=1&a[]=2&a[]=3&a[x]=y",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"1","1":"2","2":"3","x":"y"}}),
        );
        assert_decodes(
            "a[]=1&a[]=2&a[]=3&a[x]=y&a[0]=z",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":["1","z"],"1":"2","2":"3","x":"y"}}),
        );
    }

    #[test]
    fn plain_values_around_overflow() {
        assert_decodes(
            "a=x&a=y&a=z&a[]=w",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"x","1":"y","2":"z","3":"w"}}),
        );
        assert_decodes(
            "a[]=w&a=x&a=y&a=z",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"w","1":"x","2":"y","3":"z"}}),
        );
        // Upstream 0ca5fa89 folds plain and `[]` spellings in arrival order.
        assert_decodes(
            "a=x&a[]=y&a=z&a=w",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a":{"0":"x","1":"y","2":"z","3":"w"}}),
        );
        assert_decodes(
            "a=x&a=b,c,d",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":{"0":"x","1":"b","2":"c","3":"d"}}),
        );
        assert_decodes(
            "a=b,c,d&a=x",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":{"0":"b","1":"c","2":"d","3":"x"}}),
        );
        assert_decodes(
            "a=b,c,d&a=e,f,g",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":{"0":"b","1":"c","2":"d","3":"e","4":"f","5":"g"}}),
        );
        assert_decodes(
            "a=x&a[]=b,c,d",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":["x",["b","c","d"]]}),
        );
        assert_decodes(
            "a[]=b,c,d&a[]=e",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":[["b","c","d"],"e"]}),
        );
        assert_decodes(
            "a[]=b,c,d&a[]=e,f",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":[["b","c","d"],["e","f"]]}),
        );
        assert_decodes(
            "a=x&a[]=b,c,d&a[]=e",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":{"0":"x","1":["b","c","d"],"2":"e"}}),
        );
    }

    #[test]
    fn an_oversized_comma_group_spreads() {
        assert_decodes(
            "a[]=b,c,d,e",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":[["b","c","d","e"]]}),
        );
        assert_decodes(
            "a=b,c,d,e",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":{"0":"b","1":"c","2":"d","3":"e"}}),
        );
        assert_decodes(
            "a[]=x&a[]=b,c,d,e",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":["x",["b","c","d","e"]]}),
        );
        assert_decodes(
            "a[]=b,c,d,e&a[]=x",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":[["b","c","d","e"],"x"]}),
        );
        assert_decodes(
            "a=x&a=b,c,d,e&a=y",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":{"0":"x","1":"b","2":"c","3":"d","4":"e","5":"y"}}),
        );
        assert_decodes(
            "a[]=b,c,d&a[]=e,f,g",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":[["b","c","d"],["e","f","g"]]}),
        );
    }

    #[test]
    fn strict_merge_conflicts_append_in_either_order() {
        assert_decodes(
            "a=x&a[b]=1",
            &DecodeOptions::new(),
            json!({"a":["x",{"b":"1"}]}),
        );
        assert_decodes(
            "a[b]=1&a=x",
            &DecodeOptions::new(),
            json!({"a":[{"b":"1"},"x"]}),
        );
        assert_decodes(
            "a=x&a[b]=1&a=y",
            &DecodeOptions::new(),
            json!({"a":{"0":"x","1":"y","b":"1"}}),
        );
        assert_decodes(
            "a[b]=1&a=x&a=y",
            &DecodeOptions::new(),
            json!({"a":{"0":"x","1":"y","b":"1"}}),
        );
        assert_decodes(
            "a=x&a[b]=1&a[c]=2",
            &DecodeOptions::new(),
            json!({"a":{"0":"x","1":{"b":"1"},"c":"2"}}),
        );
        assert_decodes(
            "a=x&a[b]=1&a[]=y",
            &DecodeOptions::new(),
            json!({"a":["x",{"b":"1"},"y"]}),
        );
        assert_decodes(
            "a[b]=1&a=x&a[c]=2",
            &DecodeOptions::new(),
            json!({"a":{"0":{"b":"1"},"1":"x","c":"2"}}),
        );
        assert_decodes(
            "a=x&a[b]=1",
            &DecodeOptions::new().with_strict_merge(false),
            json!({"a":["x",{"b":"1"}]}),
        );
        assert_decodes(
            "a[b]=1&a=x",
            &DecodeOptions::new().with_strict_merge(false),
            json!({"a":{"b":"1","x":true}}),
        );
        assert_decodes(
            "a=x&a[b]=1&a=y",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
            json!({"a":{"0":"x","1":"y","b":"1"}}),
        );
        assert_decodes(
            "a=x&a[b]=1",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a":{"0":"x","1":{"b":"1"}}}),
        );
        assert_list_limit_error(
            "a=x&a[b]=1",
            &DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        );
    }

    #[test]
    fn empty_values_are_merged() {
        assert_decodes(
            "m[a]=1&m=",
            &DecodeOptions::new(),
            json!({"m":[{"a":"1"},""]}),
        );
        assert_decodes(
            "m=&m[a]=1",
            &DecodeOptions::new(),
            json!({"m":["",{"a":"1"}]}),
        );
        assert_decodes(
            "m[a]=1&m",
            &DecodeOptions::new().with_strict_null_handling(true),
            json!({"m":[{"a":"1"},null]}),
        );
        assert_decodes(
            "m[a]=1&m=&m[b]=2",
            &DecodeOptions::new(),
            json!({"m":{"0":{"a":"1"},"1":"","b":"2"}}),
        );
        assert_decodes(
            "m[a]=1&m=",
            &DecodeOptions::new().with_strict_merge(false),
            json!({"m":{"a":"1"}}),
        );
        assert_decodes(
            "m[a]=1&m",
            &DecodeOptions::new()
                .with_strict_merge(false)
                .with_strict_null_handling(true),
            json!({"m":{"a":"1"}}),
        );
        assert_decodes("m[]=1&m=", &DecodeOptions::new(), json!({"m":["1",""]}));
        assert_decodes("m=&m=", &DecodeOptions::new(), json!({"m":["",""]}));
        assert_decodes(
            "m=0&m[a]=1",
            &DecodeOptions::new(),
            json!({"m":["0",{"a":"1"}]}),
        );
        assert_decodes(
            "m[a]=1&m=0",
            &DecodeOptions::new().with_strict_merge(false),
            json!({"m":{"0":true,"a":"1"}}),
        );
        assert_decodes(
            "m[a]=1&m=x",
            &DecodeOptions::new().with_strict_merge(false),
            json!({"m":{"a":"1","x":true}}),
        );
        assert_decodes(
            "m[a]=1&m=",
            &DecodeOptions::new().with_strict_merge(false),
            json!({"m":{"a":"1"}}),
        );
    }

    #[test]
    fn sparse_elements_count_as_elements() {
        assert_decodes(
            "a=y&a[19]=x",
            &DecodeOptions::new().with_list_limit(3),
            json!({"a":{"0":"y","19":"x"}}),
        );
        assert_decodes(
            "a=y&a[19]=x",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"y","19":"x"}}),
        );
        assert_decodes(
            "a=y&a[1]=x",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
            json!({"a":["y","x"]}),
        );
        assert_decodes(
            "a=y&a[1]=x&a[2]=z",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"y","2":"x","3":"z"}}),
        );
        assert_list_limit_error(
            "a=y&a[1]=x&a[2]=z",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
        );
        assert_decodes(
            "a[2]=x&a[]=y&a[]=z",
            &DecodeOptions::new().with_list_limit(3),
            json!({"a":["y","z","x"]}),
        );
        assert_decodes(
            "a=v0&a[1]=v1&a[x]=v2&a[]=v3",
            &DecodeOptions::new(),
            json!({"a":{"0":["v0","v3"],"2":"v1","x":"v2"}}),
        );
    }

    #[test]
    fn a_scalar_before_an_overflow_object() {
        assert_decodes(
            "a=s&a[20]=x",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"0":"s","20":"x"}}),
        );
        assert_decodes(
            "a=s&a[]=1&a[]=2&a[]=3",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"s","1":"1","2":"2","3":"3"}}),
        );
        assert_decodes(
            "a=s&a=b,c,d",
            &DecodeOptions::new().with_list_limit(2).with_comma(true),
            json!({"a":{"0":"s","1":"b","2":"c","3":"d"}}),
        );
        assert_decodes(
            "a=s&a[20]=x&a[21]=y",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"0":"s","20":"x","21":"y"}}),
        );
        assert_decodes(
            "a=s&a[0]=w&a[20]=x",
            &DecodeOptions::new().with_list_limit(5),
            json!({"a":{"0":"s","1":"w","20":"x"}}),
        );
    }
}

/// Stringify: the comma format, unencoded text, Latin-1 and empty keys.
mod stringify {
    use super::*;

    #[test]
    fn comma_lists_encode_each_element_and_join_with_a_literal_comma() {
        assert_encodes(
            json!({"a":["b","c"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=b,c",
        );
        assert_encodes(
            json!({"a":["b c","d&e"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=b%20c,d%26e",
        );
        assert_encodes(
            json!({"a":["b","c"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode_values_only(true),
            "a=b,c",
        );
        assert_encodes(
            json!({"a":["b,c","d"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=b%2Cc,d",
        );
        assert_encodes(
            json!({"a":["é","😀"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=%C3%A9,%F0%9F%98%80",
        );
        assert_encodes(
            json!({"a":["b c","d"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_format(Format::Rfc1738),
            "a=b+c,d",
        );
        assert_encodes(
            json!({"a":["b c","d"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_format(Format::Whatwg),
            "a=b+c,d",
        );
        assert_encodes(
            json!({"a":["é","b c"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_charset(Charset::Iso88591),
            "a=%E9,b%20c",
        );
        assert_encodes(
            json!({"a":["😀","b"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_charset(Charset::Iso88591),
            "a=%26%23128512%3B,b",
        );
        assert_encodes(
            json!({"a":["b","c"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode(false),
            "a=b,c",
        );
        assert_encodes(
            json!({"a":["b c","d"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode(false)
                .with_format(Format::Rfc1738),
            "a=b c,d",
        );
        assert_encodes(
            json!({"a":[["b","c"],"d"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=b%2Cc,d",
        );
        assert_encodes(
            json!({"a":["b"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=b",
        );
        assert_encodes(
            json!({"a":["b"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_comma_round_trip(true),
            "a%5B%5D=b",
        );
        assert_encodes(
            json!({"a":["b","c"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_comma_round_trip(true),
            "a=b,c",
        );
        assert_encodes(
            json!({"a":["b","c"],"d":"e f"}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode_values_only(true),
            "a=b,c&d=e%20f",
        );
        assert_encodes(
            json!({"a b":["c d","e"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a%20b=c%20d,e",
        );
        assert_encodes(
            json!({"a b":["c d","e"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode_values_only(true),
            "a b=c%20d,e",
        );
        assert_encodes(
            json!({"a":[1,2.5,true]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=1,2.5,true",
        );
        assert_encodes(
            json!({"a":[{"x":1},"b"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=%5Bobject%20Object%5D,b",
        );
        assert_encodes(
            json!({"a":[null,"b"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=,b",
        );
        assert_encodes(
            json!({"a":["b",null]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=b,",
        );
        assert_encodes(
            json!({"a":[null,null]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=,",
        );
        assert_encodes(
            json!({"a":["","b"]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=,b",
        );
        assert_encodes(
            json!({"a":["",""]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=,",
        );
    }

    #[test]
    fn a_list_of_one_null_or_one_empty_string_differ() {
        assert_encodes(
            json!({"a":[null]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=",
        );
        assert_encodes(
            json!({"a":[""]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "a=",
        );
        assert_encodes(
            json!({"a":[null]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_strict_null_handling(true),
            "a",
        );
        assert_encodes(
            json!({"a":[""]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_strict_null_handling(true),
            "a=",
        );
        assert_encodes(
            json!({"a":[null]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_skip_nulls(true),
            "",
        );
        assert_encodes(
            json!({"a":[""]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_skip_nulls(true),
            "a=",
        );
        assert_encodes(
            json!({"a":[""]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_comma_round_trip(true),
            "a%5B%5D=",
        );
        assert_encodes(
            json!({"a":[null]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_comma_round_trip(true)
                .with_strict_null_handling(true),
            "a%5B%5D",
        );
        assert_encodes(
            json!({"a":[]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_allow_empty_lists(true),
            "a[]",
        );
        assert_encodes(
            json!({"a":[]}),
            &EncodeOptions::new().with_list_format(ListFormat::Comma),
            "",
        );
    }

    #[test]
    fn unencoded_text_still_goes_through_the_format() {
        assert_encodes(
            json!({"a":"x%20y"}),
            &EncodeOptions::new()
                .with_encode(false)
                .with_format(Format::Rfc1738),
            "a=x+y",
        );
        assert_encodes(
            json!({"a":"x%20y"}),
            &EncodeOptions::new()
                .with_encode(false)
                .with_format(Format::Whatwg),
            "a=x+y",
        );
        assert_encodes(
            json!({"a":"x%20y"}),
            &EncodeOptions::new().with_encode(false),
            "a=x%20y",
        );
        assert_encodes(
            json!({"a%20b":"x"}),
            &EncodeOptions::new()
                .with_encode_values_only(true)
                .with_format(Format::Rfc1738),
            "a+b=x",
        );
        assert_encodes(
            json!({"a%20b":"x%20y"}),
            &EncodeOptions::new()
                .with_encode_values_only(true)
                .with_format(Format::Whatwg),
            "a+b=x%2520y",
        );
        assert_encodes(
            json!({"a":{"b%20c":"d%20e"}}),
            &EncodeOptions::new()
                .with_encode(false)
                .with_format(Format::Rfc1738),
            "a[b+c]=d+e",
        );
        assert_encodes(
            json!({"a":["b%20c","d"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_encode(false)
                .with_format(Format::Whatwg),
            "a=b+c,d",
        );
        assert_encodes(
            json!({"a":["b","c%20d"]}),
            &EncodeOptions::new()
                .with_list_format(ListFormat::Repeat)
                .with_encode(false)
                .with_format(Format::Rfc1738),
            "a=b&a=c+d",
        );
    }

    #[test]
    fn iso_8859_1_is_escape_with_one_entity_per_code_point() {
        assert_encodes(
            json!({"a":" !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"}),
            &EncodeOptions::new().with_charset(Charset::Iso88591),
            "a=%20%21%22%23%24%25%26%27%28%29*%2B%2C-./%3A%3B%3C%3D%3E%3F@%5B%5C%5D%5E_%60%7B%7C%7D%7E",
        );
        assert_encodes(
            json!({"a":" !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"}),
            &EncodeOptions::new()
                .with_format(Format::Rfc1738)
                .with_charset(Charset::Iso88591),
            "a=+%21%22%23%24%25%26%27%28%29*%2B%2C-./%3A%3B%3C%3D%3E%3F@%5B%5C%5D%5E_%60%7B%7C%7D%7E",
        );
        assert_encodes(
            json!({"a":" !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"}),
            &EncodeOptions::new()
                .with_format(Format::Whatwg)
                .with_charset(Charset::Iso88591),
            // Rust D7 preserves WHATWG escaping for @ and /.
            "a=+%21%22%23%24%25%26%27%28%29*%2B%2C-.%2F%3A%3B%3C%3D%3E%3F%40%5B%5C%5D%5E_%60%7B%7C%7D%7E",
        );
        assert_encodes(
            json!({"a":"(x) y"}),
            &EncodeOptions::new()
                .with_format(Format::Rfc1738)
                .with_charset(Charset::Iso88591),
            "a=%28x%29+y",
        );
        assert_encodes(
            json!({"a":"é€😀ÿ"}),
            &EncodeOptions::new().with_charset(Charset::Iso88591),
            "a=%E9%26%238364%3B%26%23128512%3B%FF",
        );
        assert_encodes(
            json!({"a":"a+b"}),
            &EncodeOptions::new().with_charset(Charset::Iso88591),
            "a=a%2Bb",
        );
        assert_encodes(
            json!({"a":"😀😀"}),
            &EncodeOptions::new()
                .with_format(Format::Rfc1738)
                .with_charset(Charset::Iso88591),
            "a=%26%23128512%3B%26%23128512%3B",
        );
        assert_encodes(
            json!({"(k)":"(v)"}),
            &EncodeOptions::new()
                .with_format(Format::Rfc1738)
                .with_charset(Charset::Iso88591),
            "%28k%29=%28v%29",
        );
    }

    #[test]
    fn empty_keys_keep_their_dot() {
        assert_encodes(
            json!({"a":{"":1}}),
            &EncodeOptions::new().with_allow_dots(true),
            "a.=1",
        );
        assert_encodes(
            json!({"a":{"":{"b":2}}}),
            &EncodeOptions::new().with_allow_dots(true),
            "a..b=2",
        );
        assert_encodes(json!({"a":{"":1}}), &EncodeOptions::new(), "a%5B%5D=1");
        assert_encodes(
            json!({"":1}),
            &EncodeOptions::new().with_allow_dots(true),
            "=1",
        );
    }
}

/// `decode_pairs` is the structured-input entry point: it takes owned `Value`s, skips the raw
/// query-string rules, and merges the pairs the way `decode` merges parsed parts.
mod structured_input {
    use super::*;

    fn pairs(entries: Vec<(&str, Value)>) -> Vec<(String, Value)> {
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect()
    }

    fn text(value: &str) -> Value {
        Value::String(value.to_owned())
    }

    #[test]
    fn a_comma_string_is_one_value_and_is_never_split() {
        // Node splits a comma value of an object input past `arrayLimit` into an object; a Rust
        // `Value` is already structured, so a string stays a string whatever the options say.
        let options = DecodeOptions::new().with_comma(true).with_list_limit(2);
        let decoded = decode_pairs(pairs(vec![("a", text("b,c,d,e"))]), &options).unwrap();
        assert_eq!(decoded.get("a"), Some(&text("b,c,d,e")));
    }

    #[test]
    fn an_opaque_value_sharing_a_key_with_a_bracket_key_stays_a_value() {
        let bytes = Value::Bytes(vec![1, 2, 3]);
        let options = DecodeOptions::new();

        let first = decode_pairs(
            pairs(vec![("a", bytes.clone()), ("a[b]", text("c"))]),
            &options,
        )
        .unwrap();
        assert_eq!(
            first.get("a"),
            Some(&Value::Array(vec![
                bytes.clone(),
                Value::Object([("b".to_owned(), text("c"))].into()),
            ]))
        );

        let second = decode_pairs(
            pairs(vec![("a[b]", text("c")), ("a", bytes.clone())]),
            &options,
        )
        .unwrap();
        assert_eq!(
            second.get("a"),
            Some(&Value::Array(vec![
                Value::Object([("b".to_owned(), text("c"))].into()),
                bytes,
            ]))
        );
    }

    #[test]
    fn falsy_values_are_merged_like_any_other() {
        let options = DecodeOptions::new();
        for falsy in [Value::Null, Value::Bool(false), Value::I64(0), text("")] {
            let decoded = decode_pairs(
                pairs(vec![("m[a]", text("1")), ("m", falsy.clone())]),
                &options,
            )
            .unwrap();
            assert_eq!(
                decoded.get("m"),
                Some(&Value::Array(vec![
                    Value::Object([("a".to_owned(), text("1"))].into()),
                    falsy,
                ]))
            );
        }
    }
}

/// More cases from the `qs` 6.17.2 test suite: empty values, `+`, and `arrayLimit` boundaries.
mod upstream_cases {
    use super::*;

    #[test]
    fn empty_and_nested_values_keep_the_object_they_collide_with() {
        assert_decodes(
            "a[b][c]=1&a[b]=",
            &DecodeOptions::new(),
            json!({"a":{"b":[{"c":"1"},""]}}),
        );
        assert_decodes(
            "a[a]=x&a.a=",
            &DecodeOptions::new().with_allow_dots(true),
            json!({"a":{"a":["x",""]}}),
        );
        assert_decodes(
            "m[a]=1&m=",
            &DecodeOptions::new(),
            json!({"m":[{"a":"1"},""]}),
        );
        assert_decodes(
            "a[y]=v0&a=v1&a[2]=v2&a[]=v3",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":[{"y":"v0"},"v3"],"1":"v1","2":"v2"}}),
        );
        assert_decodes(
            "a[y]=v0&a=v1&a[2]=v2",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":{"y":"v0"},"1":"v1","2":"v2"}}),
        );
        assert_decodes(
            "a=v1&a[y]=v0&a[]=v3",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":{"0":"v1","1":{"y":"v0"},"2":"v3"}}),
        );
    }

    #[test]
    fn a_plus_is_a_space_in_keys_and_values() {
        assert_decodes("a+b=c+d", &DecodeOptions::new(), json!({"a b":"c d"}));
        assert_decodes("a%2Bb=c%2Bd", &DecodeOptions::new(), json!({"a+b":"c+d"}));
        assert_decodes(
            "a[b+c]=d+e",
            &DecodeOptions::new(),
            json!({"a":{"b c":"d e"}}),
        );
        assert_decodes(
            "a=b+c&a=d+e",
            &DecodeOptions::new(),
            json!({"a":["b c","d e"]}),
        );
        assert_decodes(
            "a+b=c%2Bd",
            &DecodeOptions::new().with_charset(Charset::Iso88591),
            json!({"a b":"c+d"}),
        );
        assert_decodes(
            "a%20b=c+d",
            &DecodeOptions::new().with_charset(Charset::Iso88591),
            json!({"a b":"c d"}),
        );
    }

    #[test]
    fn list_limit_boundaries() {
        assert_decodes(
            "a[0]=x&a[1]=y",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a":{"0":"x","1":"y"}}),
        );
        assert_decodes(
            "a[0]=x&a[1]=y",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":["x","y"]}),
        );
        assert_decodes(
            "a[1]=x",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a":{"1":"x"}}),
        );
        assert_decodes(
            "a[0]=x",
            &DecodeOptions::new().with_list_limit(0),
            json!({"a":{"0":"x"}}),
        );
        assert_decodes(
            "a=x&a=y",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a":{"0":"x","1":"y"}}),
        );
        assert_decodes(
            "a=x&a=y",
            &DecodeOptions::new().with_list_limit(2),
            json!({"a":["x","y"]}),
        );
        assert_decodes(
            "a=x&a=y",
            &DecodeOptions::new().with_list_limit(0),
            json!({"a":{"0":"x","1":"y"}}),
        );
        assert_list_limit_error(
            "a[]=x&a[]=y",
            &DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        );
        assert_list_limit_error(
            "a=x&a=y",
            &DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        );
        assert_decodes(
            "a=x&a=y",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
            json!({"a":["x","y"]}),
        );
        assert_list_limit_error(
            "a=x,y,z",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_comma(true)
                .with_throw_on_limit_exceeded(true),
        );
        assert_decodes(
            "a=x,y",
            &DecodeOptions::new()
                .with_list_limit(2)
                .with_comma(true)
                .with_throw_on_limit_exceeded(true),
            json!({"a":["x","y"]}),
        );
    }
}

/// Hazards that independent reviews of other ports turned up, checked against `qs` 6.17.2.
mod cross_port_hazards {
    use super::*;

    fn comma() -> EncodeOptions {
        EncodeOptions::new().with_list_format(ListFormat::Comma)
    }

    fn replace_strings() -> EncodeFilter {
        EncodeFilter::Function(FunctionFilter::new(|_, value| match value {
            Value::String(_) => FilterResult::Replace(Value::String("new value&b=evil".to_owned())),
            _ => FilterResult::Keep,
        }))
    }

    #[test]
    fn a_comma_filter_replacement_is_encoded() {
        for encode_values_only in [false, true] {
            let options = comma()
                .with_filter(Some(replace_strings()))
                .with_encode_values_only(encode_values_only);
            assert_encodes(json!({"a": ["x"]}), &options, "a=new%20value%26b%3Devil");
            // Rust filters each element, where Node filters the joined text once.
            assert_encodes(
                json!({"a": ["x", "y"]}),
                &options,
                "a=new%20value%26b%3Devil,new%20value%26b%3Devil",
            );
        }
    }

    #[test]
    fn nested_comma_lists_are_joined_then_encoded() {
        assert_encodes(json!({"a": [["x", "y"], "z"]}), &comma(), "a=x%2Cy,z");
        assert_encodes(json!({"a": [["x", []], "y", [[]]]}), &comma(), "a=x%2C,y,");
        assert_encodes(
            json!({"a": [["x", null, ["p q"]], "z"]}),
            &comma().with_encode_values_only(true),
            "a=x%2C%2Cp%20q,z",
        );
    }

    #[test]
    fn a_deeply_nested_comma_list_does_not_exhaust_the_stack() {
        let mut list = Value::String("x".to_owned());
        for _ in 0..5_000 {
            list = Value::Array(vec![list]);
        }
        let root = Value::Object([("a".to_owned(), list)].into());

        let encoded = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(128 * 1024)
                .spawn_scoped(scope, || encode(&root, &comma()).unwrap())
                .unwrap()
                .join()
                .unwrap()
        });

        assert_eq!(encoded, "a=x");
    }

    #[test]
    fn empty_brackets_after_an_overflowed_index_fill_the_free_slots_in_order() {
        for strict_merge in [true, false] {
            let options = DecodeOptions::new()
                .with_list_limit(2)
                .with_strict_merge(strict_merge);
            assert_decodes(
                "a[1]=x&a[]=A&a[]=B&a[]=C",
                &options,
                json!({"a": {"0": "A", "1": "x", "2": "B", "3": "C"}}),
            );
            assert_decodes(
                "a[2]=x&a[]=A&a[]=B&a[]=C",
                &options,
                json!({"a": {"0": "A", "1": "B", "2": "x", "3": "C"}}),
            );
        }
    }

    #[test]
    fn sparse_lists_leave_no_internal_values_behind() {
        let options = DecodeOptions::new()
            .with_list_limit(1_000)
            .with_decoder(Some(DecodeDecoder::new(|input, _, _| input.to_owned())));
        assert_decodes(
            "a[500]=y&a[2]=x&b[0][900]=z",
            &options,
            json!({"a": ["x", "y"], "b": [["z"]]}),
        );

        let decoded = decode("a[3]=x", &options.with_allow_sparse_lists(true)).unwrap();
        let hole = Value::Null;
        assert_eq!(
            decoded.get("a"),
            Some(&Value::Array(vec![
                hole.clone(),
                hole.clone(),
                hole,
                Value::String("x".to_owned()),
            ]))
        );
    }

    #[test]
    fn a_comma_encoder_sees_each_element_with_its_own_type() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let capture = Arc::clone(&seen);
        let encoder = EncodeTokenEncoder::new(move |token, _, _| match token {
            EncodeToken::Key(key) => key.to_owned(),
            EncodeToken::Value(value) => {
                capture.lock().unwrap().push(value.clone());
                "v".to_owned()
            }
            EncodeToken::TextValue(text) => panic!("unexpected text token {text:?}"),
        });
        let elements = vec![
            Value::I64(1),
            Value::Bool(true),
            Value::Null,
            Value::Array(vec![Value::F64(1.5)]),
        ];
        let root = Value::Object([("a".to_owned(), Value::Array(elements.clone()))].into());

        encode(&root, &comma().with_encoder(Some(encoder))).unwrap();

        let mut expected = elements;
        expected.remove(2);
        assert_eq!(*seen.lock().unwrap(), expected);
    }

    #[test]
    fn an_empty_result_has_no_prefix_or_sentinel() {
        let options = EncodeOptions::new()
            .with_add_query_prefix(true)
            .with_charset_sentinel(true);

        for value in [json!({}), json!([]), json!({"a": []}), json!({"a": {}})] {
            assert_encodes(value, &options, "");
        }
        let skipping = options.clone().with_skip_nulls(true);
        assert_encodes(json!({"a": null}), &skipping, "");
        assert_encodes(json!({"a": {"b": {"c": null}}}), &skipping, "");
        for list_format in [ListFormat::Comma, ListFormat::Repeat, ListFormat::Indices] {
            let skipping = skipping.clone().with_list_format(list_format);
            assert_encodes(json!({"a": [null]}), &skipping, "");
        }

        let unlisted = options
            .clone()
            .with_whitelist(Some(vec![WhitelistSelector::Key("nope".to_owned())]));
        assert_encodes(json!({"a": 1}), &unlisted, "");

        let omit_below_root = FunctionFilter::new(|prefix, _| {
            if prefix.is_empty() {
                FilterResult::Keep
            } else {
                FilterResult::Omit
            }
        });
        assert_encodes(
            json!({"a": 1, "b": [2]}),
            &options.with_filter(Some(EncodeFilter::Function(omit_below_root))),
            "",
        );
    }
}

#[test]
fn legacy_merge_uses_javascript_float_keys_without_losing_decimal_properties() {
    for (number, key) in [
        (1e-7, "1e-7"),
        (1e-6, "0.000001"),
        (1e20, "100000000000000000000"),
        (1e21, "1e+21"),
        (-1e-7, "-1e-7"),
        (793_998_059_991_787.3, "793998059991787.2"),
    ] {
        let pairs = [
            ("a[0.0000001]".to_owned(), Value::String("v".into())),
            ("a".to_owned(), Value::F64(number)),
        ];
        let result = decode_pairs(pairs, &DecodeOptions::new().with_strict_merge(false)).unwrap();
        assert_eq!(
            to_json(&Value::Object(result)),
            json!({"a":{"0.0000001":"v",(key):true}})
        );
    }
}

#[test]
fn legacy_merge_uses_boolean_and_integer_text_as_keys() {
    let options = DecodeOptions::new().with_strict_merge(false);
    for (value, key) in [
        (Value::Bool(true), "true"),
        (Value::Bool(false), "false"),
        (Value::I64(-3), "-3"),
        (Value::U64(42), "42"),
    ] {
        let pairs = [
            ("a[x]".to_owned(), Value::String("v".into())),
            ("a".to_owned(), value),
        ];
        let result = decode_pairs(pairs, &options).unwrap();
        // Node lists an array-index key such as "42" first. Key order is not compared here, as
        // in the Node-backed parity suites.
        let Value::Object(entries) = &result["a"] else {
            panic!("expected an object for {key}, got {result:?}");
        };
        assert_eq!(entries.len(), 2, "{key}: {entries:?}");
        assert_eq!(entries.get("x"), Some(&Value::String("v".into())), "{key}");
        assert_eq!(entries.get(key), Some(&Value::Bool(true)), "{key}");
    }
}

#[test]
fn structured_null_is_an_element_unless_strict_null_handling_marks_an_empty_list() {
    for strict in [false, true] {
        let options = DecodeOptions::new()
            .with_allow_empty_lists(true)
            .with_strict_null_handling(strict);
        let pair = || ("a[]".to_owned(), Value::Null);
        let result = decode_pairs([pair()], &options).unwrap();
        assert_eq!(
            to_json(&Value::Object(result)),
            if strict {
                json!({"a":[]})
            } else {
                json!({"a":[null]})
            }
        );
        let result = decode_pairs(
            [("a".to_owned(), Value::String("x".into())), pair()],
            &options,
        )
        .unwrap();
        assert_eq!(
            to_json(&Value::Object(result)),
            if strict {
                json!({"a":["x"]})
            } else {
                json!({"a":["x",null]})
            }
        );
        let limited = decode_pairs(
            [pair()],
            &options
                .with_list_limit(0)
                .with_throw_on_limit_exceeded(true),
        );
        if strict {
            assert_eq!(limited.unwrap()["a"], Value::Array(vec![]));
        } else {
            assert!(limited.unwrap_err().is_list_limit_exceeded());
        }
    }
}

#[test]
fn latin1_escapes_do_not_reinterpret_literal_unicode() {
    let options = DecodeOptions::new()
        .with_charset(Charset::Iso88591)
        .with_comma(true)
        .with_interpret_numeric_entities(true);
    assert_decodes(
        "é+%E9=é+%E9,🐶%26%2355357%3B",
        &options,
        json!({"é é":["é é","🐶�"]}),
    );
    assert_decodes("水%20x=💧%+é%FF水", &options, json!({"水 x":"💧% éÿ水"}));
}

#[test]
fn raw_decoder_receives_original_escapes_when_matching_normalized_delimiters() {
    let options =
        DecodeOptions::new().with_decoder(Some(DecodeDecoder::new(|s, _, _| s.to_owned())));
    for delimiter in [
        Delimiter::String(";".into()),
        Delimiter::String("b".into()),
        Delimiter::String("5".into()),
        Delimiter::Regex(regex::Regex::new("[;b]").unwrap()),
    ] {
        let o = options.clone().with_delimiter(delimiter);
        assert_decodes("a%5B0%5D=x", &o, json!({"a%5B0%5D":"x"}));
        assert_decodes("a=%5Bhi%5D", &o, json!({"a":"%5Bhi%5D"}));
    }
    for delimiter in [
        Delimiter::String("[".into()),
        Delimiter::Regex(regex::Regex::new(r"\[").unwrap()),
    ] {
        let o = options.clone().with_delimiter(delimiter);
        assert_decodes(
            "é=x%5D%5By=%5d😀%5bz=w",
            &o,
            json!({"é":"x%5D","y":"%5d😀","z":"w"}),
        );
    }
}

#[test]
fn only_accepted_parts_affect_split_shape_charset_and_callbacks() {
    let base = DecodeOptions::new()
        .with_parameter_limit(1)
        .with_charset_sentinel(true);
    for delimiter in [
        Delimiter::String("[".into()),
        Delimiter::Regex(regex::Regex::new(r"\[").unwrap()),
    ] {
        let o = base.clone().with_delimiter(delimiter);
        assert_decodes("q=x%5D=y%5Bz=1", &o, json!({"q":"x]=y"}));
        assert_decodes("a=%E9%5Bz%5Butf8=%26%2310003%3b", &o, json!({"a":"%E9"}));
    }
    for (delimiter, sep) in [
        (Delimiter::String("&".into()), "&"),
        (Delimiter::String(";;".into()), ";;"),
        (Delimiter::Regex(regex::Regex::new("[&;]").unwrap()), ";"),
        (Delimiter::String("[".into()), "%5B"),
    ] {
        let o = base.clone().with_delimiter(delimiter);
        assert_decodes(
            &format!("a=%E9{sep}utf8=%26%2310003%3b"),
            &o,
            json!({"a":"%E9"}),
        );
        for sentinel in [true, false] {
            let o = o.clone().with_charset_sentinel(sentinel);
            let q = format!("a=1{sep}{sep}b=2");
            let o = o.with_parameter_limit(2);
            assert_decodes(&q, &o, json!({"a":"1"}));
            let strict = o.with_throw_on_limit_exceeded(true);
            for q in [q, format!("a=1{sep}b=2{sep}"), format!("{sep}a=1{sep}b=2")] {
                assert_eq!(decode(&q, &strict).unwrap_err().parameter_limit(), Some(2));
                let custom = strict
                    .clone()
                    .with_decoder(Some(DecodeDecoder::new(|_, _, _| {
                        panic!("limit must be checked before callbacks")
                    })));
                assert_eq!(decode(&q, &custom).unwrap_err().parameter_limit(), Some(2));
            }
        }
    }
    let o = DecodeOptions::new().with_charset_sentinel(true);
    assert_decodes(
        "UTF8=foo&utf8=unknown&utf8=%26%2310003%3b&a=%E9",
        &o,
        json!({"UTF8":"foo","utf8":"&#10003;","a":"%E9"}),
    );
}

#[test]
fn comma_compaction_preserves_two_empty_strings() {
    for filtered in [false, true] {
        for skip in [false, true] {
            let mut options = EncodeOptions::new()
                .with_list_format(ListFormat::Comma)
                .with_comma_compact_nulls(true)
                .with_strict_null_handling(true)
                .with_skip_nulls(skip);
            if filtered {
                options = options.with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
                    |_, _| FilterResult::Keep,
                ))));
            }
            assert_encodes(json!({"a":[null,"",""]}), &options, "a=,");
            assert_encodes(json!({"a":["","",null]}), &options, "a=,");
        }
    }
}

#[test]
fn nested_comma_depth_includes_filtered_replacements() {
    let root = to_value(&json!({"a":[[["x"]]]}));
    for filtered in [false, true] {
        let mut options = EncodeOptions::new().with_list_format(ListFormat::Comma);
        if filtered {
            options =
                options.with_filter(Some(EncodeFilter::Function(FunctionFilter::new(|_, _| {
                    FilterResult::Keep
                }))));
        }
        for limit in [0, 1] {
            assert!(
                encode(&root, &options.clone().with_max_depth(Some(limit)))
                    .unwrap_err()
                    .is_depth_exceeded()
            );
        }
        assert_eq!(
            encode(&root, &options.with_max_depth(Some(2))).unwrap(),
            "a=x"
        );
    }
    let options = EncodeOptions::new()
        .with_list_format(ListFormat::Comma)
        .with_max_depth(Some(0))
        .with_filter(Some(EncodeFilter::Function(FunctionFilter::new(
            |_, v| match v {
                Value::String(_) => FilterResult::Replace(Value::Array(vec![Value::I64(1)])),
                _ => FilterResult::Keep,
            },
        ))));
    assert!(
        encode(&to_value(&json!({"a":["x"]})), &options)
            .unwrap_err()
            .is_depth_exceeded()
    );
}

#[test]
fn filtered_depth_check_on_a_small_stack() {
    const CHILD: &str = "QS_RUST_DEPTH_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "filtered_depth_check_on_a_small_stack"])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success(), "child process exited with {status}");
        return;
    }
    fn deep_list() -> Value {
        (0..5000).fold(Value::String("x".into()), |v, _| Value::Array(vec![v]))
    }
    let root = Value::Object(
        [(
            "a".into(),
            Value::Object([("b".into(), deep_list())].into()),
        )]
        .into(),
    );
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn_scoped(scope, || {
                for filter in [
                    EncodeFilter::Function(FunctionFilter::new(|_, _| FilterResult::Keep)),
                    EncodeFilter::Whitelist(vec![
                        WhitelistSelector::Key("a".into()),
                        WhitelistSelector::Key("b".into()),
                    ]),
                    EncodeFilter::Function(FunctionFilter::new(|prefix, _| {
                        if prefix == "a" {
                            FilterResult::Replace(Value::Object([("b".into(), deep_list())].into()))
                        } else {
                            FilterResult::Keep
                        }
                    })),
                ] {
                    let o = EncodeOptions::new()
                        .with_list_format(ListFormat::Comma)
                        .with_filter(Some(filter))
                        .with_max_depth(Some(0));
                    assert!(encode(&root, &o).unwrap_err().is_depth_exceeded());
                }
            })
            .unwrap()
            .join()
            .unwrap()
    });
}

#[test]
fn filter_owned_children_keep_traversal_order_and_borrowed_whitelist_can_repeat() {
    let replace = FunctionFilter::new(|key, _| {
        if key == "a" {
            FilterResult::Replace(to_value(&json!({"b":[1,2],"c":"3","d":4})))
        } else {
            FilterResult::Keep
        }
    });
    let o = EncodeOptions::new()
        .with_encode(false)
        .with_filter(Some(EncodeFilter::Function(replace)));
    assert_encodes(json!({"a":0}), &o, "a[b][0]=1&a[b][1]=2&a[c]=3&a[d]=4");
    let o = EncodeOptions::new()
        .with_encode(false)
        .with_whitelist(Some(vec![
            WhitelistSelector::Key("a".into()),
            WhitelistSelector::Index(0),
            WhitelistSelector::Index(0),
        ]));
    assert_encodes(json!({"a":[1]}), &o, "a[0]=1&a[0]=1");
}

#[test]
fn charset_sentinel_fast_path_respects_parameter_limit_and_first_sentinel() {
    let opts = DecodeOptions::new()
        .with_charset(Charset::Iso88591)
        .with_charset_sentinel(true);
    assert_decodes("utf8=foo&a=1", &opts, json!({"a": "1"}));
    assert_decodes(
        "utf8=foo&utf8=%E2%9C%93&a=%C3%A9",
        &opts,
        json!({"utf8": "â\u{9c}\u{93}", "a": "Ã©"}),
    );
    assert_decodes(
        "utf8=%E2%9C%93&utf8=bar&a=%C3%A9",
        &opts,
        json!({"utf8": "bar", "a": "é"}),
    );
    assert_decodes(
        "a=1&utf8=%E2%9C%93&b=%C3%A9",
        &opts,
        json!({"a": "1", "b": "é"}),
    );
    assert_decodes(
        "a=%E9&utf8=%26%2310003%3B",
        &DecodeOptions::new()
            .with_charset(Charset::Utf8)
            .with_charset_sentinel(true)
            .with_parameter_limit(1),
        json!({"a": "%E9"}),
    );
    assert_decodes(
        "a=1&utf8=%E2%9C%93&b=2",
        &DecodeOptions::new()
            .with_charset_sentinel(true)
            .with_parameter_limit(3)
            .with_throw_on_limit_exceeded(true),
        json!({"a": "1", "b": "2"}),
    );
    assert!(matches!(
        decode(
            "a=1&utf8=%E2%9C%93&b=2",
            &DecodeOptions::new()
                .with_charset_sentinel(true)
                .with_parameter_limit(2)
                .with_throw_on_limit_exceeded(true),
        ),
        Err(qs_rust::DecodeError::ParameterLimitExceeded { limit: 2 })
    ));
}

#[test]
fn whitelist_and_skip_nulls_encode_depth_matches_node() {
    let skipped = EncodeOptions::new()
        .with_skip_nulls(true)
        .with_max_depth(Some(1));
    assert_eq!(
        encode(&to_value(&json!({"a": [[null]]})), &skipped).unwrap(),
        ""
    );

    let whitelisted = EncodeOptions::new()
        .with_whitelist(Some(vec![
            WhitelistSelector::Key("a".into()),
            WhitelistSelector::Key("b".into()),
        ]))
        .with_max_depth(Some(1));
    assert!(
        encode(&to_value(&json!({"a": {"b": {"c": "d"}}})), &whitelisted)
            .unwrap_err()
            .is_depth_exceeded()
    );
}

#[test]
fn root_numeric_key_collisions_follow_js_object_keys_order() {
    let defaults = DecodeOptions::new();
    assert_decodes("[]=x&0=y", &defaults, json!({"0": ["y", "x"]}));
    assert_decodes("0=y&[]=x", &defaults, json!({"0": ["y", "x"]}));
    assert_decodes("[0]=x&0=y", &defaults, json!({"0": ["y", "x"]}));
    assert_decodes("0=y&[0]=x", &defaults, json!({"0": ["y", "x"]}));
    assert_decodes("[0][2]=x&0=y", &defaults, json!({"0": ["y", "x"]}));
    assert_decodes(
        "[4294967294]=x&4294967294=y",
        &defaults,
        json!({"4294967294": ["y", "x"]}),
    );
    assert_decodes(
        "[4294967295]=x&4294967295=y",
        &defaults,
        json!({"4294967295": ["x", "y"]}),
    );
    assert_decodes("[01]=x&01=y", &defaults, json!({"01": ["x", "y"]}));
    assert_decodes(
        "[]=x&[]=z&1=y&0=w",
        &defaults,
        json!({"0": ["w", "x"], "1": ["y", "z"]}),
    );
    assert_decodes("[][b]=x&0=y", &defaults, json!({"0": ["y", {"b": "x"}]}));
    assert_decodes(
        "[0][2]=x&0=y",
        &DecodeOptions::new().with_allow_sparse_lists(true),
        json!({"0": ["y", null, null, "x"]}),
    );
    assert_decodes(
        "[]=x&0=y",
        &DecodeOptions::new().with_list_limit(1).with_comma(true),
        json!({"0": {"0": "y", "1": "x"}}),
    );
    assert_decodes(
        "[3]=&[0][1]=&[]=y",
        &DecodeOptions::new().with_list_limit(2),
        json!({"0": ["", "y"], "3": ""}),
    );
    assert_decodes(
        "[]=x&[2]=&[]=x&[]=1,2,3",
        &DecodeOptions::new().with_list_limit(2).with_comma(true),
        json!({"0": "x", "1": "x", "2": {"0": "1", "1": "2", "2": "3", "3": ""}}),
    );
    assert_list_limit_error(
        "[]=x&0=y",
        &DecodeOptions::new()
            .with_list_limit(1)
            .with_throw_on_limit_exceeded(true),
    );
}

#[test]
fn a_key_decoder_that_removes_the_brackets_leaves_flat_keys() {
    // Node: qs.parse(q, { decoder: (s, d, c, type) => type === 'key' ? s.replace(/[[\]]/g, '') : d(s, d, c) })
    let options =
        DecodeOptions::new().with_decoder(Some(DecodeDecoder::new(|input, _, kind| match kind {
            qs_rust::DecodeKind::Key => input.replace(['[', ']'], ""),
            qs_rust::DecodeKind::Value => input.to_owned(),
        })));
    assert_decodes("a[b]=1", &options, json!({ "ab": "1" }));
    assert_decodes("a[b]=1&ab=2", &options, json!({ "ab": ["1", "2"] }));
    // `[]=` still asks for a list, however the key decodes
    assert_decodes("a[]=1&a[]=2", &options, json!({ "a": ["1", "2"] }));
}

#[test]
fn ignored_first_duplicates_check_only_the_commas_they_carry() {
    // With `duplicates: 'first'`, a later value is dropped, but under `comma` and
    // `throwOnLimitExceeded` its comma list still counts against `arrayLimit` (Node 6.17.2).
    let options = DecodeOptions::new()
        .with_duplicates(Duplicates::First)
        .with_comma(true)
        .with_list_limit(3)
        .with_throw_on_limit_exceeded(true);
    assert_decodes("a=1&a&a=", &options, json!({ "a": "1" }));
    assert_decodes("a=1,2&a&a=", &options, json!({ "a": ["1", "2"] }));
    assert_decodes("a=1&a=x,y,z", &options, json!({ "a": "1" }));
    assert_list_limit_error("a=1&a=x,y,z,w", &options);
    assert_list_limit_error("a=1,2&a=x,y,z,w", &options);
}

// Upstream 33059e1 (after 6.17.2); expected values are Node qs 6.17.2's. Cases that need options added
// after 6.17.2, decoder-returned containers, Symbol keys or JavaScript prototype keys are not ported.
mod plain_and_bracket_spellings_of_one_key {
    use super::*;
    use qs_rust::{DecodeError, DecodeKind};

    #[test]
    fn the_spellings_combine_in_order() {
        let defaults = DecodeOptions::new();
        assert_decodes(
            "a[]=x&a[]=z&a=y",
            &defaults,
            json!({ "a": ["x", "z", "y"] }),
        );
        assert_decodes(
            "a[]=x&a=y",
            &DecodeOptions::new().with_depth(0),
            json!({ "a[]": "x", "a": "y" }),
        );
        assert_decodes(
            "a[]&a=x",
            &DecodeOptions::new().with_allow_empty_lists(true),
            json!({ "a": ["x"] }),
        );
        assert_decodes("a[0]=x&a[0][]=y", &defaults, json!({ "a": ["x", ["y"]] }));
        assert_decodes("a[]=x&a[][]=y", &defaults, json!({ "a": ["x", "y"] }));
        assert_decodes(
            "a[][b]=x&a[][b][]=y",
            &defaults,
            json!({ "a": [{ "b": ["x", "y"] }] }),
        );
        assert_decodes(
            "a[]x=v0&a[1]=v1&a[]x[]=v2",
            &defaults,
            json!({ "a": ["v0", "v1", "v2"] }),
        );
    }

    #[test]
    fn a_named_sibling_turns_the_list_into_an_object() {
        let expected = json!({ "a": { "0": "x", "1": "y", "b": "z" } });
        assert_decodes("a[]=x&a=y&a[b]=z", &DecodeOptions::new(), expected.clone());
        assert_decodes(
            "a[]=x&a=y&a.b=z",
            &DecodeOptions::new().with_allow_dots(true),
            expected,
        );
    }

    #[test]
    fn a_comma_group_past_the_limit_then_a_duplicate_then_a_bracket_value() {
        assert_decodes(
            "a=x,y&a=z&a[]=w",
            &DecodeOptions::new().with_comma(true).with_list_limit(1),
            json!({ "a": { "0": "x", "1": "y", "2": "z", "3": "w" } }),
        );
    }

    #[test]
    fn a_key_the_decoder_renames_joins_the_other_spellings() {
        let options =
            DecodeOptions::new().with_decoder(Some(DecodeDecoder::new(|input, _, kind| {
                if kind == DecodeKind::Key && input == "a[]" {
                    "b".to_owned()
                } else {
                    input.to_owned()
                }
            })));
        assert_decodes("a[]=1&b=2&b[]=3", &options, json!({ "b": ["1", "2", "3"] }));
    }

    #[test]
    fn strict_depth_still_fails_for_another_key() {
        let error = decode(
            "a[]=x&a=y&b[c][d]=1",
            &DecodeOptions::new().with_depth(1).with_strict_depth(true),
        )
        .unwrap_err();
        assert!(
            matches!(error, DecodeError::DepthExceeded { depth: 1 }),
            "{error:?}"
        );
    }
}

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

mod bracket_spelling_order_0ca5fa89 {
    use qs_rust::DecodeError;

    use super::*;

    #[test]
    fn interleaves_plain_and_bracket_values_in_arrival_order() {
        let default = DecodeOptions::new();
        assert_decodes("a=1&a[]=2&a=3", &default, json!({"a": ["1", "2", "3"]}));
        assert_decodes("a[]=1&a=2&a[]=3", &default, json!({"a": ["1", "2", "3"]}));
        assert_decodes(
            "a=1&a%5B%5D=2&a=3&a%5b%5d=4",
            &default,
            json!({"a": ["1", "2", "3", "4"]}),
        );
        assert_decodes("a&a[]=1&a", &default, json!({"a": ["", "1", ""]}));
        assert_decodes(
            "a&a[]=1&a",
            &DecodeOptions::new().with_strict_null_handling(true),
            json!({"a": [null, "1", null]}),
        );
        assert_decodes(
            "a[b]=x&a[b][]=y&a[b]=z",
            &default,
            json!({"a": {"b": ["x", "y", "z"]}}),
        );
        assert_decodes(
            "a.b=x&a.b[]=y&a.b=z",
            &DecodeOptions::new().with_allow_dots(true),
            json!({"a": {"b": ["x", "y", "z"]}}),
        );
        assert_decodes(
            "a%252ec=1&a%252Ec[]=2&a%252ec=3",
            &DecodeOptions::new().with_decode_dot_in_keys(true),
            json!({"a.c": ["1", "2", "3"]}),
        );
        // Non-ASCII digits and negative numbers are not ASCII `^\[\d+\]$`, so they fold.
        assert_decodes(
            "a[١]=x&a[١][]=y&a[١]=z",
            &default,
            json!({"a": {"١": ["x", "y", "z"]}}),
        );
        assert_decodes(
            "a[-1]=x&a[-1][]=y&a[-1]=z",
            &default,
            json!({"a": {"-1": ["x", "y", "z"]}}),
        );
        // With `allow_empty_lists`, two `a[]=` accumulate `["", ""]` (not the `""` sentinel),
        // so folding still applies in arrival order.
        assert_decodes(
            "a[]=&a=x&a[]=",
            &DecodeOptions::new().with_allow_empty_lists(true),
            json!({"a": ["", "x", ""]}),
        );
    }

    #[test]
    fn preserves_survivor_key_order_and_numeric_keys() {
        let default = DecodeOptions::new();

        let plain_first = decode("a=1&b=2&a[]=3", &default).unwrap();
        assert_eq!(
            plain_first.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert_eq!(
            to_json(&Value::Object(plain_first)),
            json!({"a": ["1", "3"], "b": "2"})
        );

        let bracket_first = decode("b=1&a[]=2&c=3&a=4", &default).unwrap();
        assert_eq!(
            bracket_first.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["b", "a", "c"]
        );
        assert_eq!(
            to_json(&Value::Object(bracket_first)),
            json!({"b": "1", "a": ["2", "4"], "c": "3"})
        );

        let simultaneous = decode("a=1&b[]=2&a[]=3&b=4", &default).unwrap();
        assert_eq!(
            simultaneous.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["a", "b"]
        );
        assert_eq!(
            to_json(&Value::Object(simultaneous)),
            json!({"a": ["1", "3"], "b": ["2", "4"]})
        );

        assert_decodes(
            "5[]=x&b=1&5=y",
            &default,
            json!({"5": ["x", "y"], "b": "1"}),
        );
        assert_decodes(
            "5=x&b=1&5[]=y",
            &default,
            json!({"5": ["x", "y"], "b": "1"}),
        );
    }

    #[test]
    fn excludes_non_foldable_shapes_and_option_gates() {
        let default = DecodeOptions::new();

        // Bracketed ASCII digit indices do not fold.
        assert_decodes(
            "a[0]=x&a[0][]=y&a[0]=z",
            &default,
            json!({"a": [["x", "z", "y"]]}),
        );
        assert_decodes(
            "a[01]=x&a[01][]=y&a[01]=z",
            &default,
            json!({"a": {"01": ["x", "z", "y"]}}),
        );

        // Ancestor/descendant/sibling conflicts do not fold.
        assert_decodes(
            "a=1&a[]=2&a[b]=3",
            &default,
            json!({"a": {"0": "1", "1": "2", "b": "3"}}),
        );
        assert_decodes(
            "a=1&a[b]=2&a[b][]=3&a[b]=4",
            &default,
            json!({"a": {"0": "1", "1": {"b": ["2", "4"]}, "b": ["3"]}}),
        );
        assert_decodes(
            "a[][b]=1&a[][b][]=2&a[][b]=3",
            &default,
            json!({"a": [{"b": ["1", "3", "2"]}]}),
        );
        assert_decodes(
            "a=1&a[]=2&a=3&a[][]=4",
            &default,
            json!({"a": ["1", "3", "2", "4"]}),
        );
        assert_decodes(
            "a[]=1&a[][]=2&a[]=3",
            &default,
            json!({"a": ["1", "3", "2"]}),
        );
        assert_decodes(
            "a[b]=1&a[b][]=2&a[b][c]=3",
            &default,
            json!({"a": {"b": {"0": "1", "1": "2", "c": "3"}}}),
        );

        // `allow_empty_lists` guard.
        let empty_lists = DecodeOptions::new().with_allow_empty_lists(true);
        assert_decodes("a[]=&a=x", &empty_lists, json!({"a": ["x"]}));
        assert_decodes("a=x&a[]=", &empty_lists, json!({"a": ["x"]}));
        assert_decodes("a[]=&a[]=&a=x", &empty_lists, json!({"a": ["", "", "x"]}));
        assert_decodes(
            "a[]&a=x",
            &DecodeOptions::new()
                .with_allow_empty_lists(true)
                .with_strict_null_handling(true),
            json!({"a": ["x"]}),
        );
        assert_decodes("a[]&a=x", &empty_lists, json!({"a": ["x"]}));

        // Option gates.
        assert_decodes(
            "a=1&a[]=2&a=3",
            &DecodeOptions::new().with_duplicates(Duplicates::First),
            json!({"a": ["1", "2"]}),
        );
        assert_decodes(
            "a=1&a[]=2&a=3",
            &DecodeOptions::new().with_duplicates(Duplicates::Last),
            json!({"a": ["3", "2"]}),
        );
        assert_decodes(
            "a=1&a[]=2&a=3",
            &DecodeOptions::new().with_parse_lists(false),
            json!({"a": {"0": ["1", "2"], "1": "3"}}),
        );
        assert_decodes(
            "a=1&a[]=2&a=3",
            &DecodeOptions::new().with_depth(0),
            json!({"a": ["1", "3"], "a[]": "2"}),
        );

        // `strict_depth` error takes precedence over folding.
        let err = decode(
            "a=1&a[]=2&b[c][d]=3",
            &DecodeOptions::new().with_depth(1).with_strict_depth(true),
        )
        .unwrap_err();
        assert!(matches!(err, DecodeError::DepthExceeded { depth: 1 }));
    }

    #[test]
    fn handles_limits_comma_delimiters_sentinels_and_custom_decoders() {
        // Soft overflow and comma insulation (including promoting the direct accumulator before a
        // subsequent plain/[] folded pair).
        assert_decodes(
            "a=1,2&a[]=x&a=3",
            &DecodeOptions::new().with_comma(true).with_list_limit(1),
            json!({"a": {"0": "1", "1": "2", "2": "x", "3": "3"}}),
        );
        assert_decodes(
            "a=1,2&b=3&b[]=4&b=5",
            &DecodeOptions::new().with_comma(true).with_list_limit(1),
            json!({"a": {"0": "1", "1": "2"}, "b": {"0": "3", "1": "4", "2": "5"}}),
        );
        assert_decodes(
            "a[]=1,2&a=x&a[]=3,4",
            &DecodeOptions::new().with_comma(true),
            json!({"a": [["1", "2"], "x", ["3", "4"]]}),
        );
        assert_decodes(
            "a[]=x&a=y&a[]=z",
            &DecodeOptions::new().with_list_limit(1),
            json!({"a": {"0": "x", "1": "y", "2": "z"}}),
        );
        assert!(matches!(
            decode(
                "a=x&a[]=y&a=z",
                &DecodeOptions::new()
                    .with_list_limit(2)
                    .with_throw_on_limit_exceeded(true),
            ),
            Err(DecodeError::ListLimitExceeded { limit: 2 })
        ));

        // Multi-byte string delimiter and regex delimiter (including M21 composition).
        assert_decodes(
            "a=1::a[]=2::a=3",
            &DecodeOptions::new().with_delimiter(Delimiter::String("::".to_owned())),
            json!({"a": ["1", "2", "3"]}),
        );
        let regex_limit = |limit: usize| {
            DecodeOptions::new()
                .with_delimiter(Delimiter::Regex(regex::Regex::new("^|&").unwrap()))
                .with_parameter_limit(limit)
                .with_throw_on_limit_exceeded(true)
        };
        assert_decodes(
            "a[]=x&a=y&a[]=z",
            &regex_limit(3),
            json!({"a": ["x", "y", "z"]}),
        );
        assert!(matches!(
            decode("a[]=x&a=y&a[]=z", &regex_limit(2)),
            Err(DecodeError::ParameterLimitExceeded { limit: 2 })
        ));

        // Charset sentinel stays excluded from folded values.
        assert_decodes(
            "utf8=%E2%9C%93&a=1&a[]=2&a=3",
            &DecodeOptions::new().with_charset_sentinel(true),
            json!({"a": ["1", "2", "3"]}),
        );

        // Custom renaming decoder: both plain-first and bracket-first.
        let renaming =
            DecodeOptions::new().with_decoder(Some(DecodeDecoder::new(|input, _, kind| {
                match (kind, input) {
                    (qs_rust::DecodeKind::Key, "foo") => "a".to_owned(),
                    (qs_rust::DecodeKind::Key, "bar") => "a[]".to_owned(),
                    _ => input.to_owned(),
                }
            })));
        assert_decodes(
            "foo=1&bar=2&foo=3",
            &renaming,
            json!({"a": ["1", "2", "3"]}),
        );
        assert_decodes(
            "bar=1&foo=2&bar=3",
            &renaming,
            json!({"a": ["1", "2", "3"]}),
        );
    }

    #[test]
    fn folds_proto_keys_as_ordinary_data_and_keeps_decode_pairs_unchanged() {
        // Unlike JavaScript, Rust maps have no prototype chain, so `__proto__` and keys containing
        // `__proto__` fold like any other ordinary key (intentional non-JS divergence).
        let default = DecodeOptions::new();
        assert_decodes(
            "__proto__[]=x&__proto__=y&__proto__[]=z",
            &default,
            json!({"__proto__": ["x", "y", "z"]}),
        );
        assert_decodes(
            "x__proto__y=1&x__proto__y[]=2&x__proto__y=3",
            &default,
            json!({"x__proto__y": ["1", "2", "3"]}),
        );

        // `decode_pairs` accepts already-separated `(key, Value)` pairs and preserves its existing
        // duplicate-grouping behaviour rather than query-string folding.
        let pairs_out = qs_rust::decode_pairs(
            vec![
                ("a".to_owned(), Value::String("x".to_owned())),
                ("a[]".to_owned(), Value::String("y".to_owned())),
                ("a".to_owned(), Value::String("z".to_owned())),
            ],
            &default,
        )
        .unwrap();
        assert_eq!(
            to_json(&Value::Object(pairs_out)),
            json!({"a": ["x", "z", "y"]})
        );
    }
}
