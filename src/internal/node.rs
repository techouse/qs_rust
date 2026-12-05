//! Internal node tree used while decoding and merging structured data.

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::value::Value;

/// The internal decode tree.
///
/// Unlike the public [`Value`] model, this representation can carry
/// placeholders and overflow-object state while the decode pipeline is still
/// assembling the final structure.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Node {
    /// A placeholder used while compacting or merging sparse structures.
    Undefined,
    /// A finalized scalar or already-materialized public value.
    Value(Value),
    /// A dense list node.
    Array(Vec<Node>),
    /// A list created by an object-first `strictMerge` conflict wrap.
    ConflictArray(Vec<Node>),
    /// An ordered object node.
    Object(IndexMap<String, Node>),
    /// A numeric-keyed object used once list growth has overflowed list rules.
    OverflowObject {
        /// The accumulated entries.
        entries: IndexMap<String, Node>,
        /// The greatest numeric index observed so far.
        max_index: u64,
        /// Lazily tracked indices generated past `MAX_SAFE_ARRAY_INDEX`.
        generated_indices: Option<HashSet<u64>>,
    },
    /// A map converted from a conflict array, tracking its next conflict index.
    ConflictObject {
        /// The accumulated entries.
        entries: IndexMap<String, Node>,
        /// The greatest numeric index observed so far.
        max_index: u64,
    },
}

impl Node {
    pub(crate) fn scalar(value: Value) -> Self {
        debug_assert!(value.is_scalar());
        Self::Value(value)
    }

    pub(crate) fn is_undefined(&self) -> bool {
        matches!(self, Self::Undefined)
    }

    pub(crate) fn is_falsy_merge_source(&self) -> bool {
        matches!(
            self,
            Self::Undefined
                | Self::Value(Value::Null)
                | Self::Value(Value::Bool(false))
                | Self::Value(Value::I64(0))
                | Self::Value(Value::U64(0))
        ) || matches!(self, Self::Value(Value::F64(value)) if *value == 0.0 || value.is_nan())
            || matches!(self, Self::Value(Value::String(text)) if text.is_empty())
    }

    pub(crate) fn is_map_like(&self) -> bool {
        matches!(
            self,
            Self::Object(_) | Self::OverflowObject { .. } | Self::ConflictObject { .. }
        )
    }

    pub(crate) fn is_list_like(&self) -> bool {
        matches!(self, Self::Array(_) | Self::ConflictArray(_))
    }

    pub(crate) fn is_container(&self) -> bool {
        self.is_map_like() || self.is_list_like()
    }
}
