#![cfg(feature = "transrept")]

//! A JSON-LD context whose terms lead to one another more than 64 deep is refused before the
//! parse, as ikigai-jsonld already does, at `urn:rdf:transrept` and at ikigai-sniff's
//! `urn:transrept:auto`, which routes JSON-LD to it. Every shape in `support/context_chain.rs`
//! runs in a child process on a 2 MiB thread.

use futures::executor::block_on;
use ikigai_core::{ArgRef, Capability, Iri, Kernel, Request, Verb};
use ikigai_rdf::{check_json_nesting, MAX_JSON_LD_CONTEXT_DEPTH};
use std::sync::Arc;

include!("support/context_chain.rs");

fn issue(door: &str, text: String) -> Result<String, String> {
    let kernel = Kernel::new(Arc::new(ikigai_core::Fallback::new(vec![
        Arc::new(ikigai_rdf::space()),
        Arc::new(ikigai_sniff::space()),
    ])));
    let inline = |s: &str| ArgRef::Inline(s.as_bytes().to_vec());
    let iri = match door {
        "transrept" => "urn:rdf:transrept",
        "auto" => "urn:transrept:auto",
        other => panic!("no door named {other}"),
    };
    let request = Request::new(Verb::Source, Iri::parse(iri).unwrap())
        .with_arg("content", inline(&text))
        .with_arg("as", inline("application/n-triples"));
    block_on(kernel.issue(request, &Capability::root()))
        .map(|rep| String::from_utf8_lossy(&rep.bytes).into_owned())
        .map_err(|e| e.to_string())
}

#[test]
fn chain_probe_child() {
    child_main(issue);
}

#[test]
fn every_shape_of_a_deep_chain_is_refused_at_transrept() {
    assert_every_shape_refused("transrept", "content");
}

#[test]
fn every_shape_of_a_deep_chain_is_refused_at_auto() {
    for shape in SHAPES {
        let outcome = probe("auto", shape, 3000);
        // Sniffing does not read `\u0040context` as JSON-LD, so that body is refused as plain
        // JSON, which no transreptor reads; every other one reaches `urn:rdf:transrept`.
        let refused = if shape == "escaped-key" {
            outcome.starts_with("err ") && outcome.contains("application/json")
        } else {
            outcome.starts_with("err invalid argument `content`")
        };
        assert!(refused, "`{shape}` through `auto`: {outcome}");
    }
}

#[test]
fn a_chain_at_the_bound_is_answered_and_one_past_is_refused() {
    for shape in SHAPES {
        let at = body(shape, MAX_JSON_LD_CONTEXT_DEPTH);
        if shape != "trailing" {
            assert!(
                check_json_nesting(at.as_bytes(), "content").is_ok(),
                "{shape}"
            );
        }
        let past = body(shape, MAX_JSON_LD_CONTEXT_DEPTH + 1);
        let refusal = check_json_nesting(past.as_bytes(), "content")
            .unwrap_err()
            .to_string();
        assert!(
            refusal.starts_with("invalid argument `content`"),
            "{shape}: {refusal}"
        );
    }
    let answer = probe("transrept", "string", MAX_JSON_LD_CONTEXT_DEPTH);
    assert!(
        answer.starts_with("ok ") && answer.contains("urn:ex:s"),
        "{answer}"
    );
}

#[test]
fn five_thousand_independent_terms_pass_in_linear_time() {
    let wide = body("independent", 5000);
    let start = std::time::Instant::now();
    check_json_nesting(wide.as_bytes(), "content").unwrap();
    // Twenty times the terms: a quadratic check would take ~400 times as long.
    let wider = body("independent", 100_000);
    check_json_nesting(wider.as_bytes(), "content").unwrap();
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
    let answer = probe("transrept", "independent", 5000);
    assert!(
        answer.starts_with("ok ") && answer.contains("urn:ex:s"),
        "{answer}"
    );
}

#[test]
fn bodies_that_are_not_json_are_refused_before_the_parse() {
    for text in [
        "{} x",
        "{\"@id\":\"urn:ex:s\"",
        "{\"a\" 1}",
        "{\"a\":1,}",
        "[1 2]",
        "{\"a\":\"\\q\"}",
        "",
        "nul",
    ] {
        let refusal = check_json_nesting(text.as_bytes(), "content")
            .unwrap_err()
            .to_string();
        assert!(
            refusal.starts_with("invalid argument `content`")
                && refusal.contains("not well-formed"),
            "{text:?}: {refusal}"
        );
    }
    for text in [
        "{}",
        "[]",
        " \n{\"a\":[1,-0.5e+3,true,false,null,\"\\u00e9\\ud83d\\ude00\"]}\n",
        "\u{feff}{\"a\":1e999}",
    ] {
        check_json_nesting(text.as_bytes(), "content").unwrap_or_else(|e| panic!("{text:?}: {e}"));
    }
}

#[test]
fn cycles_and_self_references_count_their_size() {
    // `t0` → `t1` → … → `t63` → `t0`: 64 in one cycle passes; 65 is refused.
    let cycle = |n: usize| {
        let terms = (0..n)
            .map(|i| format!("\"t{i}\":\"t{}:x\"", (i + 1) % n))
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"@context\":{{{terms}}}}}")
    };
    assert!(check_json_nesting(cycle(64).as_bytes(), "c").is_ok());
    assert!(check_json_nesting(cycle(65).as_bytes(), "c").is_err());
    // A term mapped to itself, or with `@id` itself, is not a dependency.
    let own = "{\"@context\":{\"t\":\"t\",\"u\":{\"@id\":\"u\"},\"v\":\"_:x\",\"w\":\"w://x\"}}";
    assert!(check_json_nesting(own.as_bytes(), "c").is_ok());
    // Terms in a `@value` are data, not a context.
    let data = format!(
        "{{\"urn:ex:p\":{{\"@value\":{{\"@context\":{{{}}}}},\"@type\":\"@json\"}}}}",
        (0..200)
            .map(|i| format!("\"t{i}\":\"t{}:x\"", i + 1))
            .collect::<Vec<_>>()
            .join(",")
    );
    assert!(check_json_nesting(data.as_bytes(), "c").is_ok());
}
