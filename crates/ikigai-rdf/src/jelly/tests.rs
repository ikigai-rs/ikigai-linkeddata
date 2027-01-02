//! The Jelly-RDF 1.2 codec (ledger #5055): the pinned vectors, round trips, and every bound.
//! Inside the crate, because these build frames by hand from the private prost types.

use crate::jelly::proto::{
    rdf_stream_row, RdfColumn, RdfColumnBatch, RdfLookupEntryPacked, RdfStreamFrame,
    RdfStreamOptions, RdfStreamRow,
};
use crate::jelly::{
    decode_jelly, encode_jelly, JellyDecoder, JellyEncoder, JellyLimits, Physical, Position,
    MAX_FRAME_BYTES, MAX_IRI_BYTES, MAX_LITERAL_BYTES, MAX_ROW_COUNT,
};
use crate::TRIPLE_COST;
use oxrdf::{BlankNode, Dataset, GraphName, Literal, NamedNode, Quad};
use prost::Message;
use std::path::{Path, PathBuf};
use std::process::Command;

const ARG: &str = "content";

fn limits() -> JellyLimits {
    JellyLimits::default()
}

fn options(physical: i32) -> RdfStreamOptions {
    RdfStreamOptions {
        physical_type: physical,
        max_name_table_size: 128,
        max_prefix_table_size: 16,
        max_datatype_table_size: 16,
        version: 3,
        ..Default::default()
    }
}

fn delimited(frame: &RdfStreamFrame) -> Vec<u8> {
    frame.encode_length_delimited_to_vec()
}

fn options_frame(o: RdfStreamOptions) -> Vec<u8> {
    delimited(&RdfStreamFrame {
        rows: vec![RdfStreamRow {
            row: Some(rdf_stream_row::Row::Options(o)),
        }],
        ..Default::default()
    })
}

fn batch_frame(batch: RdfColumnBatch) -> Vec<u8> {
    delimited(&RdfStreamFrame {
        columns: Some(batch),
        ..Default::default()
    })
}

fn names(entries: &[&str]) -> Vec<RdfLookupEntryPacked> {
    vec![RdfLookupEntryPacked {
        id: 1,
        values: entries.iter().map(|s| s.to_string()).collect(),
    }]
}

fn iris(ids: &[u32]) -> Option<RdfColumn> {
    Some(RdfColumn {
        name_ids: ids.to_vec(),
        ..Default::default()
    })
}

/// One statement `<urn:s> <urn:p> <urn:o>` in a TRIPLES stream.
fn one_triple() -> Vec<u8> {
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 1,
        names: names(&["urn:s", "urn:p", "urn:o"]),
        subjects: iris(&[1]),
        predicates: iris(&[2]),
        objects: iris(&[3]),
        ..Default::default()
    }));
    bytes
}

fn err(result: ikigai_core::Result<impl std::fmt::Debug>) -> String {
    match result {
        Ok(v) => panic!("expected a refusal, got {v:?}"),
        Err(e) => e.to_string(),
    }
}

// ------------------------------------------------------------------------- the pinned vectors

/// The vendored vectors, or `None` in the published package, which leaves them out to stay
/// small: there the tests that read them pass without reading them. In a checkout of the
/// repository, told apart by the workspace manifest two directories up, which the package does
/// not have, a missing folder is a failure.
fn vectors() -> Option<PathBuf> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = crate_dir.join("tests/jelly-vectors");
    if dir.is_dir() {
        return Some(dir);
    }
    let workspace = crate_dir.join("../../Cargo.toml");
    assert!(
        !workspace.is_file(),
        "{} is missing from this checkout of the repository",
        dir.display()
    );
    eprintln!("skipped: the Jelly vectors are not in the published package");
    None
}

fn canonical(quads: impl IntoIterator<Item = Quad>) -> Dataset {
    let mut d: Dataset = quads.into_iter().collect();
    d.canonicalize(oxrdf::dataset::CanonicalizationAlgorithm::Unstable);
    d
}

fn expected(case: &Path) -> Option<Dataset> {
    let mut quads = Vec::new();
    let mut found = false;
    let mut files: Vec<_> = std::fs::read_dir(case)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    for path in files {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext != "nt" && ext != "nq" {
            continue;
        }
        found = true;
        let text = std::fs::read(&path).unwrap();
        for quad in oxttl::NQuadsParser::new().for_slice(&text) {
            quads.push(quad.unwrap_or_else(|e| panic!("{}: {e}", path.display())));
        }
    }
    found.then(|| canonical(quads))
}

/// Cases this codec does not support, each refused, with the reason reported.
const NOT_SUPPORTED: &[(&str, &str)] = &[(
    "triples_rdf_1_1/pos_021",
    "a single non-delimited frame: only the delimited variant is read (a SHOULD of the \
     specification)",
)];

/// Every from-Jelly case of the 1.2 suite. A positive case must decode to its expected
/// statements, or be refused as unsupported and reported; a negative one must be refused.
#[test]
fn the_pinned_jelly_1_2_vectors() {
    let Some(vectors) = vectors() else {
        return;
    };
    let root = vectors.join("v1_2/from_jelly");
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.retain(|d| d.is_dir());
    dirs.sort();
    let (mut passed, mut refused, mut unsupported, mut failures) = (0, 0, Vec::new(), Vec::new());
    for dir in dirs {
        let mut cases: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        cases.sort();
        for case in cases {
            let name = format!(
                "{}/{}",
                dir.file_name().unwrap().to_string_lossy(),
                case.file_name().unwrap().to_string_lossy()
            );
            let input = std::fs::read(case.join("in.jelly")).unwrap();
            if let Some((_, why)) = NOT_SUPPORTED.iter().find(|(c, _)| *c == name) {
                unsupported.push(format!("{name}: {why}"));
                assert!(decode_jelly(&input, limits(), ARG).is_err(), "{name}");
                continue;
            }
            let got = decode_jelly(&input, limits(), ARG);
            let positive = name.contains("/pos_");
            match (positive, got) {
                (true, Ok(dataset)) => match expected(&case) {
                    Some(want) if canonical(dataset.quads.clone()) == want => passed += 1,
                    Some(want) => failures.push(format!(
                        "{name}: decoded {} statements, expected {}",
                        dataset.quads.len(),
                        want.len()
                    )),
                    None => failures.push(format!("{name}: no expected output")),
                },
                (true, Err(e @ ikigai_core::Error::Unsupported { .. })) => {
                    unsupported.push(format!("{name}: {e}"))
                }
                (true, Err(e)) => failures.push(format!("{name}: refused: {e}")),
                (false, Ok(_)) => failures.push(format!("{name}: a negative case was accepted")),
                (false, Err(e @ ikigai_core::Error::Unsupported { .. })) => {
                    unsupported.push(format!("{name}: {e}"));
                    refused += 1
                }
                (false, Err(_)) => refused += 1,
            }
        }
    }
    eprintln!("Jelly 1.2 vectors: {passed} positive passed, {refused} negative refused");
    eprintln!("unsupported, reported ({}):", unsupported.len());
    for u in &unsupported {
        eprintln!("  {u}");
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    // The counts are pinned, and the unsupported cases named, so a change to what is read shows.
    let names_of = |kind: &str| -> Vec<&str> {
        unsupported
            .iter()
            .filter(|u| u.contains(kind))
            .map(|u| u.split(':').next().unwrap())
            .collect()
    };
    let positive = names_of("/pos_");
    let negative = names_of("/neg_");
    let mut always: Vec<String> = (1..=16).map(|i| format!("messages/pos_{i:03}")).collect();
    always.push("triples_rdf_1_1/pos_021".into());
    for name in &always {
        assert!(positive.contains(&name.as_str()), "{name} is not reported");
    }
    // Of the negative cases, 4 are refused because they are MESSAGES streams, and without
    // `rdf-12` 15 more because they carry RDF 1.2 terms (and 4 by version tag or row layout).
    let messages_neg = negative
        .iter()
        .filter(|n| n.starts_with("messages/"))
        .count();
    assert_eq!(messages_neg, 4);
    if cfg!(feature = "rdf-12") {
        assert_eq!((passed, refused, positive.len()), (113, 96, 17));
        assert_eq!(negative.len(), 8);
    } else {
        assert_eq!((passed, refused, positive.len()), (90, 96, 40));
        assert_eq!(negative.len(), 8 + 15);
    }
    // Every positive case reported unsupported is a MESSAGES stream, the non-delimited frame,
    // or RDF 1.2 terms in a build without `rdf-12`. A negative case refused as unsupported is
    // still refused.
    for u in &unsupported {
        let expected_kind = u.contains("/neg_")
            || u.starts_with("messages/")
            || NOT_SUPPORTED.iter().any(|(c, _)| u.starts_with(c))
            || (!cfg!(feature = "rdf-12") && u.contains("`rdf-12` feature"));
        assert!(expected_kind, "unexpected unsupported case: {u}");
    }
}

/// Version tags 1 and 2 (Jelly-RDF 1.0 and 1.1) are refused by name, never read as tag 3.
#[test]
fn version_tags_1_and_2_are_refused_explicitly() {
    let mut seen = 0;
    let cases = match vectors() {
        Some(vectors) => std::fs::read_dir(vectors.join("v1_1/triples_rdf_1_1"))
            .unwrap()
            .flatten()
            .collect(),
        None => Vec::new(),
    };
    let packaged = cases.is_empty();
    for case in cases {
        if !case.file_name().to_string_lossy().starts_with("pos_") {
            continue;
        }
        let input = std::fs::read(case.path().join("in.jelly")).unwrap();
        let e = err(decode_jelly(&input, limits(), ARG));
        // Each is refused: by its version tag or its rows when they are read, or as malformed
        // when the file is not a delimited stream.
        if e.contains("version tag") || e.contains("row layout") {
            seen += 1;
        }
    }
    assert!(packaged || seen > 0);
    for tag in [1, 2] {
        let mut o = options(1);
        o.version = tag;
        let e = err(decode_jelly(&options_frame(o), limits(), ARG));
        assert!(
            e.contains(&format!("version tag {tag}")) && e.contains("Jelly-RDF 1.2"),
            "{e}"
        );
    }
    let mut o = options(1);
    o.version = 4;
    assert!(err(decode_jelly(&options_frame(o), limits(), ARG)).contains("version tag 4"));
}

#[test]
fn unsupported_options_are_refused_not_flattened() {
    type Change = fn(&mut RdfStreamOptions);
    let cases: [(&str, Change); 5] = [
        ("GRAPHS", |o| o.physical_type = 3),
        ("MESSAGES", |o| o.stream_type = 1),
        ("generalized_statements", |o| {
            o.generalized_statements = true
        }),
        ("rdf_star", |o| o.rdf_star = true),
        ("logical_type", |o| o.logical_type = 1),
    ];
    for (name, change) in cases {
        let mut o = options(1);
        change(&mut o);
        let e = err(decode_jelly(&options_frame(o), limits(), ARG));
        assert!(e.contains(name), "{name}: {e}");
        if name == "MESSAGES" {
            assert!(e.contains("JellyMessageDecoder"), "{e}");
        }
    }
}

// ------------------------------------------------------------------------------- round trips

fn sample(named: bool) -> Vec<Quad> {
    let n = |s: &str| NamedNode::new(s).unwrap();
    let g = |s: &str| {
        if named {
            GraphName::NamedNode(n(s))
        } else {
            GraphName::DefaultGraph
        }
    };
    let mut quads = vec![
        Quad::new(n("urn:s"), n("urn:p"), n("urn:o"), g("urn:g")),
        Quad::new(
            BlankNode::new("b1").unwrap(),
            n("urn:p"),
            Literal::new_simple_literal("plain"),
            GraphName::DefaultGraph,
        ),
        Quad::new(
            n("urn:s"),
            n("urn:p"),
            Literal::new_typed_literal("5", n("http://www.w3.org/2001/XMLSchema#integer")),
            g("urn:g2"),
        ),
        Quad::new(
            n("urn:s"),
            n("urn:q"),
            Literal::new_language_tagged_literal("hallo", "de").unwrap(),
            GraphName::DefaultGraph,
        ),
        Quad::new(
            n("urn:s"),
            n("urn:q"),
            BlankNode::new("b1").unwrap(),
            g("urn:g"),
        ),
    ];
    if named {
        quads.push(Quad::new(
            n("urn:s"),
            n("urn:p"),
            n("urn:o"),
            BlankNode::new("gb").unwrap(),
        ));
    }
    quads
}

#[test]
fn triples_and_quads_round_trip() {
    for (physical, named) in [
        (Physical::Triples, false),
        (Physical::Quads, true),
        (Physical::Quads, false),
    ] {
        let quads = sample(named);
        let bytes = encode_jelly(physical, &quads).unwrap();
        let back = decode_jelly(&bytes, limits(), ARG).unwrap();
        assert_eq!(back.physical, Some(physical));
        assert_eq!(back.quads, quads, "{physical:?}");
    }
}

#[test]
fn many_statements_round_trip_across_frames_and_table_reuse() {
    // 10,000 distinct IRIs through a 4,096-entry table, in batches of 1,024.
    let quads: Vec<Quad> = (0..10_000)
        .map(|i| {
            Quad::new(
                NamedNode::new(format!("urn:s:{i}")).unwrap(),
                NamedNode::new(format!("urn:p:{}", i % 7)).unwrap(),
                Literal::new_typed_literal(
                    i.to_string(),
                    NamedNode::new(format!("urn:dt:{}", i % 50)).unwrap(),
                ),
                GraphName::DefaultGraph,
            )
        })
        .collect();
    let bytes = encode_jelly(Physical::Triples, &quads).unwrap();
    let back = decode_jelly(&bytes, limits(), ARG).unwrap();
    assert_eq!(back.quads, quads);
}

#[test]
fn a_named_graph_in_a_triples_stream_is_refused() {
    let quads = sample(true);
    let e = err(encode_jelly(Physical::Triples, &quads));
    assert!(e.contains("QUADS"), "{e}");
}

#[test]
fn an_empty_stream_encodes_to_options_alone() {
    let bytes = encode_jelly(Physical::Quads, Vec::<&Quad>::new()).unwrap();
    let back = decode_jelly(&bytes, limits(), ARG).unwrap();
    assert!(back.quads.is_empty());
    assert_eq!(back.physical, Some(Physical::Quads));
}

#[test]
fn a_statement_larger_than_a_frame_is_refused_when_encoding() {
    let big = "x".repeat(MAX_FRAME_BYTES);
    let quad = Quad::new(
        NamedNode::new("urn:s").unwrap(),
        NamedNode::new("urn:p").unwrap(),
        Literal::new_simple_literal(big),
        GraphName::DefaultGraph,
    );
    let e = err(encode_jelly(Physical::Triples, [&quad]));
    assert!(e.contains("JellyLimits::frame_bytes"), "{e}");
}

#[cfg(feature = "rdf-12")]
fn nested_triple(levels: usize) -> oxrdf::Triple {
    let n = |s: &str| NamedNode::new(s).unwrap();
    let mut t = oxrdf::Triple::new(n("urn:a"), n("urn:b"), n("urn:c"));
    for _ in 1..levels {
        t = oxrdf::Triple::new(n("urn:a"), n("urn:b"), oxrdf::Term::Triple(Box::new(t)));
    }
    t
}

#[cfg(feature = "rdf-12")]
#[test]
fn rdf_1_2_terms_round_trip_under_rdf_12() {
    let n = |s: &str| NamedNode::new(s).unwrap();
    let quads = vec![
        Quad::new(
            n("urn:s"),
            n("urn:p"),
            oxrdf::Term::Triple(Box::new(nested_triple(5))),
            GraphName::DefaultGraph,
        ),
        Quad::new(
            n("urn:s"),
            n("urn:p"),
            Literal::new_directional_language_tagged_literal(
                "שלום",
                "he",
                oxrdf::BaseDirection::Rtl,
            )
            .unwrap(),
            GraphName::DefaultGraph,
        ),
    ];
    let bytes = encode_jelly(Physical::Quads, &quads).unwrap();
    assert_eq!(decode_jelly(&bytes, limits(), ARG).unwrap().quads, quads);
    let too_deep = Quad::new(
        n("urn:s"),
        n("urn:p"),
        oxrdf::Term::Triple(Box::new(nested_triple(65))),
        GraphName::DefaultGraph,
    );
    assert!(err(encode_jelly(Physical::Quads, [&too_deep])).contains("MAX_TURTLE_NESTING"));
}

// ---------------------------------------------------------------------------- framing and ends

#[test]
fn empty_input_is_an_empty_graph_and_ends_at_a_boundary() {
    let empty = decode_jelly(&[], limits(), ARG).unwrap();
    assert!(empty.quads.is_empty() && empty.physical.is_none());
    let d = JellyDecoder::new(limits(), ARG);
    assert_eq!(d.position(), Position::AtFrameBoundary);
    assert_eq!(d.finish().unwrap(), Position::AtFrameBoundary);
}

#[test]
fn split_frames_decode_the_same_at_every_chunk_size() {
    let bytes = encode_jelly(Physical::Quads, &sample(true)).unwrap();
    let whole = decode_jelly(&bytes, limits(), ARG).unwrap().quads;
    for size in [1, 2, 3, 7, 64] {
        let mut d = JellyDecoder::new(limits(), ARG);
        let mut got = Vec::new();
        for chunk in bytes.chunks(size) {
            got.extend(d.feed(chunk).unwrap());
        }
        assert_eq!(d.finish().unwrap(), Position::AtFrameBoundary);
        assert_eq!(got, whole, "chunks of {size}");
    }
}

/// A cut at every byte: inside a frame it is refused; at a frame boundary it looks like a clean
/// end, which is why the transport must say whether the stream ended.
#[test]
fn a_cut_at_every_byte_is_refused_inside_a_frame_and_indistinguishable_at_a_boundary() {
    let mut bytes = one_triple();
    let first = bytes.len();
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 1,
        subjects: iris(&[1]),
        predicates: iris(&[2]),
        objects: iris(&[1]),
        ..Default::default()
    }));
    let boundaries = [0, options_frame(options(1)).len(), first, bytes.len()];
    for cut in 0..=bytes.len() {
        let mut d = JellyDecoder::new(limits(), ARG);
        let fed = d.feed(&bytes[..cut]);
        if boundaries.contains(&cut) {
            fed.unwrap();
            assert_eq!(d.position(), Position::AtFrameBoundary, "cut at {cut}");
            d.finish().unwrap();
        } else {
            fed.unwrap();
            assert!(
                matches!(d.position(), Position::InsideFrame { .. }),
                "cut at {cut}"
            );
            assert!(err(d.finish()).contains("cut off"), "cut at {cut}");
        }
    }
}

#[test]
fn malformed_length_prefixes_are_refused_before_any_frame_is_read() {
    // Five continuation bytes: longer than any u32 varint.
    let e = err(decode_jelly(&[0xff, 0xff, 0xff, 0xff, 0xff], limits(), ARG));
    assert!(e.contains("MAX_LENGTH_PREFIX_BYTES"), "{e}");
    // A five-byte varint past u32.
    let e = err(decode_jelly(&[0xff, 0xff, 0xff, 0xff, 0x7f], limits(), ARG));
    assert!(e.contains("overflows"), "{e}");
    // A frame one byte over the cap: refused on its prefix, without the frame.
    let mut prefix = Vec::new();
    prost::encoding::encode_varint((MAX_FRAME_BYTES + 1) as u64, &mut prefix);
    let e = err(decode_jelly(&prefix, limits(), ARG));
    assert!(e.contains("MAX_FRAME_BYTES"), "{e}");
    // A host's smaller cap.
    let small = JellyLimits {
        frame_bytes: 8,
        ..limits()
    };
    assert!(err(decode_jelly(&one_triple(), small, ARG)).contains("8 allowed"));
    // A malformed varint inside a frame.
    let e = err(decode_jelly(&[3, 0x08, 0xff, 0xff], limits(), ARG));
    assert!(e.contains("not a valid Jelly"), "{e}");
}

#[test]
fn missing_state_is_refused() {
    // A batch before any options.
    let e = err(decode_jelly(
        &batch_frame(RdfColumnBatch::default()),
        limits(),
        ARG,
    ));
    assert!(e.contains("before any stream options"), "{e}");
    // A name id that was never declared.
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 1,
        subjects: iris(&[1]),
        predicates: iris(&[1]),
        objects: iris(&[1]),
        ..Default::default()
    }));
    assert!(err(decode_jelly(&bytes, limits(), ARG)).contains("empty lookup entry"));
}

#[test]
fn restated_options_reset_the_lookups() {
    let mut bytes = one_triple();
    bytes.extend(options_frame(options(1)));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 1,
        subjects: iris(&[1]),
        predicates: iris(&[2]),
        objects: iris(&[3]),
        ..Default::default()
    }));
    assert!(err(decode_jelly(&bytes, limits(), ARG)).contains("empty lookup entry"));
    // Without the restatement, the same batch decodes.
    let mut bytes = one_triple();
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 1,
        subjects: iris(&[1]),
        predicates: iris(&[2]),
        objects: iris(&[3]),
        ..Default::default()
    }));
    assert_eq!(decode_jelly(&bytes, limits(), ARG).unwrap().quads.len(), 2);
}

#[test]
fn a_refused_stream_stays_refused_and_dropping_one_cancels_it() {
    let mut d = JellyDecoder::new(limits(), ARG);
    d.feed(&one_triple()).unwrap();
    assert!(d.feed(&[0xff, 0xff, 0xff, 0xff, 0xff]).is_err());
    assert!(err(d.feed(&one_triple())).contains("already refused"));
    // Cancellation: a decoder dropped mid-frame leaves nothing behind and answers nothing more.
    let mut d = JellyDecoder::new(limits(), ARG);
    let bytes = one_triple();
    let got = d.feed(&bytes[..bytes.len() - 3]).unwrap();
    assert!(got.is_empty(), "nothing from the unfinished frame");
    drop(d);
}

#[test]
fn a_statement_is_never_answered_from_a_frame_that_fails() {
    // One frame whose first row is good and whose second row names an unknown id.
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 2,
        names: names(&["urn:s", "urn:p", "urn:o"]),
        subjects: iris(&[1, 1]),
        predicates: iris(&[2, 2]),
        objects: iris(&[3, 9]),
        ..Default::default()
    }));
    let mut d = JellyDecoder::new(limits(), ARG);
    assert!(d.feed(&bytes).is_err());
}

// ----------------------------------------------------------------------------- adversarial bounds

/// A few bytes of dictionary reference repeat one long name many times: the input is small, so
/// only the count of what the statements hold, by `ParsedBytes`, stops it.
#[test]
fn a_long_name_repeated_by_reference_is_bounded_by_what_it_holds_not_by_input_size() {
    let long = format!("urn:{}", "x".repeat(MAX_IRI_BYTES - 8));
    let rows = 1_000u32;
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: rows,
        names: names(&[&long, "urn:p"]),
        // One run value each, repeated for every row by one layout token.
        subjects: Some(RdfColumn {
            name_ids: vec![1],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        predicates: Some(RdfColumn {
            name_ids: vec![2],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        objects: Some(RdfColumn {
            name_ids: vec![1],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        ..Default::default()
    }));
    assert!(
        bytes.len() < MAX_IRI_BYTES + 200,
        "the input is about one name: {}",
        bytes.len()
    );
    // What it holds: 1,000 triples of two long names each.
    let held = rows as usize * (TRIPLE_COST + 2 * long.len());
    assert!(held > 100 * bytes.len());
    let small = JellyLimits {
        parsed_bytes: 16 << 20,
        ..limits()
    };
    let e = err(decode_jelly(&bytes, small, ARG));
    assert!(
        e.contains("once decoded")
            && e.contains("JellyLimits::parsed_bytes")
            && !e.contains("prefix")
            && e.contains(&(16usize << 20).to_string()),
        "{e}"
    );
    // Under a larger limit the same stream decodes in full.
    let large = JellyLimits {
        // The statements, and the run values they are copied from, held at the same time.
        parsed_bytes: held + rows as usize * 64 + 3 * long.len(),
        ..limits()
    };
    assert_eq!(
        decode_jelly(&bytes, large, ARG).unwrap().quads.len(),
        rows as usize
    );
}

/// A huge row count is counted against the node limit before its cells are allocated.
#[test]
fn a_huge_row_count_is_refused_before_allocation() {
    let rows = MAX_ROW_COUNT;
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: rows,
        names: names(&["urn:s"]),
        subjects: Some(RdfColumn {
            name_ids: vec![1],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        ..Default::default()
    }));
    let e = err(decode_jelly(&bytes, limits(), ARG));
    assert!(e.contains("RDF terms") && e.contains("1000000"), "{e}");
    // Across frames: many small batches add up, in checked arithmetic.
    let tiny = JellyLimits {
        nodes: 30,
        ..limits()
    };
    let mut bytes = one_triple();
    for _ in 0..20 {
        bytes.extend(batch_frame(RdfColumnBatch {
            row_count: 1,
            subjects: iris(&[1]),
            predicates: iris(&[2]),
            objects: iris(&[3]),
            ..Default::default()
        }));
    }
    assert!(err(decode_jelly(&bytes, tiny, ARG)).contains("more than 30 RDF terms"));
    // One past the spec's maximum row count is malformed.
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: MAX_ROW_COUNT + 1,
        ..Default::default()
    }));
    assert!(err(decode_jelly(&bytes, limits(), ARG)).contains("MAX_ROW_COUNT"));
}

#[test]
fn oversized_tables_are_refused_by_name() {
    for (field, limit) in [
        (9, "MAX_NAME_TABLE"),
        (10, "MAX_PREFIX_TABLE"),
        (11, "MAX_DATATYPE_TABLE"),
    ] {
        let mut o = options(1);
        match field {
            9 => o.max_name_table_size = 1 << 20,
            10 => o.max_prefix_table_size = 1 << 20,
            _ => o.max_datatype_table_size = 1 << 20,
        }
        let e = err(decode_jelly(&options_frame(o), limits(), ARG));
        assert!(e.contains(limit), "{e}");
    }
    let mut o = options(1);
    o.max_name_table_size = 8;
    assert!(err(decode_jelly(&options_frame(o), limits(), ARG)).contains("minimum of 128"));
}

#[test]
fn dictionary_bytes_and_iri_lengths_are_bounded() {
    // Entries in force past MAX_DICTIONARY_BYTES, over several frames of the largest names.
    let mut o = options(1);
    o.max_name_table_size = 1024;
    let mut bytes = options_frame(o);
    let name = "n".repeat(MAX_IRI_BYTES);
    for frame in 0..10u32 {
        let values = vec![name.clone(); 14];
        bytes.extend(batch_frame(RdfColumnBatch {
            names: vec![RdfLookupEntryPacked {
                id: frame * 14 + 1,
                values,
            }],
            ..Default::default()
        }));
    }
    let e = err(decode_jelly(&bytes, limits(), ARG));
    assert!(e.contains("MAX_DICTIONARY_BYTES"), "{e}");
    // One entry too long.
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        names: names(&[&"n".repeat(MAX_IRI_BYTES + 1)]),
        ..Default::default()
    }));
    assert!(err(decode_jelly(&bytes, limits(), ARG)).contains("MAX_IRI_BYTES"));
    // A prefix and a name that are each allowed, but too long together.
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 1,
        names: names(&[&"n".repeat(MAX_IRI_BYTES / 2 + 1), "urn:p"]),
        prefixes: names(&[&format!("urn:{}", "p".repeat(MAX_IRI_BYTES / 2))]),
        subjects: Some(RdfColumn {
            name_ids: vec![1],
            prefix_ids: vec![1],
            ..Default::default()
        }),
        predicates: iris(&[2]),
        objects: iris(&[2]),
        ..Default::default()
    }));
    let e = err(decode_jelly(&bytes, limits(), ARG));
    assert!(e.contains("MAX_IRI_BYTES"), "{e}");
}

#[test]
fn a_frame_of_many_tiny_messages_is_refused_before_prost_builds_them() {
    // 500,000 empty triple terms: 1 MiB of input, far more once built.
    let mut column = Vec::new();
    for _ in 0..500_000 {
        column.extend([0x52, 0x00]); // field 10, length 0
    }
    let mut batch = vec![0x42]; // RdfColumnBatch.subjects (field 8 = objects: 0x42)
    prost::encoding::encode_varint(column.len() as u64, &mut batch);
    batch.extend(column);
    let mut frame = vec![0x12];
    prost::encoding::encode_varint(batch.len() as u64, &mut frame);
    frame.extend(batch);
    let mut bytes = options_frame(options(1));
    prost::encoding::encode_varint(frame.len() as u64, &mut bytes);
    bytes.extend(frame);
    let e = err(decode_jelly(&bytes, limits(), ARG));
    assert!(e.contains("MAX_DECODED_FRAME_BYTES"), "{e}");
}

#[test]
fn a_row_of_the_row_layout_is_refused_before_prost_recurses_into_it() {
    // RdfStreamRow.triple (field 2) with an RdfTriple nested 10,000 deep through field 12.
    let mut inner: Vec<u8> = Vec::new();
    for _ in 0..10_000 {
        let mut outer = vec![0x62];
        prost::encoding::encode_varint(inner.len() as u64, &mut outer);
        outer.extend(&inner);
        inner = outer;
    }
    let mut row = vec![0x12];
    prost::encoding::encode_varint(inner.len() as u64, &mut row);
    row.extend(inner);
    let mut frame = vec![0x0a];
    prost::encoding::encode_varint(row.len() as u64, &mut frame);
    frame.extend(row);
    let mut bytes = Vec::new();
    prost::encoding::encode_varint(frame.len() as u64, &mut bytes);
    bytes.extend(frame);
    let e = err(decode_jelly(&bytes, limits(), ARG));
    assert!(e.contains("row layout") && e.contains("version tag"), "{e}");
}

// ------------------------------------------------------- deep nesting, in a child on 2 MiB

const PROBE: &str = "IKIGAI_JELLY_DEPTH_PROBE";

/// A TRIPLES stream whose one object is a triple term nested `levels` deep.
fn deep_stream(levels: usize) -> Vec<u8> {
    // RdfTripleTerm: s_iri (1) = {name_id 1}, p_iri (5) = {name_id 1}, o_iri (9) or o_triple_term (12).
    let leaf: Vec<u8> = vec![
        0x0a, 0x02, 0x10, 0x01, 0x2a, 0x02, 0x10, 0x01, 0x4a, 0x02, 0x10, 0x01,
    ];
    let mut term = leaf;
    for _ in 1..levels {
        let mut outer = vec![0x0a, 0x02, 0x10, 0x01, 0x2a, 0x02, 0x10, 0x01, 0x62];
        prost::encoding::encode_varint(term.len() as u64, &mut outer);
        outer.extend(&term);
        term = outer;
    }
    let mut objects = vec![0x52];
    prost::encoding::encode_varint(term.len() as u64, &mut objects);
    objects.extend(term);
    let mut batch = RdfColumnBatch {
        row_count: 1,
        names: names(&["urn:x"]),
        subjects: iris(&[1]),
        predicates: iris(&[1]),
        ..Default::default()
    }
    .encode_to_vec();
    batch.push(0x42);
    prost::encoding::encode_varint(objects.len() as u64, &mut batch);
    batch.extend(objects);
    let mut frame = vec![0x12];
    prost::encoding::encode_varint(batch.len() as u64, &mut frame);
    frame.extend(batch);
    let mut bytes = options_frame(options(1));
    prost::encoding::encode_varint(frame.len() as u64, &mut bytes);
    bytes.extend(frame);
    bytes
}

#[test]
fn depth_probe_child() {
    let Ok(levels) = std::env::var(PROBE) else {
        return;
    };
    let levels: usize = levels.parse().unwrap();
    let outcome = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(
            move || match decode_jelly(&deep_stream(levels), limits(), ARG) {
                Ok(d) => format!("ok {}", d.quads.len()),
                Err(e) => format!("err {}", e.to_string().replace('\n', " ")),
            },
        )
        .unwrap()
        .join()
        .unwrap();
    println!("\nOUTCOME {outcome}");
    std::process::exit(0);
}

fn probe(levels: usize) -> String {
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "jelly::tests::depth_probe_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(PROBE, levels.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "triple terms {levels} deep did not survive a 2 MiB thread: {} {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let at = stdout.find("\nOUTCOME ").expect("the probe reported");
    stdout[at + 9..].lines().next().unwrap().to_string()
}

#[test]
fn triple_terms_nested_past_64_are_refused_on_a_2_mib_thread() {
    for levels in [65, 1_000, 50_000] {
        let outcome = probe(levels);
        assert!(
            outcome.starts_with("err")
                && outcome.contains("MAX_TURTLE_NESTING")
                && outcome.contains("64"),
            "{levels}: {outcome}"
        );
    }
    let at_bound = probe(64);
    if cfg!(feature = "rdf-12") {
        assert_eq!(at_bound, "ok 1");
    } else {
        assert!(at_bound.contains("`rdf-12` feature"), "{at_bound}");
    }
}

/// A refused statement leaves the encoder as it was: what follows still encodes and decodes.
#[test]
fn a_refused_statement_leaves_the_encoder_whole() {
    let mut encoder = JellyEncoder::new(Physical::Triples);
    let good = sample(false);
    let mut bytes = Vec::new();
    bytes.extend(encoder.push(&good[0]).unwrap());
    let named = Quad::new(
        NamedNode::new("urn:s").unwrap(),
        NamedNode::new("urn:p").unwrap(),
        NamedNode::new("urn:o").unwrap(),
        NamedNode::new("urn:g").unwrap(),
    );
    assert!(encoder.push(&named).is_err());
    let big = Quad::new(
        NamedNode::new("urn:s").unwrap(),
        NamedNode::new("urn:p").unwrap(),
        Literal::new_simple_literal("x".repeat(MAX_FRAME_BYTES)),
        GraphName::DefaultGraph,
    );
    assert!(encoder.push(&big).is_err());
    for quad in &good[1..] {
        bytes.extend(encoder.push(quad).unwrap());
    }
    bytes.extend(encoder.finish());
    assert_eq!(decode_jelly(&bytes, limits(), ARG).unwrap().quads, good);
}

// ----------------------------------------------- second round (ledger #5055): counted before copied

/// The bytes this thread holds, counted by the test binary's allocator, so a peak is measured
/// and not assumed. Per thread, so tests running beside it do not blur it.
#[allow(
    unsafe_code,
    reason = "a global allocator is an unsafe trait; this one only counts around the system's"
)]
mod peaks {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static HELD: Cell<isize> = const { Cell::new(0) };
        static PEAK: Cell<isize> = const { Cell::new(0) };
    }

    fn moved(bytes: isize) {
        let _ = HELD.try_with(|held| {
            let now = held.get() + bytes;
            held.set(now);
            let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
        });
    }

    struct Counting;

    // SAFETY: every call is the system allocator's, with the caller's own layout and pointer; the
    // counters are thread-local cells with constant initializers, which never allocate.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let p = unsafe { System.alloc(layout) };
            if !p.is_null() {
                moved(layout.size() as isize);
            }
            p
        }

        unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
            unsafe { System.dealloc(p, layout) };
            moved(-(layout.size() as isize));
        }

        unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            let q = unsafe { System.realloc(p, layout, size) };
            if !q.is_null() {
                moved(size as isize);
                moved(-(layout.size() as isize));
            }
            q
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    /// What `work` answers, and the most bytes this thread held at once while it ran.
    pub fn peak<T>(work: impl FnOnce() -> T) -> (T, usize) {
        let before = HELD.with(Cell::get);
        PEAK.with(|peak| peak.set(before));
        let answer = work();
        let peak = PEAK.with(Cell::get) - before;
        (answer, peak.max(0) as usize)
    }
}

const MIB: usize = 1 << 20;

/// 4,000 references to one long table entry, in one column of a TRIPLES stream; the rest of the
/// statement is in the other columns. Decoded with 1 MiB of `parsed_bytes`.
fn repeated(batch: RdfColumnBatch, o: RdfStreamOptions) -> (String, usize, usize) {
    let mut bytes = options_frame(o);
    bytes.extend(batch_frame(batch));
    let small = limits().with_parsed_bytes(MIB);
    let (outcome, peak) = peaks::peak(|| decode_jelly(&bytes, small, ARG));
    (err(outcome), peak, bytes.len())
}

const REFS: u32 = 4_000;

fn assert_bounded(case: &str, (e, peak, input): (String, usize, usize)) {
    assert!(
        e.contains("JellyLimits::parsed_bytes") && e.contains(&MIB.to_string()),
        "{case}: {e}"
    );
    assert!(input < 200 << 10, "{case}: the input is small: {input}");
    // Without the count, each reference was a full copy: 4,000 of about 60 KB, over 200 MiB.
    assert!(peak < 4 * MIB, "{case}: held {peak} bytes at the peak");
}

#[test]
fn a_name_referenced_many_times_is_counted_before_each_copy() {
    let long = format!("urn:{}", "n".repeat(60_000));
    let case = repeated(
        RdfColumnBatch {
            row_count: REFS,
            names: names(&[&long]),
            subjects: iris(&vec![1; REFS as usize]),
            ..Default::default()
        },
        options(1),
    );
    assert_bounded("name", case);
}

#[test]
fn a_datatype_referenced_many_times_is_counted_before_each_copy() {
    let long = format!("urn:{}", "d".repeat(60_000));
    let case = repeated(
        RdfColumnBatch {
            row_count: REFS,
            datatypes: names(&[&long]),
            subjects: Some(RdfColumn {
                lex_values: vec![String::new(); REFS as usize],
                literal_kinds: vec![1],
                ..Default::default()
            }),
            ..Default::default()
        },
        options(1),
    );
    assert_bounded("datatype", case);
}

#[test]
fn a_language_tag_referenced_many_times_is_counted_before_each_copy() {
    let tag = format!("x{}", "-abcdefgh".repeat(6_600));
    let case = repeated(
        RdfColumnBatch {
            row_count: REFS,
            subjects: Some(RdfColumn {
                lex_values: vec![String::new(); REFS as usize],
                literal_kinds: vec![2],
                langtags: vec![tag],
                ..Default::default()
            }),
            ..Default::default()
        },
        options(1),
    );
    assert_bounded("language tag", case);
}

#[test]
fn names_inside_triple_terms_are_counted_before_each_copy() {
    use crate::jelly::proto::{rdf_triple_term, RdfIri, RdfTripleTerm};
    let long = format!("urn:{}", "t".repeat(60_000));
    let iri = || RdfIri {
        prefix_id: 0,
        name_id: 1,
    };
    let term = RdfTripleTerm {
        subject: Some(rdf_triple_term::Subject::SIri(iri())),
        p_iri: Some(iri()),
        object: Some(rdf_triple_term::Object::OIri(iri())),
    };
    let case = repeated(
        RdfColumnBatch {
            row_count: REFS,
            names: names(&[&long]),
            subjects: Some(RdfColumn {
                triple_terms: vec![term; REFS as usize],
                ..Default::default()
            }),
            ..Default::default()
        },
        options(1),
    );
    if cfg!(feature = "rdf-12") {
        assert_bounded("triple term", case);
    } else {
        assert!(case.0.contains("`rdf-12` feature"), "{}", case.0);
        assert!(case.1 < 4 * MIB, "held {} bytes", case.1);
    }
}

#[test]
fn more_run_values_than_rows_is_refused_before_any_is_built() {
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 2,
        names: names(&["urn:s"]),
        subjects: iris(&[1, 1, 1]),
        ..Default::default()
    }));
    let (outcome, peak) = peaks::peak(|| decode_jelly(&bytes, limits(), ARG));
    let e = err(outcome);
    assert!(e.contains("3 run values for 2 rows"), "{e}");
    assert!(peak < MIB, "{peak}");
}

#[test]
fn a_huge_row_count_holds_no_memory_for_its_rows() {
    let rows = MAX_ROW_COUNT;
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: rows,
        names: names(&["urn:s"]),
        subjects: Some(RdfColumn {
            name_ids: vec![1],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        ..Default::default()
    }));
    let (outcome, peak) = peaks::peak(|| decode_jelly(&bytes, limits(), ARG));
    let e = err(outcome);
    assert!(e.contains("JellyLimits::nodes"), "{e}");
    // A cell is 8 bytes: 2^27 of them would be 1 GiB.
    assert!(peak < MIB, "held {peak} bytes at the peak");
}

fn namespaces(count: usize, name: &str) -> Vec<u8> {
    use crate::jelly::proto::{RdfIri, RdfNamespaceDeclaration};
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 0,
        names: names(&[name]),
        namespaces: (0..count)
            .map(|_| RdfNamespaceDeclaration {
                name: "ex".into(),
                value: Some(RdfIri {
                    prefix_id: 0,
                    name_id: 1,
                }),
            })
            .collect(),
        ..Default::default()
    }));
    bytes
}

#[test]
fn namespace_declarations_are_counted_as_terms_and_bytes() {
    // 40,000 declarations of a 7 KB IRI: each joined and checked, and all accepted, before.
    let long = format!("urn:{}", "s".repeat(7_000));
    let bytes = namespaces(40_000, &long);
    assert!(bytes.len() < 400 << 10, "{}", bytes.len());
    let e = err(decode_jelly(&bytes, limits(), ARG));
    assert!(e.contains("JellyLimits::parsed_bytes"), "{e}");
    let bytes = namespaces(2_000, "urn:x");
    let e = err(decode_jelly(&bytes, limits().with_nodes(1_000), ARG));
    assert!(e.contains("more than 1000 RDF terms"), "{e}");
    // A few are still read.
    assert!(decode_jelly(&namespaces(10, "urn:x"), limits(), ARG).is_ok());
}

#[test]
fn a_literal_past_the_limit_is_refused_and_a_host_may_raise_it() {
    let big = "x".repeat(5 << 20);
    let quad = Quad::new(
        NamedNode::new("urn:s").unwrap(),
        NamedNode::new("urn:p").unwrap(),
        Literal::new_simple_literal(big),
        GraphName::DefaultGraph,
    );
    let e = err(encode_jelly(Physical::Triples, [&quad]));
    assert!(e.contains("JellyLimits::literal_bytes"), "{e}");
    let raised = limits().with_literal_bytes(5 << 20);
    let mut encoder = JellyEncoder::with_limits(Physical::Triples, raised);
    let mut bytes = encoder.push(&quad).unwrap();
    bytes.extend(encoder.finish());
    assert_eq!(
        decode_jelly(&bytes, raised, ARG).unwrap().quads,
        vec![quad.clone()]
    );
    // The reader with the default limits refuses it by the literal limit, with the frame
    // raised so that the frame limit is not what is met first.
    let frame_only = limits().with_frame_bytes(raised.frame_bytes);
    let e = err(decode_jelly(&bytes, frame_only, ARG));
    assert!(
        e.contains("JellyLimits::literal_bytes") && e.contains(&(1usize << 20).to_string()),
        "{e}"
    );
}

#[test]
fn the_writer_refuses_what_the_reader_would() {
    let long = NamedNode::new(format!("urn:{}", "i".repeat(MAX_IRI_BYTES))).unwrap();
    let p = NamedNode::new("urn:p").unwrap();
    let e = err(encode_jelly(
        Physical::Triples,
        [&Quad::new(
            long.clone(),
            p.clone(),
            p.clone(),
            GraphName::DefaultGraph,
        )],
    ));
    assert!(e.contains("MAX_IRI_BYTES"), "{e}");
    let untagged = Literal::new_typed_literal("a", oxrdf::vocab::rdf::LANG_STRING);
    let e = err(encode_jelly(
        Physical::Triples,
        [&Quad::new(
            p.clone(),
            p.clone(),
            untagged,
            GraphName::DefaultGraph,
        )],
    ));
    assert!(
        e.contains("rdf:langString") && e.contains("language tag"),
        "{e}"
    );
    let untagged = Literal::new_typed_literal(
        "a",
        NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#dirLangString").unwrap(),
    );
    assert!(encode_jelly(
        Physical::Triples,
        [&Quad::new(
            p.clone(),
            p.clone(),
            untagged,
            GraphName::DefaultGraph
        )],
    )
    .is_err());
}

#[test]
fn the_writer_keeps_its_tables_under_max_dictionary_bytes() {
    // 4,096 names of 2.1 KB fill the name table past 8 MiB.
    let quads: Vec<Quad> = (0..4_096 * 2)
        .map(|i| {
            Quad::new(
                NamedNode::new(format!("urn:{i}:{}", "q".repeat(2_100))).unwrap(),
                NamedNode::new("urn:p").unwrap(),
                Literal::new_simple_literal("v"),
                GraphName::DefaultGraph,
            )
        })
        .collect();
    let bytes = encode_jelly(Physical::Triples, &quads).unwrap();
    assert_eq!(decode_jelly(&bytes, limits(), ARG).unwrap().quads, quads);
}

/// A small generator, so the property test needs no new dependency and replays exactly.
struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len() as u64) as usize]
    }
}

fn random_term(r: &mut Xorshift, object: bool) -> oxrdf::Term {
    let len = match r.below(6) {
        0 => MAX_IRI_BYTES - 4 + r.below(8) as usize,
        1 => 2_000 + r.below(200) as usize,
        _ => r.below(20) as usize,
    };
    let text = "a".repeat(len);
    match if object { r.below(5) } else { r.below(2) } {
        0 => NamedNode::new(format!("urn:{}:{text}", r.below(50)))
            .unwrap()
            .into(),
        1 => BlankNode::new(format!("b{}", r.below(50))).unwrap().into(),
        2 => Literal::new_simple_literal(text).into(),
        3 => {
            let tag = r.pick(&["en", "fr-be", "de"]);
            Literal::new_language_tagged_literal(text, tag)
                .unwrap()
                .into()
        }
        _ => {
            let dt = r.pick(&[
                "http://www.w3.org/2001/XMLSchema#integer",
                "urn:dt",
                "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString",
            ]);
            Literal::new_typed_literal(text, NamedNode::new(dt).unwrap()).into()
        }
    }
}

/// Whatever `push` accepts, `decode_jelly` with the same limits reads back equal.
#[test]
fn whatever_the_writer_accepts_the_reader_reads_back_equal() {
    let mut r = Xorshift(0x5055_2027_0101);
    for round in 0..40 {
        let limits = limits();
        let mut encoder = JellyEncoder::with_limits(Physical::Quads, limits);
        let (mut bytes, mut accepted) = (Vec::new(), Vec::new());
        for _ in 0..200 {
            let subject = match random_term(&mut r, false) {
                oxrdf::Term::NamedNode(n) => oxrdf::NamedOrBlankNode::from(n),
                oxrdf::Term::BlankNode(b) => b.into(),
                _ => unreachable!(),
            };
            let predicate = match random_term(&mut r, false) {
                oxrdf::Term::NamedNode(n) => n,
                _ => NamedNode::new("urn:p").unwrap(),
            };
            let graph = match r.below(3) {
                0 => GraphName::DefaultGraph,
                1 => NamedNode::new(format!("urn:g{}", r.below(4)))
                    .unwrap()
                    .into(),
                _ => BlankNode::new("g").unwrap().into(),
            };
            let quad = Quad::new(subject, predicate, random_term(&mut r, true), graph);
            if let Ok(out) = encoder.push(&quad) {
                bytes.extend(out);
                accepted.push(quad);
            }
        }
        bytes.extend(encoder.finish());
        let back = decode_jelly(&bytes, limits, ARG)
            .unwrap_or_else(|e| panic!("round {round}: the reader refused: {e}"));
        assert_eq!(back.quads, accepted, "round {round}");
    }
}

/// Switching off `MAX_LITERAL_BYTES` in the reader would fail this.
#[test]
fn the_reader_refuses_a_literal_past_max_literal_bytes() {
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: 1,
        names: names(&["urn:s"]),
        subjects: iris(&[1]),
        predicates: iris(&[1]),
        objects: Some(RdfColumn {
            lex_values: vec!["x".repeat(MAX_LITERAL_BYTES + 1)],
            ..Default::default()
        }),
        ..Default::default()
    }));
    let big = limits().with_frame_bytes(4 * MIB);
    let e = err(decode_jelly(&bytes, big, ARG));
    assert!(e.contains("MAX_LITERAL_BYTES"), "{e}");
    assert!(decode_jelly(&bytes, big.with_literal_bytes(MAX_LITERAL_BYTES + 1), ARG).is_ok());
}

/// Switching off the count of a repeated triple term's parts would fail this: one triple term,
/// repeated by the layout, is four terms each time.
#[cfg(feature = "rdf-12")]
#[test]
fn a_repeated_triple_term_counts_its_parts_each_time() {
    use crate::jelly::proto::{rdf_triple_term, RdfIri, RdfTripleTerm};
    let iri = |id| RdfIri {
        prefix_id: 0,
        name_id: id,
    };
    let rows = 100u32;
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: rows,
        names: names(&["urn:s"]),
        subjects: Some(RdfColumn {
            name_ids: vec![1],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        predicates: Some(RdfColumn {
            name_ids: vec![1],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        objects: Some(RdfColumn {
            triple_terms: vec![RdfTripleTerm {
                subject: Some(rdf_triple_term::Subject::SIri(iri(1))),
                p_iri: Some(iri(1)),
                object: Some(rdf_triple_term::Object::OIri(iri(1))),
            }],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        ..Default::default()
    }));
    // 100 subjects, 100 predicates, 100 objects: 300 without the parts; 600 with them.
    let e = err(decode_jelly(&bytes, limits().with_nodes(500), ARG));
    assert!(e.contains("more than 500 RDF terms"), "{e}");
    assert!(decode_jelly(&bytes, limits().with_nodes(700), ARG).is_ok());
}

#[test]
fn a_refused_decoder_says_refused() {
    let mut decoder = JellyDecoder::new(limits(), ARG);
    assert_eq!(decoder.position(), Position::AtFrameBoundary);
    assert!(decoder.feed(&[0xff; 8]).is_err());
    assert_eq!(decoder.position(), Position::Refused);
}

#[test]
fn frames_with_no_statements_and_no_options_are_an_empty_graph() {
    let empty = delimited(&RdfStreamFrame::default());
    let bytes = [empty.clone(), empty.clone(), empty].concat();
    let dataset = decode_jelly(&bytes, limits(), ARG).unwrap();
    assert_eq!((dataset.physical, dataset.quads.len()), (None, 0));
}

/// A trailing run of unbound cells in the graphs column is left out, as the specification
/// advises; the reader fills the rows with the default graph.
#[test]
fn trailing_default_graphs_are_left_out() {
    let named = sample(true);
    let mut quads: Vec<Quad> = named
        .iter()
        .filter(|q| q.graph_name.is_default_graph())
        .cloned()
        .collect();
    quads.insert(
        0,
        named
            .iter()
            .find(|q| !q.graph_name.is_default_graph())
            .unwrap()
            .clone(),
    );
    assert!(quads.len() > 1);
    let bytes = encode_jelly(Physical::Quads, &quads).unwrap();
    let frame = RdfStreamFrame::decode_length_delimited(bytes.as_slice()).unwrap();
    let graphs = frame.columns.unwrap().graphs.unwrap();
    assert!(graphs.layouts.is_empty(), "{:?}", graphs.layouts);
    assert_eq!(decode_jelly(&bytes, limits(), ARG).unwrap().quads, quads);
}

// ------------------------------------------------------ third round (ledger #5055): the four fixes

/// A name of exactly `len` bytes, distinct for each `tag`.
fn long_iri(tag: &str, len: usize) -> NamedNode {
    let head = format!("urn:{tag}:");
    NamedNode::new(format!("{head}{}", "x".repeat(len - head.len()))).unwrap()
}

#[test]
fn replaced_datatypes_still_count_when_a_batch_adds_names() {
    let p = NamedNode::new("urn:p").unwrap();
    let s = NamedNode::new("urn:s").unwrap();
    let mut quads = Vec::new();
    // 32 datatypes and 97 names of 65 KB: 8,385,000 bytes of tables, just under 8 MiB.
    for i in 0..32 {
        quads.push(Quad::new(
            s.clone(),
            p.clone(),
            Literal::new_typed_literal("v", long_iri(&format!("d{i}"), 65_000)),
            GraphName::DefaultGraph,
        ));
    }
    for i in 0..97 {
        quads.push(Quad::new(
            long_iri(&format!("n{i}"), 65_000),
            p.clone(),
            s.clone(),
            GraphName::DefaultGraph,
        ));
    }
    let mut encoder = JellyEncoder::new(Physical::Triples);
    let mut bytes = Vec::new();
    for quad in &quads {
        bytes.extend(encoder.push(quad).unwrap());
    }
    // Short statements until a batch ends, so the next batch starts with the long datatypes
    // still in the table.
    loop {
        let quad = Quad::new(
            s.clone(),
            p.clone(),
            Literal::new_simple_literal(format!("{}", quads.len())),
            GraphName::DefaultGraph,
        );
        let out = encoder.push(&quad).unwrap();
        quads.push(quad);
        if !out.is_empty() {
            bytes.extend(out);
            break;
        }
    }
    // In that one batch: 32 short datatypes replace the long ones, then 5 names of 60 KB. A
    // reader applies the names first, while the long datatypes still count.
    for i in 0..32 {
        quads.push(Quad::new(
            s.clone(),
            p.clone(),
            Literal::new_typed_literal("v", NamedNode::new(format!("urn:t{i}")).unwrap()),
            GraphName::DefaultGraph,
        ));
    }
    for i in 0..5 {
        quads.push(Quad::new(
            long_iri(&format!("m{i}"), 60_000),
            p.clone(),
            s.clone(),
            GraphName::DefaultGraph,
        ));
    }
    for quad in &quads[quads.len() - 37..] {
        bytes.extend(encoder.push(quad).unwrap());
    }
    bytes.extend(encoder.finish());
    let read = decode_jelly(&bytes, limits(), ARG).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(read.quads.len(), quads.len());
    assert_eq!(read.quads, quads);
}

#[cfg(feature = "rdf-12")]
#[test]
fn a_statement_too_large_for_the_tables_is_refused_and_the_encoder_goes_on() {
    let tall = |levels: usize| {
        let mut t = oxrdf::Triple::new(
            long_iri("s0", 65_500),
            long_iri("p0", 65_500),
            long_iri("o", 65_500),
        );
        for i in 1..levels {
            t = oxrdf::Triple::new(
                long_iri(&format!("s{i}"), 65_500),
                long_iri(&format!("p{i}"), 65_500),
                oxrdf::Term::Triple(Box::new(t)),
            );
        }
        t
    };
    let n = |s: &str| NamedNode::new(s).unwrap();
    let big = Quad::new(
        n("urn:s"),
        n("urn:p"),
        oxrdf::Term::Triple(Box::new(tall(64))),
        GraphName::DefaultGraph,
    );
    let wide = limits().with_frame_bytes(32 << 20);
    let mut encoder = JellyEncoder::with_limits(Physical::Triples, wide);
    let e = err(encoder.push(&big));
    assert!(e.contains("MAX_DICTIONARY_BYTES"), "{e}");
    let good = Quad::new(n("urn:s"), n("urn:p"), n("urn:o"), GraphName::DefaultGraph);
    let mut bytes = encoder.push(&good).unwrap();
    bytes.extend(encoder.finish());
    assert_eq!(decode_jelly(&bytes, wide, ARG).unwrap().quads, vec![good]);
}

/// `rows` rows of one short name, each referenced by id, in one batch.
fn short_rows(rows: usize) -> Vec<u8> {
    let mut bytes = options_frame(options(1));
    let ids = vec![1; rows];
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: rows as u32,
        names: names(&["urn:s"]),
        subjects: iris(&ids),
        predicates: iris(&ids),
        objects: iris(&ids),
        ..Default::default()
    }));
    bytes
}

#[test]
fn many_short_values_are_refused_before_they_are_built() {
    let bytes = short_rows(250_000);
    assert!(
        bytes.len() > 700_000 && bytes.len() < 800_000,
        "{}",
        bytes.len()
    );
    for max in [64 << 10, MIB] {
        let (outcome, peak) =
            peaks::peak(|| decode_jelly(&bytes, limits().with_parsed_bytes(max), ARG));
        let e = err(outcome);
        assert!(e.contains("JellyLimits::parsed_bytes"), "{max}: {e}");
        assert!(peak < 8 * MIB, "{max}: held {peak} bytes at the peak");
    }
    // One value repeated by the layout over 333,333 rows, under a 1 KB limit.
    let rows = 333_333;
    let layout = || {
        Some(RdfColumn {
            name_ids: vec![1],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        })
    };
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: rows,
        names: names(&["urn:s"]),
        subjects: layout(),
        predicates: layout(),
        objects: layout(),
        ..Default::default()
    }));
    let (outcome, peak) =
        peaks::peak(|| decode_jelly(&bytes, limits().with_parsed_bytes(1_000), ARG));
    let e = err(outcome);
    assert!(e.contains("JellyLimits::parsed_bytes"), "{e}");
    assert!(peak < MIB, "held {peak} bytes at the peak");
}

#[test]
fn options_that_declare_the_largest_tables_hold_little() {
    let bytes = options_frame(RdfStreamOptions {
        physical_type: 1,
        max_name_table_size: crate::jelly::MAX_NAME_TABLE,
        max_prefix_table_size: crate::jelly::MAX_PREFIX_TABLE,
        max_datatype_table_size: crate::jelly::MAX_DATATYPE_TABLE,
        version: 3,
        ..Default::default()
    });
    assert_eq!(bytes.len(), 19);
    let (outcome, peak) = peaks::peak(|| decode_jelly(&bytes, limits(), ARG));
    assert!(outcome.unwrap().quads.is_empty());
    // One slot per declared entry was 20,737 of 24 bytes each, about 486 KiB.
    assert!(peak < 64 << 10, "held {peak} bytes at the peak");
}

#[cfg(feature = "rdf-12")]
#[test]
fn a_triple_term_is_counted_once() {
    let n = |s: &str| NamedNode::new(s).unwrap();
    let nodes = |levels: usize| {
        let quad = Quad::new(
            n("urn:s"),
            n("urn:p"),
            oxrdf::Term::Triple(Box::new(nested_triple(levels))),
            GraphName::DefaultGraph,
        );
        let mut decoder = JellyDecoder::new(limits(), ARG);
        let quads = decoder
            .feed(&encode_jelly(Physical::Triples, [&quad]).unwrap())
            .unwrap();
        assert_eq!(quads, vec![quad]);
        decoder.nodes()
    };
    // Subject, predicate, the triple term and its three parts.
    assert_eq!(nodes(1), 6);
    // Subject, predicate, then ten triple terms of three each, and the last object.
    assert_eq!(nodes(10), 33);
    let quads: Vec<Quad> = (0..115_000)
        .map(|i| {
            Quad::new(
                n("urn:s"),
                n("urn:p"),
                oxrdf::Term::Triple(Box::new(oxrdf::Triple::new(
                    n("urn:a"),
                    n("urn:b"),
                    Literal::new_simple_literal(i.to_string()),
                ))),
                GraphName::DefaultGraph,
            )
        })
        .collect();
    let bytes = encode_jelly(Physical::Triples, &quads).unwrap();
    assert_eq!(
        decode_jelly(&bytes, limits(), ARG)
            .unwrap_or_else(|e| panic!("{e}"))
            .quads
            .len(),
        115_000
    );
}

#[test]
fn what_a_batch_holds_for_its_values_is_given_back() {
    const BATCHES: usize = 100;
    let mut bytes = options_frame(options(1));
    for _ in 0..BATCHES {
        bytes.extend(batch_frame(RdfColumnBatch {
            row_count: 1,
            names: names(&["urn:s", "urn:p", "urn:o"]),
            subjects: iris(&[1]),
            predicates: iris(&[2]),
            objects: iris(&[3]),
            ..Default::default()
        }));
    }
    let quad = Quad::new(
        NamedNode::new("urn:s").unwrap(),
        NamedNode::new("urn:p").unwrap(),
        NamedNode::new("urn:o").unwrap(),
        GraphName::DefaultGraph,
    );
    let mut total = crate::ParsedBytes::new(usize::MAX);
    for _ in 0..BATCHES {
        total.add_quad(&quad).unwrap();
    }
    // The statements' own total, and the run values of one batch: three names of 5 bytes.
    let exact = total.bytes() + 15;
    let read = decode_jelly(&bytes, limits().with_parsed_bytes(exact), ARG).unwrap();
    assert_eq!(read.quads.len(), BATCHES);
    let e = err(decode_jelly(
        &bytes,
        limits().with_parsed_bytes(exact - 1),
        ARG,
    ));
    assert!(e.contains("JellyLimits::parsed_bytes"), "{e}");
}

#[test]
fn the_default_writer_stops_near_512_kib_and_literal_bytes_raises_it() {
    let p = NamedNode::new("urn:p").unwrap();
    let quad = Quad::new(
        p.clone(),
        p.clone(),
        Literal::new_simple_literal("l".repeat(MAX_LITERAL_BYTES)),
        GraphName::DefaultGraph,
    );
    let e = err(encode_jelly(Physical::Triples, [&quad]));
    assert!(e.contains("JellyLimits::frame_bytes"), "{e}");
    let wide = limits().with_literal_bytes(MAX_LITERAL_BYTES);
    let mut encoder = JellyEncoder::with_limits(Physical::Triples, wide);
    let mut bytes = encoder.push(&quad).unwrap();
    bytes.extend(encoder.finish());
    assert_eq!(decode_jelly(&bytes, wide, ARG).unwrap().quads, vec![quad]);
}

/// The writer bounds each statement and frame, not the totals a reader counts.
#[test]
fn the_writer_does_not_count_the_totals_a_reader_does() {
    let quads: Vec<Quad> = (0..300_000)
        .map(|i| {
            Quad::new(
                NamedNode::new(format!("urn:s{i}")).unwrap(),
                NamedNode::new("urn:p").unwrap(),
                Literal::new_simple_literal(i.to_string()),
                GraphName::DefaultGraph,
            )
        })
        .collect();
    let bytes = encode_jelly(Physical::Triples, &quads).unwrap();
    let e = err(decode_jelly(&bytes, limits(), ARG));
    assert!(e.contains("JellyLimits::parsed_bytes"), "{e}");
    let some = encode_jelly(Physical::Triples, &quads[..200_000]).unwrap();
    assert_eq!(
        decode_jelly(&some, limits(), ARG).unwrap().quads.len(),
        200_000
    );
    // A tag built unchecked in upper case comes back in lower case.
    let p = NamedNode::new("urn:p").unwrap();
    let upper = Quad::new(
        p.clone(),
        p.clone(),
        Literal::new_language_tagged_literal_unchecked("a", "EN"),
        GraphName::DefaultGraph,
    );
    let read = decode_jelly(
        &encode_jelly(Physical::Triples, [&upper]).unwrap(),
        limits(),
        ARG,
    )
    .unwrap();
    assert_eq!(read.quads[0].object.to_string(), "\"a\"@en");
}

#[test]
fn message_vectors_keep_their_boundaries() {
    use super::{JellyMessageDecoder, MessageEvent};
    let Some(vectors) = vectors() else { return };
    let root = vectors.join("v1_2/from_jelly/messages");
    let mut cases: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    cases.sort();
    for case in cases {
        let name = case.file_name().unwrap().to_string_lossy();
        let bytes = std::fs::read(case.join("in.jelly")).unwrap();
        let mut decoder = JellyMessageDecoder::new(limits(), ARG);
        let mut actual = Vec::new();
        let mut current = Vec::new();
        let mut error = None;
        for chunk in bytes.chunks(11) {
            match decoder.feed(chunk) {
                Ok(events) => {
                    for event in events {
                        match event {
                            MessageEvent::Statement(q) => current.push(q),
                            MessageEvent::End => {
                                actual.push(canonical(std::mem::take(&mut current)))
                            }
                        }
                    }
                }
                Err(e) => {
                    error = Some(e.to_string());
                    break;
                }
            }
        }
        if error.is_none() {
            match decoder.finish() {
                Ok(events) => {
                    for event in events {
                        match event {
                            MessageEvent::Statement(q) => current.push(q),
                            MessageEvent::End => {
                                actual.push(canonical(std::mem::take(&mut current)))
                            }
                        }
                    }
                }
                Err(e) => error = Some(e.to_string()),
            }
        }
        if name.starts_with("neg_") {
            assert!(error.is_some(), "{name} accepted");
            continue;
        }
        assert!(error.is_none(), "{name}: {error:?}");
        let mut paths: Vec<_> = std::fs::read_dir(&case)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("nt" | "nq")))
            .collect();
        paths.sort();
        let expected: Vec<_> = paths
            .iter()
            .map(|p| {
                canonical(
                    oxttl::NQuadsParser::new()
                        .for_slice(&std::fs::read(p).unwrap())
                        .map(Result::unwrap)
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            actual.iter().map(Dataset::len).collect::<Vec<_>>(),
            expected.iter().map(Dataset::len).collect::<Vec<_>>(),
            "{name} lengths"
        );
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn a_message_spans_frames_and_nonempty_eof_ends_the_next() {
    use super::{JellyMessageDecoder, MessageEvent};
    let mut opts = options(1);
    opts.stream_type = 1;
    let first = options_frame(opts);
    let batch = |with_names: bool, lengths: Vec<u32>| {
        batch_frame(RdfColumnBatch {
            row_count: 1,
            names: if with_names {
                names(&["urn:s", "urn:p", "urn:o"])
            } else {
                vec![]
            },
            subjects: iris(&[1]),
            predicates: iris(&[2]),
            objects: iris(&[3]),
            message_lengths: lengths,
            ..Default::default()
        })
    };
    let second = batch(true, vec![]);
    let third = batch(false, vec![1]);
    let fourth = batch(false, vec![]);
    let mut decoder = JellyMessageDecoder::new(limits(), ARG);
    assert!(decoder.feed(&first).unwrap().is_empty());
    assert!(matches!(
        &decoder.feed(&second).unwrap()[..],
        [MessageEvent::Statement(_)]
    ));
    assert!(matches!(
        &decoder.feed(&third).unwrap()[..],
        [MessageEvent::Statement(_), MessageEvent::End]
    ));
    assert!(matches!(
        &decoder.feed(&fourth).unwrap()[..],
        [MessageEvent::Statement(_)]
    ));
    assert_eq!(decoder.finish().unwrap(), vec![MessageEvent::End]);

    let bytes = [first, second, third, fourth].concat();
    let mut position = super::wire::FrameReader::default();
    for cut in 0..bytes.len() {
        if cut > 0 {
            position
                .feed(&bytes[cut - 1..cut], MAX_FRAME_BYTES, ARG, |_| Ok(()))
                .unwrap();
        }
        let mut d = JellyMessageDecoder::new(limits(), ARG);
        d.feed(&bytes[..cut]).unwrap();
        if position.at_boundary() {
            assert!(d.finish().is_ok(), "cut {cut}");
        } else {
            assert!(err(d.finish()).contains("cut off"), "cut {cut}");
        }
    }
}

#[test]
fn message_events_are_bounded_even_for_empty_messages() {
    use super::{JellyMessageDecoder, MessageEvent};
    let mut opts = options(1);
    opts.stream_type = 1;
    let mut bytes = options_frame(opts);
    bytes.extend(batch_frame(RdfColumnBatch {
        message_lengths: vec![0; 1000],
        ..Default::default()
    }));
    let limits = limits().with_parsed_bytes(std::mem::size_of::<MessageEvent>() * 10);
    let mut decoder = JellyMessageDecoder::new(limits, ARG);
    let error = err(decoder.feed(&bytes));
    assert!(
        error.contains("message events") && error.contains("JellyLimits::parsed_bytes"),
        "{error}"
    );
    assert!(err(decoder.feed(&[])).contains("already refused"));
}

#[test]
fn message_reader_checks_the_frame_before_prost() {
    // A field numbered zero also fails prost decoding. Require the preflight diagnostic.
    let mut decoder = super::JellyMessageDecoder::new(limits(), ARG);
    let error = err(decoder.feed(&[1, 0]));
    assert!(error.contains("protobuf field number is 0"), "{error}");
}

#[test]
fn message_reader_requires_options_before_a_batch() {
    let mut decoder = super::JellyMessageDecoder::new(limits(), ARG);
    let error = err(decoder.feed(&batch_frame(RdfColumnBatch::default())));
    assert!(error.contains("write the options first"), "{error}");
}

#[test]
fn message_decoder_debug_omits_input() {
    let mut decoder = super::JellyMessageDecoder::new(limits(), "private argument");
    decoder.feed(&[10, 1, 2, 3]).unwrap();
    assert_eq!(format!("{decoder:?}"), "JellyMessageDecoder { .. }");
}

#[cfg(feature = "transrept")]
#[test]
fn one_large_repeated_literal_yields_one_statement_per_piece() {
    use super::body::{decode_body, TextTarget};
    use futures::{executor::block_on, StreamExt};
    use ikigai_core::Body;

    // Keep CI small. The full stress case uses 120 rows and 500,000 characters.
    let rows = 20;
    let length = 16_384;
    let mut bytes = options_frame(options(1));
    bytes.extend(batch_frame(RdfColumnBatch {
        row_count: rows,
        names: names(&["urn:s", "urn:p"]),
        subjects: iris(&vec![1; rows as usize]),
        predicates: iris(&vec![2; rows as usize]),
        objects: Some(RdfColumn {
            lex_values: vec!["\u{1}".repeat(length)],
            layouts: vec![15, rows - 2 - 15],
            ..Default::default()
        }),
        ..Default::default()
    }));
    for target in [TextTarget::NQuads, TextTarget::Turtle, TextTarget::TriG] {
        let mut output = decode_body(Body::from(bytes.clone()), target, limits()).into_stream();
        let mut pieces = 0;
        while let Some(piece) = block_on(output.next()) {
            let size = piece.unwrap().len();
            // Each control character expands to six ASCII bytes.
            assert!(
                (6 * length..6 * length + 64).contains(&size),
                "{target:?}: {size}"
            );
            pieces += 1;
        }
        assert_eq!(pieces, rows);
    }
}
