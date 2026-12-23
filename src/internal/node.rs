//! Internal node tree used while decoding and merging structured data.

use std::collections::{BTreeMap, HashSet};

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
    /// A list node, possibly containing holes.
    Array(ListItems),
    /// A list created by an object-first `strictMerge` conflict wrap.
    ConflictArray(ListItems),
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
        /// Whether this began as an object or holds a named key, so it is an
        /// object past the list limit rather than a stand-in for a list.
        /// Only a list-like overflow object merges lists the way lists merge.
        named: bool,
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
    pub(crate) fn array(items: Vec<Node>) -> Self {
        Self::Array(ListItems::new(items))
    }

    pub(crate) fn conflict_array(items: Vec<Node>) -> Self {
        Self::ConflictArray(ListItems::new(items))
    }

    pub(crate) fn scalar(value: Value) -> Self {
        debug_assert!(value.is_scalar());
        Self::Value(value)
    }

    pub(crate) fn is_undefined(&self) -> bool {
        matches!(self, Self::Undefined)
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

/// How far past its end a list may be written before it is kept sparsely.
const SPARSE_GAP: usize = 32;

/// The slots of a decode list, holes included.
///
/// A list is mostly holes when its indices are far apart or arrive from the top down, as in
/// `a[999]=x&a[998]=y`. Such a list keeps only its elements, so building and merging it costs the
/// elements it holds and not the index it reaches.
#[derive(Clone, Debug)]
pub(crate) struct ListItems {
    slots: Slots,
}

#[derive(Clone, Debug)]
enum Slots {
    Dense {
        items: Vec<Node>,
        /// Carries the occupied count across appends once a list first reaches its limit.
        occupied: Option<usize>,
    },
    Sparse {
        items: BTreeMap<usize, Node>,
        len: usize,
    },
}

impl Default for ListItems {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl ListItems {
    pub(crate) fn new(items: Vec<Node>) -> Self {
        Self {
            slots: Slots::Dense {
                items,
                occupied: None,
            },
        }
    }

    /// A list holding `item` at `index` and holes below it.
    pub(crate) fn single(index: usize, item: Node) -> Self {
        let mut list = Self::default();
        list.place(index, item);
        list
    }

    /// `[first]` followed by the slots of `rest`, as `[first].concat(rest)`, or `None` when that
    /// would be longer than `usize::MAX`.
    pub(crate) fn prepend(first: Node, rest: Self) -> Option<Self> {
        match rest.slots {
            Slots::Dense { items, .. } => {
                let mut merged = Vec::with_capacity(items.len().saturating_add(1));
                merged.push(first);
                merged.extend(items);
                Some(Self::new(merged))
            }
            Slots::Sparse { items, len } => {
                let len = len.checked_add(1)?;
                // Every index was below the old length, so none can overflow when shifted.
                let mut shifted: BTreeMap<usize, Node> = items
                    .into_iter()
                    .map(|(index, item)| (index + 1, item))
                    .collect();
                if !first.is_undefined() {
                    shifted.insert(0, first);
                }
                Some(Self {
                    slots: Slots::Sparse {
                        items: shifted,
                        len,
                    },
                })
            }
        }
    }

    pub(crate) fn len(&self) -> usize {
        match &self.slots {
            Slots::Dense { items, .. } => items.len(),
            Slots::Sparse { len, .. } => *len,
        }
    }

    /// The element at `index`; a hole is `None` or [`Node::Undefined`].
    pub(crate) fn get(&self, index: usize) -> Option<&Node> {
        match &self.slots {
            Slots::Dense { items, .. } => items.get(index),
            Slots::Sparse { items, .. } => items.get(&index),
        }
    }

    /// Every slot, holes as [`Node::Undefined`].
    pub(crate) fn into_vec(self) -> Vec<Node> {
        match self.slots {
            Slots::Dense { items, .. } => items,
            Slots::Sparse { items, len } => {
                let mut dense = Vec::new();
                dense.resize_with(len, || Node::Undefined);
                for (index, item) in items {
                    dense[index] = item;
                }
                dense
            }
        }
    }

    /// The elements with their indices, in index order, without the holes.
    pub(crate) fn into_present(self) -> Vec<(usize, Node)> {
        match self.slots {
            Slots::Dense { items, .. } => items
                .into_iter()
                .enumerate()
                .filter(|(_, item)| !item.is_undefined())
                .collect(),
            Slots::Sparse { items, .. } => items.into_iter().collect(),
        }
    }

    pub(crate) fn occupied(&mut self) -> usize {
        match &mut self.slots {
            Slots::Dense { items, occupied } => *occupied
                .get_or_insert_with(|| items.iter().filter(|item| !item.is_undefined()).count()),
            Slots::Sparse { items, .. } => items.len(),
        }
    }

    /// Appends `item`, or returns `None` and changes nothing when the list is `usize::MAX` long.
    #[must_use]
    pub(crate) fn push(&mut self, item: Node) -> Option<()> {
        match &mut self.slots {
            Slots::Dense { items, occupied } => {
                if let Some(occupied) = occupied {
                    *occupied += usize::from(!item.is_undefined());
                }
                items.push(item);
            }
            Slots::Sparse { items, len } => {
                let next = len.checked_add(1)?;
                if !item.is_undefined() {
                    items.insert(*len, item);
                }
                *len = next;
            }
        }
        Some(())
    }

    /// Writes `item` at `index`, growing the list as needed, and returns what was there.
    ///
    /// `index` must be below `usize::MAX`, as one below `list_limit` or another list's length is.
    pub(crate) fn place(&mut self, index: usize, item: Node) -> Node {
        if let Slots::Dense { items, .. } = &mut self.slots
            // Bound the number of holes per write, even for geometrically growing gaps.
            && index.saturating_sub(items.len()) > SPARSE_GAP
        {
            let len = items.len();
            let sparse = std::mem::take(items)
                .into_iter()
                .enumerate()
                .filter(|(_, item)| !item.is_undefined())
                .collect();
            self.slots = Slots::Sparse { items: sparse, len };
        }

        match &mut self.slots {
            Slots::Dense { items, occupied } => {
                if index >= items.len() {
                    items.resize_with(index + 1, || Node::Undefined);
                }
                let present = usize::from(!item.is_undefined());
                let previous = std::mem::replace(&mut items[index], item);
                if let Some(occupied) = occupied {
                    *occupied = *occupied - usize::from(!previous.is_undefined()) + present;
                }
                previous
            }
            Slots::Sparse { items, len } => {
                *len = (*len).max(index + 1);
                let previous = if item.is_undefined() {
                    items.remove(&index)
                } else {
                    items.insert(index, item)
                };
                previous.unwrap_or(Node::Undefined)
            }
        }
    }
}

impl PartialEq for ListItems {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.clone().into_present() == other.clone().into_present()
    }
}

#[cfg(test)]
mod tests;
