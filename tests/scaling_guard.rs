//! A coarse guard against decode going quadratic again.
//!
//! It compares the time for 4,000 and 16,000 parameters rather than any absolute timing: linear
//! work grows about fourfold between them and quadratic work about sixteenfold. Timing is still
//! noisy on a loaded machine, so it is ignored by default:
//!
//! ```text
//! cargo test --release --test scaling_guard -- --ignored
//! ```
//!
//! `cargo run --release --bin qs_perf -- --scenario scaling` prints the full table.

use std::time::{Duration, Instant};

use qs_rust::{DecodeDecoder, DecodeOptions, Value, decode};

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
        "duplicates" | "brackets push" | "indexed" | "sparse" => flat(),
        _ => panic!("missing expectation for {name}"),
    }
}

fn best_of_five(name: &str, count: usize, part: Part, options: &DecodeOptions) -> Duration {
    let query = (0..count).map(part).collect::<Vec<_>>().join("&");
    let expected = expected(name, count);
    (0..5)
        .map(|_| {
            let start = Instant::now();
            let decoded = decode(&query, options).expect("workload should decode");
            let elapsed = start.elapsed();
            assert_eq!(decoded.len(), 1);
            assert_eq!(decoded.get("a"), Some(&expected), "{name}");
            elapsed
        })
        .min()
        .expect("five runs")
}

#[test]
#[ignore = "timing-based; run in release with --ignored"]
fn decode_time_grows_about_linearly_with_the_parameter_count() {
    let workloads: [(&str, Part); 8] = [
        ("duplicates", |index| format!("a={index}")),
        ("brackets push", |index| format!("a[]={index}")),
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
    let options = DecodeOptions::new()
        .with_parameter_limit(usize::MAX)
        .with_list_limit(10_000_000);

    let custom = options
        .clone()
        .with_decoder(Some(DecodeDecoder::new(|input, _, _| input.to_owned())));

    for (decoder, options) in [("default", &options), ("custom", &custom)] {
        for (name, part) in workloads {
            let small = best_of_five(name, 4_000, part, options);
            let large = best_of_five(name, 16_000, part, options);
            let ratio = large.as_secs_f64() / small.as_secs_f64();
            assert!(
                ratio < 10.0,
                "{name} ({decoder} decoder): 4x the parameters took {ratio:.1}x as long \
                 ({small:?} -> {large:?})"
            );
        }
    }
}
