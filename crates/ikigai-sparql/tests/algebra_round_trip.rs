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

/// A store for the filter-scope shapes: `<urn:s1>` has a label, `<urn:s2>` has none.
fn labeled_store() -> Store {
    let store = Store::new().unwrap();
    let data =
        "<urn:s1> <urn:type> <urn:C> .\n<urn:s1> <urn:label> \"x\" .\n<urn:s1> <urn:p> <urn:o> .\n\
                <urn:s2> <urn:type> <urn:C> .\n<urn:s2> <urn:p> <urn:o> .\n";
    store
        .load_from_reader(RdfFormat::NTriples, data.as_bytes())
        .unwrap();
    store
}

/// Second defect (review of #108). `Display for GraphPattern` prints the left side of `Join`,
/// `LeftJoin`, `Lateral`, `Minus`, and the inner side of `Extend`, without braces, so a `Filter`
/// there is reparsed as a filter of the OUTER group, where more variables are bound. A `Filter`
/// that is the whole right side of an OPTIONAL is reparsed as the OPTIONAL's join condition,
/// which sees the left side's variables. Each case is (text, rows before, rows after printing).
const FILTER_ESCAPES: &[(&str, &str, usize, usize)] = &[
    (
        "join: the left group's FILTER escapes",
        "SELECT ?s ?x WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } VALUES ?x { 2 } }",
        1,
        0,
    ),
    (
        "extend: the inner group's FILTER escapes past a BIND the projection drops",
        "SELECT ?s WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } BIND(2 AS ?x) }",
        1,
        0,
    ),
    (
        "lateral: the left group's FILTER escapes",
        "SELECT * WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } LATERAL { VALUES ?x { 2 } } }",
        1,
        0,
    ),
    (
        "join: NOT EXISTS with a variable the outer group binds",
        "SELECT * WHERE { { ?s <urn:type> ?c FILTER NOT EXISTS { ?s <urn:label> ?o } } ?s ?p ?o }",
        2,
        4,
    ),
    (
        "sub-SELECT DISTINCT under an outer SELECT without one",
        "SELECT ?p WHERE { { SELECT DISTINCT ?s ?p WHERE { ?s ?p ?o } } }",
        5,
        3,
    ),
];

#[test]
fn a_nested_groups_filter_or_distinct_does_not_survive_the_printer() {
    let store = labeled_store();
    for (case, text, rows, printed_rows) in FILTER_ESCAPES {
        let parsed = parse(text);
        let printed = parsed.to_string();
        assert_eq!(answer(&store, parsed).len(), *rows, "{case}: {text}");
        assert_eq!(
            answer(&store, parse(&printed)).len(),
            *printed_rows,
            "{case}: the printer is fixed: move it to EXACT\n  printed: {printed}"
        );
    }
}

const INT1: &str = "\"1\"^^<http://www.w3.org/2001/XMLSchema#integer>";
const INT2: &str = "\"2\"^^<http://www.w3.org/2001/XMLSchema#integer>";

#[test]
fn an_optionals_nested_filter_becomes_its_join_condition() {
    let store = labeled_store();
    let text =
        "SELECT * WHERE { VALUES ?a { 1 } OPTIONAL { { VALUES ?b { 2 } FILTER(BOUND(?a)) } } }";
    let parsed = parse(text);
    let printed = parsed.to_string();
    assert_eq!(answer(&store, parsed), [format!("?a={INT1}")], "{text}");
    assert_eq!(
        answer(&store, parse(&printed)),
        [format!("?a={INT1} ?b={INT2}")],
        "the printer is fixed: move it to EXACT\n  printed: {printed}"
    );
}

/// The quads left after running an update over [`labeled_store`].
fn after_update(update: spargebra::Update) -> Vec<String> {
    let store = labeled_store();
    SparqlEvaluator::new()
        .for_update(update)
        .on_store(&store)
        .execute()
        .unwrap();
    let mut quads: Vec<String> = store.iter().map(|q| q.unwrap().to_string()).collect();
    quads.sort();
    quads
}

#[test]
fn a_delete_where_with_a_nested_filter_deletes_more_once_printed() {
    let text = "DELETE { ?s ?p ?o } WHERE { { ?s <urn:type> ?c FILTER NOT EXISTS { ?s <urn:label> ?o } } ?s ?p ?o }";
    let parsed = SparqlParser::new().parse_update(text).unwrap();
    let printed = parsed.to_string();
    let reparsed = SparqlParser::new().parse_update(&printed).unwrap();
    // As written: only `<urn:s2>`, which has no label, loses its quads.
    assert_eq!(
        after_update(parsed.clone()),
        [
            "<urn:s1> <urn:label> \"x\"",
            "<urn:s1> <urn:p> <urn:o>",
            "<urn:s1> <urn:type> <urn:C>",
        ]
    );
    // As printed: `<urn:s1>` also loses every quad but its label.
    assert_eq!(
        after_update(reparsed),
        ["<urn:s1> <urn:label> \"x\""],
        "the printer is fixed: move it to EXACT\n  printed: {printed}"
    );
    // The repair below prints text that deletes what the source deletes.
    let repaired = SparqlParser::new()
        .parse_update(&repair::print_update(&parsed))
        .unwrap();
    assert_eq!(after_update(repaired), after_update(parsed));
}

/// PROTOTYPE of B1's repair (not library code). Before printing with 0.4.9's `Display`, wrap each
/// child the printer would leave unbraced as `Join { left: empty Bgp, right: child }`. The
/// printer then puts that child in braces (or a sub-SELECT), and the parser's `new_join` drops
/// the empty group again, so the reparse is the original algebra. The wrapped positions are
/// the ones Oxigraph main (`8ee0d5f`) braces, plus every out-of-order modifier in a root chain.
/// It does not walk into `EXISTS` (B1 does, on B2's traversal).
mod repair {
    use spargebra::algebra::GraphPattern;
    use spargebra::GraphUpdateOperation;
    use spargebra::{Query, Update};

    fn braced(p: GraphPattern) -> GraphPattern {
        GraphPattern::Join {
            left: Box::new(GraphPattern::default()),
            right: Box::new(p),
        }
    }

    fn fix_box(p: &mut Box<GraphPattern>) {
        fix(p);
    }

    /// Wrap `p` if it is a `Filter` (or, `join_too`, a `Join`), after fixing it.
    fn fix_side(p: &mut Box<GraphPattern>, join_too: bool) {
        fix(p);
        if matches!(**p, GraphPattern::Filter { .. })
            || (join_too && matches!(**p, GraphPattern::Join { .. }))
        {
            let inner = std::mem::take(&mut **p);
            **p = braced(inner);
        }
    }

    /// A pattern in a non-root position: any modifier starts a new root chain.
    fn fix(p: &mut GraphPattern) {
        match p {
            GraphPattern::Bgp { .. } | GraphPattern::Path { .. } | GraphPattern::Values { .. } => {}
            GraphPattern::Join { left, right } => {
                fix_side(left, false);
                fix_side(right, true);
            }
            GraphPattern::LeftJoin { left, right, .. } => {
                fix_side(left, false);
                fix_side(right, false);
            }
            GraphPattern::Lateral { left, right } | GraphPattern::Minus { left, right } => {
                fix_side(left, false);
                fix_box(right);
            }
            GraphPattern::Filter { inner, .. } | GraphPattern::Extend { inner, .. } => {
                fix_side(inner, false)
            }
            GraphPattern::Union { left, right } => {
                fix_box(left);
                fix_box(right);
            }
            GraphPattern::Graph { inner, .. }
            | GraphPattern::Service { inner, .. }
            | GraphPattern::Group { inner, .. } => fix_box(inner),
            GraphPattern::OrderBy { .. }
            | GraphPattern::Project { .. }
            | GraphPattern::Distinct { .. }
            | GraphPattern::Reduced { .. }
            | GraphPattern::Slice { .. } => fix_root(p),
        }
    }

    /// A root chain, as `SparqlGraphRootPattern` peels it: at most one of each modifier, in the
    /// parser's order (Slice, Distinct or Reduced, Project, OrderBy). A modifier out of that
    /// order belongs to a sub-SELECT, so it is wrapped and becomes a new root.
    fn fix_root(root: &mut GraphPattern) {
        let mut stage = 0;
        let mut p = root;
        loop {
            let rank = match p {
                GraphPattern::Slice { .. } => 1,
                GraphPattern::Distinct { .. } | GraphPattern::Reduced { .. } => 2,
                GraphPattern::Project { .. } => 3,
                GraphPattern::OrderBy { .. } => 4,
                _ => return fix(p),
            };
            if rank <= stage {
                fix_root(p);
                let inner = std::mem::take(p);
                *p = braced(inner);
                return;
            }
            stage = rank;
            p = match p {
                GraphPattern::Slice { inner, .. }
                | GraphPattern::Distinct { inner }
                | GraphPattern::Reduced { inner }
                | GraphPattern::Project { inner, .. }
                | GraphPattern::OrderBy { inner, .. } => inner,
                _ => unreachable!(),
            };
        }
    }

    pub fn print_query(query: &Query) -> String {
        let mut query = query.clone();
        match &mut query {
            Query::Select { pattern, .. }
            | Query::Construct { pattern, .. }
            | Query::Describe { pattern, .. }
            | Query::Ask { pattern, .. } => fix_root(pattern),
        }
        query.to_string()
    }

    pub fn print_update(update: &Update) -> String {
        let mut update = update.clone();
        for op in &mut update.operations {
            if let GraphUpdateOperation::DeleteInsert { pattern, .. } = op {
                fix_root(pattern);
            }
        }
        update.to_string()
    }
}

#[test]
fn the_prototype_repair_prints_every_shape_exactly() {
    let mut failures = Vec::new();
    let nested = [
        "SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } LIMIT 3 } } OFFSET 1",
        "SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } OFFSET 1 } } LIMIT 3",
        "SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } ORDER BY ?s LIMIT 3 } } \
         ORDER BY DESC(?s) LIMIT 1",
        "SELECT * WHERE { VALUES ?a { 1 } OPTIONAL { { VALUES ?b { 2 } FILTER(BOUND(?a)) } } }",
        "SELECT * WHERE { VALUES ?a { 1 } OPTIONAL { { VALUES ?b { 2 } FILTER(BOUND(?a)) } FILTER(true) } }",
        "SELECT * WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } MINUS { VALUES ?x { 2 } } }",
        "SELECT * WHERE { { { VALUES ?s { 1 } FILTER(?s > 0) } FILTER(?s < 2) } }",
        "SELECT * WHERE { ?s ?p ?o { ?o ?q ?r . ?r ?t ?u } }",
    ];
    let filters = FILTER_ESCAPES.iter().map(|(_, text, _, _)| *text);
    for text in EXACT.iter().copied().chain(nested).chain(filters) {
        let parsed = parse(text);
        let printed = repair::print_query(&parsed);
        let reparsed = parse(&printed);
        if reparsed != parsed || repair::print_query(&reparsed) != printed {
            failures.push(format!("{text}\n  printed: {printed}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_prototype_repair_answers_what_the_source_answers() {
    let (store, labeled) = (store(), labeled_store());
    for (store, text) in [
        (&store, "SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } LIMIT 3 } } OFFSET 1"),
        (&store, "SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } ORDER BY ?s LIMIT 3 } } ORDER BY DESC(?s) LIMIT 1"),
        (&labeled, "SELECT * WHERE { VALUES ?a { 1 } OPTIONAL { { VALUES ?b { 2 } FILTER(BOUND(?a)) } } }"),
    ]
    .into_iter()
    .chain(FILTER_ESCAPES.iter().map(|(_, text, _, _)| (&labeled, *text)))
    {
        let parsed = parse(text);
        let printed = repair::print_query(&parsed);
        assert_eq!(
            answer(store, parse(&printed)),
            answer(store, parsed),
            "{text}\n  printed: {printed}"
        );
    }
}

#[test]
fn a_plain_order_by_query_is_printed_unchanged_by_the_repair() {
    // The parser puts OrderBy UNDER Project, so a refusal of "a modifier under Project" would
    // refuse this; the repair must leave it alone.
    let parsed = parse("SELECT ?s WHERE { ?s ?p ?o } ORDER BY ?s LIMIT 2 OFFSET 1");
    assert!(matches!(
        &parsed,
        Query::Select { pattern: spargebra::algebra::GraphPattern::Slice { inner, .. }, .. }
            if matches!(&**inner, spargebra::algebra::GraphPattern::Project { inner, .. }
                if matches!(&**inner, spargebra::algebra::GraphPattern::OrderBy { .. }))
    ));
    assert_eq!(repair::print_query(&parsed), parsed.to_string());
}
