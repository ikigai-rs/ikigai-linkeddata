//! Design spike (ledger #5029, docs/design/n3-proofs.md): pin what the note relies on in
//! eyeron's published C1-C10 proof contract (eyeron 0.9.4 SPEC.md section 9) and in its
//! run outcomes (section 6.5), through the prototype's refusals. These tests assert the
//! contract's verdicts and named conditions, not eyeron's internals or its proof layout.

#[path = "n3/prototype.rs"]
mod prototype;

use ikigai_core::Error;
use prototype::{check, prove, Bounds};

const RULES: &str = "@prefix : <http://example.org/> .
{ ?s :memberOf ?g . ?g :partOf ?h } => { ?s :memberOf ?h } .
";
const DATA: &str = "@prefix : <http://example.org/> .
:alice :memberOf :team .
:team :partOf :org .
";

fn sources<'a>(rules: &'a str, data: &'a str) -> [(&'a str, &'a str); 2] {
    [
        ("urn:test:rule:name:member", rules),
        ("urn:test:graph:name:org", data),
    ]
}

#[test]
fn derived_answer_carries_a_proof_that_checks() {
    let proven = prove(&sources(RULES, DATA), Bounds::default(), 0).unwrap();
    assert!(
        proven.answer.contains(":alice :memberOf :org"),
        "{}",
        proven.answer
    );
    assert!(proven.verdict.starts_with("checked:"), "{}", proven.verdict);
    assert_eq!(proven.trusted, 0);
    // The report is N3 a program can read: verdict and every condition, C1 to C10.
    assert!(
        proven.report.contains("pe:verdict pe:checked"),
        "{}",
        proven.report
    );
    for id in 1..=10 {
        assert!(
            proven.report.contains(&format!("pe:id \"C{id}\"")),
            "C{id} missing"
        );
    }
}

#[test]
fn a_forged_claim_is_invalid() {
    let proven = prove(&sources(RULES, DATA), Bounds::default(), 0).unwrap();
    let forged = proven
        .proof
        .replace(":alice :memberOf :org", ":mallory :memberOf :org");
    assert_ne!(forged, proven.proof, "the forgery must change the proof");
    let checked = check(&sources(RULES, DATA), &forged, Bounds::default()).unwrap();
    assert!(!checked.valid, "{}", checked.verdict);
    assert!(
        checked.verdict.starts_with("invalid"),
        "{}",
        checked.verdict
    );
    assert!(!checked.failed.is_empty(), "{}", checked.report);
}

#[test]
fn a_proof_stops_checking_when_a_premise_leaves_its_source() {
    // What a cut means for a cached proof: re-checked against the edited graph, the old
    // proof fails C1 because a fact it cites is no longer given.
    let proven = prove(&sources(RULES, DATA), Bounds::default(), 0).unwrap();
    let edited = "@prefix : <http://example.org/> .\n:alice :memberOf :team .\n";
    let checked = check(&sources(RULES, edited), &proven.proof, Bounds::default()).unwrap();
    assert!(!checked.valid, "{}", checked.verdict);
    // Every report names all ten conditions, so assert on the FAILED ones.
    assert!(checked.failed.contains(&"C1"), "{:?}", checked.failed);
}

#[test]
fn source_labels_are_not_evidence() {
    // The checker resolves a `pe:fact` against the merged sources; the label string is not
    // checked (SPEC 9.8 only requires a string). So a proof cannot say WHICH graph a premise
    // came from, and ikigai must bind the source set itself (the note's dependency set).
    let proven = prove(&sources(RULES, DATA), Bounds::default(), 0).unwrap();
    let relabeled = proven.proof.replace(
        "\"urn:test:graph:name:org\"",
        "\"urn:test:graph:name:elsewhere\"",
    );
    assert_ne!(relabeled, proven.proof, "the proof must cite the label");
    let checked = check(&sources(RULES, DATA), &relabeled, Bounds::default()).unwrap();
    assert!(
        checked.valid,
        "if this fails, eyeron now checks labels: revisit the note. {}",
        checked.verdict
    );
}

const NEGATION: &str = "@prefix : <http://example.org/> .
@prefix log: <http://www.w3.org/2000/10/swap/log#> .
{ ?d a :Doc . ?SCOPE log:notIncludes { ?d :retractedBy ?x } } => { ?d :status :current } .
";
const DOCS: &str = "@prefix : <http://example.org/> .
:d1 a :Doc .
:d2 a :Doc .
:d2 :retractedBy :erratum .
";

#[test]
fn scoped_negation_is_settled_and_a_forged_one_fails() {
    let proven = prove(&sources(NEGATION, DOCS), Bounds::default(), 0).unwrap();
    assert!(
        proven.answer.contains(":d1 :status :current"),
        "{}",
        proven.answer
    );
    assert!(!proven.answer.contains(":d2"), "{}", proven.answer);
    assert!(proven.verdict.starts_with("checked:"), "{}", proven.verdict);
    let forged = proven.proof.replace(":d1", ":d2");
    let checked = check(&sources(NEGATION, DOCS), &forged, Bounds::default()).unwrap();
    assert!(!checked.valid, "{}", checked.verdict);
    assert!(
        checked.failed.contains(&"C6") && checked.failed.contains(&"C9"),
        "{:?}",
        checked.failed
    );
}

#[test]
fn a_fuse_refuses_on_graph() {
    let rules = "@prefix : <http://example.org/> .
{ ?s :memberOf :org . ?s :suspended true } => false .
";
    let data = "@prefix : <http://example.org/> .
:alice :memberOf :org .
:alice :suspended true .
";
    match prove(&sources(rules, data), Bounds::default(), 0) {
        Err(Error::InvalidArgument { name, detail }) => {
            assert_eq!(name, "graph");
            assert!(detail.contains("inference fuse"), "{detail}");
            assert!(detail.contains(":alice :suspended true"), "{detail}");
        }
        other => panic!("expected a fuse refusal, got {other:?}"),
    }
}

#[test]
fn a_runaway_rule_refuses_with_no_partial_answer() {
    let rules = "@prefix : <http://example.org/> .
@prefix math: <http://www.w3.org/2000/10/swap/math#> .
:c :n 0 .
{ :c :n ?n . (?n 1) math:sum ?m } => { :c :n ?m } .
";
    let bounds = Bounds {
        max_iterations: 500,
        ..Bounds::default()
    };
    match prove(&[("urn:test:rule:name:count", rules)], bounds, 0) {
        Err(Error::OverBudget { detail }) => {
            {
                // A refusal names the limit and says what to do (ACCESSIBILITY.md).
                assert!(detail.contains("iteration limit"), "{detail}");
                assert!(
                    detail.starts_with("Narrow the graph or the rules"),
                    "{detail}"
                );
            }
        }
        other => panic!("expected OverBudget, got {other:?}"),
    }
}

#[test]
fn one_firing_can_pass_the_iteration_bound_so_the_answer_is_counted_too() {
    // SPEC 6.4: "max_iterations is not a closure-size cap". A cross product derives n*n
    // triples in few agenda steps, so the prototype counts the answer after the run.
    let mut data = String::from("@prefix : <http://example.org/> .\n");
    for i in 0..40 {
        data.push_str(&format!(":a{i} :p :b{i} .\n"));
    }
    let rules = "@prefix : <http://example.org/> .\n{ ?a :p ?b . ?c :p ?d } => { ?a :q ?d } .\n";
    let bounds = Bounds {
        max_derived_triples: 1_000,
        ..Bounds::default()
    };
    match prove(&sources(rules, &data), bounds, 0) {
        Err(Error::OverBudget { detail }) => assert!(detail.contains("1000 derived"), "{detail}"),
        other => panic!("expected OverBudget, got {other:?}"),
    }
}

#[test]
fn the_proof_bound_follows_the_answer_bound() {
    // 900 derived triples, a proof well over the 64 KiB input bound: the default proof bound
    // is sized from max_derived_triples, so an honest answer under it is not refused.
    let mut data = String::from("@prefix : <http://example.org/> .\n");
    for i in 0..30 {
        data.push_str(&format!(":a{i} :p :b{i} .\n"));
    }
    let rules = "@prefix : <http://example.org/> .\n{ ?a :p ?b . ?c :p ?d } => { ?a :q ?d } .\n";
    let bounds = Bounds::default();
    let proven = prove(&sources(rules, &data), bounds, 0).unwrap();
    assert!(
        proven.proof.len() > bounds.max_input_bytes,
        "{}",
        proven.proof.len()
    );
    assert!(bounds.max_proof_bytes >= bounds.max_derived_triples * 257);
    // Lowered, the proof bound refuses with no answer.
    let lowered = Bounds {
        max_proof_bytes: 4 * 1024,
        ..bounds
    };
    match prove(&sources(rules, &data), lowered, 0) {
        Err(Error::OverBudget { detail }) => {
            assert!(detail.contains("proof exceeds 4096"), "{detail}")
        }
        other => panic!("expected OverBudget, got {other:?}"),
    }
    assert!(matches!(
        check(&sources(rules, &data), &proven.proof, lowered),
        Err(Error::OverBudget { .. })
    ));
}

#[test]
fn input_is_bounded_before_parsing() {
    let bounds = Bounds {
        max_input_bytes: 16,
        ..Bounds::default()
    };
    assert!(matches!(
        prove(&sources(RULES, DATA), bounds, 0),
        Err(Error::OverBudget { .. })
    ));
}

#[test]
fn external_reads_derive_nothing_and_the_clock_is_pinned() {
    // Without `cli`, log:semantics and log:content read nothing: no network, no files.
    let rules = "@prefix : <http://example.org/> .
@prefix log: <http://www.w3.org/2000/10/swap/log#> .
@prefix time: <http://www.w3.org/2000/10/swap/time#> .
{ <http://127.0.0.1:9/data.n3> log:semantics ?f } => { :fetched :graph ?f } .
{ <file:///etc/hostname> log:content ?c } => { :read :text ?c } .
{ \"\" time:localTime ?t } => { :run :at ?t } .
";
    let first = prove(&[("urn:test:rule:name:io", rules)], Bounds::default(), 0).unwrap();
    let second = prove(&[("urn:test:rule:name:io", rules)], Bounds::default(), 0).unwrap();
    assert!(!first.answer.contains(":fetched"), "{}", first.answer);
    assert!(!first.answer.contains(":read"), "{}", first.answer);
    assert!(first.answer.contains("1970-01-01"), "{}", first.answer);
    assert_eq!(first.answer, second.answer);
    // The clock read is an impure built-in: the checker trusts it, and says so.
    assert!(
        first.verdict.starts_with("checked with obligations"),
        "{}",
        first.verdict
    );
    assert!(first.trusted >= 1);
}
