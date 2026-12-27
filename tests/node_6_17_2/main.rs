//! Regression tests for the behaviour of Node `qs` 6.17.2.
//!
//! Expectations were recorded from `qs@6.17.2` itself, so none of these tests needs Node at run
//! time. The Node-backed parity suites cover the same ground against the installed fixture.
//!
//! Not recorded from 6.17.2:
//!
//! - `bracket_spelling_order_0ca5fa89`, and the `a=x&a[]=y&a=z&a=w` case in `merging`, follow the
//!   upstream commit `0ca5fa89`, made after the 6.17.2 release.
//! - Rust options that Node does not have: `max_depth` and `comma_compact_nulls`.
//! - Rust differences that `docs/divergences.md` lists: `Format::Whatwg` in ISO-8859-1, a function
//!   filter on a comma list, a comma string given to `decode_pairs`, and `__proto__` kept as
//!   ordinary data.

mod decode;
mod delimiters;
mod encode;
mod helpers;
mod merge;
mod spelling;
mod upstream;
