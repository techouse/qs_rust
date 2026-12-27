## 3.0.0

Aligns decode and encode with Node `qs` `6.17.2`, and ports one fix that upstream made after that release (`0ca5fa89`). This is a major release because `ListFormat::Comma` wire output and custom-encoder invocation order, ISO-8859-1 RFC percent-encoding, numeric-entity replacement, malformed `%` fallback, and several merge/root-ordering decode shapes change observably to match Node `qs` `6.17.2`.

* [BREAKING] **(wire change)** encode each element of a `ListFormat::Comma` list on its own and join them with a literal `,`: `a=b,c` instead of `a=b%2Cc`, in every format and charset and whether or not `encode_values_only` is set; with encoding on, a comma inside an element is still `%2C` (with `encode = false` it stays literal), and the key is encoded unless `encode_values_only` is set. A custom encoder now receives retained elements in order before the key token and joins them with literal commas without another callback
* [BREAKING] **(wire change, `Charset::Iso88591` only)** use the Node Latin-1 safe set for RFC formats: `*`, `@` and `/` are written literally, `~`, `(` and `)` are always escaped (including `(` and `)` under `Format::Rfc1738`), and a space is `+` for `Format::Rfc1738`; `Format::Whatwg` retains its existing escaping, and code points outside Latin-1 remain one numeric entity each
* [BREAKING] decode numeric entities the way Node `qs` `6.17.2` does (with `interpret_numeric_entities`, which applies only under `Charset::Iso88591`; Decision A): a code point above `U+10FFFF` or a lone surrogate half now decodes to `U+FFFD` instead of staying literal, and two adjacent entities forming a surrogate pair combine into one character (with bounded digit parsing); Rust also decodes hexadecimal entities, which Node leaves as written, and the same two changes apply to them
* [BREAKING] merge the values Node `qs` `6.17.2` merges: `''`, `0`, `false` and `null` are real merge values rather than absent (`m[a]=1&m=` keeps both), an object past `list_limit` that began as an object keeps its keys, and structured string decode roots are processed in JavaScript `Object.keys` array-index order (`0..=2^32 - 2` ascending, then insertion order) so collisions such as `[]=x&0=y` and `[0]=x&0=y` decode to `{"0": ["y", "x"]}`
* [BREAKING] with `Charset::Utf8`, leave a value (or key) with a malformed `%` escape undecoded, as `decodeURIComponent` does in Node `qs`: `a=%20%` now decodes to `%20%` instead of ` %` (with `Charset::Iso88591` the valid escapes still decode, so it stays ` %`, as in Node); only `+` still becomes a space, and `%5B`/`%5D` still become brackets
* [FIX] preserve literal Unicode beside Latin-1 percent escapes and plus signs in keys and values, and preserve typed nulls and JavaScript float keys in structured merges
* [FIX] split a query part on its first `=`, as Node does: `q=%5B1%5D=2` is `q` and `[1]=2`, while a bracket group opened before the `=` (`a[>=]=23`) or a literal `]=` still ends the key at that `]=`; a custom `[` or `]` delimiter now splits at the encoded brackets too
* [FIX] handle zero-width boundary matches of a `Delimiter::Regex` the way JavaScript `String.prototype.split` does: an empty match at the start of the current part or at the end of the input is not a split point, so a pattern that can match the empty string there (`^|&`, `&|$`, `(?:)`) adds no empty part at either end and takes no `parameter_limit` slot; a consuming match still splits wherever it falls, so an empty field between two consuming matches (`a=1&&b=2` with `[&]`) or after a trailing one (`a=1&`) still counts, as in Node
* [FIX] combine a `[]` key with no `=` (`a[]&a[]`) with `duplicates` as for any other key, and keep the charset sentinel fast path clean while recognizing either hex case
* [FIX] keep input arrival order for eligible plain and trailing-`[]` spellings sharing a key under `Duplicates::Combine` and `parse_lists = true` (`a=1&a[]=2&a=3` → `["1", "2", "3"]`, `5[]=x&b=1&5=y` → `{"5": ["x", "y"], "b": "1"}`), ported from upstream Node `qs` `0ca5fa89`, a post-`6.17.2` change, so the `6.17.2` release itself still groups the values by spelling: `1`, `3`, `2` (conflicting descendants prevent folding—for example `a=1&a[]=2&a=3&a[][]=4` decodes to `["1", "3", "2", "4"]` under default options—while `__proto__` is folded as ordinary data in Rust maps and `decode_pairs` retains its existing grouping)
* [FIX] treat keys that differ only in the hex case of a decoded dot escape (`a%2Eb` and `a%2eb` with `decode_dot_in_keys`) as one key, in either order
* [FIX] merge a list into an overflow object (a list past `list_limit`) the way lists merge: a free index takes the value, two containers at one index merge, and any other value appends after the highest index, whatever the order of the keys
* [FIX] append an overflow object to a list, or to another overflow object, by spreading its values (`a=x&a=b,c,d` with `comma` and `list_limit = 2` is `x`, `b`, `c`, `d`)
* [FIX] place a plain value at index `0` of an overflow object and shift the rest only when the object already holds index `0`: `a=y&a[20]=x` past `list_limit` keeps `x` at `20`
* [FIX] count the elements of a sparse list, not its length, against `list_limit` when a plain value joins it (`a=s&a[1]=x` with `list_limit = 2` is the list `s`, `x`, not an overflow object, and no longer fails under `throw_on_limit_exceeded`), and wrap an object that follows a plain value in the same `strict_merge` conflict list as the reverse order
* [FIX] tell a comma list that holds one `null` (`a=` or, with `strict_null_handling`, `a`) from one that holds one empty string (always `a=`)
* [FIX] apply the `Format::Rfc1738`/`Format::Whatwg` space rule to text that is not encoded (`encode = false`, or keys under `encode_values_only`): a `%20` in it is written as `+`, as in Node
* [FIX] keep the dot of an empty key segment with `allow_dots` (`{"a": {"": 1}}` is `a.=1`, not `a=1`)
* [FIX] on 32-bit targets with `list_limit` at or near `usize::MAX`, fail with `DecodeError::ListLimitExceeded` when a list would need more than `usize::MAX` slots, instead of panicking on arithmetic overflow (or wrapping the length where overflow checks are off)
* [FIX] join nested `ListFormat::Comma` lists without recursing, traverse filtered values without recursive clones, bound nested comma depth and encode depth on entered whitelist levels, and resolve temporal callbacks once per element
* [PERF] combine duplicate keys and `[]` pushes in linear time, keep far-apart/descending list indices sparse, and bound dense list growth across geometric sparse writes so decoding indexed, reversed, sparse and nested list keys (`a[0]=…&a[1]=…`, `a[i][j]`) scales linearly with input size even when `list_limit` is raised
* [CHORE] pin the Node `qs` comparison fixture to `6.17.2` and expand structured-input, boundary, and decode-scaling regression coverage
* [DOCS] clarify dot-option builder normalization vs internal validation guards (`with_decode_dot_in_keys(true)` normalizes `allow_dots` to `true` on builders) and document `qs` `6.17.2` parity and intentional divergences

### Migration Guide (`2.x` → `3.0.0`)

* **Comma lists on the wire:** `ListFormat::Comma` output changes from `a=b%2Cc` to `a=b,c`. This fixes the round trip: with `with_comma(true)`, `a=b,c` decodes to the list `["b", "c"]`, while the old `a=b%2Cc` decoded to the single string `"b,c"`. A consumer that compares, signs or splits the encoded string itself needs the new form. There is no switch to restore the old output; encode each element yourself and join with `%2C` if you need it. `comma_round_trip`, `strict_null_handling`, `skip_nulls`, `encode_values_only`, `Format` and `Charset` all apply to each element as before.
* **Custom encoders with comma lists:** With `ListFormat::Comma`, the encoder receives retained elements in order before the key token (when enabled). Ordinary elements, including nested lists, use `EncodeToken::Value`. A temporal is serialized once and its text uses `EncodeToken::TextValue`. Nulls and temporals that serialize to `None` produce no value token. The encoder joins the results with literal commas without another callback.
* **Latin-1 output:** only the RFC formats under `Charset::Iso88591` change, and only for `*`, `@`, `/`, `~`, `(` and `)`; every form decodes to the same text.
* **Numeric entities:** with `interpret_numeric_entities` (ISO-8859-1 only), a decimal or hexadecimal entity above `U+10FFFF` or naming a lone surrogate half now decodes to `U+FFFD` instead of staying as literal text, and two entities that form a surrogate pair decode to one character.
* **Merging, `list_limit`, and root numeric collisions:** values such as `''`, `0`, `false` and `null` now take part in merges, an object that outgrew `list_limit` keeps its indices instead of being shifted, and colliding root numeric keys follow JavaScript `Object.keys` ordering (`[]=x&0=y` → `{"0": ["y", "x"]}`). Query strings that mix a plain key with bracket keys of the same name (`a=x&a[b]=y`) are the ones most likely to decode differently; the result matches Node `qs` `6.17.2`, except for the order of plain and `[]` values of one key, which follows the later upstream fix.
* **Unencoded output and empty key segments:** with `encode = false` (or for keys under `encode_values_only`) a `%20` in the text is now written as `+` for `Format::Rfc1738` and `Format::Whatwg`, and `allow_dots` writes `a.=1` for an empty key below `a`.
* **Malformed `%` escapes (UTF-8):** a value with a malformed escape is left as written (`%20%` stays `%20%`) instead of being half decoded.

## 2.0.1

* [FIX] write `Value::F64` like JavaScript `String(x)`, as Node `qs` does: `1e21` as `1e+21` instead of `1000000000000000000000`, `1e-7` as `1e-7` instead of `0.0000001`, `-0.0` as `0`, and infinities as `Infinity`/`-Infinity`; when several shortest digit strings round-trip, the one closest to the exact value is used, as in JavaScript
* [FIX] keep an `f32`'s own shortest digits in the `serde` bridge (`0.1f32` encodes as `0.1`, not `0.10000000149011612`), and format `f32`/`f64` map keys like JavaScript

### Upgrade Notes (`2.0.0` → `2.0.1`)

* **Float output:** numbers from `1e21` up and below `1e-6` now use JavaScript's exponent form (`1e+21`, `1e-7`), and a few 16–17 digit values change in their last digit to match JavaScript. Encode a `Value::String` yourself if you need Rust's `Display` form.

## 2.0.0

* [BREAKING] add `Format::Whatwg` and mark five extensible public enums `#[non_exhaustive]`: `Format`, `ListFormat`, `Duplicates`, `SortMode`, and `TemporalValue` (alongside the already `#[non_exhaustive]` `DecodeError`, `EncodeError`, and `TemporalValueError`); keep `Charset`, `DecodeKind`, `Delimiter`, `WhitelistSelector`, `EncodeFilter`, `FilterResult`, `EncodeToken`, and `Value` intentionally exhaustive
* [FEAT] add `Format::Whatwg` for WHATWG `application/x-www-form-urlencoded` (`URLSearchParams`-compatible UTF-8 percent-encoding: spaces as `+`, `A-Za-z0-9-._*` unencoded, and `~`, `(`, `)` percent-encoded; Latin-1 follows `qs_rust`'s byte-encoding convention)
* [FIX] align decode and encode behavior with Node `qs` `6.17.1`, including `strict_merge` conflict tracking across repeated object/scalar collisions, 2-element colliding-pair `list_limit` enforcement, falsy primitive merge-source skipping, sparse `Undefined` hole preservation in scalar-first merges and empty-bracket combines, `depth = 0` single-wrapping-bracket stripping, `allow_dots` depth-0 dot normalization and stray `]` clamping, case-insensitive `%2e`/`%2E` handling in `decode_dot_in_keys`, and preservation of flat keys after root overflow
* [FIX] cap canonical numeric bracket, overflow, and conflict indices at `9_007_199_254_740_991` (`2^53 - 1`) with checked `u64` arithmetic, lazy generated-index provenance, and occupied-key skipping across consecutive appends and scalar-first shifts (Decision D9)
* [FIX] decode astral numeric entities (`0x10000..=0x10FFFF`) with bounded ASCII decimal parsing while keeping out-of-range (`> 0x10FFFF`) and surrogate entities literal (Decision D4)
* [FIX] align `qs` `6.17.1` encoding details for `Format::Rfc1738` / `Format::Whatwg`, empty-list key formatting, comma-list null compaction, and Latin-1 percent-encoding
* [CHORE] pin Node `qs` comparison fixture to `6.17.1`, add `compile_fail` doctests for all five newly `#[non_exhaustive]` enums verified on stable and MSRV `1.88`, and expand parity, WPT, D9 boundary, and regression suites
* [DOCS] document `qs` `6.17.1` parity, canonical D9 index rules, `#[non_exhaustive]` enum policy, soft comma-overflow scoping, `Format::Whatwg` UTF-8 vs Latin-1 rules, and bracket-grammar parser-differential guidance

### Migration Guide (`1.x` → `2.0.0`)

* **Exhaustive `match` expressions on `Format`, `ListFormat`, `Duplicates`, `SortMode`, and `TemporalValue`:** Add a catch-all arm (`_ => ...`), and handle `Format::Whatwg` wherever formats are dispatched.
* **Irrefutable single-variant `TemporalValue` destructuring:** Because `TemporalValue` is now `#[non_exhaustive]`, `let TemporalValue::DateTime(dt) = value;` fails with `E0005`; switch to `let Some(dt) = value.as_datetime() else { ... };` (since `as_datetime()` returns `Option<&DateTimeValue>`) or a `match` with a wildcard arm.

## 1.0.5

* [FIX] enforce strict `list_limit` checks on each `[]=` comma group before splitting or invoking custom value decoders, closing the bracket-key bypass while preserving non-throwing behavior
* [FIX] apply `encode_dot_in_keys` to top-level primitive-valued keys, preserving literal dots through round trips and function filters
* [CHORE] expand Node `qs` 6.16.0 parity coverage for strict comma-group boundaries and top-level dotted keys
* [DOCS] update the Node semantic baseline to 6.16.0 and clarify strict inner comma-group limits

## 1.0.4

* [FIX] align cumulative `list_limit` handling with Node `qs` 6.15.3 across duplicate keys, comma values, bracket notation, mixed scalar/index/append paths, sparse lists, and nested merges, including strict `DecodeError::ListLimitExceeded` errors and numeric-key overflow fallback
* [FIX] count comma groups assigned through `a[]=` as one outer list element and preserve Node-compatible custom-decoder invocation order for immediate and cumulative limit failures
* [FIX] preserve overflow-object metadata and numeric indices through later scalar, array, object, sparse, and nested merges
* [CHORE] update the Node comparison fixture to `qs` 6.15.3 and expand parity coverage for mixed list growth, all 18 upstream unbalanced-bracket cases, and valid astral-character boundaries
* [DOCS] document the `qs` 6.15.3 semantic baseline and cumulative list-limit behavior across README, rustdoc, divergence and comparison docs, and `skills/qs-rust/SKILL.md`
* [CHORE] streamline overflow merges by queueing array-source entries directly, preserving order and undefined filtering without an intermediate `IndexMap`

## 1.0.3

* [FEAT] add `DecodeOptions::with_strict_merge` / `strict_merge` for Node `qs` `strictMerge` parity, defaulting to modern object/scalar array wrapping while supporting the legacy scalar-key merge mode
* [FIX] align decode duplicate handling with Node `qs` by combining bracket-array assignments under `Duplicates::First` and `Duplicates::Last` while preserving normal duplicate behavior for plain keys
* [FIX] align decode key parsing with Node `qs` 6.15.2, including depth-zero dot normalization, unterminated and nested bracket groups, literal bracket text, trailing text after closed brackets, and encoded-bracket cases
* [FIX] align stringify behavior with Node `qs` 6.15.2 for charset-sentinel delimiters, strict-null RFC1738 key-only formatting, and comma-array null handling
* [CHORE] update the Node comparison fixture to `qs` 6.15.2 and expand Node-backed parse/stringify parity coverage for the upstream 6.15.0-6.15.2 changes
* [DOCS] document the `qs` 6.15.2 semantic baseline, pnpm-based comparison fixture setup, bracket duplicate behavior, and `strict_merge` legacy-mode decode output

## 1.0.2

* [CHORE] update `rand` from 0.9.2 to 0.9.4
* [CHORE] bump `indexmap` from 2.13.1 to 2.14.0
* [CHORE] bump Node `qs` from 6.15.0 to 6.15.1 in

## 1.0.1

* [FIX] remove `serde` temporal helper warnings by cfg-gating imports that are only needed when `chrono` or `time` support is enabled
* [CHORE] expand decode, encode, temporal, and public-surface regression coverage, including WPT URL-encoded compatibility cases and broader internal helper tests
* [CHORE] move inline unit tests into dedicated `tests.rs` modules to keep production modules smaller and test coverage easier to maintain
* [CHORE] improve CI and release verification by deriving the MSRV from `Cargo.toml`, adding an aggregate required job, pinning the `dtolnay/rust-toolchain` action, and hardening package-list validation
* [CHORE] update dependencies and packaging metadata, including `codecov-action` v6, `indexmap` 2.13.1, removal of the unused `encoding_rs` dependency, and excluding `.codacy.yml` from the published crate
* [CHORE] refresh repository metadata and local tooling support with README badge/license cleanup, Codacy test-file exclusions, and macOS-specific ignore rules

## 1.0.0

Initial stable release.
