#![cfg(all(feature = "jelly", feature = "transrept"))]

use futures::{executor::block_on, stream, StreamExt, TryStreamExt};
use ikigai_core::{Body, Bytes, Error};
use ikigai_rdf::jelly::{
    body::{decode_body, encode_body, TextTarget},
    JellyLimits, Physical,
};

const TURTLE: &str = "<urn:a> <urn:p> <urn:b> .\n<urn:a> <urn:q> \"hello\" .\n";
const QUADS: &str = "<urn:a> <urn:p> <urn:b> <urn:g> .\n";

#[test]
fn replay_and_live_round_trip() {
    let replay = encode_body(
        Body::from(TURTLE.as_bytes().to_vec()),
        Physical::Triples,
        JellyLimits::default(),
    );
    assert!(matches!(replay, Body::Replay(_)));
    let bytes = block_on(replay.into_stream().collect::<Vec<_>>())
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
        .concat();
    let live = Body::once(stream::iter(
        bytes
            .iter()
            .copied()
            .map(|b| Ok(Bytes::copy_from_slice(&[b])))
            .collect::<Vec<_>>(),
    ));
    let text = decode_body(live, TextTarget::Turtle, JellyLimits::default());
    assert!(matches!(text, Body::Once(_)));
    let text = block_on(text.collect(100_000)).unwrap();
    let parsed = oxrdfio::RdfParser::from_format(oxrdfio::RdfFormat::Turtle)
        .for_slice(&text)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(parsed.len(), 2);
}

#[test]
fn named_graphs_are_preserved_or_refused() {
    let binary = encode_body(
        Body::from(QUADS.as_bytes().to_vec()),
        Physical::Quads,
        JellyLimits::default(),
    );
    let bytes = block_on(binary.collect(100_000)).unwrap();
    let out = block_on(
        decode_body(
            Body::from(bytes.clone()),
            TextTarget::NQuads,
            JellyLimits::default(),
        )
        .collect(100_000),
    )
    .unwrap();
    assert!(String::from_utf8_lossy(&out).contains("<urn:g>"));
    let trig = block_on(
        decode_body(
            Body::from(bytes.clone()),
            TextTarget::TriG,
            JellyLimits::default(),
        )
        .collect(100_000),
    )
    .unwrap();
    let quads = oxrdfio::RdfParser::from_format(oxrdfio::RdfFormat::TriG)
        .for_slice(&trig)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(quads.len(), 1);
    assert_eq!(quads[0].graph_name.to_string(), "<urn:g>");
    let error = block_on(
        decode_body(
            Body::from(bytes),
            TextTarget::Turtle,
            JellyLimits::default(),
        )
        .collect(100_000),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("named graphs") && error.contains("application/trig"),
        "{error}"
    );
}

#[test]
fn transport_error_at_a_frame_boundary_is_not_eof() {
    let binary = encode_body(
        Body::from(TURTLE.as_bytes().to_vec()),
        Physical::Triples,
        JellyLimits::default(),
    );
    let bytes = block_on(binary.collect(100_000)).unwrap();
    let input = Body::once(stream::iter(vec![
        Ok(bytes),
        Err(Error::Endpoint("transport failed".into())),
    ]));
    let error =
        block_on(decode_body(input, TextTarget::NQuads, JellyLimits::default()).collect(100_000))
            .unwrap_err()
            .to_string();
    assert!(error.contains("transport failed"), "{error}");
}

#[test]
fn truncated_body_is_an_error() {
    let binary = encode_body(
        Body::from(TURTLE.as_bytes().to_vec()),
        Physical::Triples,
        JellyLimits::default(),
    );
    let bytes = block_on(binary.collect(100_000)).unwrap();
    let cut = bytes.slice(..bytes.len() - 1);
    let error = block_on(
        decode_body(Body::from(cut), TextTarget::NQuads, JellyLimits::default()).collect(100_000),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("cut off"), "{error}");
}

#[test]
fn large_export_exposes_the_read_limit_and_can_raise_it() {
    let input = "<urn:s> <urn:p> <urn:o> .\n".repeat(300_000);
    let binary = block_on(
        encode_body(
            Body::from(input.into_bytes()),
            Physical::Triples,
            JellyLimits::default(),
        )
        .collect(64 << 20),
    )
    .unwrap();
    let read = |limits| {
        block_on(
            decode_body(Body::from(binary.clone()), TextTarget::NQuads, limits)
                .into_stream()
                .try_fold(0usize, |n, b| async move {
                    Ok(n + b.iter().filter(|&&c| c == b'\n').count())
                }),
        )
    };
    let error = read(JellyLimits::default()).unwrap_err().to_string();
    assert!(error.contains("JellyLimits::parsed_bytes"), "{error}");
    let limits = JellyLimits::default()
        .with_parsed_bytes(128 << 20)
        .with_nodes(2_000_000);
    assert_eq!(read(limits).unwrap(), 300_000);
}

#[test]
fn replay_opens_independent_readers() {
    let encoded = encode_body(
        Body::from(TURTLE.as_bytes().to_vec()),
        Physical::Triples,
        JellyLimits::default(),
    );
    let Body::Replay(replay) = encoded else {
        panic!("expected replay")
    };
    let read = || block_on(Body::Once(replay.open()).collect(100_000)).unwrap();
    assert_eq!(read(), read());
}

#[test]
fn dropping_the_output_cancels_the_input() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    struct OnDrop(Arc<AtomicBool>);
    impl Drop for OnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let dropped = Arc::new(AtomicBool::new(false));
    let guard = OnDrop(dropped.clone());
    let input = stream::unfold(guard, |guard| async move {
        Some((
            Ok(Bytes::from_static(b"<urn:s> <urn:p> <urn:o> .\n")),
            guard,
        ))
    });
    let output = encode_body(Body::once(input), Physical::Triples, JellyLimits::default());
    assert!(!dropped.load(Ordering::SeqCst));
    drop(output);
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn encoding_yields_a_frame_before_polling_the_next_input_chunk() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let reads = Arc::new(AtomicUsize::new(0));
    let seen = reads.clone();
    let first = Bytes::from("<urn:s> <urn:p> <urn:o> .\n".repeat(2_000));
    let input = stream::unfold((first, seen), |(first, seen)| async move {
        let n = seen.fetch_add(1, Ordering::SeqCst);
        Some((
            if n == 0 {
                Ok(first.clone())
            } else {
                Err(Error::Endpoint("later".into()))
            },
            (first, seen),
        ))
    });
    let mut output =
        encode_body(Body::once(input), Physical::Triples, JellyLimits::default()).into_stream();
    let frame = block_on(output.next()).unwrap().unwrap();
    assert!(!frame.is_empty());
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[test]
fn depth_probe_child() {
    if std::env::var_os("JELLY_BODY_DEPTH_PROBE").is_none() {
        return;
    }
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            let deep = format!(
                "{}<urn:s> <urn:p> <urn:o> .{}",
                "<<( <urn:s> <urn:p> ".repeat(1000),
                " )>>".repeat(1000)
            );
            let out = encode_body(
                Body::from(deep.into_bytes()),
                Physical::Triples,
                JellyLimits::default(),
            );
            let error = block_on(out.collect(100_000)).unwrap_err().to_string();
            assert!(error.contains("64") && error.contains("content"), "{error}");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn nesting_is_refused_before_parsing_on_a_small_stack() {
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "depth_probe_child", "--nocapture"])
        .env("JELLY_BODY_DEPTH_PROBE", "1")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn oversized_statement_is_refused_by_the_encoder() {
    let input = format!("<urn:s> <urn:p> \"{}\" .", "x".repeat(600_000));
    let error = block_on(
        encode_body(
            Body::from(input.into_bytes()),
            Physical::Triples,
            JellyLimits::default(),
        )
        .collect(2 << 20),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("JellyLimits::frame_bytes"), "{error}");
}

#[test]
fn trig_output_remains_valid_across_frames() {
    let input = QUADS.repeat(2_100);
    let binary = encode_body(
        Body::from(input.into_bytes()),
        Physical::Quads,
        JellyLimits::default(),
    );
    let text =
        block_on(decode_body(binary, TextTarget::TriG, JellyLimits::default()).collect(2 << 20))
            .unwrap();
    let quads = oxrdfio::RdfParser::from_format(oxrdfio::RdfFormat::TriG)
        .for_slice(&text)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(quads.len(), 2_100);
    assert!(quads.iter().all(|q| q.graph_name.to_string() == "<urn:g>"));
}

#[test]
fn every_byte_cut_is_detected_or_needs_transport_failure() {
    use ikigai_rdf::jelly::{JellyDecoder, Position};
    let bytes = block_on(
        encode_body(
            Body::from(TURTLE.as_bytes().to_vec()),
            Physical::Triples,
            JellyLimits::default(),
        )
        .collect(100_000),
    )
    .unwrap();
    let mut decoder = JellyDecoder::new(JellyLimits::default(), "content");
    for cut in 0..bytes.len() {
        if cut > 0 {
            decoder.feed(&bytes[cut - 1..cut]).unwrap();
        }
        let boundary = matches!(decoder.position(), Position::AtFrameBoundary);
        let prefix = bytes.slice(..cut);
        let input = if boundary {
            Body::once(stream::iter(vec![
                Ok(prefix),
                Err(Error::Endpoint("transport failed".into())),
            ]))
        } else {
            Body::from(prefix)
        };
        let error = block_on(
            decode_body(input, TextTarget::NQuads, JellyLimits::default()).collect(100_000),
        )
        .unwrap_err()
        .to_string();
        assert!(
            if boundary {
                error.contains("transport failed")
            } else {
                error.contains("cut off")
            },
            "cut {cut}: {error}"
        );
    }
}

#[test]
fn input_without_a_complete_statement_is_bounded() {
    let input = Body::once(stream::repeat(Ok(Bytes::from(vec![b' '; 8192]))));
    let error =
        block_on(encode_body(input, Physical::Triples, JellyLimits::default()).collect(100_000))
            .unwrap_err()
            .to_string();
    assert!(
        error.contains("DEFAULT_MAX_PARSED_BYTES")
            && error.contains("content")
            && error.contains("split"),
        "{error}"
    );
}

#[test]
fn repeated_blank_nodes_have_a_named_label_budget() {
    let input = "_:a <urn:p> <urn:o> .\n".repeat(140_000);
    let error = block_on(
        encode_body(
            Body::from(input.into_bytes()),
            Physical::Triples,
            JellyLimits::default(),
        )
        .collect(64 << 20),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("blank node labels")
            && error.contains("repeated occurrences")
            && error.contains("Split"),
        "{error}"
    );
}

#[test]
fn each_emitted_chunk_contains_one_complete_frame() {
    let input = Body::from(TURTLE.repeat(3_000).into_bytes());
    let chunks = block_on(
        encode_body(input, Physical::Triples, JellyLimits::default())
            .into_stream()
            .collect::<Vec<_>>(),
    );
    assert!(chunks.len() > 1);
    for chunk in chunks {
        let chunk = chunk.unwrap();
        let mut length = 0usize;
        let mut prefix = 0usize;
        for (i, &byte) in chunk.iter().enumerate() {
            length |= usize::from(byte & 0x7f) << (7 * i);
            prefix = i + 1;
            if byte & 0x80 == 0 {
                break;
            }
        }
        assert_eq!(
            prefix + length,
            chunk.len(),
            "chunk must contain exactly one delimited frame"
        );
    }
}
