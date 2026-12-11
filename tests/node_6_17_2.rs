//! Regression tests for the behaviour of Node `qs` 6.17.2.
//!
//! Every expectation was recorded from `qs@6.17.2` itself, so none of these tests needs Node at
//! run time. The Node-backed parity suites cover the same ground against the installed fixture.

use qs_rust::{Charset, DecodeOptions, Delimiter, Duplicates, Value, decode};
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
    fn a_failed_decode_still_turns_encoded_brackets_into_brackets() {
        let options = DecodeOptions::new();
        assert_decodes("a=%5Bx%5D%zz", &options, json!({ "a": "[x]%zz" }));
        assert_decodes("a=%FF%5b+x", &options, json!({ "a": "%FF[ x" }));
        assert_decodes("a%5Bb%5D%zz=1", &options, json!({ "a": { "b": "1" } }));
        assert_decodes("%5B%zz%5D=1", &options, json!({ "%zz": "1" }));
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
