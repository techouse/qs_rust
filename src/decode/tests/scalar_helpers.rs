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
fn numeric_entities_decode_astral_and_leading_zeros_and_keep_out_of_range_literal() {
    // U24: astral plane (0x10000..=0x10FFFF)
    assert_eq!(interpret_numeric_entities("&#65536;"), "\u{10000}");
    assert_eq!(interpret_numeric_entities("&#128512;"), "😀");
    assert_eq!(interpret_numeric_entities("&#1114111;"), "\u{10FFFF}");

    // Leading zeros including all-zero NUL entity
    assert_eq!(interpret_numeric_entities("&#0;"), "\0");
    assert_eq!(interpret_numeric_entities("&#0000;"), "\0");
    assert_eq!(interpret_numeric_entities("&#000065;"), "A");
    assert_eq!(interpret_numeric_entities("&#00128512;"), "😀");

    // Decision D4: out-of-range > 0x10FFFF and surrogates stay literal (including huge digit strings)
    assert_eq!(interpret_numeric_entities("&#1114112;"), "&#1114112;");
    assert_eq!(interpret_numeric_entities("&#55296;"), "&#55296;");
    assert_eq!(interpret_numeric_entities("&#57343;"), "&#57343;");
    assert_eq!(interpret_numeric_entities("&#4294967296;"), "&#4294967296;");
    let huge = format!("&#1{};", "0".repeat(4300));
    assert_eq!(interpret_numeric_entities(&huge), huge);
}
