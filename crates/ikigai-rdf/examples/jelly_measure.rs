//! Reproduce the Jelly design note's parse measurements with the Rust codec.
//! See docs/design/jelly.md for inputs and commands.
use ikigai_rdf::jelly::{decode_jelly, encode_jelly, JellyLimits, Physical};
use oxrdf::{Graph, Quad};
use oxrdfio::{RdfFormat, RdfParser, RdfSerializer};
use std::{env, fs, time::Instant};

fn graph(bytes: &[u8], format: &str) -> Graph {
    let quads: Vec<Quad> = if format == "jelly" {
        decode_jelly(
            bytes,
            JellyLimits::default()
                .with_nodes(10_000_000)
                .with_parsed_bytes(512 << 20),
            "input",
        )
        .unwrap()
        .quads
    } else {
        let fmt = match format {
            "nt" => RdfFormat::NTriples,
            "ttl" => RdfFormat::Turtle,
            _ => panic!("format"),
        };
        RdfParser::from_format(fmt)
            .for_slice(bytes)
            .map(Result::unwrap)
            .collect()
    };
    quads.into_iter().map(oxrdf::Triple::from).collect()
}

fn main() {
    let args: Vec<_> = env::args().collect();
    if args[1] == "prepare" {
        let input = fs::read(&args[2]).unwrap();
        let original = graph(&input, "nt");
        println!("statements {}", original.len());
        let quads: Vec<Quad> = original
            .iter()
            .map(|t| {
                Quad::new(
                    t.subject,
                    t.predicate,
                    t.object,
                    oxrdf::GraphName::DefaultGraph,
                )
            })
            .collect();
        for fmt in ["jelly", "nt", "ttl"] {
            let bytes = if fmt == "jelly" {
                encode_jelly(Physical::Triples, &quads).unwrap()
            } else {
                let mut output = Vec::new();
                let mut writer = RdfSerializer::from_format(if fmt == "nt" {
                    RdfFormat::NTriples
                } else {
                    RdfFormat::Turtle
                })
                .for_writer(&mut output);
                for quad in &quads {
                    writer.serialize_quad(quad).unwrap();
                }
                writer.finish().unwrap();
                output
            };
            assert_eq!(graph(&bytes, fmt), original, "{fmt} changed graph");
            println!("{fmt} bytes {}", bytes.len());
            fs::write(format!("{}.{}", args[3], fmt), bytes).unwrap();
        }
    } else {
        let bytes = fs::read(&args[3]).unwrap();
        let mut times = Vec::new();
        let runs = if args[1] == "cold" { 1 } else { 8 };
        for n in 0..runs {
            let start = Instant::now();
            let parsed = graph(&bytes, &args[2]);
            let elapsed = start.elapsed();
            println!(
                "run {n}: {:.6} seconds, {} statements",
                elapsed.as_secs_f64(),
                parsed.len()
            );
            if n > 0 {
                times.push(elapsed);
            }
        }
        if !times.is_empty() {
            times.sort();
            println!("median {:.6} seconds", times[3].as_secs_f64());
        }
    }
}
