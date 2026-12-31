#![cfg(feature = "transrept")]

//! What RDF holds once parsed is counted in full and stops at the maximum: `ParsedBytes` for
//! Turtle, `check_json_ld_expansion` for JSON-LD, and both at `urn:rdf:transrept`. The bytes held
//! are measured by this binary's allocator (`support/peak.rs`), so the counts are held to what
//! the parsers do and not to what they are thought to do.

#[path = "support/peak.rs"]
mod peaks;

use futures::StreamExt;
use ikigai_core::{
    ArgRef, Body, Bytes, Capability, Endpoint, EndpointSpace, Error, Exact, Fallback, Invocation,
    Iri, Kernel, ReprType, Representation, Request, Result, Space, Verb,
};
use ikigai_rdf::{
    check_json_ld_expansion, ParsedBytes, DEFAULT_MAX_PARSED_BYTES, JSON_LD_STACK, TRIPLE_COST,
};
use oxrdf::Quad;
use oxrdfio::{RdfFormat, RdfParser};
use peaks::{alone, peak};
use std::sync::Arc;

const MIB: usize = 1 << 20;

/// The maximum these tests give, unless they say otherwise.
const MAX: usize = 8 * MIB;

/// Read Turtle or TriG as a caller should: the names first, then each quad before it is kept.
fn read_turtle(text: &str, base: Option<&str>, max: usize) -> Result<Vec<Quad>> {
    let mut held = ParsedBytes::for_turtle(text, base, max, "content")?;
    let mut parser = RdfParser::from_format(RdfFormat::TriG);
    if let Some(base) = base {
        parser = parser.with_base_iri(base).unwrap();
    }
    let mut quads = Vec::new();
    for quad in parser.for_slice(text.as_bytes()) {
        let quad = quad.map_err(|e| Error::Endpoint(e.to_string()))?;
        held.add_quad(&quad)?;
        quads.push(quad);
    }
    Ok(quads)
}

/// Parse JSON-LD with no bound: what the count is compared with. On a thread of its own, as
/// `JSON_LD_STACK` asks.
fn parse_json_ld(text: &str, base: Option<&str>) -> (Vec<Quad>, Option<String>) {
    let parse = || {
        let format = RdfFormat::from_media_type("application/ld+json").unwrap();
        let mut parser = RdfParser::from_format(format);
        if let Some(base) = base {
            parser = parser.with_base_iri(base).unwrap();
        }
        let mut quads = Vec::new();
        for quad in parser.for_slice(text.as_bytes()) {
            match quad {
                Ok(quad) => quads.push(quad),
                Err(error) => return (quads, Some(error.to_string())),
            }
        }
        (quads, None)
    };
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(JSON_LD_STACK)
            .spawn_scoped(scope, parse)
            .unwrap()
            .join()
            .unwrap()
    })
}

fn over_budget<T>(outcome: Result<T>, what: &str) -> String {
    match outcome {
        Err(Error::OverBudget { detail }) => detail,
        Err(other) => panic!("{what}: {other}"),
        Ok(_) => panic!("{what}: accepted"),
    }
}

/// `item` over and over, comma-separated, to about `bytes`.
fn fill(item: &str, bytes: usize) -> String {
    vec![item; bytes / (item.len() + 1)].join(",")
}

/// `item(0)`, `item(1)`, … with `between`, to about `bytes`.
fn number(item: impl Fn(usize) -> String, between: &str, bytes: usize) -> String {
    let mut out = String::new();
    for i in 0.. {
        if out.len() >= bytes {
            return out;
        }
        if i > 0 {
            out.push_str(between);
        }
        out.push_str(&item(i));
    }
    unreachable!()
}

/// Turtle that shares one long name among many short uses of it, about `size` bytes each.
fn turtle_with_one_long_name(size: usize) -> Vec<(&'static str, String)> {
    let (long, rest) = ("x".repeat(size / 2), size / 2);
    let nest = rest / 7;
    vec![
        (
            "a prefix used many times",
            format!(
                "@prefix p: <http://e/{long}> . <urn:s> <urn:p> {} .",
                fill("p:", rest)
            ),
        ),
        (
            "a prefix used as a graph name",
            format!(
                "@prefix p: <http://e/{long}> . {}",
                "p: {<urn:s> <urn:p> 1} ".repeat(rest / 23)
            ),
        ),
        (
            "prefixes that stand for the base",
            format!(
                "@base <http://e/{long}> . {} <urn:s> <urn:p> 1 .",
                number(|i| format!("@prefix a{i}: <> ."), "", rest)
            ),
        ),
        (
            "a base extended by each prefix",
            format!(
                "BASE <http://e/{long}/> {} <urn:s> <urn:p> 1 .",
                number(|i| format!("PREFIX a{i}: <{i}> "), "", rest)
            ),
        ),
        (
            "prefixes whose names begin with `base.`",
            format!(
                "@base <http://e/{long}> . {} <urn:s> <urn:p> 1 .",
                number(|i| format!("@prefix base.{i}: <> ."), "", rest)
            ),
        ),
        (
            "prefixes whose names have `prefix` between dots",
            format!(
                "BASE <http://e/{long}> {} <urn:s> <urn:p> 1 .",
                number(|i| format!("PREFIX a{i}.prefix.b: <> "), "", rest)
            ),
        ),
        (
            "a prefix inside open brackets",
            format!(
                "@prefix p: <http://e/{long}> . <urn:s> <urn:p> {}1{} .",
                "[p:a ".repeat(nest),
                "]".repeat(nest)
            ),
        ),
        (
            "a prefix inside brackets never closed",
            format!(
                "@prefix p: <http://e/{long}> . <urn:s> <urn:p> {}",
                "[p:a (".repeat(nest)
            ),
        ),
        (
            "one long subject",
            format!("<http://e/{long}> <urn:p> {} .", fill("1", rest)),
        ),
    ]
}

/// JSON-LD that shares one long name among many short uses of it, about `size` bytes each.
fn json_ld_with_one_long_name(size: usize) -> Vec<(&'static str, String)> {
    let (long, rest) = ("x".repeat(size / 2), size / 2);
    let tag = format!("en-x{}", "-aaaaaaaa".repeat(size / 18));
    let ones = fill("1", rest);
    let terms = |value: &str| number(|i| format!(r#""t{i}":"{value}""#), ",", rest);
    let mut nested = "1".to_string();
    for _ in 0..25 {
        nested = format!(r#"{{"@context":{{"z":"urn:z"}},"urn:p":{nested}}}"#);
    }
    let mut scoped = "1".to_string();
    for _ in 0..50 {
        scoped = format!(r#"{{"s":{scoped}}}"#);
    }
    let short_terms = number(|i| format!(r#""t{i}":"urn:{i}""#), ",", size);
    vec![
        (
            "a prefix used many times",
            format!(
                r#"{{"@context":{{"p":"http://e/{long}/"}},"urn:p":[{}]}}"#,
                fill(r#"{"@id":"p:a"}"#, rest)
            ),
        ),
        (
            "a prefix used by a typed term",
            format!(
                r#"{{"@context":{{"p":"http://e/{long}/","q":{{"@id":"urn:q","@type":"@id"}}}},"q":[{}]}}"#,
                fill(r#""p:a""#, rest)
            ),
        ),
        (
            "terms that stand for a prefix",
            format!(
                r#"{{"@context":{{"p":"http://e/{long}/",{}}},"t1":1}}"#,
                terms("p:a")
            ),
        ),
        (
            "terms that stand for a term of another context",
            format!(
                r#"{{"@context":[{{"p":"http://e/{long}/"}},{{{}}}],"t1":1}}"#,
                terms("p:a")
            ),
        ),
        (
            "keys that are terms by their prefix",
            format!(
                r#"{{"@context":{{"p":"http://e/{long}/",{}}},"t1":1}}"#,
                number(|i| format!(r#""p:{i}":{{}}"#), ",", rest)
            ),
        ),
        (
            "terms under a vocabulary",
            format!(
                r#"{{"@context":{{"@vocab":"http://e/{long}/",{}}},"t1":1}}"#,
                terms("a")
            ),
        ),
        (
            "keys under a vocabulary",
            format!(
                r#"{{"@context":{{"@vocab":"http://e/{long}/"}},{}}}"#,
                number(|i| format!(r#""t{i}":1"#), ",", rest)
            ),
        ),
        (
            "types under a vocabulary",
            format!(
                r#"{{"@context":{{"@vocab":"http://e/{long}/"}},"@type":[{}]}}"#,
                fill(r#""T""#, rest)
            ),
        ),
        (
            "names against the base",
            format!(
                r#"{{"@context":{{"@base":"http://e/{long}/"}},"urn:p":[{}]}}"#,
                fill(r#"{"@id":"a"}"#, rest)
            ),
        ),
        (
            "one long subject",
            format!(r#"{{"@id":"http://e/{long}","urn:p":[{ones}]}}"#),
        ),
        (
            "one long subject under an alias of @id",
            format!(r#"{{"@context":{{"id":"@id"}},"id":"http://e/{long}","urn:p":[{ones}]}}"#),
        ),
        (
            "one long subject, above its nest",
            format!(r#"{{"@id":"http://e/{long}","@nest":{{"urn:p":[{ones}]}}}}"#),
        ),
        (
            "one long subject, inside a nest",
            format!(r#"{{"@nest":[{{"@id":"http://e/{long}"}}],"urn:p":[{ones}]}}"#),
        ),
        (
            "one long property",
            format!(r#"{{"http://e/{long}":[{ones}]}}"#),
        ),
        (
            "one long property, above its set",
            format!(r#"{{"http://e/{long}":{{"@set":[{ones}]}}}}"#),
        ),
        (
            "one long graph name",
            format!(
                r#"{{"@id":"http://e/{long}","@graph":[{}]}}"#,
                fill(r#"{"urn:p":1}"#, rest)
            ),
        ),
        (
            "one long graph name, and empty arrays in a list",
            format!(
                r#"{{"@context":{{"p":{{"@id":"urn:p","@container":"@list"}}}},"@id":"http://e/{long}","@graph":[{{"p":[{}]}}]}}"#,
                fill("[]", rest)
            ),
        ),
        (
            "one long graph name, and arrays within arrays in a list",
            format!(
                r#"{{"@context":{{"p":{{"@id":"urn:p","@container":"@list"}}}},"@id":"http://e/{long}","@graph":[{{"p":[{}]}}]}}"#,
                fill("[[],[]]", rest)
            ),
        ),
        (
            "one long subject, and a property that is an empty list many times",
            format!(
                r#"{{"@context":{{"p":{{"@id":"urn:p","@container":"@list"}}}},"@id":"http://e/{long}",{}}}"#,
                fill(r#""p":[]"#, rest)
            ),
        ),
        (
            "one long graph name, and a list in it",
            format!(r#"{{"@id":"http://e/{long}","@graph":[{{"urn:p":{{"@list":[{ones}]}}}}]}}"#),
        ),
        (
            "one long graph name, and an index in it",
            format!(
                r#"{{"@context":{{"t":{{"@id":"urn:t","@container":"@index","@index":"urn:i"}}}},"@id":"http://e/{long}","@graph":[{{"t":{{"k":[{}]}}}}]}}"#,
                fill("{}", rest)
            ),
        ),
        (
            "one long datatype",
            format!(
                r#"{{"@context":{{"t":{{"@id":"urn:t","@type":"http://e/{long}"}}}},"t":[{ones}]}}"#
            ),
        ),
        (
            "one long language tag",
            format!(
                r#"{{"@context":{{"@language":"{tag}"}},"urn:t":[{}]}}"#,
                fill(r#""a""#, rest)
            ),
        ),
        (
            "one long key of an index",
            format!(
                r#"{{"@context":{{"t":{{"@id":"urn:t","@container":"@index","@index":"urn:i"}}}},"t":{{"{long}":[{}]}}}}"#,
                fill("{}", rest)
            ),
        ),
        (
            "many values inside nested objects",
            format!("{}[{ones}]{}", r#"{"urn:p":"#.repeat(48), "}".repeat(48)),
        ),
        (
            "contexts within contexts",
            format!(r#"{{"@context":{{{short_terms}}},"urn:p":{nested}}}"#),
        ),
        (
            "contexts scoped to a term",
            format!(
                r#"{{"@context":{{{short_terms},"s":{{"@id":"urn:s","@context":{{"z":"urn:z"}}}}}},"s":{scoped}}}"#
            ),
        ),
    ]
}

/// Ordinary documents of about `size` bytes.
fn ordinary_turtle(size: usize) -> String {
    let entry = "ex:item a ex:Report ; dct:title \"A title of some words\" ; dct:creator \
                 <http://example.org/person/1> ; ex:parts ( ex:a ex:b [ ex:c 3 ] ) .\n";
    format!(
        "@prefix ex: <http://example.org/ns#> .\n@prefix dct: <http://purl.org/dc/terms/> .\n{}",
        entry.repeat(size / entry.len())
    )
}

fn ordinary_json_ld(size: usize) -> String {
    format!(
        r#"{{"@context":{{"ex":"http://example.org/ns#","dct":"http://purl.org/dc/terms/","title":"dct:title","creator":{{"@id":"dct:creator","@type":"@id"}}}},"@graph":[{}]}}"#,
        number(
            |i| format!(
                r#"{{"@id":"ex:item{i}","@type":"ex:Report","title":"A title of some words","creator":"http://example.org/person/1","ex:part":{{"ex:count":{i}}}}}"#
            ),
            ",",
            size
        )
    )
}

#[test]
fn turtle_that_shares_a_long_name_stops_at_the_maximum() {
    let _one = alone();
    for (what, text) in turtle_with_one_long_name(128 << 10) {
        let (outcome, held) = peak(|| read_turtle(&text, None, MAX));
        let refusal = over_budget(outcome, what);
        assert!(refusal.contains(&MAX.to_string()), "{what}: {refusal}");
        assert!(refusal.contains("Shorten the IRIs"), "{what}: {refusal}");
        // The count, and the vector of quads while it grows.
        assert!(held <= 2 * MAX, "{what}: {held} bytes held");
    }
}

#[test]
fn json_ld_that_shares_a_long_name_is_refused_before_the_parse() {
    let _one = alone();
    for (what, text) in json_ld_with_one_long_name(128 << 10) {
        let (outcome, held) =
            peak(|| check_json_ld_expansion(text.as_bytes(), None, MAX, "content"));
        let refusal = over_budget(outcome, what);
        assert!(
            refusal.starts_with("`content` may hold more than"),
            "{what}: {refusal}"
        );
        assert!(refusal.contains(&MAX.to_string()), "{what}: {refusal}");
        assert!(held <= 3 * MIB, "{what}: {held} bytes held by the check");
    }
}

/// The base may come from the caller and not from the document.
#[test]
fn a_long_base_given_by_the_caller_counts() {
    let _one = alone();
    let base = format!("http://e/{}/", "x".repeat(64 << 10));
    let turtle = number(|i| format!("@prefix a{i}: <> ."), "", 64 << 10);
    over_budget(read_turtle(&turtle, Some(&base), MAX), "turtle");
    read_turtle(&turtle, None, MAX).unwrap_err(); // relative, and no base: the parser's to refuse
    let json = format!(r#"{{"urn:p":[{}]}}"#, fill(r#"{"@id":"a"}"#, 24 << 10));
    let check = |base| check_json_ld_expansion(json.as_bytes(), base, MAX, "content");
    over_budget(check(Some(base.as_str())), "json");
    check(None).unwrap();
    // A vocabulary that is relative is resolved against the base.
    let json = format!(
        r#"{{"@context":{{"@vocab":"v"}},"p":[{}]}}"#,
        fill("1", 8 << 10)
    );
    let check = |base| check_json_ld_expansion(json.as_bytes(), base, MAX, "content");
    over_budget(check(Some(base.as_str())), "a relative vocabulary");
    check(None).unwrap();
}

/// The counts are held to the parsers: no document may hold much more than it counts, or the
/// maximum would not be one. A new version of either parser that keeps more fails here.
#[test]
fn a_document_holds_no_more_than_it_counts() {
    let _one = alone();
    let size = 12 << 10;
    let mut turtle = turtle_with_one_long_name(size);
    turtle.push(("ordinary", ordinary_turtle(size)));
    turtle.push(("numbers", format!("<urn:s> <urn:p> {} .", fill("1", size))));
    for (what, text) in turtle {
        // A document never closed is a parse error, and counts only its names.
        let (read, held) = peak(|| read_turtle(&text, None, usize::MAX));
        let mut count = ParsedBytes::for_turtle(&text, None, usize::MAX, "content").unwrap();
        for quad in read.iter().flatten() {
            count.add_quad(quad).unwrap();
        }
        let counted = count.bytes();
        assert!(
            held <= 2 * counted,
            "{what}: {held} held, {counted} counted"
        );
    }
    let mut json = json_ld_with_one_long_name(size);
    json.push(("ordinary", ordinary_json_ld(size)));
    json.push((
        "numbers in a list",
        format!(r#"{{"urn:p":{{"@list":[{}]}}}}"#, fill("1", size)),
    ));
    for (what, text) in json {
        let ((quads, error), held) = peak(|| parse_json_ld(&text, None));
        assert_eq!(error, None, "{what}: {} quads", quads.len());
        let less = held - held / 10;
        over_budget(
            check_json_ld_expansion(text.as_bytes(), None, less, "content"),
            &format!("{what}: {held} held"),
        );
    }
}

/// A null context keeps the one before it, which has the caller's base, and so does each term
/// with a context of its own, whatever that is.
#[test]
fn null_contexts_count_the_base_the_caller_gives() {
    let _one = alone();
    let base = format!("http://e/{}", "x".repeat(8 << 10));
    let nulls = fill("null", 10 << 10);
    let terms = |context: &str| {
        let terms: Vec<String> = (0..2000)
            .map(|i| format!(r#""t{i}":{{"@id":"urn:p","@context":{context}}}"#))
            .collect();
        format!(r#"{{"@context":{{{}}},"urn:p":1}}"#, terms.join(","))
    };
    for (what, text, reads) in [
        (
            "null contexts",
            format!(
                r#"{{"@context":{{"T":{{"@id":"urn:T","@context":[{nulls}]}}}},"@type":"T","urn:p":1}}"#
            ),
            true,
        ),
        ("a null context each", terms("null"), true),
        ("an empty context each", terms("{}"), true),
        // Read as far as the first, which names a context nobody fetches.
        ("a named context each", terms(r#""a""#), false),
    ] {
        let ((_, error), held) = peak(|| parse_json_ld(&text, Some(&base)));
        assert_eq!(error.is_none(), reads, "{what}: {error:?}");
        let less = held - held / 10;
        over_budget(
            check_json_ld_expansion(text.as_bytes(), Some(&base), less, "content"),
            &format!("{what}: {held} held"),
        );
        check_json_ld_expansion(text.as_bytes(), None, DEFAULT_MAX_PARSED_BYTES, "content")
            .unwrap();
    }
}

/// Contexts that are refused hold what is said about them: a null context over protected terms
/// says one thing of each term, and a scoped context says it again for each value it applies to.
#[test]
fn what_is_said_of_refused_contexts_counts() {
    let _one = alone();
    let terms = number(|i| format!(r#""t{i}":"urn:x""#), ",", 4 << 10);
    let protected = format!(r#"{{"@protected":true,{terms}}}"#);
    let nulls = fill("null", 2 << 10);
    let types = fill(r#""T""#, 1 << 10);
    let scoped = |context: &str| format!(r#""T":{{"@id":"urn:T","@context":{context}}}"#);
    for (what, text) in [
        (
            "null contexts in one list",
            format!(r#"{{"@context":{protected},"urn:p":{{"@context":[{nulls}]}}}}"#),
        ),
        (
            "a null context in each object",
            format!(
                r#"{{"@context":{protected},"@graph":[{}]}}"#,
                fill(r#"{"@context":null,"urn:p":1}"#, 8 << 10)
            ),
        ),
        (
            "a scoped null context for each type",
            format!(
                r#"{{"@context":[{protected},{{{}}}],"@type":[{types}]}}"#,
                scoped("null")
            ),
        ),
        (
            "arrays as scoped contexts",
            format!(
                r#"{{"@context":{{{}}},"@type":[{types}]}}"#,
                scoped(&format!("[{}]", fill("[]", 1 << 10)))
            ),
        ),
        (
            "names as scoped contexts",
            format!(
                r#"{{"@context":{{{}}},"@type":[{types}]}}"#,
                scoped(&format!("[{}]", fill(r#""a""#, 1 << 10)))
            ),
        ),
        (
            "a term's containers in a scoped context",
            format!(
                r#"{{"@context":{{{}}},"@type":[{types}]}}"#,
                scoped(&format!(
                    r#"{{"q":{{"@container":[{}]}}}}"#,
                    fill("[]", 1 << 10)
                ))
            ),
        ),
        (
            "scoped contexts within one another",
            format!(
                r#"{{"@context":{{{}}},"@type":[{types}]}}"#,
                (0..15).fold(scoped(&format!("[{}]", fill("[]", 1 << 9))), |inner, _| {
                    scoped(&format!("{{{inner}}}"))
                })
            ),
        ),
    ] {
        let ((_, error), held) = peak(|| parse_json_ld(&text, None));
        assert!(error.is_some(), "{what} is refused by the parser too");
        assert!(held > 32 * text.len(), "{what}: {held} held");
        over_budget(
            check_json_ld_expansion(text.as_bytes(), None, held - held / 10, "content"),
            &format!("{what}: {held} held"),
        );
    }
    // Protected terms alone, and one null context without any, cost what others do.
    for text in [
        format!(r#"{{"@context":{protected},"t1":1}}"#),
        format!(r#"{{"@context":[{{{terms}}},null],"urn:p":1}}"#),
    ] {
        check_json_ld_expansion(text.as_bytes(), None, 4 << 20, "content").unwrap();
        assert_eq!(parse_json_ld(&text, None).1, None);
    }
}

/// Under a container that is not a list or a set, keys and strings may be names too, a keyword
/// among them, and are resolved against `@base`.
#[test]
fn names_under_a_container_count_the_base() {
    let _one = alone();
    let base = format!("http://e/{}/", "x".repeat(8 << 10));
    let keys = number(|i| format!(r#""t{i}":{{"urn:p":1}}"#), ",", 8 << 10);
    let strings = format!(r#""t":[{}]"#, fill(r#""a""#, 8 << 10));
    let keywords = format!(r#""t":[{}]"#, fill(r#""@language""#, 8 << 10));
    for container in ["@id", "@type"] {
        for (what, members) in [
            ("keys", &keys),
            ("strings", &strings),
            ("keywords", &keywords),
        ] {
            let text = format!(
                r#"{{"@context":{{"@base":"{base}","b":{{"@id":"urn:q","@type":"@id","@container":"{container}"}}}},"b":{{{members}}}}}"#
            );
            let ((_, _), held) = peak(|| parse_json_ld(&text, None));
            let less = held - held / 10;
            over_budget(
                check_json_ld_expansion(text.as_bytes(), None, less, "content"),
                &format!("{what} under {container}: {held} held"),
            );
        }
    }
}

/// The check itself copies no key once for each array under it.
#[test]
fn the_check_holds_a_few_times_the_text() {
    let _one = alone();
    let text = format!(
        r#"{{"@context":{{"a":{{"{}":{}1{}}}}}}}"#,
        "x".repeat(MIB),
        "[".repeat(58),
        "]".repeat(58)
    );
    let (outcome, held) =
        peak(|| check_json_ld_expansion(text.as_bytes(), None, usize::MAX, "content"));
    outcome.unwrap();
    assert!(held <= 4 * MIB, "{held} bytes held by the check");
}

#[test]
fn ordinary_documents_of_the_same_size_are_read() {
    let _one = alone();
    let turtle = ordinary_turtle(256 << 10);
    assert!(
        read_turtle(&turtle, None, DEFAULT_MAX_PARSED_BYTES)
            .unwrap()
            .len()
            > 10_000
    );
    let json = ordinary_json_ld(256 << 10);
    check_json_ld_expansion(json.as_bytes(), None, DEFAULT_MAX_PARSED_BYTES, "content").unwrap();
}

/// Entries kept one after another each repeat their prefixes; the parser holds them once.
#[test]
fn five_thousand_documents_one_after_another_hold_their_prefixes_once() {
    let _one = alone();
    let mut prefixes = String::new();
    for name in ["rdf", "xsd", "dct", "foaf", "prov", "ex"] {
        prefixes += &format!("@prefix {name}: <http://example.org/vocabulary/{name}#> .\n");
    }
    let text = number(
        |i| format!("{prefixes}ex:entry{i} dct:title \"Entry {i}\" ; prov:value [ ex:n {i} ] .\n"),
        "",
        5_000 * (prefixes.len() + 75),
    );
    assert!(text.matches("@prefix").count() >= 6 * 5_000);
    let names = ParsedBytes::for_turtle(&text, None, 8 << 10, "content").unwrap();
    assert!(names.bytes() < 4 << 10, "{}", names.bytes());
    read_turtle(&text, None, DEFAULT_MAX_PARSED_BYTES).unwrap();
}

#[test]
fn fifteen_hundred_json_ld_terms_are_read() {
    let _one = alone();
    let terms = number(
        |i| {
            format!(r#""term{i}":{{"@id":"ex:term{i}","@type":"xsd:string"}},"plain{i}":"ex:p{i}""#)
        },
        ",",
        750 * 78,
    );
    assert!(terms.matches("\"plain").count() >= 750);
    let text = format!(
        r#"{{"@context":{{"ex":"http://example.org/vocabulary/2026/terms#","xsd":"http://www.w3.org/2001/XMLSchema#",{terms}}},"@id":"ex:s","term1":"x"}}"#
    );
    check_json_ld_expansion(text.as_bytes(), None, MAX, "content").unwrap();
    assert_eq!(parse_json_ld(&text, None).0.len(), 1);
}

#[test]
fn the_count_is_exact_at_the_maximum() {
    let _one = alone();
    // Quads: 5 + 5 + 5 bytes, and a graph name of 5.
    let quads = read_turtle(
        "<urn:g> { <urn:s> <urn:p> <urn:o> } <urn:s> <urn:p> \"abc\"@en .",
        None,
        DEFAULT_MAX_PARSED_BYTES,
    )
    .unwrap();
    let first = TRIPLE_COST + 4 * 5;
    let lang = "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString";
    let second = TRIPLE_COST + 2 * 5 + 3 + 2 + lang.len();
    let mut exact = ParsedBytes::new(first + second);
    exact.add_quad(&quads[0]).unwrap();
    assert_eq!(exact.bytes(), first);
    exact.add_quad(&quads[1]).unwrap();
    assert_eq!(exact.bytes(), first + second);
    let mut short = ParsedBytes::new(first + second - 1);
    short.add_quad(&quads[0]).unwrap();
    let refusal = over_budget(short.add_quad(&quads[1]), "one past");
    assert!(
        refusal.contains(&(first + second - 1).to_string()),
        "{refusal}"
    );

    // Declarations, and then a triple on top of them.
    let turtle = "@base <urn:b:> . @prefix ex: <urn:ex:> . ex:s ex:p ex:o .";
    let names = ParsedBytes::for_turtle(turtle, None, usize::MAX, "content")
        .unwrap()
        .bytes();
    assert!(ParsedBytes::for_turtle(turtle, None, names, "content").is_ok());
    let refusal = over_budget(
        ParsedBytes::for_turtle(turtle, None, names - 1, "c"),
        "names",
    );
    assert!(refusal.contains("the open brackets of `c`"), "{refusal}");
    let whole = names + TRIPLE_COST + 3 * 8;
    assert_eq!(read_turtle(turtle, None, whole).unwrap().len(), 1);
    over_budget(read_turtle(turtle, None, whole - 1), "one past");

    // JSON-LD: one number divides what is accepted from what is refused.
    let json = r#"{"@context": {"ex": "urn:ex:"}, "@id": "ex:s", "ex:p": ["a", 1]}"#;
    let check = |max| check_json_ld_expansion(json.as_bytes(), None, max, "content").is_ok();
    let (mut refused, mut accepted) = (0, MIB);
    assert!(!check(refused) && check(accepted));
    while accepted - refused > 1 {
        let middle = refused + (accepted - refused) / 2;
        if check(middle) {
            accepted = middle;
        } else {
            refused = middle;
        }
    }
    assert!(!check(accepted - 1) && check(accepted) && check(accepted + 1));
}

#[test]
fn json_ld_that_nests_too_deep_or_is_not_json_is_refused_as_before() {
    let _one = alone();
    let deep = format!("{}1{}", "[".repeat(65), "]".repeat(65));
    for text in [deep.as_str(), "{\"a\": }", ""] {
        let nesting = ikigai_rdf::check_json_nesting(text.as_bytes(), "content").unwrap_err();
        let here = check_json_ld_expansion(text.as_bytes(), None, MAX, "content").unwrap_err();
        assert_eq!(here.to_string(), nesting.to_string());
    }
}

#[cfg(feature = "rdf-12")]
#[test]
fn names_inside_triple_terms_count_in_full() {
    let _one = alone();
    let quads = read_turtle(
        "<urn:s> <urn:p> <<( <urn:s> <urn:p> <<( <urn:s> <urn:p> <urn:o> )>> )>> .",
        None,
        DEFAULT_MAX_PARSED_BYTES,
    )
    .unwrap();
    let mut count = ParsedBytes::new(usize::MAX);
    count.add_quad(&quads[0]).unwrap();
    assert_eq!(count.bytes(), 3 * TRIPLE_COST + 7 * 5);

    let long = "x".repeat(64 << 10);
    let terms = "<urn:s> <urn:p> <<( p:a p:b <<( p:a p:b p:c )>> )>> . <<p:a p:b p:c>> p:d 1 .\n"
        .repeat(800);
    let text = format!("@prefix p: <http://e/{long}> . {terms}");
    let (outcome, held) = peak(|| read_turtle(&text, None, MAX));
    over_budget(outcome, "triple terms");
    assert!(held <= 2 * MAX, "{held} bytes held");
}

/// An annotation's bracket keeps the triple terms it is about.
#[cfg(feature = "rdf-12")]
#[test]
fn triple_terms_kept_by_open_annotations_count() {
    let _one = alone();
    let long = "x".repeat(4 << 10);
    let nested = format!("{}p:c{}", "<<(p:a p:b ".repeat(40), ")>>".repeat(40));
    let text = format!(
        "@prefix p: <http://e/{long}> . p:s p:p {nested}{}{} .",
        format!("{{|p:b {nested}").repeat(40),
        "|}".repeat(40)
    );
    let names = ParsedBytes::for_turtle(&text, None, usize::MAX, "content").unwrap();
    // What the parser keeps by itself: no quad is kept here.
    let (_, held) = peak(|| {
        for quad in RdfParser::from_format(RdfFormat::TriG).for_slice(text.as_bytes()) {
            drop(quad.unwrap());
        }
    });
    assert!(
        held <= names.bytes(),
        "{held} held, {} counted",
        names.bytes()
    );
}

// urn:rdf:transrept.

/// `urn:doc`: a Turtle document, in pieces.
struct Doc(Vec<Bytes>);

#[async_trait::async_trait]
impl Endpoint for Doc {
    async fn invoke(&self, inv: &Invocation<'_>) -> Result<Representation> {
        let body = self.invoke_body(inv).await?;
        body.collect_within(inv.memory_budget().expect("minted"))
            .await
    }

    async fn invoke_body(&self, _inv: &Invocation<'_>) -> Result<Representation<Body>> {
        let pieces = self.0.clone();
        Ok(Representation::from_body(
            ReprType::new("text/turtle"),
            Body::once(futures::stream::iter(pieces).map(Ok)),
        ))
    }
}

/// Read `text` through the door as `as_type`, as a body: how many bytes it answered.
fn convert(text: &str, as_type: &str, streamed: bool) -> Result<usize> {
    let pieces = text.as_bytes().chunks(64 << 10).map(Bytes::copy_from_slice);
    let doc = EndpointSpace::new().bind(Exact::new("urn:doc"), Doc(pieces.collect()));
    let kernel = Kernel::new(Arc::new(Fallback::new(vec![
        Arc::new(ikigai_rdf::space()) as Arc<dyn Space>,
        Arc::new(doc) as Arc<dyn Space>,
    ])));
    let content = if streamed {
        ArgRef::Reference(Iri::parse("urn:doc").unwrap())
    } else {
        ArgRef::Inline(text.as_bytes().to_vec())
    };
    let request = Request::new(Verb::Source, Iri::parse("urn:rdf:transrept").unwrap())
        .with_arg("content", content)
        .with_arg("as", ArgRef::Inline(as_type.as_bytes().to_vec()));
    futures::executor::block_on(async {
        let answer = kernel.issue_body(request, &Capability::root()).await?;
        let mut stream = answer.bytes.into_stream();
        let mut length = 0;
        while let Some(piece) = stream.next().await {
            length += piece?.len();
        }
        Ok(length)
    })
}

#[test]
fn a_conversion_that_holds_its_document_stops_at_the_maximum() {
    let _one = alone();
    for (what, text) in turtle_with_one_long_name(96 << 10) {
        // The syntaxes that write a graph name, and one that does not.
        for as_type in ["application/trig", "application/ld+json", "text/html"] {
            let (outcome, held) = peak(|| convert(&text, as_type, false));
            over_budget(outcome, &format!("{what}, {as_type}"));
            assert!(
                held <= 5 * DEFAULT_MAX_PARSED_BYTES,
                "{what}, {as_type}: {held} held"
            );
        }
    }
    for (what, text) in json_ld_with_one_long_name(160 << 10) {
        let (outcome, held) = peak(|| convert(&text, "text/turtle", false));
        let refusal = over_budget(outcome, what);
        assert!(
            refusal.starts_with("`content` may hold"),
            "{what}: {refusal}"
        );
        assert!(held <= 6 * MIB, "{what}: {held} held");
    }
}

/// A streamed conversion holds no graph, so its triples are not counted together: it answers
/// many times what it holds.
#[test]
fn a_streamed_conversion_holds_a_batch_and_not_the_answer() {
    let _one = alone();
    let long = "x".repeat(16 << 10);
    let text = format!(
        "@prefix p: <http://e/{long}> . <urn:s> <urn:p> {} .",
        fill("p:", 18 << 10)
    );
    let (answered, held) = peak(|| convert(&text, "application/n-triples", true));
    let answered = answered.unwrap();
    assert!(answered > DEFAULT_MAX_PARSED_BYTES, "{answered}");
    assert!(held <= 6 * MIB, "{held} bytes held for {answered}");
}

#[test]
fn a_streamed_conversion_bounds_what_its_parser_keeps() {
    let _one = alone();
    let long = "x".repeat(64 << 10);
    let text = format!(
        "@base <http://e/{long}> . {} <urn:s> <urn:p> 1 .",
        number(|i| format!("@prefix a{i}: <> ."), "", 64 << 10)
    );
    let refusal = over_budget(convert(&text, "application/n-triples", true), "prefixes");
    assert!(refusal.contains("the prefixes, the base"), "{refusal}");
}

#[test]
fn a_large_ordinary_document_is_converted() {
    let _one = alone();
    let turtle = ordinary_turtle(MIB);
    assert!(convert(&turtle, "text/turtle", false).unwrap() > MIB / 2);
    assert!(convert(&turtle, "application/n-triples", true).unwrap() > MIB);
    let json = ordinary_json_ld(MIB);
    assert!(convert(&json, "text/turtle", false).unwrap() > MIB / 4);
    // The densest a document gets: one-digit numbers in one list.
    let numbers = format!(r#"{{"urn:p":{{"@list":[{}]}}}}"#, fill("1", 192 << 10));
    assert!(convert(&numbers, "application/n-triples", false).unwrap() > MIB);
}

/// RDF/XML with these entity declarations and this literal.
fn rdf_xml(entities: &str, about: &str, literal: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE rdf:RDF [{entities}]>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:e="urn:e:">
<rdf:Description rdf:about="{about}"><e:p>{literal}</e:p></rdf:Description>
</rdf:RDF>"#
    )
}

#[test]
fn the_entities_of_rdf_xml_are_written_out_within_the_maximum() {
    let _one = alone();
    // Each entity is ten of the one before it; `with` spells the reference to it.
    let nested = |with: &str| {
        let mut entities = r#"<!ENTITY a0 "xxxxxxxxxx">"#.to_string();
        for i in 1..8 {
            let before = with.replace('N', &(i - 1).to_string()).repeat(10);
            entities.push_str(&format!(r#"<!ENTITY a{i} "{before}">"#));
        }
        entities
    };
    let long = format!(r#"<!ENTITY a "{}">"#, "x".repeat(32 << 10));
    for (what, text) in [
        ("nested", rdf_xml(&nested("&aN;"), "urn:a", "1")),
        (
            "nested, spelled",
            rdf_xml(&nested("&#38;aN;"), "urn:&a7;", "1"),
        ),
        (
            "nested, spelled in hex",
            rdf_xml(&nested("&#x26;aN;"), "urn:&a7;", "1"),
        ),
        (
            "nested, spelled by name",
            rdf_xml(&nested("&amp;aN;"), "urn:&a7;", "1"),
        ),
        (
            "one many times",
            rdf_xml(&long, "urn:a", &"&a;".repeat(4000)),
        ),
    ] {
        let (outcome, held) = peak(|| convert(&text, "text/turtle", false));
        let refusal = over_budget(outcome, what);
        assert!(refusal.contains("the entities of"), "{what}: {refusal}");
        assert!(held <= MIB, "{what}: {held} held");
    }
    // As ontologies write them.
    let ordinary = r#"
        <!ENTITY owl "http://www.w3.org/2002/07/owl#">
        <!ENTITY base "http://example.org/">
        <!ENTITY ex '&base;ns#'>
        <!ENTITY query "http://example.org/?a=1&amp;b=2">"#;
    let text = rdf_xml(ordinary, "&ex;s", &"&owl;Thing &#38; more ".repeat(4000));
    assert!(convert(&text, "text/turtle", false).unwrap() > 64 << 10);
}
