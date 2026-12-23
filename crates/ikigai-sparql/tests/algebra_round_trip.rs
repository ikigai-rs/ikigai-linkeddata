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
//! 5. The same holds for a nested group's FILTER, a `Join` on the right of a `Join`, an
//!    arithmetic or unary operand, and an update's `WITH` or empty templates (second review of
//!    #108). Each is pinned before and after printing. The repair that fixes them is not here:
//!    ikigai-script PR 52 (`src/faithful.rs`) is the prototype B1 starts from.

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
/// which sees the left side's variables. A `Join` on the right of a `Join` is printed without
/// braces too, so the group re-associates. Each case is (text, rows before, rows after printing).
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
        "minus: the left group's FILTER escapes past a pattern after the MINUS (review 2 of #108)",
        "SELECT * WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } MINUS { VALUES ?s { 7 } } VALUES ?x { 2 } }",
        1,
        0,
    ),
    (
        "join: a Join on the right is printed without braces, so an OPTIONAL in it re-associates",
        "SELECT * WHERE { VALUES ?x { 1 } { VALUES ?y { 5 } OPTIONAL { VALUES ?x { 2 } } VALUES ?z { 3 } } }",
        0,
        1,
    ),
    (
        "select expression: the printer folds the Extend, then the sub-SELECT's LIMIT moves out",
        "SELECT ?s (1 AS ?one) WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } LIMIT 2 } } OFFSET 1",
        1,
        2,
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
        // `<urn:p>` is the only predicate the two stores share: the sub-SELECT case reads it.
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
    after_update_on(labeled_store(), update)
}

/// The quads left after running an update over `store`.
fn after_update_on(store: Store, update: spargebra::Update) -> Vec<String> {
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
}

/// The printer writes `Add`, `Subtract`, `Multiply`, `Divide` and the unary operators without
/// parentheses around an operand that binds more loosely (review 2 of #108). Each case is
/// (text, `?x` as written, `?x` once printed).
const ARITHMETIC: &[(&str, &str, &str)] = &[
    (
        "SELECT ?x WHERE { VALUES ?v { 5 } BIND(10 - (?v - 1) AS ?x) }",
        "6",
        "4",
    ),
    (
        "SELECT ?x WHERE { VALUES ?v { 5 } BIND((?v + 1) * 2 AS ?x) }",
        "12",
        "7",
    ),
    (
        "SELECT ?x WHERE { VALUES ?v { 5 } BIND(-(?v - 4) AS ?x) }",
        "-1",
        "-9",
    ),
];

fn int(n: &str) -> String {
    format!("?x=\"{n}\"^^<http://www.w3.org/2001/XMLSchema#integer>")
}

#[test]
fn arithmetic_loses_its_parentheses_once_printed() {
    let store = store();
    for (text, before, after) in ARITHMETIC {
        let parsed = parse(text);
        let printed = parsed.to_string();
        assert_eq!(answer(&store, parsed), [int(before)], "{text}");
        assert_eq!(
            answer(&store, parse(&printed)),
            [int(after)],
            "the printer is fixed for {text}: move it to EXACT\n  printed: {printed}"
        );
    }
}

/// `<urn:a>` and `<urn:b>` with values 5 and 1 in the default graph.
fn valued_store() -> Store {
    let store = Store::new().unwrap();
    let data = "<urn:a> <urn:v> \"5\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n\
                <urn:b> <urn:v> \"1\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n";
    store
        .load_from_reader(RdfFormat::NTriples, data.as_bytes())
        .unwrap();
    store
}

#[test]
fn a_delete_whose_filter_uses_arithmetic_deletes_less_once_printed() {
    let text = "DELETE { ?s <urn:v> ?v } WHERE { ?s <urn:v> ?v FILTER(10 - (?v - 1) > 5) }";
    let parsed = SparqlParser::new().parse_update(text).unwrap();
    let printed = parsed.to_string();
    assert!(printed.contains(" - ?v - "), "{printed}");
    let reparsed = SparqlParser::new().parse_update(&printed).unwrap();
    // As written, 10 - (5 - 1) = 6 and 10 - (1 - 1) = 10: both are over 5, both go.
    assert!(after_update_on(valued_store(), parsed).is_empty());
    // As printed, 10 - 5 - 1 = 4: `<urn:a>` stays.
    assert_eq!(
        after_update_on(valued_store(), reparsed),
        ["<urn:a> <urn:v> \"5\"^^<http://www.w3.org/2001/XMLSchema#integer>"],
        "the printer is fixed\n  printed: {printed}"
    );
}

#[test]
fn nested_unary_operators_print_without_parentheses() {
    // `!(!e)` prints as `!!e`. The SPARQL 1.1 grammar's `UnaryExpression` takes a
    // `PrimaryExpression`, so `!!e` is not SPARQL; spargebra 0.4.9 accepts it and reads it back
    // equal, so another parser (a SERVICE endpoint) may refuse what ikigai sends.
    let parsed = parse("SELECT * WHERE { VALUES ?v { 5 } FILTER(!(!(?v > 1))) }");
    let printed = parsed.to_string();
    assert!(printed.contains("FILTER(!!("), "{printed}");
    assert_eq!(parse(&printed), parsed, "{printed}");
    // `-(-(1))` prints as `--1`, which does not parse at all.
    let parsed = parse("SELECT * WHERE { BIND(-(-(1)) AS ?x) }");
    let printed = parsed.to_string();
    assert!(printed.contains("(--\"1\""), "{printed}");
    assert!(
        SparqlParser::new().parse_query(&printed).is_err(),
        "the printer or parser changed\n  printed: {printed}"
    );
}

/// `<urn:a>` and `<urn:b>` with values in `<urn:g>`; `<urn:a>` is protected by `<urn:k>` there.
fn graph_store() -> Store {
    let store = Store::new().unwrap();
    let data = "<urn:a> <urn:v> \"1\" <urn:g> .\n<urn:b> <urn:v> \"2\" <urn:g> .\n\
                <urn:a> <urn:k> \"1\" <urn:g> .\n";
    store
        .load_from_reader(RdfFormat::NQuads, data.as_bytes())
        .unwrap();
    store
}

#[test]
fn with_prints_as_using_so_a_graph_block_in_the_where_matches_nothing() {
    let text = "WITH <urn:g> DELETE { ?s <urn:v> ?v } WHERE { ?s <urn:v> ?v \
                FILTER NOT EXISTS { GRAPH <urn:g> { ?s <urn:k> ?k } } }";
    let parsed = SparqlParser::new().parse_update(text).unwrap();
    let printed = parsed.to_string();
    assert!(
        printed.contains("USING <urn:g>") && !printed.contains("WITH"),
        "{printed}"
    );
    let reparsed = SparqlParser::new().parse_update(&printed).unwrap();
    // As written: `WITH` leaves every named graph readable, so `<urn:a>` is protected.
    assert_eq!(
        after_update_on(graph_store(), parsed),
        [
            "<urn:a> <urn:k> \"1\" <urn:g>",
            "<urn:a> <urn:v> \"1\" <urn:g>",
        ]
    );
    // As printed: `USING` names no named graph, the NOT EXISTS is always true, both values go.
    assert_eq!(
        after_update_on(graph_store(), reparsed),
        ["<urn:a> <urn:k> \"1\" <urn:g>"],
        "the printer is fixed\n  printed: {printed}"
    );
}

#[test]
fn an_update_with_both_templates_empty_prints_text_that_does_not_parse() {
    for text in [
        "DELETE { } INSERT { } WHERE { ?s ?p ?o }",
        "DELETE { } WHERE { ?s ?p ?o }",
        "INSERT { } WHERE { ?s ?p ?o }",
    ] {
        let printed = SparqlParser::new().parse_update(text).unwrap().to_string();
        assert!(printed.starts_with("WHERE"), "{text}\n  printed: {printed}");
        assert!(
            SparqlParser::new().parse_update(&printed).is_err(),
            "the printer is fixed for {text}\n  printed: {printed}"
        );
    }
}

#[test]
fn a_join_written_as_one_group_parses_to_one_bgp() {
    // The first prototype's right-nested `Join` case tested nothing: this is one BGP.
    let parsed = parse("SELECT * WHERE { ?s ?p ?o { ?o ?q ?r . ?r ?t ?u } }");
    let Query::Select { pattern, .. } = &parsed else {
        unreachable!()
    };
    let spargebra::algebra::GraphPattern::Project { inner, .. } = pattern else {
        panic!("{pattern:?}")
    };
    assert!(
        matches!(&**inner, spargebra::algebra::GraphPattern::Bgp { patterns } if patterns.len() == 3),
        "{inner:?}"
    );
}

/// The deepest bracket nesting in `text`, outside string literals and IRIs.
fn bracket_depth(text: &str) -> usize {
    let (mut depth, mut deepest, mut quoted, mut iri) = (0usize, 0, false, false);
    for c in text.chars() {
        match c {
            '"' if !iri => quoted = !quoted,
            '<' if !quoted => iri = true,
            '>' if !quoted => iri = false,
            '(' | '{' if !quoted && !iri => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            ')' | '}' if !quoted && !iri => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

#[test]
fn a_wide_or_is_admitted_flat_and_printed_deep() {
    // 300 terms joined by `||` are 2 brackets deep as written, under the doors' bound of 64.
    // The printer writes each `Or` in its own parentheses, so the text it sends is about 300
    // deep: a shared printer must check the printed text against the bound too.
    let terms = "|| ?v = 1 ".repeat(299);
    let text = format!("SELECT * WHERE {{ ?s <urn:v> ?v FILTER(?v = 1 {terms}) }}");
    assert!(bracket_depth(&text) <= 2, "{text}");
    let printed = parse(&text).to_string();
    let depth = bracket_depth(&printed);
    assert!((299..=310).contains(&depth), "printed {depth} deep");
}

#[test]
fn the_parser_puts_order_by_under_the_projection() {
    // So a refusal of "a modifier under Project" would refuse every ORDER BY query.
    let parsed = parse("SELECT ?s WHERE { ?s ?p ?o } ORDER BY ?s LIMIT 2 OFFSET 1");
    assert!(matches!(
        &parsed,
        Query::Select { pattern: spargebra::algebra::GraphPattern::Slice { inner, .. }, .. }
            if matches!(&**inner, spargebra::algebra::GraphPattern::Project { inner, .. }
                if matches!(&**inner, spargebra::algebra::GraphPattern::OrderBy { .. }))
    ));
}
