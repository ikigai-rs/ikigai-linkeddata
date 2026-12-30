//! A JSON-LD context whose terms lead to one another more than 64 deep is refused before the
//! parse, as ikigai-jsonld already does, when `urn:sparql:select` reads a `graph=` source that serves
//! it. The check is ikigai-rdf's `check_json_nesting`; the shapes and the child-process
//! harness are ikigai-rdf's `tests/support/context_chain.rs`.

use futures::executor::block_on;
use ikigai_core::{
    ArgRef, Capability, Description, EndpointSpace, Exact, Fallback, FnEndpoint, Invocation, Iri,
    Kernel, ReprType, Representation, Request, Verb,
};
use std::sync::Arc;

include!("../../ikigai-rdf/tests/support/context_chain.rs");

const SOURCE: &str = "urn:test:chain";

fn issue(_door: &str, text: String) -> Result<String, String> {
    let source = FnEndpoint::new("chain", move |_: &Invocation<'_>| {
        Ok(Representation::new(
            ReprType::new("application/ld+json"),
            text.clone().into_bytes(),
        ))
    })
    .with_description(Description::new("chain").verb(Verb::Source));
    let kernel = Kernel::new(Arc::new(Fallback::new(vec![
        Arc::new(ikigai_sparql::space()),
        Arc::new(EndpointSpace::new().bind(Exact::new(SOURCE), source)),
    ])));
    let inline = |s: &str| ArgRef::Inline(s.as_bytes().to_vec());
    let request = Request::new(Verb::Source, Iri::parse("urn:sparql:select").unwrap())
        .with_arg("graph", inline(SOURCE))
        .with_arg("query", inline("SELECT * WHERE { ?s ?p ?o }"));
    block_on(kernel.issue(request, &Capability::root()))
        .map(|rep| String::from_utf8_lossy(&rep.bytes).into_owned())
        .map_err(|e| e.to_string())
}

#[test]
fn chain_probe_child() {
    child_main(issue);
}

#[test]
fn every_shape_of_a_deep_chain_is_refused() {
    assert_every_shape_refused("sparql", "graph");
}

#[test]
fn a_chain_at_the_bound_and_a_wide_context_are_answered() {
    for (shape, n) in [("string", 64), ("independent", 5000)] {
        let answer = probe("sparql", shape, n);
        assert!(answer.starts_with("ok "), "{shape} at {n}: {answer}");
    }
}
