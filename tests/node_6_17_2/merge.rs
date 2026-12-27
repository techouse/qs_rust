use qs_rust::{DecodeOptions, Value, decode_pairs};
use serde_json::json;

use crate::helpers::{assert_decodes, assert_list_limit_error, to_json};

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
