//! The Jelly-RDF 1.2 codec (ledger #5055): the pinned vectors, round trips, and every bound.
//! Inside the crate, because these build frames by hand from the private prost types.

use crate::jelly::proto::{
    rdf_stream_row, RdfColumn, RdfColumnBatch, RdfLookupEntryPacked, RdfStreamFrame,
    RdfStreamOptions, RdfStreamRow,
};
use crate::jelly::{
    decode_jelly, encode_jelly, JellyDecoder, JellyLimits, Physical, Position, MAX_FRAME_BYTES,
    MAX_IRI_BYTES, MAX_ROW_COUNT,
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

fn vectors() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/jelly-vectors")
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
    let root = vectors().join("v1_2/from_jelly");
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
    assert!(passed > 0 && refused > 0);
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
    let root = vectors().join("v1_1/triples_rdf_1_1");
    let mut seen = 0;
    for case in std::fs::read_dir(root).unwrap().flatten() {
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
    assert!(seen > 0);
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
    let mut encoder = crate::jelly::JellyEncoder::new(Physical::Triples);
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
