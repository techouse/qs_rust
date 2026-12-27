//! Coarse guards against decode going quadratic again.
//!
//! Both decode a workload at one size and at four times that size and compare the growth, never an
//! absolute figure: linear work grows about fourfold between them and quadratic work about
//! sixteenfold.
//!
//! - The allocation guard counts the bytes asked of the allocator. The count is the same on every
//!   run, so it is part of the ordinary tests. It sees work that copies or rebuilds what has been
//!   collected, but not work that only reads it or moves it in place.
//! - The time guard sees those too. Timing is noisy on a loaded machine and means little without
//!   optimisation, so it is ignored by default and CI runs it in a release build:
//!
//! ```text
//! cargo test --release --test scaling_guard -- --ignored
//! ```
//!
//! `cargo run --release --bin qs_perf -- --scenario scaling` prints the full table.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

use qs_rust::{DecodeDecoder, DecodeOptions, Value, decode};

thread_local! {
    /// Bytes asked for on this thread, so that tests running side by side do not count each other.
    static ALLOCATED: Cell<u64> = const { Cell::new(0) };
}

struct CountingAllocator;

impl CountingAllocator {
    fn count(bytes: usize) {
        ALLOCATED.with(|total| total.set(total.get() + bytes as u64));
    }
}

// SAFETY: every call is passed on to `System` unchanged; counting allocates nothing.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::count(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        Self::count(new_size);
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

type Part = fn(usize) -> String;

fn expected(name: &str, count: usize) -> Value {
    let text = |index: usize| Value::String(index.to_string());
    let flat = || Value::Array((0..count).map(text).collect());
    match name {
        "reversed" => Value::Array((0..count).rev().map(text).collect()),
        "nested" => Value::Array(
            (0..count)
                .step_by(2)
                .map(|i| Value::Array(vec![text(i), text(i + 1)]))
                .collect(),
        ),
        "nested sparse, two writes" => Value::Object(
            (0..count)
                .step_by(2)
                .map(|i| {
                    (
                        format!("k{}", i / 2),
                        Value::Array(vec![text(i + 1), text(i)]),
                    )
                })
                .collect(),
        ),
        "one nested sparse list" => Value::Array(vec![flat()]),
        "duplicates" | "brackets push" | "indexed" | "sparse" | "folded hot pair" => flat(),
        // A list past `list_limit` is a map keyed by index.
        "duplicates past the limit"
        | "brackets push past the limit"
        | "hot pair past the limit" => {
            Value::Object((0..count).map(|i| (i.to_string(), text(i))).collect())
        }
        "indices past the limit" => Value::Object(
            (0..count)
                .map(|i| ((i + 100).to_string(), text(i)))
                .collect(),
        ),
        "folded many pairs" => {
            let half = count / 2;
            Value::Object(
                (0..half)
                    .map(|i| (format!("k{i}"), Value::Array(vec![text(i), text(i + half)])))
                    .collect(),
            )
        }
        _ => panic!("missing expectation for {name}"),
    }
}

/// Workloads with a list limit that none of them reaches.
const WITHIN_THE_LIMIT: [(&str, Part); 9] = [
    ("duplicates", |index| format!("a={index}")),
    ("brackets push", |index| format!("a[]={index}")),
    ("folded hot pair", hot_pair),
    ("indexed", |index| format!("a[{index}]={index}")),
    ("reversed", |index| {
        format!("a[{}]={index}", 1_000_000 - index)
    }),
    ("sparse", |index| format!("a[{}]={index}", index * 100)),
    ("nested", |index| {
        format!("a[{}][{}]={index}", index / 2, index % 2)
    }),
    ("nested sparse, two writes", |index| {
        let slot = if index % 2 == 0 { 1_000_000 } else { 1 };
        format!("a[k{}][{slot}]={index}", index / 2)
    }),
    ("one nested sparse list", |index| {
        format!("a[0][{}]={index}", index * 100)
    }),
];

/// Workloads that run past the default `list_limit`, where a list becomes a map.
const PAST_THE_LIMIT: [(&str, Part); 4] = [
    ("duplicates past the limit", |index| format!("a={index}")),
    ("brackets push past the limit", |index| {
        format!("a[]={index}")
    }),
    ("hot pair past the limit", hot_pair),
    ("indices past the limit", |index| {
        format!("a[{}]={index}", index + 100)
    }),
];

fn hot_pair(index: usize) -> String {
    if index.is_multiple_of(2) {
        format!("a={index}")
    } else {
        format!("a[]={index}")
    }
}

fn query(part: Part, count: usize) -> String {
    (0..count).map(part).collect::<Vec<_>>().join("&")
}

/// `k` distinct plain keys followed by their `k` `[]` companions (exposes O(k^2) removal).
fn many_pairs(count: usize) -> String {
    let half = count / 2;
    (0..half)
        .map(|i| format!("k{i}={i}"))
        .chain((0..half).map(|i| format!("k{i}[]={}", i + half)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Every workload under the default and under a custom decoder, as a name, the two queries and
/// the options to decode them with.
fn for_each_workload(
    small: usize,
    large: usize,
    mut check: impl FnMut(&str, &str, [(usize, String); 2], &DecodeOptions),
) {
    let base = DecodeOptions::new().with_parameter_limit(usize::MAX);
    let within = base.clone().with_list_limit(10_000_000);
    let custom = DecodeDecoder::new(|input, _, _| input.to_owned());

    for (decoder_name, decoder) in [("default", None), ("custom", Some(custom))] {
        let within = within.clone().with_decoder(decoder.clone());
        let past = base.clone().with_decoder(decoder);
        for (workloads, options) in [(&WITHIN_THE_LIMIT[..], &within), (&PAST_THE_LIMIT, &past)] {
            for &(name, part) in workloads {
                let queries = [small, large].map(|count| (count, query(part, count)));
                check(name, decoder_name, queries, options);
            }
        }
        let queries = [small, large].map(|count| (count, many_pairs(count)));
        check("folded many pairs", decoder_name, queries, &within);
    }
}

/// Decodes `query` `times` over, checks the results, and returns the time and the bytes allocated.
fn measure(
    name: &str,
    count: usize,
    query: &str,
    options: &DecodeOptions,
    times: usize,
) -> (Duration, u64) {
    let expected = expected(name, count);
    let mut results = Vec::with_capacity(times);
    let before = ALLOCATED.with(Cell::get);
    let start = Instant::now();
    for _ in 0..times {
        results.push(decode(query, options).expect("workload should decode"));
    }
    let elapsed = start.elapsed();
    let allocated = ALLOCATED.with(Cell::get) - before;
    for decoded in results {
        if name == "folded many pairs" {
            assert_eq!(Value::Object(decoded), expected, "{name}");
        } else {
            assert_eq!(decoded.len(), 1);
            assert_eq!(decoded.get("a"), Some(&expected), "{name}");
        }
    }
    (elapsed, allocated)
}

#[test]
fn decode_allocations_grow_about_linearly_with_the_parameter_count() {
    for_each_workload(1_000, 4_000, |name, decoder, queries, options| {
        let [small, large] =
            queries.map(|(count, query)| measure(name, count, &query, options, 1).1);
        let ratio = large as f64 / small as f64;
        // Linear decoding gives 4.0.
        assert!(
            ratio < 5.0,
            "{name} ({decoder} decoder): 4x the parameters allocated {ratio:.2}x as much \
             ({small} -> {large} bytes)"
        );
    });
}

#[test]
#[ignore = "timing-based; run in release with --ignored"]
fn decode_time_grows_about_linearly_with_the_parameter_count() {
    for_each_workload(4_000, 16_000, |name, decoder, queries, options| {
        // The small query is decoded four times against the large one once, so that both timings
        // last about as long and a busy machine holds up one as readily as the other. The two
        // take turns and the best of each counts. A growth over the bound is measured again:
        // code that is clearly quadratic stays over it. Linear work grows about fourfold. A busy
        // machine can push one measurement past 8, but rarely three in a row. Mildly quadratic
        // work can grow as little as elevenfold, and a bound of 10 would be too close to that.
        let [(small_count, small), (large_count, large)] = &queries;
        let times = large_count / small_count;
        let mut growths = Vec::new();
        while growths.len() < 3 {
            let mut best = [Duration::MAX; 2];
            for _ in 0..5 {
                best[0] = best[0].min(measure(name, *small_count, small, options, times).0);
                best[1] = best[1].min(measure(name, *large_count, large, options, 1).0);
            }
            let growth = times as f64 * best[1].as_secs_f64() / best[0].as_secs_f64();
            if growth < 8.0 {
                return;
            }
            growths.push(format!(
                "{growth:.1}x ({times} times {small_count}: {:?}, {large_count} once: {:?})",
                best[0], best[1]
            ));
        }
        panic!(
            "{name} ({decoder} decoder): {times}x the parameters took, in three measurements, {}",
            growths.join(", ")
        );
    });
}
