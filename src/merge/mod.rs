//! Structured node merge logic used during decode.

mod engine;
mod list;
mod map;
mod overflow;

pub(crate) use self::engine::merge;

#[cfg(test)]
use self::map::map_entries;

#[cfg(test)]
mod tests;
