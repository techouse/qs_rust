pub(super) use super::merge;
pub(super) use crate::internal::node::Node;
pub(super) use crate::options::DecodeOptions;
pub(super) use crate::value::Value;

pub(super) fn scalar(value: &str) -> Node {
    Node::scalar(Value::String(value.to_owned()))
}

pub(super) fn boolean(value: bool) -> Node {
    Node::scalar(Value::Bool(value))
}

mod conflicts;
mod lists;
mod maps;
mod overflow;
mod overflow_provenance;
