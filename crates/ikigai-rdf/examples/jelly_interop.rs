//! The Rust side of the Jelly differential round trips (ledger #5056,
//! `tools/jelly-interop/README.md`). Not part of the crate: run by `tools/jelly-interop/run.sh`.
//!
//! Statements travel as JSON lines, one statement per line, `[s, p, o, g]`; `g` is `null` for
//! the default graph. A term is `{"t":"iri","v":…}`, `{"t":"bnode","v":…}`,
//! `{"t":"lit","v":…,"dt":…,"lang":…,"dir":…}` or `{"t":"triple","s":…,"p":…,"o":…}`.
//!
//! - `encode <in.jsonl> <out.jelly> <triples|quads> <frame_bytes>` writes a stream and prints one
//!   JSON object: the statements in each frame, as this encoder cut them.
//! - `decode <in.jelly> <out.jsonl>` splits the stream at its length prefixes, feeds the decoder
//!   one frame at a time, writes the statements, and prints the statements of each frame and how
//!   the stream ended (`finish`), or the refusal. It reads with the default limits.

use std::io::Write as _;

use ikigai_rdf::jelly::{JellyDecoder, JellyEncoder, JellyLimits, Physical};
use oxrdf::{
    BaseDirection, BlankNode, GraphName, Literal, NamedNode, NamedOrBlankNode, Quad, Term, Triple,
};
use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = match args.get(1).map(String::as_str) {
        Some("encode") if args.len() == 6 => encode(&args[2], &args[3], &args[4], &args[5]),
        Some("decode") if args.len() == 4 => decode(&args[2], &args[3]),
        _ => Err(
            "usage: jelly_interop encode <in.jsonl> <out.jelly> <triples|quads> \
                  <frame_bytes> | decode <in.jelly> <out.jsonl>"
                .to_string(),
        ),
    };
    match out {
        Ok(report) => println!("{report}"),
        Err(e) => {
            eprintln!("jelly_interop: {e}");
            std::process::exit(2);
        }
    }
}

fn encode(input: &str, output: &str, physical: &str, frame_bytes: &str) -> Result<Value, String> {
    let physical = match physical {
        "triples" => Physical::Triples,
        "quads" => Physical::Quads,
        other => return Err(format!("unknown physical type {other}")),
    };
    let frame_bytes: usize = frame_bytes
        .parse()
        .map_err(|e| format!("frame_bytes: {e}"))?;
    let text = std::fs::read_to_string(input).map_err(|e| format!("{input}: {e}"))?;
    let mut encoder = JellyEncoder::with_limits(
        physical,
        JellyLimits::default().with_frame_bytes(frame_bytes),
    );
    let mut bytes = Vec::new();
    let mut frames: Vec<usize> = Vec::new();
    let mut pending = 0usize;
    for (n, line) in text.lines().enumerate() {
        let value: Value = serde_json::from_str(line).map_err(|e| format!("line {n}: {e}"))?;
        let quad = quad_from_json(&value).map_err(|e| format!("line {n}: {e}"))?;
        let chunk = encoder
            .push(&quad)
            .map_err(|e| format!("statement {n}: {e}"))?;
        if !chunk.is_empty() {
            // A frame was completed before this statement went in: the statement opens the
            // next one.
            frames.extend(split_frames(&chunk)?.iter().map(|_| 0));
            if let Some(last) = frames.last_mut() {
                *last = pending;
            }
            pending = 0;
            bytes.extend(chunk);
        }
        pending += 1;
    }
    let tail = encoder.finish();
    frames.extend(split_frames(&tail)?.iter().map(|_| 0));
    if let Some(last) = frames.last_mut() {
        *last = pending;
    }
    bytes.extend(tail);
    std::fs::write(output, &bytes).map_err(|e| format!("{output}: {e}"))?;
    Ok(json!({"bytes": bytes.len(), "frames": frames}))
}

fn decode(input: &str, output: &str) -> Result<Value, String> {
    let bytes = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
    let mut decoder = JellyDecoder::new(JellyLimits::default(), "jelly");
    let mut out = std::fs::File::create(output).map_err(|e| format!("{output}: {e}"))?;
    let mut frames = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        // Feed exactly one frame (or what is left of a cut one) at a time.
        let end = frame_end(&bytes, at)
            .unwrap_or(bytes.len())
            .min(bytes.len());
        match decoder.feed(&bytes[at..end]) {
            Ok(quads) => {
                if end - at > 0 && frame_end(&bytes, at).is_some_and(|e| e <= bytes.len()) {
                    frames.push(quads.len());
                }
                for quad in &quads {
                    writeln!(out, "{}", quad_to_json(quad)).map_err(|e| e.to_string())?;
                }
            }
            Err(e) => return Ok(json!({"frames": frames, "refused": e.to_string()})),
        }
        at = end;
    }
    match decoder.finish() {
        Ok(position) => Ok(json!({"frames": frames, "end": format!("{position:?}")})),
        Err(e) => Ok(json!({"frames": frames, "refused": e.to_string()})),
    }
}

/// Where the frame starting at `at` ends, from its varint length prefix; `None` if the prefix
/// itself is cut.
fn frame_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut len: usize = 0;
    for (i, byte) in bytes[at..].iter().enumerate().take(10) {
        len |= usize::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Some(at + i + 1 + len);
        }
    }
    None
}

fn split_frames(bytes: &[u8]) -> Result<Vec<&[u8]>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let end = frame_end(bytes, at).ok_or("the encoder wrote a cut length prefix")?;
        out.push(&bytes[at..end]);
        at = end;
    }
    Ok(out)
}

fn str_field<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing {key} in {v}"))
}

fn term_from_json(v: &Value) -> Result<Term, String> {
    Ok(match str_field(v, "t")? {
        "iri" => NamedNode::new(str_field(v, "v")?)
            .map_err(|e| e.to_string())?
            .into(),
        "bnode" => BlankNode::new(str_field(v, "v")?)
            .map_err(|e| e.to_string())?
            .into(),
        "lit" => {
            let lex = str_field(v, "v")?;
            match (
                v.get("lang").and_then(Value::as_str),
                v.get("dir").and_then(Value::as_str),
            ) {
                (Some(lang), Some(dir)) => Literal::new_directional_language_tagged_literal(
                    lex,
                    lang,
                    if dir == "rtl" {
                        BaseDirection::Rtl
                    } else {
                        BaseDirection::Ltr
                    },
                )
                .map_err(|e| e.to_string())?,
                (Some(lang), None) => {
                    Literal::new_language_tagged_literal(lex, lang).map_err(|e| e.to_string())?
                }
                _ => match v.get("dt").and_then(Value::as_str) {
                    Some(dt) => Literal::new_typed_literal(
                        lex,
                        NamedNode::new(dt).map_err(|e| e.to_string())?,
                    ),
                    None => Literal::new_simple_literal(lex),
                },
            }
            .into()
        }
        "triple" => Triple::new(
            subject_from_json(&v["s"])?,
            predicate_from_json(&v["p"])?,
            term_from_json(&v["o"])?,
        )
        .into(),
        other => return Err(format!("unknown term type {other}")),
    })
}

fn subject_from_json(v: &Value) -> Result<NamedOrBlankNode, String> {
    match term_from_json(v)? {
        Term::NamedNode(n) => Ok(n.into()),
        Term::BlankNode(b) => Ok(b.into()),
        other => Err(format!("{other} cannot be a subject")),
    }
}

fn predicate_from_json(v: &Value) -> Result<NamedNode, String> {
    match term_from_json(v)? {
        Term::NamedNode(n) => Ok(n),
        other => Err(format!("{other} cannot be a predicate")),
    }
}

fn quad_from_json(v: &Value) -> Result<Quad, String> {
    let graph = match &v[3] {
        Value::Null => GraphName::DefaultGraph,
        g => match term_from_json(g)? {
            Term::NamedNode(n) => n.into(),
            Term::BlankNode(b) => b.into(),
            other => return Err(format!("{other} cannot name a graph")),
        },
    };
    Ok(Quad::new(
        subject_from_json(&v[0])?,
        predicate_from_json(&v[1])?,
        term_from_json(&v[2])?,
        graph,
    ))
}

fn term_to_json(term: &Term) -> Value {
    match term {
        Term::NamedNode(n) => json!({"t": "iri", "v": n.as_str()}),
        Term::BlankNode(b) => json!({"t": "bnode", "v": b.as_str()}),
        Term::Literal(l) => {
            let mut v = json!({"t": "lit", "v": l.value(), "dt": l.datatype().as_str()});
            if let Some(lang) = l.language() {
                v["lang"] = json!(lang);
            }
            if let Some(dir) = l.direction() {
                v["dir"] = json!(match dir {
                    BaseDirection::Ltr => "ltr",
                    BaseDirection::Rtl => "rtl",
                });
            }
            v
        }
        Term::Triple(t) => json!({
            "t": "triple",
            "s": term_to_json(&t.subject.clone().into()),
            "p": term_to_json(&t.predicate.clone().into()),
            "o": term_to_json(&t.object),
        }),
    }
}

fn quad_to_json(quad: &Quad) -> Value {
    let graph = match &quad.graph_name {
        GraphName::DefaultGraph => Value::Null,
        GraphName::NamedNode(n) => term_to_json(&n.clone().into()),
        GraphName::BlankNode(b) => term_to_json(&b.clone().into()),
    };
    json!([
        term_to_json(&quad.subject.clone().into()),
        term_to_json(&quad.predicate.clone().into()),
        term_to_json(&quad.object),
        graph
    ])
}
