//! Design-spike prototype (ledger #5029): N3 reasoning with a checkable proof, through
//! eyeron's library API. **Not an API.** It is a module of `tests/n3_spike.rs`, eyeron is a
//! dev-dependency, and nothing here is compiled into the published crate. It binds no
//! resource, and it may change or vanish with the design note (`docs/design/n3-proofs.md`).
//!
//! It shows two things the note relies on: how an eyeron run maps onto ikigai refusals, and
//! that a proof is checked by a second, separate pass against the same sources. Sources are
//! text the caller has already read. In a module they would be read through the kernel under
//! the caller's capability; this function does no I/O, and neither does eyeron without its
//! `cli` feature.
use ikigai_core::Error;

/// Host-set ceilings for one N3 run. Every bound refuses and never truncates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// Total source bytes, checked before parsing.
    pub max_input_bytes: usize,
    /// eyeron's `max_iterations`: forward passes plus agenda steps.
    pub max_iterations: usize,
    /// eyeron's `max_match_steps`: steps in one premise search.
    pub max_match_steps: usize,
    /// eyeron's `max_backward_depth`: backward-rule recursion depth.
    pub max_backward_depth: usize,
    /// Derived triples in the answer, counted AFTER the run (eyeron has no closure cap).
    pub max_derived_triples: usize,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            max_input_bytes: 64 * 1024,
            max_iterations: 100_000,
            max_match_steps: 200_000,
            max_backward_depth: 32,
            max_derived_triples: 10_000,
        }
    }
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

/// Parse each `(label, n3_text)` source in its own blank-node scope and merge them in order.
/// The label is also the base IRI, as a graph IRI would be.
fn document(sources: &[(&str, &str)], bounds: Bounds) -> Result<eyeron::Document, Error> {
    let bytes: usize = sources.iter().map(|(_, text)| text.len()).sum();
    if bytes > bounds.max_input_bytes {
        return Err(Error::OverBudget {
            detail: format!(
                "Send fewer or smaller sources, or ask the host for a larger bound: N3 input exceeds {} bytes.",
                bounds.max_input_bytes
            ),
        });
    }
    let mut merged: Option<eyeron::Document> = None;
    for (label, text) in sources {
        let doc = eyeron::parse_n3_with_source(text, Some(label), Some(label))
            .map_err(|e| invalid("graph", format!("Correct the N3 in <{label}>: {e}")))?;
        match merged.as_mut() {
            Some(all) => all.merge(doc),
            None => merged = Some(doc),
        }
    }
    merged.ok_or_else(|| invalid("graph", "expected one or more sources"))
}

/// Reason over `sources`, write the proof, then check it in a separate pass.
///
/// `now_ms` pins `time:localTime`, so the answer is a function of its sources and its
/// arguments and never of the wall clock.
pub fn prove(sources: &[(&str, &str)], bounds: Bounds, now_ms: i64) -> Result<Proven, Error> {
    let doc = document(sources, bounds)?;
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
    let (verdict, report, valid, trusted) = check(sources, &proof, bounds)?;
    // Our own proof failing our own check is an engine defect, not a caller error.
    if !valid {
        return Err(Error::Endpoint(format!(
            "Report this reasoner defect: eyeron wrote a proof its own checker rejects ({verdict})."
        )));
    }
    Ok(Proven {
        answer,
        proof,
        report,
        verdict,
        trusted,
    })
}

/// Check `proof` against `sources` without running the reasoner.
///
/// Returns the verdict line, the N3 report, whether the proof is valid, and how many
/// justifications were trusted. An invalid proof is an answer (`pe:invalid`), not an
/// error; a proof that cannot be read is `InvalidArgument` on `proof`.
pub fn check(
    sources: &[(&str, &str)],
    proof: &str,
    bounds: Bounds,
) -> Result<(String, String, bool, usize), Error> {
    if proof.len() > bounds.max_input_bytes {
        return Err(Error::OverBudget {
            detail: format!(
                "Check a smaller proof, or ask the host for a larger bound: N3 proof exceeds {} bytes.",
                bounds.max_input_bytes
            ),
        });
    }
    let doc = document(sources, bounds)?;
    let labels: Vec<String> = sources.iter().map(|(l, _)| (*l).to_owned()).collect();
    let (report, text) = eyeron::proof_check_n3::check_proof_report(&doc, proof, None, &labels)
        .map_err(|e| invalid("proof", e.to_string()))?;
    Ok((
        report.verdict(),
        text,
        report.valid(),
        report.obligations.len(),
    ))
}
