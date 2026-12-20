use super::{
    Charset, DecodeDecoder, DecodeKind, DecodeOptions, Node, Value, decode_component,
    interpret_numeric_entities, interpret_numeric_entities_in_node,
};

#[test]
fn scalar_helpers_cover_custom_decoders_and_recursive_numeric_entity_nodes() {
    let options = DecodeOptions::new().with_decoder(Some(DecodeDecoder::new(
        |input, _charset, kind| match kind {
            DecodeKind::Value => input.to_ascii_uppercase(),
            DecodeKind::Key => input.to_owned(),
        },
    )));
    assert_eq!(
        decode_component("plain", Charset::Utf8, DecodeKind::Value, &options),
        "PLAIN"
    );
    assert_eq!(interpret_numeric_entities("plain"), "plain");

    let interpreted = interpret_numeric_entities_in_node(Node::array(vec![
        Node::scalar(Value::String("&#65;".to_owned())),
        Node::scalar(Value::String("plain".to_owned())),
    ]));
    assert_eq!(
        interpreted,
        Node::array(vec![
            Node::scalar(Value::String("A".to_owned())),
            Node::scalar(Value::String("plain".to_owned())),
        ])
    );

    let untouched_object = Node::Object([("field".to_owned(), Node::scalar(Value::Null))].into());
    assert_eq!(
        interpret_numeric_entities_in_node(untouched_object.clone()),
        untouched_object
    );
}

#[test]
fn numeric_entities_decode_astral_and_leading_zeros_and_turn_out_of_range_and_lone_surrogates_into_the_replacement_character()
 {
    // U24: astral plane (0x10000..=0x10FFFF)
    assert_eq!(interpret_numeric_entities("&#65536;"), "\u{10000}");
    assert_eq!(interpret_numeric_entities("&#128512;"), "😀");
    assert_eq!(interpret_numeric_entities("&#1114111;"), "\u{10FFFF}");

    // Leading zeros including all-zero NUL entity
    assert_eq!(interpret_numeric_entities("&#0;"), "\0");
    assert_eq!(interpret_numeric_entities("&#0000;"), "\0");
    assert_eq!(interpret_numeric_entities("&#000065;"), "A");
    assert_eq!(interpret_numeric_entities("&#00128512;"), "😀");

    // Decision A (Node `qs` 6.17.2): out-of-range > 0x10FFFF and lone surrogate halves are
    // U+FFFD, including huge digit strings, with bounded digit parsing.
    assert_eq!(interpret_numeric_entities("&#1114112;"), "\u{FFFD}");
    assert_eq!(interpret_numeric_entities("&#55296;"), "\u{FFFD}");
    assert_eq!(interpret_numeric_entities("&#57343;"), "\u{FFFD}");
    assert_eq!(interpret_numeric_entities("&#4294967296;"), "\u{FFFD}");
    assert_eq!(interpret_numeric_entities("&#4294967356;"), "\u{FFFD}");
    assert_eq!(interpret_numeric_entities("&#x110000;"), "\u{FFFD}");
    let huge = format!("&#1{};", "0".repeat(4300));
    assert_eq!(interpret_numeric_entities(&huge), "\u{FFFD}");
    let very_long = format!("a&#{};b", "9".repeat(5000));
    assert_eq!(interpret_numeric_entities(&very_long), "a\u{FFFD}b");
    let very_long_hex = format!("a&#x{};b", "F".repeat(5000));
    assert_eq!(interpret_numeric_entities(&very_long_hex), "a\u{FFFD}b");

    // A high surrogate entity followed directly by a low one is one code point, wherever it
    // appears; a half without its partner is U+FFFD.
    assert_eq!(interpret_numeric_entities("&#55357;&#56832;"), "😀");
    assert_eq!(interpret_numeric_entities("x&#55357;&#56832;y"), "x😀y");
    assert_eq!(
        interpret_numeric_entities("&#55357;&#56832;&#55357;&#56832;"),
        "😀😀"
    );
    assert_eq!(interpret_numeric_entities("&#56319;&#56320;"), "\u{10FC00}");
    assert_eq!(
        interpret_numeric_entities("&#55357;&#55357;&#56832;"),
        "\u{FFFD}😀"
    );
    assert_eq!(
        interpret_numeric_entities("&#55357;&#56832;&#56832;"),
        "😀\u{FFFD}"
    );
    assert_eq!(interpret_numeric_entities("&#55357;&#65;"), "\u{FFFD}A");
    assert_eq!(
        interpret_numeric_entities("&#56832;&#55357;"),
        "\u{FFFD}\u{FFFD}"
    );
    assert_eq!(
        interpret_numeric_entities("&#55357;x&#56832;"),
        "\u{FFFD}x\u{FFFD}"
    );
    assert_eq!(interpret_numeric_entities("&#xD83D;&#xDE00;"), "😀");
}
