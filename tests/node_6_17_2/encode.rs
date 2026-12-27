use qs_rust::{
    Charset, EncodeFilter, EncodeOptions, FilterResult, Format, FunctionFilter, ListFormat, Value,
    WhitelistSelector, encode,
};
use serde_json::json;

use crate::helpers::{assert_encodes, to_value};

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
            .args(["--exact", "encode::filtered_depth_check_on_a_small_stack"])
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
