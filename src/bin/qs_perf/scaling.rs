//! Scaling scenario: how decode time grows with the number of query parameters.
//!
//! Each workload builds a query of `n` parameters that stresses one merge path (duplicate keys,
//! `[]` pushes, indexed keys in order, reversed and sparse, nested lists, scalar/container
//! collisions, and the soft and strict `list_limit` paths). The report gives the time per size and
//! the ratio between consecutive sizes. A linear workload shows a ratio near the size step (4 for
//! `250, 1000, 4000, 16000`); a quadratic one shows a ratio near its square (16).

use std::time::Instant;

use qs_rust::{DecodeOptions, decode};

pub(super) const DEFAULT_SIZES: [usize; 5] = [250, 1_000, 4_000, 16_000, 32_000];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Limit {
    /// A `list_limit` no workload reaches, so lists stay lists.
    Wide,
    /// The default `list_limit` (20), so most workloads overflow into an object.
    Default,
    /// A wide `list_limit` with `throw_on_limit_exceeded`, which takes the strict checks.
    Strict,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Workload {
    pub(super) name: &'static str,
    pub(super) limit: Limit,
    pub(super) build: fn(usize) -> String,
}

pub(super) const WORKLOADS: [Workload; 12] = [
    Workload {
        name: "duplicates",
        limit: Limit::Wide,
        build: duplicates,
    },
    Workload {
        name: "duplicates_overflow",
        limit: Limit::Default,
        build: duplicates,
    },
    Workload {
        name: "brackets_push",
        limit: Limit::Wide,
        build: brackets_push,
    },
    Workload {
        name: "brackets_push_overflow",
        limit: Limit::Default,
        build: brackets_push,
    },
    Workload {
        name: "indexed",
        limit: Limit::Wide,
        build: indexed,
    },
    Workload {
        name: "reversed",
        limit: Limit::Wide,
        build: reversed,
    },
    Workload {
        name: "sparse",
        limit: Limit::Wide,
        build: sparse,
    },
    Workload {
        name: "nested_lists",
        limit: Limit::Wide,
        build: nested_lists,
    },
    Workload {
        name: "mixed_merges",
        limit: Limit::Wide,
        build: mixed_merges,
    },
    Workload {
        name: "indexed_overflow",
        limit: Limit::Default,
        build: indexed,
    },
    Workload {
        name: "brackets_push_strict",
        limit: Limit::Strict,
        build: brackets_push,
    },
    Workload {
        name: "duplicates_strict",
        limit: Limit::Strict,
        build: duplicates,
    },
];

fn join(count: usize, part: impl Fn(usize) -> String) -> String {
    (0..count).map(part).collect::<Vec<_>>().join("&")
}

fn duplicates(count: usize) -> String {
    join(count, |index| format!("a={index}"))
}

fn brackets_push(count: usize) -> String {
    join(count, |index| format!("a[]={index}"))
}

fn indexed(count: usize) -> String {
    join(count, |index| format!("a[{index}]={index}"))
}

fn reversed(count: usize) -> String {
    join(count, |index| {
        let key = count - 1 - index;
        format!("a[{key}]={key}")
    })
}

fn sparse(count: usize) -> String {
    join(count, |index| format!("a[{}]={index}", index * 7))
}

fn nested_lists(count: usize) -> String {
    join(count, |index| {
        format!("a[{}][{}]={index}", index / 2, index % 2)
    })
}

fn mixed_merges(count: usize) -> String {
    join(count, |index| match index % 3 {
        0 => format!("a=s{index}"),
        1 => format!("a[k{index}]={index}"),
        _ => format!("a[]={index}"),
    })
}

fn options_for(limit: Limit, count: usize) -> DecodeOptions {
    // Sparse indices use stride seven. Keep that workload below the overflow boundary.
    let wide = count.saturating_mul(8).saturating_add(64);
    let base = DecodeOptions::new().with_parameter_limit(usize::MAX);
    match limit {
        Limit::Wide => base.with_list_limit(wide),
        Limit::Default => base,
        Limit::Strict => base
            .with_list_limit(wide)
            .with_throw_on_limit_exceeded(true),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct SizeResult {
    pub(super) size: usize,
    pub(super) ms: f64,
    /// A cheap digest of the decoded value so the work cannot be optimized away.
    pub(super) keys: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct WorkloadResult {
    pub(super) name: &'static str,
    pub(super) sizes: Vec<SizeResult>,
}

pub(super) fn measure_scaling(
    sizes: &[usize],
    only: Option<&str>,
    warmups: usize,
    samples: usize,
) -> Vec<WorkloadResult> {
    WORKLOADS
        .iter()
        .filter(|workload| only.is_none_or(|name| workload.name == name))
        .map(|workload| WorkloadResult {
            name: workload.name,
            sizes: sizes
                .iter()
                .map(|&size| measure_one(workload, size, warmups, samples))
                .collect(),
        })
        .collect()
}

fn measure_one(workload: &Workload, size: usize, warmups: usize, samples: usize) -> SizeResult {
    let query = (workload.build)(size);
    let options = options_for(workload.limit, size);

    let run = || {
        decode(&query, &options).unwrap_or_else(|error| {
            panic!("{} at size {size} failed to decode: {error}", workload.name)
        })
    };
    for _ in 0..warmups {
        std::hint::black_box(run());
    }

    let mut timings = Vec::with_capacity(samples);
    let mut keys = 0usize;
    for _ in 0..samples {
        let start = Instant::now();
        let decoded = run();
        timings.push(start.elapsed().as_secs_f64() * 1000.0);
        keys = decoded.len();
    }
    timings.sort_by(|left, right| left.partial_cmp(right).expect("timings should be finite"));

    SizeResult {
        size,
        ms: timings[timings.len() / 2],
        keys,
    }
}

pub(super) fn render_scaling_text(
    results: &[WorkloadResult],
    warmups: usize,
    samples: usize,
) -> String {
    let mut output = format!(
        "qs_rust decode scaling (median of {samples} samples after {warmups} warm-ups; ratio = time / time at the previous size)\n"
    );
    for result in results {
        output.push_str(&format!("{}:\n", result.name));
        let mut previous: Option<&SizeResult> = None;
        for entry in &result.sizes {
            let ratio = previous.map_or_else(
                || "      -".to_owned(),
                |prev| format!("{:7.2}", entry.ms / prev.ms.max(f64::MIN_POSITIVE)),
            );
            let step = previous.map_or_else(
                || "-".to_owned(),
                |prev| format!("{:.2}", entry.size as f64 / prev.size as f64),
            );
            output.push_str(&format!(
                "  n={:6}: {:10.3} ms | ratio {ratio} (size step {step}x) | keys={}\n",
                entry.size, entry.ms, entry.keys
            ));
            previous = Some(entry);
        }
    }
    output
}

pub(super) fn render_scaling_json(
    results: &[WorkloadResult],
    warmups: usize,
    samples: usize,
) -> String {
    let workloads = results
        .iter()
        .map(|result| {
            let sizes = result
                .sizes
                .iter()
                .map(|entry| {
                    format!(
                        "{{\"size\":{},\"ms\":{:.6},\"keys\":{}}}",
                        entry.size, entry.ms, entry.keys
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{{\"name\":\"{}\",\"sizes\":[{sizes}]}}", result.name)
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{{\"warmups\":{warmups},\"samples\":{samples},\"scaling\":[{workloads}]}}")
}

#[cfg(test)]
mod tests;
