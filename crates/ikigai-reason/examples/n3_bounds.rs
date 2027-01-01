//! Design spike (ledger #5029, docs/design/n3-proofs.md): what eyeron's operation budgets
//! do and do not bound. Run in release:
//!
//! ```text
//! cargo run --release -p ikigai-reason --example n3_bounds
//! ```
//!
//! Prints elapsed time, run status, the limits reached and the derived count for two
//! shapes: a two-premise cross product (one firing derives n*n triples) and a four-premise
//! join that derives nothing, which no default budget stops. Then the proof bytes an honest
//! cross-product answer takes, and the time eyeron's checker spends on a forged search
//! certificate (SPEC 9.6.1) whose closure step meets the empty-join shape.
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

fn proof_bytes(n: usize) {
    let rules = "@prefix : <http://example.org/> .\n{ ?a :p ?b . ?c :p ?d } => { ?a :q ?d } .\n";
    let mut doc = parse_n3_with_source(rules, None, Some("rules")).expect("rules parse");
    doc.merge(parse_n3_with_source(&facts(n), None, Some("data")).expect("data parses"));
    let options = ReasonerOptions {
        proof: true,
        now: Some(0),
        ..Default::default()
    };
    let result = reason_document(&doc, &options);
    let proof = eyeron::proof_to_n3(&doc.prefixes, &result);
    println!(
        "proof size: cross product n={n} -> derived {}, proof {} B ({} B per derived triple)",
        result.derived.len(),
        proof.len(),
        proof.len() / result.derived.len().max(1)
    );
}

/// A caller-supplied proof for a host rule set with a negation test and an empty-join rule.
/// The proof is written for the rules WITHOUT the empty join (so writing it is cheap), then
/// a search certificate is appended by hand, as a caller could: `:y pe:derived {}` and every
/// `:p` fact. Settling the negation makes the checker close the `:p` listing against the
/// empty-join rule (SPEC 9.6.1 step 2).
fn forged_certificate(n: usize) {
    let negation = "@prefix : <http://example.org/> .
@prefix log: <http://www.w3.org/2000/10/swap/log#> .
{ ?s :q ?o } => { ?s :p ?o } .
{ ?d a :Doc . ?SCOPE log:notIncludes { :x :y :z } } => { ?d :ok true } .
";
    let join = "{ ?a :p ?b . ?c :p ?d . ?e :p ?f . ( ?a ?d ?f ) log:equalTo ( :none :none :none ) } => { :x :y :z } .\n";
    let mut data = String::from("@prefix : <http://example.org/> .\n:d0 a :Doc .\n");
    for i in 0..n {
        data.push_str(&format!(":a{i} :q :b{i} .\n"));
    }
    let parse = |rules: &str| {
        let mut doc = parse_n3_with_source(rules, Some("r"), Some("r")).expect("rules parse");
        doc.merge(parse_n3_with_source(&data, Some("d"), Some("d")).expect("data parses"));
        doc
    };
    let light = parse(negation);
    let options = ReasonerOptions {
        proof: true,
        now: Some(0),
        ..Default::default()
    };
    let mut proof = eyeron::proof_to_n3(&light.prefixes, &reason_document(&light, &options));
    let listed: Vec<String> = (0..n).map(|i| format!("{{ :a{i} :p :b{i} . }}")).collect();
    proof.push_str(&format!(
        "\n:y pe:derived {{}}.\n:p pe:derived {}.\n",
        listed.join(", ")
    ));
    let host = parse(&format!("{negation}{join}"));
    let labels = ["r".to_owned(), "d".to_owned()];
    let started = Instant::now();
    let (report, _) = eyeron::proof_check_n3::check_proof_report(&host, &proof, None, &labels)
        .expect("the proof parses");
    println!(
        "forged certificate: n={n} sources={} B proof={} B -> {}, {:?}",
        data.len(),
        proof.len(),
        report.verdict(),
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
    proof_bytes(60);
    for n in [100, 300] {
        forged_certificate(n);
    }
}
