//! Floats are written like JavaScript `String(x)`. Expected values come from
//! Node qs 6.17.1 `stringify`.

use qs_rust::{EncodeOptions, ListFormat, Value, encode};

fn object(entries: Vec<(&str, Value)>) -> Value {
    Value::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

#[test]
fn encodes_floats_like_qs() {
    let cases: &[(f64, &str, &str)] = &[
        (1e20, "a=100000000000000000000", "a=100000000000000000000"),
        (1e21, "a=1e%2B21", "a=1e+21"),
        (1.5e300, "a=1.5e%2B300", "a=1.5e+300"),
        (1e-6, "a=0.000001", "a=0.000001"),
        (1e-7, "a=1e-7", "a=1e-7"),
        (-1.5e-7, "a=-1.5e-7", "a=-1.5e-7"),
        (2.0, "a=2", "a=2"),
        (-0.0, "a=0", "a=0"),
        (f64::NAN, "a=NaN", "a=NaN"),
        (f64::NEG_INFINITY, "a=-Infinity", "a=-Infinity"),
    ];
    for (value, encoded, unencoded) in cases {
        let data = object(vec![("a", Value::F64(*value))]);
        assert_eq!(encode(&data, &EncodeOptions::new()).unwrap(), *encoded);
        assert_eq!(
            encode(&data, &EncodeOptions::new().with_encode(false)).unwrap(),
            *unencoded
        );
    }
}

#[test]
fn encodes_nested_and_list_floats_like_qs() {
    let data = object(vec![
        ("a", object(vec![("b", Value::F64(1e20))])),
        ("c", Value::Array(vec![Value::F64(1e-7), Value::F64(2.5)])),
    ]);
    let expected = "a[b]=100000000000000000000&c[0]=1e-7&c[1]=2.5";
    assert_eq!(
        encode(&data, &EncodeOptions::new().with_encode(false)).unwrap(),
        expected
    );
    assert_eq!(
        encode(&data, &EncodeOptions::new().with_encode_values_only(true)).unwrap(),
        expected
    );
}

#[test]
fn encodes_comma_lists_of_floats_like_qs() {
    let data = object(vec![(
        "a",
        Value::Array(vec![Value::F64(1e20), Value::F64(1e-7), Value::F64(2.5)]),
    )]);
    let comma = EncodeOptions::new().with_list_format(ListFormat::Comma);
    assert_eq!(
        encode(&data, &comma.clone().with_encode(false)).unwrap(),
        "a=100000000000000000000,1e-7,2.5"
    );
    assert_eq!(
        encode(&data, &comma).unwrap(),
        "a=100000000000000000000%2C1e-7%2C2.5"
    );
}

#[cfg(feature = "serde")]
#[test]
fn serde_keeps_f32_digits_and_formats_float_keys() {
    use std::collections::BTreeMap;

    #[derive(serde::Serialize)]
    struct Query {
        ratio: f32,
        big: f64,
    }

    let options = EncodeOptions::new().with_encode(false);
    assert_eq!(
        qs_rust::to_string(
            &Query {
                ratio: 0.1,
                big: 1e21
            },
            &options
        )
        .unwrap(),
        "ratio=0.1&big=1e+21"
    );

    // JavaScript turns a numeric property key into String(key): { a: { [1e21]: 2, [1e20]: 0.5 } }.
    struct FloatKeys;
    impl serde::Serialize for FloatKeys {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeMap;
            let mut map = serializer.serialize_map(Some(2))?;
            map.serialize_entry(&1e21_f64, &2.0_f64)?;
            map.serialize_entry(&1e20_f32, &0.5_f64)?;
            map.end()
        }
    }

    let mut nested: BTreeMap<&str, FloatKeys> = BTreeMap::new();
    nested.insert("a", FloatKeys);
    assert_eq!(
        qs_rust::to_string(&nested, &options).unwrap(),
        "a[1e+21]=2&a[100000000000000000000]=0.5"
    );

    // 1.00390625 (bits 0x3f80_8000) lies halfway between 1.0039062 and 1.0039063; like the key formatter, a value
    // takes the even one (Rust's `Display` writes 1.0039063).
    struct TiedF32;
    impl serde::Serialize for TiedF32 {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeMap;
            let mut map = serializer.serialize_map(Some(1))?;
            let tie = f32::from_bits(0x3f80_8000);
            map.serialize_entry(&tie, &tie)?;
            map.end()
        }
    }

    let mut tied: BTreeMap<&str, TiedF32> = BTreeMap::new();
    tied.insert("a", TiedF32);
    assert_eq!(
        qs_rust::to_string(&tied, &options).unwrap(),
        "a[1.0039062]=1.0039062"
    );

    // Negative zero keeps its sign in the Value, as it does for f64.
    for value in [
        qs_rust::to_value(&-0.0_f32).unwrap(),
        qs_rust::to_value(&-0.0_f64).unwrap(),
    ] {
        match value {
            Value::F64(number) => assert!(number == 0.0 && number.is_sign_negative()),
            other => panic!("expected Value::F64, got {other:?}"),
        }
    }
}
