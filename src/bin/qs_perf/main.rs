mod args;
mod cases;
mod measure;
mod payloads;
mod render;
mod scaling;

use self::args::{OutputFormat, Scenario, parse_args};
use self::measure::measure_snapshot;
use self::render::{emit_output, render_snapshot_json, render_snapshot_text};
use self::scaling::{DEFAULT_SIZES, measure_scaling, render_scaling_json, render_scaling_text};

fn main() {
    let args = parse_args();
    if args.scenario == Scenario::Scaling {
        let sizes = args.sizes.clone().unwrap_or_else(|| DEFAULT_SIZES.to_vec());
        let results = measure_scaling(&sizes, args.workload.as_deref(), args.warmups, args.samples);
        let rendered = match args.format {
            OutputFormat::Text => render_scaling_text(&results, args.warmups, args.samples),
            OutputFormat::Json => render_scaling_json(&results, args.warmups, args.samples),
        };
        emit_output(&rendered, args.output.as_deref());
        return;
    }
    let snapshot = measure_snapshot(&args);
    let rendered = match args.format {
        OutputFormat::Text => render_snapshot_text(&snapshot),
        OutputFormat::Json => render_snapshot_json(&snapshot),
    };
    emit_output(&rendered, args.output.as_deref());
}
