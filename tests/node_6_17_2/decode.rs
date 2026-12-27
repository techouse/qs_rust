use qs_rust::{Charset, DecodeDecoder, DecodeOptions, Delimiter, Duplicates, decode};
use serde_json::json;

use crate::helpers::{assert_decodes, assert_list_limit_error};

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
