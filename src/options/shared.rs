//! Shared enums used by both [`super::DecodeOptions`] and
//! [`super::EncodeOptions`].

use regex::Regex;

/// The character set used when encoding or decoding percent-escaped text.
///
/// This enum is intentionally exhaustive because it models the fixed binary
/// UTF-8 / ISO-8859-1 sentinel pair from upstream `qs`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Charset {
    /// UTF-8 semantics.
    #[default]
    Utf8,
    /// ISO-8859-1 semantics.
    Iso88591,
}

impl Charset {
    pub(crate) const UTF8_SENTINEL: &str = "utf8=%E2%9C%93";
    pub(crate) const ISO_SENTINEL: &str = "utf8=%26%2310003%3B";

    pub(crate) fn sentinel(self) -> &'static str {
        match self {
            Self::Utf8 => Self::UTF8_SENTINEL,
            Self::Iso88591 => Self::ISO_SENTINEL,
        }
    }
}

/// The percent-encoding flavor used when building query strings.
///
/// This enum is marked `#[non_exhaustive]` so additional wire-encoding formats
/// can be added without a breaking change.
///
/// ```
/// use qs_rust::Format;
///
/// let label = match Format::Whatwg {
///     Format::Rfc3986 => "rfc3986",
///     Format::Rfc1738 => "rfc1738",
///     Format::Whatwg => "whatwg",
///     _ => "other",
/// };
/// assert_eq!(label, "whatwg");
/// ```
///
/// ```compile_fail,E0004
/// use qs_rust::Format;
///
/// fn describe(format: Format) -> &'static str {
///     match format {
///         Format::Rfc3986 => "rfc3986",
///         Format::Rfc1738 => "rfc1738",
///         Format::Whatwg => "whatwg",
///     }
/// }
/// ```
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Format {
    /// Percent-encode spaces as `%20` (RFC 3986).
    #[default]
    Rfc3986,
    /// Percent-encode spaces as `+` and keep `(` and `)` unencoded (RFC 1738).
    Rfc1738,
    /// WHATWG `application/x-www-form-urlencoded` (`URLSearchParams`) encoding:
    /// spaces as `+`, `A-Za-z0-9-._*` unencoded, and `~`, `(`, `)` percent-encoded.
    Whatwg,
}

/// The list notation used when encoding arrays.
///
/// This enum is marked `#[non_exhaustive]` so future array notations can be
/// introduced without breaking downstream `match` expressions.
///
/// ```
/// use qs_rust::ListFormat;
///
/// let label = match ListFormat::Brackets {
///     ListFormat::Indices => "indices",
///     ListFormat::Brackets => "brackets",
///     ListFormat::Repeat => "repeat",
///     ListFormat::Comma => "comma",
///     _ => "other",
/// };
/// assert_eq!(label, "brackets");
/// ```
///
/// ```compile_fail,E0004
/// use qs_rust::ListFormat;
///
/// fn describe(format: ListFormat) -> &'static str {
///     match format {
///         ListFormat::Indices => "indices",
///         ListFormat::Brackets => "brackets",
///         ListFormat::Repeat => "repeat",
///         ListFormat::Comma => "comma",
///     }
/// }
/// ```
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ListFormat {
    /// Encode arrays as `a[0]=x&a[1]=y`.
    #[default]
    Indices,
    /// Encode arrays as `a[]=x&a[]=y`.
    Brackets,
    /// Encode arrays as `a=x&a=y`.
    Repeat,
    /// Encode arrays as `a=x,y`.
    Comma,
}

/// The strategy used when the same key appears multiple times during decode.
///
/// This enum is marked `#[non_exhaustive]` so additional duplicate-key policies
/// can be added in minor releases.
///
/// ```
/// use qs_rust::Duplicates;
///
/// let label = match Duplicates::Combine {
///     Duplicates::Combine => "combine",
///     Duplicates::First => "first",
///     Duplicates::Last => "last",
///     _ => "other",
/// };
/// assert_eq!(label, "combine");
/// ```
///
/// ```compile_fail,E0004
/// use qs_rust::Duplicates;
///
/// fn describe(duplicates: Duplicates) -> &'static str {
///     match duplicates {
///         Duplicates::Combine => "combine",
///         Duplicates::First => "first",
///         Duplicates::Last => "last",
///     }
/// }
/// ```
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Duplicates {
    /// Combine repeated values into an array when possible.
    #[default]
    Combine,
    /// Keep the first occurrence and ignore later ones.
    First,
    /// Keep the last occurrence and overwrite earlier ones.
    Last,
}

/// The built-in key ordering mode for encoding objects.
///
/// This enum is marked `#[non_exhaustive]` so additional built-in ordering
/// modes can be added without a breaking change.
///
/// ```
/// use qs_rust::SortMode;
///
/// let label = match SortMode::Preserve {
///     SortMode::Preserve => "preserve",
///     SortMode::LexicographicAsc => "asc",
///     _ => "other",
/// };
/// assert_eq!(label, "preserve");
/// ```
///
/// ```compile_fail,E0004
/// use qs_rust::SortMode;
///
/// fn describe(mode: SortMode) -> &'static str {
///     match mode {
///         SortMode::Preserve => "preserve",
///         SortMode::LexicographicAsc => "asc",
///     }
/// }
/// ```
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SortMode {
    /// Preserve the original insertion order.
    #[default]
    Preserve,
    /// Sort keys lexicographically in ascending order.
    LexicographicAsc,
}

/// Identifies whether a custom decoder is processing a key or a value.
///
/// This enum is intentionally exhaustive to keep custom decoder callbacks ergonomic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecodeKind {
    /// The current input is a key component.
    Key,
    /// The current input is a value component.
    Value,
}

/// The query-string delimiter used during decode.
///
/// This enum is intentionally exhaustive over literal string and regex delimiters.
#[derive(Clone, Debug)]
pub enum Delimiter {
    /// Split on a literal string delimiter such as `&` or `;`.
    String(String),
    /// Split on regex matches.
    Regex(Regex),
}

impl Default for Delimiter {
    fn default() -> Self {
        Self::String("&".to_owned())
    }
}

/// A whitelist entry used to select object keys or array indices during
/// encoding.
///
/// This enum is intentionally exhaustive over object-key and array-index selectors.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WhitelistSelector {
    /// Select an object key.
    Key(String),
    /// Select an array index.
    Index(usize),
}
