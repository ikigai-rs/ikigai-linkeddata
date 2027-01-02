//! `ikigai-rdf` — RDF **transreption** as an ikigai resource.
//!
//! `urn:rdf:transrept` takes an RDF document and re-serializes it into another syntax,
//! chosen by the `as` argument (content negotiation): Turtle, N-Triples, N-Quads, TriG,
//! RDF/XML, JSON-LD, or a human-readable HTML table. The input syntax is sniffed (an
//! explicit format isn't needed for the common cases).
//!
//! It's the first step toward NetKernel-style *transreption* — lossless transformation
//! between representations of the same resource. Built on Oxigraph's **pure** parser/
//! serializer crates (`oxrdfio`/`oxrdf`) — no store, no rocksdb — so it compiles to
//! `wasm32` and the browser can transrept a fetched graph **client-side**:
//!
//! ```text
//! source urn:http:get url=https://example.org/thing | urn:rdf:transrept as=text/turtle
//! ```
//!
//! The kernel pipes the fetched bytes into `content`; `as` picks the representation.
//! Instead of `content`, `src=<iri>` names the resource to transrept: it is resolved through
//! the kernel under the caller's capability, and the answer follows its golden thread:
//!
//! ```text
//! source urn:rdf:transrept src=urn:org:agenda:week as=text/html
//! ```
//!
//! The default `transrept` feature provides `space()` and all formats. With
//! `default-features = false`, Turtle/JSON depth scans, the bounds on what RDF holds once parsed
//! ([`ParsedBytes`], [`check_json_ld_expansion`]), canonicalization and
//! [`subclass_axioms`] remain available without oxrdfio. The `rdfxml` feature adds
//! `check_rdfxml_nesting` and quick-xml independently of transreption. The optional
//! `sparql-algebra` feature classifies parsed queries without an evaluator.

// The library has no unsafe code. Its unit tests have one block: the counting allocator of the
// Jelly tests (`jelly::tests::peaks`), which measures what a decoder holds.
#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(test, deny(unsafe_code))]

#[cfg(feature = "sparql-algebra")]
pub mod algebra;
mod canonical;
mod depth;
mod held;
#[cfg(feature = "jelly")]
pub mod jelly;
mod json_held;
mod json_scan;
mod rdfc;
pub use canonical::{canonical_triples, BlankNodeLabels};
pub use depth::{
    check_json_nesting, check_turtle_nesting, JSON_LD_STACK, MAX_JSON_LD_CONTEXT_DEPTH,
    MAX_JSON_NESTING, MAX_TURTLE_NESTING,
};
pub use held::{ParsedBytes, DEFAULT_MAX_PARSED_BYTES, TRIPLE_COST};
pub use json_held::check_json_ld_expansion;
pub use rdfc::canonicalize_dataset;

#[cfg(feature = "rdfxml")]
pub use depth::check_rdfxml_nesting;

#[cfg(feature = "transrept")]
mod serialize;
#[cfg(feature = "transrept")]
mod transrept;
#[cfg(feature = "transrept")]
mod turtle_family;
#[cfg(feature = "transrept")]
mod xml_held;
#[cfg(feature = "transrept")]
pub use serialize::serialize_turtle;
#[cfg(feature = "transrept")]
pub use transrept::{space, SPACE_ID};
#[cfg(all(feature = "transrept", feature = "jelly"))]
pub use transrept::{space_with_jelly, space_with_jelly_limits};

use oxrdf::{NamedOrBlankNode, Term};

/// The `rdfs:subClassOf` IRI.
const SUBCLASS_OF: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";

/// Parse a Turtle alignment graph and return every `rdfs:subClassOf` axiom as a
/// `(subclass, superclass)` IRI pair — the closure pairs a host feeds to the kernel's
/// type-aware action selection (`Kernel::with_subclass_axioms`), so an entity typed
/// `foaf:Person` satisfies a `schema:Person` action. Best-effort: triples whose subject or
/// object isn't an IRI (blank nodes, literals) and any unparseable triples are skipped —
/// `subClassOf` relates named classes.
pub fn subclass_axioms(turtle: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for triple in oxttl::TurtleParser::new().for_slice(turtle.as_bytes()) {
        let Ok(triple) = triple else { continue };
        if triple.predicate.as_str() != SUBCLASS_OF {
            continue;
        }
        if let (NamedOrBlankNode::NamedNode(sub), Term::NamedNode(sup)) =
            (&triple.subject, &triple.object)
        {
            pairs.push((sub.as_str().to_string(), sup.as_str().to_string()));
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subclass_axioms_extracts_rdfs_subclassof_pairs() {
        let ttl = r#"@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix foaf: <http://xmlns.com/foaf/0.1/> .
@prefix schema: <https://schema.org/> .
foaf:Person rdfs:subClassOf schema:Person .
schema:Person rdfs:subClassOf schema:Thing .
foaf:Person foaf:name "ignored" ."#;
        let mut pairs = subclass_axioms(ttl);
        pairs.sort();
        assert_eq!(
            pairs,
            vec![
                (
                    "http://xmlns.com/foaf/0.1/Person".to_string(),
                    "https://schema.org/Person".to_string()
                ),
                (
                    "https://schema.org/Person".to_string(),
                    "https://schema.org/Thing".to_string()
                ),
            ],
            "only the two rdfs:subClassOf triples, as IRI pairs"
        );
    }
}
