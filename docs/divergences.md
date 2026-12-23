# Divergence Matrix

`qs_rust` uses Node `qs` `6.17.2` as the baseline for shared public query-string semantics, while tracking sibling-port behavior explicitly in three buckets:

- `shared-port default`: Rust adopts the sibling-port extension or fix directly.
- `Node-compatible default`: Rust intentionally keeps Node behavior even when another port diverges.
- `unsupported in Rust`: the behavior depends on host-object/runtime features outside the Rust public API.

## Matrix

| Case | Classification | Rust status | Coverage |
| --- | --- | --- | --- |
| Parameter counting includes skipped charset sentinel parameters and empty-key pairs | Node-compatible default | Kept | `tests/divergences.rs`, `tests/parity_decode.rs` |
| Top-level dotted keys normalize before `depth = 0` preservation when `allow_dots = true` | Node-compatible default | Kept | `tests/divergences.rs`, `tests/parity_decode.rs` |
| Plain and `[]` values of one key (`a=1&a[]=2&a=3`) | Node-compatible default (upstream `0ca5fa89`, after `6.17.2`) | Kept in input order: `1`, `2`, `3`. The `6.17.2` release groups them by spelling: `1`, `3`, `2` | `tests/node_6_17_2.rs` |
| Negative or infinite limits (`depth`, `listLimit`, `parameterLimit`) from dynamic ports | Unsupported in Rust | Rejected at the type level (`usize`) | `tests/porting_ledger.md` |
| Prototype/plain-object/null-prototype host behavior from Node | Unsupported in Rust | Not modeled | `tests/porting_ledger.md` |
| Arbitrary host-object graphs, cycles, reflection-heavy map/object coercions | Unsupported in Rust | Not modeled | `tests/porting_ledger.md` |
| Out-of-range (`> 0x10FFFF`) and lone-surrogate numeric entities in `interpret_numeric_entities` (Decision A, supersedes D4) | Node-compatible default (`qs` 6.17.2) | Decoded as U+FFFD, with bounded ASCII digit parsing and saturating arithmetic so a very long digit run cannot overflow; a high and a low surrogate entity written next to each other combine into one code point; astral `0x10000..=0x10FFFF` decode normally | `tests/divergences.rs`, `src/decode/tests/scalar_helpers.rs`, `tests/node_6_17_2.rs` |
| Hexadecimal numeric entities (`&#x41;`, `&#X41;`) in `interpret_numeric_entities` | Intentional Rust divergence | Decoded like decimal ones, with the same U+FFFD and surrogate-pair rules. Node `qs` leaves them as written | `tests/divergences.rs`, `src/decode/tests/charset.rs`, `src/decode/tests/scalar_helpers.rs` |
| `Format::Whatwg` under `Charset::Iso88591` (Decision D7) | Rust Latin-1 convention | WHATWG escapes `@` and `/` as `%40` and `%2F`, keeps `*` literal and uses one numeric entity per non-Latin-1 code point. The RFC formats follow Node’s Latin-1 safe set. | `tests/divergences.rs`, `tests/node_6_17_2.rs` |
| Canonical numeric bracket/overflow/conflict indices at or above `2^53` (Decision D9) | Shared-port default | Capped at `MAX_SAFE_ARRAY_INDEX = 9_007_199_254_740_991` (`2^53 - 1`) with checked `u64` arithmetic, lazy generated-index provenance, and occupied-key skipping; avoids JS IEEE-754 precision-loss overwrite at `2^53` | `tests/divergences.rs`, `tests/regressions.rs`, `src/merge/tests.rs` |
| Internal `Node::Undefined` hole representation | Rust internal model | Internal `Node::Undefined` represents sparse holes during merge without a separate JS own-`undefined` property distinction; scalar-first sparse array merges (`a=s&a[1]=x`) and empty-bracket combines (`a[][1]=w`) preserve holes before `list_limit` checks identically to Node `qs` `6.17.2` | `tests/divergences.rs`, `tests/regressions.rs`, `src/merge/tests.rs` |
| `encode_dot_in_keys = true` / `decode_dot_in_keys = true` with `allow_dots = false` | Rust option invariant | Public builder methods normalize contradictory flags in either call order: `with_decode_dot_in_keys(true)` / `with_encode_dot_in_keys(true)` auto-enable `allow_dots = true`, while `with_allow_dots(false)` clears `decode_dot_in_keys` / `encode_dot_in_keys` to `false`. `DecodeOptions::validate()` and `EncodeOptions::validate()` also retain `DecodeError::DecodeDotInKeysRequiresAllowDots` / `EncodeError::EncodeDotInKeysRequiresAllowDots` as internal invariant guards (unreachable through the public builder API). | `src/options/encode/tests.rs`, `src/options/decode.rs`, `tests/regressions.rs` |
| `ListFormat::Comma` with `EncodeFilter::Whitelist` and `sort`/`sorter` | Shared-port default | Preserves whitelist selector order (e.g. `[Index(2), Index(0)]` → `a=z,x`) without sorting, while non-comma formats sort stringified array indices | `tests/divergences.rs`, `src/encode/tests/filters.rs` |
| `ListFormat::Comma` with `EncodeFilter::Function` | Shared-port default | The filter is called for the list and then for each element, under the list's own key; Node calls it for the list and then once for the joined text. A replaced element is encoded like any other, including with `encode_values_only`, where Node writes a replacement of the joined text unencoded | `tests/node_6_17_2.rs` |
| `EncodeFilter::Function` replacing the root with a scalar | Shared-port default | The replacement is ignored and the original root is encoded; Node returns an empty string | `src/encode/tests/filters.rs` |
| Capture groups in a `Delimiter::Regex` pattern | Intentional Rust divergence | What a group captures is dropped with the rest of the delimiter, so `(&)` splits exactly like `(?:&)`. Node splits with JavaScript `String.prototype.split`, which puts every captured group between the parts: `a=1&b=2` split on `/(&)/` decodes to `a`, a key `&` and `b`, the captured part takes a `parameterLimit` slot, and a group that does not take part in a match (`/&|(;)/` on `&`) throws a `TypeError` | `tests/divergences.rs` |
| `%5B` and `%5D` in the input of a custom `DecodeDecoder` | Intentional Rust divergence | The decoder receives the key or value as written. Node replaces both with brackets before it calls the decoder. With a decoder that returns its input, `a%5B0%5D=x` is therefore the flat key `a%5B0%5D` in Rust and a list in Node | `tests/divergences.rs` |
| A map that an earlier decode returned for a list past `list_limit`, handed back through `decode_pairs` | Unsupported in Rust | `Value` carries no overflow mark, so the map is an ordinary value: it counts as one element and is not spread, and a strict limit can reject it with `DecodeError::ListLimitExceeded`. Node keeps a mark on the object and, when it is the later value, spreads it without a limit check. A single decode never meets this case, because a strict limit fails before it builds such a map | `tests/divergences.rs` |
| Encode-side function filtering without a public `Undefined` value | Shared-port default | Added as `EncodeFilter::Function` + `FilterResult` | `tests/divergences.rs`, `src/encode/tests/filters.rs` |
| Key-aware custom query decoding | Shared-port default | Added as `DecodeDecoder` + `DecodeKind` | `tests/divergences.rs`, `src/decode/tests/flat.rs` |
| Encode-side custom sorting | Shared-port default | Added as `Sorter`; `SortMode` remains the non-callback convenience layer | `src/encode/tests/helpers.rs` |
| Encode-side custom key/value token encoding | Shared-port default | Added as `EncodeTokenEncoder` + `EncodeToken` | `src/encode/tests/helpers.rs` |
| Comma-list null compaction | Shared-port default | Added as `comma_compact_nulls` opt-in behavior | `tests/divergences.rs`, `src/encode/tests/helpers.rs` |
| Encode depth guard for iterative traversal | Shared-port default | Added as `max_depth` with stable `EncodeError::DepthExceeded` | `src/encode/tests/iterative.rs`, `tests/regressions.rs` |
| Core temporal leaves plus native feature-adapter conversions | Shared-port default | Added as `Value::Temporal`, `TemporalValue`, `TemporalSerializer`, and `chrono_support` / `time_support` conversion helpers | `src/temporal.rs`, `src/chrono_support.rs`, `src/time_support.rs`, `src/serde.rs` |

## Notes

- Node `qs` `6.17.2` is the semantic baseline for shared public behavior, while the C# port remains the architectural reference for internal design choices. Other sibling ports are informative only.
- The public contract is the re-exported surface from `src/lib.rs` together with the intentional boundaries recorded in this matrix and the support/stability policy in `README.md`.
- Public enum `#[non_exhaustive]` policy (introduced in `2.0.0`, retained in `3.x`):
  - Marked `#[non_exhaustive]` (8): `DecodeError`, `EncodeError`, `TemporalValueError` (extensible error taxonomies), plus `Format`, `ListFormat`, `Duplicates`, `SortMode`, and `TemporalValue` (extensible configuration/value enums so future variants such as additional formats or temporal kinds remain semver-compatible).
  - Intentionally exhaustive (8): `Charset` (fixed binary UTF-8 / ISO-8859-1 upstream sentinel pair), `DecodeKind` (binary key/value callback discriminator), `Delimiter` (closed literal string vs regex pair), `WhitelistSelector` (closed object-key vs array-index pair), `EncodeFilter` (closed whitelist vs function pair), `FilterResult` (closed keep/omit/replace callback outcome triple), `EncodeToken` (deliberately kept exhaustive for `EncodeTokenEncoder` callback ergonomics), and `Value` (core AST where exhaustive matching is the primary consumer API).
- Optional features (`serde`, `chrono`, and `time`) follow the same MSRV and platform support policy as the core crate.
- Rust does not silently inherit every sibling-port divergence. When sibling ports disagree and there is no clear shared correction, the crate stays Node-compatible by default.
- Swift-derived encode/decode edge cases are imported selectively:
  - portable public query-string behavior goes into the Node-backed parity suites
  - sentinel/numeric-entity/key-protection and runtime-bridge hardening can stay in local Rust tests when the same behavior is already covered there
- The callback/customization surface is intentionally Rust-specific:
  - no public `Undefined`
  - no arbitrary host-object reflection
  - no cyclic public value graphs
- `decode_pairs` remains a structured-input helper and intentionally bypasses raw query-string behaviors such as delimiter tokenization, charset sentinel detection, numeric-entity interpretation, comma splitting, and numeric-root `[]` list-length checks.
