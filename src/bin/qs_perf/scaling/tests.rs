use qs_rust::{DecodeOptions, decode};

use super::{Limit, WORKLOADS, measure_scaling, options_for, render_scaling_text};

#[test]
fn every_workload_decodes_at_a_small_size() {
    for workload in WORKLOADS {
        let query = (workload.build)(40);
        let decoded = decode(&query, &options_for(workload.limit, 40))
            .unwrap_or_else(|error| panic!("{} failed to decode: {error:?}", workload.name));
        assert_eq!(decoded.len(), 1, "{}", workload.name);
    }
}

#[test]
fn builders_produce_the_named_shapes() {
    let build = |name: &str| {
        let workload = WORKLOADS
            .iter()
            .find(|workload| workload.name == name)
            .expect("workload exists");
        (workload.build)(3)
    };
    assert_eq!(build("duplicates"), "a=0&a=1&a=2");
    assert_eq!(build("brackets_push"), "a[]=0&a[]=1&a[]=2");
    assert_eq!(build("indexed"), "a[0]=0&a[1]=1&a[2]=2");
    assert_eq!(build("reversed"), "a[2]=2&a[1]=1&a[0]=0");
    assert_eq!(build("sparse"), "a[0]=0&a[7]=1&a[14]=2");
    assert_eq!(build("nested_lists"), "a[0][0]=0&a[0][1]=1&a[1][0]=2");
    assert_eq!(build("mixed_merges"), "a=s0&a[k1]=1&a[]=2");
}

#[test]
fn strict_workloads_stay_within_their_limit() {
    let options = options_for(Limit::Strict, 100);
    assert!(options.throw_on_limit_exceeded());
    assert!(options.list_limit() >= 100);
    assert_eq!(
        options_for(Limit::Default, 100).list_limit(),
        DecodeOptions::new().list_limit()
    );
}

#[test]
fn the_report_lists_every_size_with_its_ratio() {
    let results = measure_scaling(&[10, 40], Some("indexed"), 0, 1);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].sizes.len(), 2);
    let text = render_scaling_text(&results, 0, 1);
    assert!(text.contains("indexed:"));
    assert!(text.contains("n=    40"));
    assert!(text.contains("size step 4.00x"));
}

#[test]
fn sparse_workload_preserves_every_value_in_index_order() {
    let size = 250;
    let result = decode(&super::sparse(size), &options_for(Limit::Wide, size)).unwrap();
    let values = (0..size)
        .map(|i| qs_rust::Value::String(i.to_string()))
        .collect();
    assert_eq!(result["a"], qs_rust::Value::Array(values));
}
