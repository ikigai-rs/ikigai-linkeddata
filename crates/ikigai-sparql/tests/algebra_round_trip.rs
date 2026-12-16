//! What survives `spargebra` text -> algebra -> text -> algebra (ledger #5036, design spike).
//!
//! `docs/design/sparql-algebra.md` proposes ONE parsed algebra as a resource, reached from SPARQL
//! text and printed back. These tests pin the facts that design rests on, for the spargebra
//! this workspace resolves (0.4.9 when written, 2026-12-16), so an upgrade that changes any of
//! them fails here first:
//!
//! 1. For the shapes listed in `EXACT`, printing with `Display` and parsing again gives an EQUAL
//!    algebra, and printing again gives the same text.
//! 2. Parsing the same text twice does NOT give an equal algebra when the text has an anonymous
//!    blank node, a property-path sequence, or an aggregate: each parse makes up fresh random
//!    names. So a parsed algebra cannot key a cache as it is; the key must be the text, or the
//!    algebra with those names relabeled canonically.
//! 3. Printing ASK, CONSTRUCT, DESCRIBE, an aggregate or a DELETE WHERE wraps the pattern in a
//!    sub-SELECT. The reparsed algebra is not equal and the printed text is not a fixed point,
//!    but these tests found the same answers.
//! 4. ⚠ Printing a query whose sub-SELECT has its own LIMIT, OFFSET or ORDER BY under an outer
//!    one CHANGES WHAT IT ANSWERS: the printer moves the inner modifier to the outer query and
//!    drops the outer one. A rewrite that prints its result (a scope rewrite, a repair, a
//!    pattern sent to a SERVICE) has to refuse these shapes or print them itself until the
//!    printer is fixed. When this test fails because the answers agree, the printer is fixed:
//!    move these shapes to `EXACT`.

use oxigraph::io::RdfFormat;
use oxigraph::sparql::{QueryResults, SparqlEvaluator};
use oxigraph::store::Store;
use spargebra::{Query, SparqlParser};

fn parse(text: &str) -> Query {
    SparqlParser::new()
        .parse_query(text)
        .unwrap_or_else(|e| panic!("{text}: {e}"))
}

/// Shapes whose algebra survives a print and a parse exactly. LATERAL and RDF 1.2 triple terms
/// need spargebra's `sep-0006` and `sparql-12`, which this crate's test build has (oxigraph's
/// `rdf-12`, and ikigai-rdf's `sparql-algebra` as a dev-dependency).
const EXACT: &[&str] = &[
    "SELECT * WHERE { ?s ?p ?o }",
    "PREFIX ex: <http://ex/> SELECT ?s WHERE { ?s a ex:C . # a comment\n }",
    "BASE <http://ex/> SELECT * WHERE { <a> ?p ?o }",
    "SELECT * WHERE { _:b <urn:p> ?o }",
    "SELECT * WHERE { ?s ?p ?o FILTER NOT EXISTS { ?o ?q ?r } }",
    "SELECT * WHERE { ?s ^<urn:a>|!(<urn:b>|^<urn:c>) ?o }",
    "SELECT * FROM <urn:g> FROM NAMED <urn:h> WHERE { GRAPH ?g { ?s ?p ?o } }",
    "SELECT * WHERE { SERVICE SILENT <urn:svc> { ?s ?p ?o } }",
    "SELECT * WHERE { SERVICE ?svc { ?s ?p ?o } }",
    "SELECT * WHERE { VALUES (?a ?b) { (1 UNDEF) (\"x\"@en <urn:x>) } }",
    "SELECT * WHERE { ?s ?p ?o OPTIONAL { ?o ?q ?r FILTER(?r > 1) } MINUS { ?s a <urn:C> } }",
    "SELECT * WHERE { BIND(NOW() AS ?t) BIND(<urn:fn>(?t) AS ?u) }",
    "SELECT * WHERE { VALUES ?s { <urn:s> } LATERAL { SELECT ?o WHERE { ?s ?p ?o } LIMIT 1 } }",
    "SELECT ?s WHERE { ?s ?p ?o } ORDER BY ?s LIMIT 2 OFFSET 1",
    "SELECT * WHERE { ?s ?p <<( <urn:a> <urn:b> <urn:c> )>> }",
];

#[test]
fn listed_shapes_survive_a_print_and_a_parse_exactly() {
    let mut failures = Vec::new();
    for text in EXACT {
        let parsed = parse(text);
        let printed = parsed.to_string();
        let reparsed = parse(&printed);
        if reparsed != parsed || reparsed.to_string() != printed {
            failures.push(format!("{text}\n  printed: {printed}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn prefixes_and_comments_are_not_kept_only_what_they_mean() {
    let printed = parse(EXACT[1]).to_string();
    assert!(!printed.contains("PREFIX"), "{printed}");
    assert!(!printed.contains("a comment"), "{printed}");
    assert!(!printed.contains(" a "), "{printed}");
    assert!(printed.contains("<http://ex/C>"), "{printed}");
}

#[test]
fn the_same_text_parsed_twice_is_not_an_equal_algebra_when_it_makes_up_names() {
    for text in [
        // An anonymous blank node gets a random label.
        "SELECT * WHERE { [] <urn:p> ?o }",
        // A sequence path gets a random blank node between its steps.
        "SELECT * WHERE { ?s <urn:a>/<urn:b> ?o }",
        // An aggregate gets a random variable.
        "SELECT (COUNT(*) AS ?n) WHERE { ?s ?p ?o }",
    ] {
        assert_ne!(
            parse(text),
            parse(text),
            "{text} now parses deterministically"
        );
    }
    let text = "SELECT * WHERE { _:b <urn:p> ?o }";
    assert_eq!(
        parse(text),
        parse(text),
        "a labeled blank node keeps its label"
    );
}

fn store() -> Store {
    let store = Store::new().unwrap();
    let data: String = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|s| format!("<urn:{s}> <urn:p> <urn:o> .\n<urn:{s}> <urn:q> \"{s}\" .\n"))
        .collect();
    store
        .load_from_reader(RdfFormat::NTriples, data.as_bytes())
        .unwrap();
    store
}

/// The answer, order-insensitive: sorted rows of a SELECT, the boolean of an ASK, or sorted
/// triples of a CONSTRUCT or DESCRIBE.
fn answer(store: &Store, query: Query) -> Vec<String> {
    let mut rows: Vec<String> = match SparqlEvaluator::new()
        .for_query(query)
        .on_store(store)
        .execute()
        .unwrap()
    {
        QueryResults::Solutions(solutions) => solutions
            .map(|s| {
                let s = s.unwrap();
                let mut row: Vec<String> = s.iter().map(|(v, t)| format!("{v}={t}")).collect();
                row.sort();
                row.join(" ")
            })
            .collect(),
        QueryResults::Boolean(b) => vec![b.to_string()],
        QueryResults::Graph(triples) => triples.map(|t| t.unwrap().to_string()).collect(),
    };
    rows.sort();
    rows
}

#[test]
fn wrapped_forms_are_not_equal_algebra_but_answer_the_same() {
    let store = store();
    for text in [
        "ASK { ?s <urn:p> <urn:o> }",
        "CONSTRUCT { ?s <urn:r> ?o } WHERE { ?s <urn:q> ?o }",
        "CONSTRUCT WHERE { ?s <urn:q> ?o }",
        "DESCRIBE <urn:a>",
        "SELECT (COUNT(*) AS ?n) WHERE { ?s ?p ?o }",
        "SELECT ?s (SAMPLE(?o) AS ?x) WHERE { ?s ?p ?o } GROUP BY ?s HAVING (COUNT(?o) > 1)",
        "SELECT (GROUP_CONCAT(?o; SEPARATOR=\"|\") AS ?x) WHERE { ?s <urn:q> ?o } GROUP BY ?s",
    ] {
        let parsed = parse(text);
        let printed = parsed.to_string();
        let reparsed = parse(&printed);
        assert_ne!(
            reparsed, parsed,
            "{text} now prints exactly: move it to EXACT"
        );
        assert_ne!(
            reparsed.to_string(),
            printed,
            "{text} now prints to a fixed point"
        );
        assert_eq!(
            answer(&store, parsed),
            answer(&store, reparsed),
            "{text}\n  {printed}"
        );
    }
}

#[test]
fn a_nested_limit_offset_or_order_does_not_survive_the_printer() {
    let store = store();
    for (text, rows, printed_rows) in [
        (
            "SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } LIMIT 3 } } OFFSET 1",
            2,
            3,
        ),
        (
            "SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } OFFSET 1 } } LIMIT 3",
            3,
            4,
        ),
        (
            "SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } ORDER BY ?s LIMIT 3 } } \
             ORDER BY DESC(?s) LIMIT 1",
            1,
            3,
        ),
    ] {
        let parsed = parse(text);
        let printed = parsed.to_string();
        assert_eq!(answer(&store, parsed).len(), rows, "{text}");
        assert_eq!(
            answer(&store, parse(&printed)).len(),
            printed_rows,
            "the printer is fixed for {text}: move it to EXACT and drop the refusal the design \
             note asks rewrites to make\n  printed: {printed}"
        );
    }
}
