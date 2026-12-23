//! Design-spike prototype (ledger #5029): N3 reasoning with a checkable proof, through
//! eyeron's library API. **Not an API.** It is a module of `tests/n3_spike.rs`, eyeron is a
//! dev-dependency, and nothing here is compiled into the published crate. It binds no
//! resource, and it may change or vanish with the design note (`docs/design/n3-proofs.md`).
//!
//! It shows two things the note relies on: how an eyeron run maps onto ikigai refusals, and
//! that a proof is checked by a second, separate pass against the same sources. Rules and
//! graphs are separate arguments: rules are N3, graphs are RDF and never N3. Sources are
//! text the caller has already read. In a module they would be read through the kernel under
//! the caller's capability; this function does no I/O, and neither does eyeron without its
//! `cli` feature.
use ikigai_core::Error;

/// Host-set ceilings for one N3 run. Every bound refuses and never truncates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// Total source bytes, checked before parsing.
    pub max_input_bytes: usize,
    /// Proof bytes: refused after writing (`prove`) and before reading (`check`). Sized from
    /// `max_derived_triples`, because an honest proof grows with its answer (about 257 bytes
    /// per derived triple for a two-premise rule over short names, `examples/n3_bounds.rs`).
    pub max_proof_bytes: usize,
    /// eyeron's `max_iterations`: forward passes plus agenda steps.
    pub max_iterations: usize,
    /// eyeron's `max_match_steps`: steps in one premise search.
    pub max_match_steps: usize,
    /// eyeron's `max_backward_depth`: backward-rule recursion depth.
    pub max_backward_depth: usize,
    /// Derived triples in the answer, counted AFTER the run (eyeron has no closure cap).
    pub max_derived_triples: usize,
}

/// Proof bytes allowed per derived triple: a tunable default, twice the 257 measured for a
/// two-premise rule over short names. Wider rules and longer names need more; most of
/// eyeron's packaged example proofs exceed 512 bytes per rule step.
pub const PROOF_BYTES_PER_DERIVED_TRIPLE: usize = 512;

impl Default for Bounds {
    fn default() -> Self {
        let max_derived_triples = 10_000;
        Self {
            max_input_bytes: 64 * 1024,
            max_proof_bytes: max_derived_triples * PROOF_BYTES_PER_DERIVED_TRIPLE,
            max_iterations: 100_000,
            max_match_steps: 200_000,
            max_backward_depth: 32,
            max_derived_triples,
        }
    }
}

/// The outcome of one check.
#[derive(Clone, Debug)]
pub struct Checked {
    /// The report's verdict line, such as `checked: 3 steps, 3 verified, 0 trusted`.
    pub verdict: String,
    /// The N3 report. It lists every condition, C1 to C10, whether or not it failed.
    pub report: String,
    /// No condition failed.
    pub valid: bool,
    /// How many justifications the checker accepted as obligations rather than verified.
    pub trusted: usize,
    /// The conditions that failed (`"C1"` to `"C10"`), one entry per failure, from the
    /// report's failures rather than its text, which names every condition.
    pub failed: Vec<&'static str>,
}

/// A derived answer with its proof and the independent check of that proof.
#[derive(Clone, Debug)]
pub struct Proven {
    /// The derived triples as N3.
    pub answer: String,
    /// The `pe:` proof document eyeron wrote.
    pub proof: String,
    /// The N3 check report from a separate checking pass.
    pub report: String,
    /// The report's verdict line, such as `checked: 3 steps, 3 verified, 0 trusted`.
    pub verdict: String,
    /// How many justifications the checker accepted as obligations rather than verified.
    pub trusted: usize,
}

fn invalid(name: &str, detail: impl Into<String>) -> Error {
    Error::InvalidArgument {
        name: name.into(),
        detail: detail.into(),
    }
}

/// Read each `(label, turtle_text)` graph source as RDF, never as N3, and hand eyeron its
/// N-Triples. A graph is data only: N3 that would add a rule (`{ } => { }`, `<=`), a fuse
/// (`=> false`) or a query (`log:query`) to the program is not Turtle, so it is refused here
/// with `InvalidArgument` on `graph`. N-Triples cannot carry a formula, and the parsed
/// document is checked for rules as well. Blank nodes get labels in order of first
/// appearance, so the same text always gives the same document. The label is also the base
/// IRI, as a graph IRI would be.
fn graph_as_ntriples(label: &str, text: &str) -> Result<String, Error> {
    use oxrdf::{NamedOrBlankNode, Term};
    use std::collections::HashMap;
    use std::fmt::Write;
    let refuse = |e: String| {
        invalid(
            "graph",
            format!(
                "Send rules as rule=, and a graph as RDF Turtle: <{label}> is not RDF data: {e}"
            ),
        )
    };
    let parser = oxrdfio::RdfParser::from_format(oxrdfio::RdfFormat::Turtle)
        .with_base_iri(label)
        .map_err(|e| refuse(e.to_string()))?;
    let mut blank: HashMap<String, usize> = HashMap::new();
    let mut name = |id: &str| {
        let next = blank.len();
        format!("_:b{}", *blank.entry(id.to_owned()).or_insert(next))
    };
    let mut out = String::new();
    for quad in parser.for_slice(text.as_bytes()) {
        let quad = quad.map_err(|e| refuse(e.to_string()))?;
        let subject = match &quad.subject {
            NamedOrBlankNode::NamedNode(n) => n.to_string(),
            NamedOrBlankNode::BlankNode(b) => name(b.as_str()),
        };
        let object = match &quad.object {
            Term::NamedNode(n) => n.to_string(),
            Term::BlankNode(b) => name(b.as_str()),
            Term::Literal(l) => l.to_string(),
            #[allow(unreachable_patterns)]
            _ => return Err(refuse("a triple term is not supported".into())),
        };
        writeln!(out, "{subject} {} {object} .", quad.predicate).expect("write to String");
    }
    Ok(out)
}

/// Parse the rule sources as N3 and the graph sources as RDF, each in its own blank-node
/// scope, and merge them in order: rules first, then graphs.
fn document(
    rules: &[(&str, &str)],
    graphs: &[(&str, &str)],
    bounds: Bounds,
) -> Result<eyeron::Document, Error> {
    let bytes: usize = rules.iter().chain(graphs).map(|(_, text)| text.len()).sum();
    if bytes > bounds.max_input_bytes {
        return Err(Error::OverBudget {
            detail: format!(
                "Send fewer or smaller sources, or ask the host for a larger bound: N3 input exceeds {} bytes.",
                bounds.max_input_bytes
            ),
        });
    }
    let mut merged: Option<eyeron::Document> = None;
    let mut add = |doc: eyeron::Document| match merged.as_mut() {
        Some(all) => all.merge(doc),
        None => merged = Some(doc),
    };
    for (label, text) in rules {
        let doc = eyeron::parse_n3_with_source(text, Some(label), Some(label))
            .map_err(|e| invalid("rule", format!("Correct the N3 in <{label}>: {e}")))?;
        add(doc);
    }
    for (label, text) in graphs {
        let ntriples = graph_as_ntriples(label, text)?;
        let doc = eyeron::parse_n3_with_source(&ntriples, Some(label), Some(label))
            .map_err(|e| invalid("graph", format!("Correct the RDF in <{label}>: {e}")))?;
        // Belt and braces: N-Triples carries no formula, so this never holds.
        if !doc.rules.is_empty() {
            return Err(invalid(
                "graph",
                format!("Send rules as rule=, not in a graph: <{label}> carries a rule."),
            ));
        }
        add(doc);
    }
    merged.ok_or_else(|| invalid("rule", "expected one or more rule sources"))
}

/// Reason over the graphs with the rules, write the proof, then check it in a separate pass.
///
/// `now_ms` pins `time:localTime`, so the answer is a function of its sources and its
/// arguments and never of the wall clock.
pub fn prove(
    rules: &[(&str, &str)],
    graphs: &[(&str, &str)],
    bounds: Bounds,
    now_ms: i64,
) -> Result<Proven, Error> {
    let doc = document(rules, graphs, bounds)?;
    let options = eyeron::ReasonerOptions {
        max_iterations: bounds.max_iterations,
        max_match_steps: bounds.max_match_steps,
        max_backward_depth: bounds.max_backward_depth,
        proof: true,
        now: Some(now_ms),
        ..Default::default()
    };
    let result = eyeron::reason_document(&doc, &options);
    // A fired fuse (`{ ... } => false`) refuses like an OWL RL contradiction does in
    // `urn:reason:closure`: the graph is inconsistent under these rules.
    if let Some(fuse) = &result.fuse {
        let report = eyeron::fuse_report(&doc.prefixes, fuse);
        return Err(invalid(
            "graph",
            format!("Correct the inconsistent graph before reasoning; an inference fuse fired.\n{report}"),
        ));
    }
    // An incomplete run has no answer. Never return its partial derivations.
    if let Some(summary) = result.incomplete_summary() {
        return Err(Error::OverBudget {
            detail: format!(
                "Narrow the graph or the rules, or ask the host for a larger bound: N3 {summary}."
            ),
        });
    }
    if result.derived.len() > bounds.max_derived_triples {
        return Err(Error::OverBudget {
            detail: format!(
                "Narrow the graph or the rules, or ask the host for a larger bound: N3 answer exceeds {} derived triples.",
                bounds.max_derived_triples
            ),
        });
    }
    let answer = eyeron::result_to_string(&doc.prefixes, &result.derived);
    let proof = eyeron::proof_to_n3(&doc.prefixes, &result);
    if proof.len() > bounds.max_proof_bytes {
        return Err(Error::OverBudget {
            detail: format!(
                "Narrow the graph or the rules, or ask the host for a larger bound: N3 proof exceeds {} bytes.",
                bounds.max_proof_bytes
            ),
        });
    }
    let checked = check(rules, graphs, &proof, bounds)?;
    // Our own proof failing our own check is an engine defect, not a caller error.
    if !checked.valid {
        return Err(Error::Endpoint(format!(
            "Report this reasoner defect: eyeron wrote a proof its own checker rejects ({}).",
            checked.verdict
        )));
    }
    Ok(Proven {
        answer,
        proof,
        report: checked.report,
        verdict: checked.verdict,
        trusted: checked.trusted,
    })
}

/// Check `proof` against the rules and graphs without running the reasoner.
///
/// An invalid proof is an answer (`pe:invalid`), not an
/// error; a proof that cannot be read is `InvalidArgument` on `proof`.
///
/// This bounds the proof's bytes only. That bounds the check's time for a proof this
/// kernel wrote, not for one a caller wrote: a forged search certificate costs seconds
/// within a few kilobytes (`examples/n3_bounds.rs`), so the design refuses caller proofs
/// unless the host allows them (docs/design/n3-proofs.md, Q3).
pub fn check(
    rules: &[(&str, &str)],
    graphs: &[(&str, &str)],
    proof: &str,
    bounds: Bounds,
) -> Result<Checked, Error> {
    if proof.len() > bounds.max_proof_bytes {
        return Err(Error::OverBudget {
            detail: format!(
                "Check a smaller proof, or ask the host for a larger bound: N3 proof exceeds {} bytes.",
                bounds.max_proof_bytes
            ),
        });
    }
    let doc = document(rules, graphs, bounds)?;
    let labels: Vec<String> = rules
        .iter()
        .chain(graphs)
        .map(|(l, _)| (*l).to_owned())
        .collect();
    let (report, text) = eyeron::proof_check_n3::check_proof_report(&doc, proof, None, &labels)
        .map_err(|e| invalid("proof", e.to_string()))?;
    Ok(Checked {
        verdict: report.verdict(),
        report: text,
        valid: report.valid(),
        trusted: report.obligations.len(),
        failed: report.failures.iter().map(|f| f.condition).collect(),
    })
}
