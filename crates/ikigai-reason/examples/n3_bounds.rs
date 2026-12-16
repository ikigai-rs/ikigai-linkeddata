//! Design spike (ledger #5029, docs/design/n3-proofs.md): what eyeron's operation budgets
//! do and do not bound. Run in release:
//!
//! ```text
//! cargo run --release -p ikigai-reason --example n3_bounds
//! ```
//!
//! Prints elapsed time, run status, the limits reached and the derived count for two
//! shapes: a two-premise cross product (one firing derives n*n triples) and a four-premise
//! join that derives nothing, which no default budget stops.
use eyeron::{parse_n3_with_source, reason_document, ReasonerOptions};
use std::time::Instant;

fn facts(n: usize) -> String {
    let mut data = String::from("@prefix : <http://example.org/> .\n");
    for i in 0..n {
        data.push_str(&format!(":a{i} :p :b{i} .\n"));
    }
    data
}

fn run(label: &str, rules: &str, n: usize, max_iterations: usize) {
    let data = facts(n);
    let mut doc = parse_n3_with_source(rules, None, Some("rules")).expect("rules parse");
    doc.merge(parse_n3_with_source(&data, None, Some("data")).expect("data parses"));
    let options = ReasonerOptions {
        max_iterations,
        now: Some(0),
        ..Default::default()
    };
    let started = Instant::now();
    let result = reason_document(&doc, &options);
    println!(
        "{label}: n={n} input={} B max_iterations={max_iterations} -> {:?}, limits {:?}, derived {}, {:?}",
        data.len(),
        result.status,
        result.limits_reached,
        result.derived.len(),
        started.elapsed()
    );
}

fn main() {
    let cross = "@prefix : <http://example.org/> .\n{ ?a :p ?b . ?c :p ?d } => { ?a :q ?d } .\n";
    for (n, iterations) in [(300, 1_000_000), (300, 10_000), (1_000, 10_000)] {
        run("cross product", cross, n, iterations);
    }
    let join = "@prefix : <http://example.org/> .\n{ ?a :p ?b . ?c :p ?d . ?e :p ?f . ?a :never ?f } => { :x :y :z } .\n";
    for n in [500, 1_000, 2_000, 3_000] {
        run("empty join", join, n, 1_000_000);
    }
}
