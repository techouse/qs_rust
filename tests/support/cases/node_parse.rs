use qs_rust::{Charset, DecodeOptions, Delimiter, Duplicates};
use regex::Regex;

use super::{CaseMeta, DecodeParityCase};

pub(crate) fn cases() -> Vec<DecodeParityCase> {
    let mut cases = vec![
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "parses a simple string",
                "basic",
                true,
            ),
            "a=b&c=d",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new("node-qs", "parse.js", "comma false", "comma", true),
            "a=b,c",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new("node-qs", "parse.js", "comma true", "comma", true),
            "a=b,c",
            DecodeOptions::new().with_comma(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new("node-qs", "parse.js", "allow dots", "dot notation", true),
            "user.name.first=alice",
            DecodeOptions::new().with_allow_dots(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "decode dot in keys",
                "dot notation",
                true,
            ),
            "name%252Eobj.first=John",
            DecodeOptions::new().with_decode_dot_in_keys(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "allows empty arrays in values",
                "empty arrays",
                true,
            ),
            "foo[]",
            DecodeOptions::new()
                .with_allow_empty_lists(true)
                .with_strict_null_handling(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "uses original key when depth is zero",
                "depth",
                true,
            ),
            "a[b][c]=d",
            DecodeOptions::new().with_depth(0),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "normalizes dots before applying depth zero",
                "depth",
                true,
            ),
            "a.b=c",
            DecodeOptions::new().with_allow_dots(true).with_depth(0),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "only parses one level when depth is one",
                "depth",
                true,
            ),
            "a[b][c][d]=e",
            DecodeOptions::new().with_depth(1),
        ),
        DecodeParityCase::new(
            CaseMeta::new("node-qs", "parse.js", "strict depth throws", "depth", true),
            "a[b][c][d]=e",
            DecodeOptions::new().with_depth(1).with_strict_depth(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "literal empty brackets inside bracket group",
                "brackets",
                true,
            ),
            "search[withbracket[]]=foobar",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "single-level literal empty brackets inside bracket group",
                "brackets",
                true,
            ),
            "a[b[]]=c",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "outer array push with literal empty brackets inside child group",
                "brackets",
                true,
            ),
            "list[][x[]]=y",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "nested bracket pairs stay literal inside bracket group",
                "brackets",
                true,
            ),
            "a[b[c[]]]=d",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "depth limit preserves literal nested bracket group",
                "depth",
                true,
            ),
            "a[b[c[]]][d]=e",
            DecodeOptions::new().with_depth(1),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "unterminated bracket group stays one literal segment",
                "brackets",
                true,
            ),
            "a[[]b=c",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "trailing text after bracket group is ignored",
                "brackets",
                true,
            ),
            "a[b]tail=x",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "stringify.js",
                "top-level percent-encoded bracket text is not mangled",
                "encoded brackets",
                true,
            ),
            "a%25255Bb=c",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "stringify.js",
                "top-level percent-encoded closing bracket text is not mangled",
                "encoded brackets",
                true,
            ),
            "a%25255Db=c",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "stringify.js",
                "nested percent-encoded bracket text is not mangled",
                "encoded brackets",
                true,
            ),
            "a%5Bb%25255Bc%5D=d",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "parses an explicit array",
                "arrays",
                true,
            ),
            "a[]=b&a[]=c",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "indexed array within limit",
                "arrays",
                true,
            ),
            "a[4]=b",
            DecodeOptions::new()
                .with_list_limit(5)
                .with_allow_sparse_lists(true)
                .with_throw_on_limit_exceeded(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "indexed array over limit converts to object",
                "arrays",
                true,
            ),
            "a[1001]=b",
            DecodeOptions::new().with_list_limit(1000),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "alternative string delimiter",
                "delimiter",
                true,
            ),
            "a=b;c=d",
            DecodeOptions::new().with_delimiter(Delimiter::String(";".to_owned())),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "alternative regex delimiter",
                "delimiter",
                true,
            ),
            "a=b;c=d,e=f",
            DecodeOptions::new().with_delimiter(Delimiter::Regex(Regex::new("[;,]").unwrap())),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "ignore query prefix",
                "delimiter",
                true,
            ),
            "?a=b&c=d",
            DecodeOptions::new().with_ignore_query_prefix(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new("node-qs", "parse.js", "parse arrays false", "arrays", true),
            "a[]=b&a[0]=c",
            DecodeOptions::new().with_parse_lists(false),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "compacts sparse arrays",
                "sparse arrays",
                true,
            ),
            "a[1]=b&a[3]=c",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "parses sparse arrays",
                "sparse arrays",
                true,
            ),
            "a[1]=b&a[3]=c",
            DecodeOptions::new().with_allow_sparse_lists(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "charset sentinel switches to latin1",
                "charset",
                true,
            ),
            "utf8=%26%2310003%3B&%F8=%F8",
            DecodeOptions::new()
                .with_charset(Charset::Utf8)
                .with_charset_sentinel(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "numeric entities in latin1",
                "charset",
                true,
            ),
            "name=%26%239786%3B",
            DecodeOptions::new()
                .with_charset(Charset::Iso88591)
                .with_interpret_numeric_entities(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "malformed uri characters",
                "decoding",
                true,
            ),
            "a=%E0%A4%A",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "duplicates first",
                "duplicates",
                true,
            ),
            "foo=bar&foo=baz",
            DecodeOptions::new().with_duplicates(Duplicates::First),
        ),
        DecodeParityCase::new(
            CaseMeta::new("node-qs", "parse.js", "duplicates last", "duplicates", true),
            "foo=bar&foo=baz",
            DecodeOptions::new().with_duplicates(Duplicates::Last),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "bracket notation combines with duplicates first",
                "duplicates",
                true,
            ),
            "a=1&a=2&b[]=1&b[]=2",
            DecodeOptions::new().with_duplicates(Duplicates::First),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "bracket notation combines with duplicates last",
                "duplicates",
                true,
            ),
            "a=1&a=2&b[]=1&b[]=2",
            DecodeOptions::new().with_duplicates(Duplicates::Last),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "strict null handling",
                "null handling",
                true,
            ),
            "flag",
            DecodeOptions::new().with_strict_null_handling(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "parameter limit throws",
                "parameter limit",
                true,
            ),
            "a=1&b=2&c=3",
            DecodeOptions::new()
                .with_parameter_limit(2)
                .with_throw_on_limit_exceeded(true),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "empty keys skipped",
                "empty keys",
                true,
            ),
            "=x&=y&a=1",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new("node-qs", "parse.js", "root collisions", "merging", true),
            "a=1&a[b]=2",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "strict merge wraps object then scalar conflicts by default",
                "merging",
                true,
            ),
            "a[b]=c&a=d",
            DecodeOptions::new(),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "legacy merge adds scalar string keys when strict merge is disabled",
                "merging",
                true,
            ),
            "a[b]=c&a=d",
            DecodeOptions::new().with_strict_merge(false),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "legacy merge ignores empty assigned scalars",
                "merging",
                true,
            ),
            "a[b]=c&a=",
            DecodeOptions::new().with_strict_merge(false),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "legacy merge ignores empty missing-value scalars",
                "merging",
                true,
            ),
            "a[b]=c&a",
            DecodeOptions::new().with_strict_merge(false),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "comma list within limit",
                "comma",
                true,
            ),
            "a=1,2,3",
            DecodeOptions::new().with_comma(true).with_list_limit(5),
        ),
        DecodeParityCase::new(
            CaseMeta::new("node-qs", "parse.js", "comma list at limit", "comma", true),
            "a=1,2,3",
            DecodeOptions::new().with_comma(true).with_list_limit(3),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "comma list over limit converts to object",
                "comma",
                true,
            ),
            "a=1,2,3,4",
            DecodeOptions::new().with_comma(true).with_list_limit(3),
        ),
        DecodeParityCase::new(
            CaseMeta::new(
                "node-qs",
                "parse.js",
                "comma list over limit throws",
                "comma",
                true,
            ),
            "a=1,2,3,4",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(3)
                .with_throw_on_limit_exceeded(true),
        ),
    ];
    cases.extend(qs_6_15_3_cases());
    cases.extend(qs_6_16_0_cases());
    cases.extend(qs_6_17_1_cases());
    cases
}

fn qs_6_15_3_cases() -> Vec<DecodeParityCase> {
    vec![
        node_parse_case(
            "mixed scalar then index enforces cumulative list limit",
            "list limits",
            "a=x&a[0]=y",
            DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "mixed index then append enforces cumulative list limit",
            "list limits",
            "a[0]=x&a[]=y",
            DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "duplicate scalars enforce cumulative list limit",
            "list limits",
            "a=x&a=y",
            DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "duplicate bracket values enforce cumulative list limit",
            "list limits",
            "a[]=x&a[]=y",
            DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "indexed list then scalar enforces cumulative list limit",
            "list limits",
            "a[0]=1&a[1]=2&a=3",
            DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "mixed index then scalar promotes on cumulative overflow",
            "list limits",
            "a[0]=x&a=y",
            DecodeOptions::new().with_list_limit(1),
        ),
        node_parse_case(
            "mixed index then append promotes on cumulative overflow",
            "list limits",
            "a[0]=x&a[]=y",
            DecodeOptions::new().with_list_limit(1),
        ),
        node_parse_case(
            "mixed overflow keeps later append indices",
            "list limits",
            "a[0]=x&a=y&a[]=z",
            DecodeOptions::new().with_list_limit(1),
        ),
        node_parse_case(
            "sparse overflow allows a later null to fill an omitted index",
            "list limits",
            "a[1]=x&a=y&a[0]",
            DecodeOptions::new()
                .with_list_limit(2)
                .with_strict_null_handling(true),
        ),
        node_parse_case(
            "nested mixed list growth enforces cumulative limit",
            "list limits",
            "a[b][0]=x&a[b][]=y",
            DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "cumulative comma growth succeeds at limit",
            "comma",
            "a=1,2,3&a=4,5",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(5)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "cumulative comma growth throws over limit",
            "comma",
            "a=1,2,3&a=4,5,6",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(5)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "cumulative comma growth softly promotes over limit",
            "comma",
            "a=1,2,3&a=4,5,6",
            DecodeOptions::new().with_comma(true).with_list_limit(5),
        ),
        node_parse_case(
            "later comma token throws after earlier cumulative overflow",
            "comma",
            "a=v,v,v,v,v&a=v,v,v,v,v&a=v,v,v,v,v",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(5)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "nested flat comma value throws before splitting",
            "comma",
            "a[b]=1,2,3,4,5,6",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(5)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "multiple bracketed comma groups count as outer items",
            "comma",
            "a[]=1,2,3&a[]=4,5,6",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(5)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "bracketed comma group softly overflows at zero outer items",
            "comma",
            "a[]=1,2",
            DecodeOptions::new().with_comma(true).with_list_limit(0),
        ),
        node_parse_case(
            "bracketed comma group throws at zero outer items",
            "comma",
            "a[]=1,2",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(0)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "unclosed group after a parent",
            "unbalanced brackets",
            "a[bc=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "bare unclosed bracket after a parent",
            "unbalanced brackets",
            "a[=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "unclosed group after a valid group",
            "unbalanced brackets",
            "a[b][c=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "unclosed group after trailing text",
            "unbalanced brackets",
            "a[b]c[d=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "issue 558 custom tag reproduction",
            "unbalanced brackets",
            "filters[customtags:Env: Prod=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "stray close before unclosed group",
            "unbalanced brackets",
            "][a=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "stray close inside parent before unclosed group",
            "unbalanced brackets",
            "a][b=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "unclosed group containing inner bracket",
            "unbalanced brackets",
            "a[b[c=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "unbalanced group containing inner close bracket",
            "unbalanced brackets",
            "a[b[c]=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "unclosed inner bracket group after valid group",
            "unbalanced brackets",
            "a[b][c[d=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "key starts with unclosed bracket",
            "unbalanced brackets",
            "[abc=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "key starts with unbalanced bracket group",
            "unbalanced brackets",
            "[[]b=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "depth budget leaves final unclosed remainder literal",
            "unbalanced brackets",
            "a[b]c[d]e[f=v",
            DecodeOptions::new().with_depth(5),
        ),
        node_parse_case(
            "low depth leaves more unclosed remainder literal",
            "unbalanced brackets",
            "a[b]c[d]e[f=v",
            DecodeOptions::new().with_depth(1),
        ),
        node_parse_case(
            "depth zero keeps unbalanced key literal",
            "unbalanced brackets",
            "a[bc=v",
            DecodeOptions::new().with_depth(0),
        ),
        node_parse_case(
            "allow dots preserves trailing unclosed bracket",
            "unbalanced brackets",
            "a.b[c=v",
            DecodeOptions::new().with_allow_dots(true),
        ),
        node_parse_case(
            "stray close without open bracket stays flat",
            "unbalanced brackets",
            "a]b=v",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "text after balanced group remains ignored",
            "unbalanced brackets",
            "a[b]extra=v",
            DecodeOptions::new(),
        ),
    ]
}

fn qs_6_16_0_cases() -> Vec<DecodeParityCase> {
    vec![
        node_parse_case(
            "bracketed comma inner group throws over limit",
            "comma",
            "a[]=1,2,3,4",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(3)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "encoded bracketed comma inner group throws over limit",
            "comma",
            "a%5B%5D=1,2,3,4",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(3)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "nested bracketed comma inner group throws over limit",
            "comma",
            "a[b][]=1,2,3,4",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(3)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "bracketed comma inner group succeeds at limit",
            "comma",
            "a[]=1,2,3",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(3)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "encoded comma remains one bracketed value",
            "comma",
            "a[]=1%2C2",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "trailing empty comma item counts toward inner limit",
            "comma",
            "a[]=1,2,",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "oversized bracketed comma inner group stays nested in soft mode",
            "comma",
            "a[]=1,2,3,4",
            DecodeOptions::new().with_comma(true).with_list_limit(3),
        ),
        node_parse_case(
            "in-limit comma groups enforce cumulative outer limit",
            "comma",
            "a[]=1,2&a[]=3,4&a[]=5,6",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
        ),
    ]
}

fn qs_6_17_1_cases() -> Vec<DecodeParityCase> {
    vec![
        // U1: repeated strictMerge conflicts + numeric index overflow provenance
        node_parse_case(
            "repeated strict merge conflicts append instead of nesting",
            "merging",
            "a[z]=o&a=p&a[y]=q&[a]=r",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "repeated strict merge conflicts throw at list limit",
            "merging",
            "a[z]=o&a=p&a[y]=q&[a]=r",
            DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "primitive-first strict merge stays unmarked",
            "merging",
            "a=p&a[z]=o&a[y]=r&[a]=q",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "numeric index over list limit keeps overflow provenance on append",
            "list limits",
            "a[21]=x&a=y",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "numeric index over list limit shifts cleanly after scalar",
            "list limits",
            "a=y&a[21]=x",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "overflow merge seeds max index from target numeric keys",
            "list limits",
            "a[30]=z&a[21]=x&a=y",
            DecodeOptions::new(),
        ),
        // U2: 2-element colliding values enforce list_limit
        node_parse_case(
            "colliding primitives throw at list limit 1",
            "list limits",
            "[a]=x&a=y",
            DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "colliding primitives softly overflow at list limit 1",
            "list limits",
            "[a]=x&a=y",
            DecodeOptions::new().with_list_limit(1),
        ),
        node_parse_case(
            "object-first strict merge throws at list limit 1",
            "list limits",
            "a[b]=x&a=y",
            DecodeOptions::new()
                .with_list_limit(1)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "object-first strict merge softly overflows at list limit 1",
            "list limits",
            "a[b]=x&a=y",
            DecodeOptions::new().with_list_limit(1),
        ),
        // U3: empty-bracket check anchored at key/value split point
        node_parse_case(
            "empty bracket sequence in value does not bypass duplicates first",
            "duplicates",
            "a[b]=1&a[b]=2[]=3",
            DecodeOptions::new().with_duplicates(Duplicates::First),
        ),
        node_parse_case(
            "empty bracket sequence in value does not bypass duplicates last",
            "duplicates",
            "a[b]=1&a[b]=2[]=3",
            DecodeOptions::new().with_duplicates(Duplicates::Last),
        ),
        node_parse_case(
            "empty bracket sequence in comma value does not double-wrap",
            "comma",
            "a[b]=1,2[]=3",
            DecodeOptions::new().with_comma(true),
        ),
        node_parse_case(
            "mixed encoded empty bracket keys combine even when parse_lists is false",
            "duplicates",
            "a%5B]=1&a[%5d=2",
            DecodeOptions::new()
                .with_parse_lists(false)
                .with_duplicates(Duplicates::First),
        ),
        // U6: allowDots only rewrites depth-0 dots; stray `]` clamps at depth 0
        node_parse_case(
            "dots inside bracket segments stay literal under allow dots",
            "dot notation",
            "outer[a.b]=1",
            DecodeOptions::new().with_allow_dots(true),
        ),
        node_parse_case(
            "stray closing brackets clamp depth before dotted segments",
            "dot notation",
            "a]].b[c.d]=e",
            DecodeOptions::new().with_allow_dots(true),
        ),
        // U12: `]=` split precedence cases
        node_parse_case(
            "split on bracket equals inside value with nested brackets",
            "brackets",
            "a=b[c]=d",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "split on percent encoded bracket equals",
            "brackets",
            "q=%5B1%5D=2",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "split on encoded bracket equals with trailing close bracket",
            "brackets",
            "role=guest%5Bx%5Dy%5D=z",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "split on encoded stray closing bracket equals",
            "brackets",
            "role=guest%5D=admin",
            DecodeOptions::new(),
        ),
        // U16: arrayLimit 0 scalars/empty lists + duplicates first/last comma + right-hand comma overflow
        node_parse_case(
            "scalar fields succeed at strict list limit 0",
            "list limits",
            "a=b&c=d",
            DecodeOptions::new()
                .with_list_limit(0)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "allow empty lists succeeds at strict list limit 0",
            "list limits",
            "a[]=",
            DecodeOptions::new()
                .with_allow_empty_lists(true)
                .with_list_limit(0)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "non-empty bracket list still throws at strict list limit 0",
            "list limits",
            "a[]=b",
            DecodeOptions::new()
                .with_allow_empty_lists(true)
                .with_list_limit(0)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "duplicates first keeps existing comma array without exceeding strict limit",
            "comma",
            "a=x,y&a=z",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(2)
                .with_duplicates(Duplicates::First)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "duplicates last replaces existing comma array without exceeding strict limit",
            "comma",
            "a=x,y&a=z",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(2)
                .with_duplicates(Duplicates::Last)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "duplicates first still rejects oversized incoming comma group",
            "comma",
            "a=1&a=2,3,4",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(2)
                .with_duplicates(Duplicates::First)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "right-hand comma overflow stays nested in duplicate combine",
            "comma",
            "a=x&a=b,c,d",
            DecodeOptions::new().with_comma(true).with_list_limit(2),
        ),
        node_parse_case(
            "left-hand comma overflow appends scalar in duplicate combine",
            "comma",
            "a=b,c,d&a=x",
            DecodeOptions::new().with_comma(true).with_list_limit(2),
        ),
        node_parse_case(
            "two comma overflows keep right-hand nested in duplicate combine",
            "comma",
            "a=b,c,d&a=e,f,g",
            DecodeOptions::new().with_comma(true).with_list_limit(2),
        ),
        // U17: interpretNumericEntities preserves comma arrays and comma-overflow containers
        node_parse_case(
            "interpret numeric entities preserves comma arrays in iso-8859-1",
            "charset",
            "a=%26%239786%3B,,%26%2344%3B",
            DecodeOptions::new()
                .with_comma(true)
                .with_charset(Charset::Iso88591)
                .with_interpret_numeric_entities(true),
        ),
        node_parse_case(
            "interpret numeric entities preserves comma overflow objects",
            "charset",
            "a=%26%239786%3B,c%20d,e%2Bf",
            DecodeOptions::new()
                .with_comma(true)
                .with_list_limit(2)
                .with_charset(Charset::Iso88591)
                .with_interpret_numeric_entities(true),
        ),
        // U18: mixed-case %2e / %2E with decodeDotInKeys
        node_parse_case(
            "decode dot in keys handles mixed-case percent escapes",
            "dot notation",
            "a%252eb.c%252Ed=1",
            DecodeOptions::new().with_decode_dot_in_keys(true),
        ),
        // U20: depth 0 single wrapping bracket strip
        node_parse_case(
            "depth zero strips one wrapping bracket pair",
            "depth",
            "[a]=b&[[c]]=d&[abc=v&[a]b=foo",
            DecodeOptions::new().with_depth(0),
        ),
        // U21: sparse array occupied-slot counting and index-preserving placement
        node_parse_case(
            "sparse merge places indexed items without clobbering",
            "merging",
            "a[]=x&a[2]=z&a[1]=y",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "sparse merge pushes colliding scalar to end and counts occupied slots",
            "merging",
            "a[]=new&a[19]=19&a[0]=0",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "sparse array plus scalar counts occupied slots instead of holes",
            "merging",
            "a[19]=x&a=y",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "sparse array plus append overflows when occupied slots exceed limit",
            "list limits",
            "a[1]=x&a[]=y&a[]=z",
            DecodeOptions::new().with_list_limit(2),
        ),
        node_parse_case(
            "sparse array plus append throws when occupied slots exceed strict limit",
            "list limits",
            "a[1]=x&a[]=y&a[]=z",
            DecodeOptions::new()
                .with_list_limit(2)
                .with_throw_on_limit_exceeded(true),
        ),
        node_parse_case(
            "nested sparse arrays merge recursively when colliding elements are lists",
            "merging",
            "a[1][0]=x&a[1][1]=y",
            DecodeOptions::new(),
        ),
        // U23: parseArrays false retains outer 0 wrapper on overflow
        node_parse_case(
            "parse lists false retains outer 0 wrapper on empty-bracket overflow",
            "list limits",
            "a[]=1&a[]=2&a[]=3",
            DecodeOptions::new()
                .with_parse_lists(false)
                .with_list_limit(2),
        ),
        // U24: astral numeric entities
        node_parse_case(
            "interpret numeric entities decodes astral code points",
            "charset",
            "a=%26%2365536%3B&b=%26%23128512%3B&c=%26%231114111%3B",
            DecodeOptions::new()
                .with_charset(Charset::Iso88591)
                .with_interpret_numeric_entities(true),
        ),
        // Falsy empty-string merge source parity (including depth=0 wrapped-key collision)
        node_parse_case(
            "default strict merge ignores empty assigned scalar on object target",
            "merging",
            "a[b]=c&a=",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "merge ignores empty assigned scalar on array and overflow targets",
            "merging",
            "a[]=1&a=&b[21]=x&b=",
            DecodeOptions::new(),
        ),
        node_parse_case(
            "depth zero wrapped key plus empty scalar ignores falsy merge source",
            "merging",
            "[a]=p+q&a=",
            DecodeOptions::new()
                .with_depth(0)
                .with_duplicates(Duplicates::First)
                .with_list_limit(0),
        ),
        node_parse_case(
            "top-level numeric bracket overflow preserves subsequent flat keys",
            "list limits",
            "[21]=a&b=x&22=y",
            DecodeOptions::new(),
        ),
    ]
}

fn node_parse_case(
    title: &'static str,
    family: &'static str,
    query: &'static str,
    options: DecodeOptions,
) -> DecodeParityCase {
    DecodeParityCase::new(
        CaseMeta::new("node-qs", "parse.js", title, family, true),
        query,
        options,
    )
}
