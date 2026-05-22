mod parser;
mod topology;
mod ui;
mod diagnosis;

use clap::Parser;
use anyhow::Result;
use parser::{parse_spans_from_file, group_by_trace};
use topology::build_trace_tree;
use ui::run_app;
use diagnosis::{analyze_traces, print_diagnosis_report};
use std::time::Instant;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    #[arg(short, long)]
    file: String,

    #[arg(short, long)]
    focus_service: String,

    #[arg(long, default_value_t = false)]
    diagnose: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();

    let start = Instant::now();
    println!("Parsing spans from: {}", args.file);

    let spans = parse_spans_from_file(&args.file)?;
    println!("Parsed {} spans in {:?}", spans.len(), start.elapsed());

    let trace_groups = group_by_trace(spans);
    println!("Found {} unique traces", trace_groups.len());

    let mut trees: Vec<_> = trace_groups
        .into_iter()
        .map(|(_, trace_spans)| build_trace_tree(trace_spans, &args.focus_service))
        .collect();

    trees.sort_by(|a, b| b.total_duration.cmp(&a.total_duration));

    if args.diagnose {
        println!("\nRunning bottleneck diagnosis...");
        let report = analyze_traces(&trees);
        print_diagnosis_report(&report);
    }

    println!("\nStarting interactive UI...");
    println!("Controls: ↑/k=Up, ↓/j=Down, n=Next Trace, p=Prev Trace, q=Quit");

    run_app(trees, &args.focus_service, args.diagnose)?;

    Ok(())
}
