//! Fallible, replay-preserving byte bodies for Jelly-RDF conversions.
//!
//! The host must convey an error item as
//! abnormal transport termination. A cut between complete frames is indistinguishable from a
//! clean end using the Jelly bytes alone. Decoded output remains provisional until clean EOF.
//! The decoder counts its limits across the whole stream, even though it yields incrementally;
//! callers must choose [`JellyLimits`] large enough for the expected export.

use super::{JellyDecoder, JellyEncoder, JellyLimits, Physical};
use crate::{
    held::TurtleNames, turtle_family::TurtleFamilyParser, BlankNodeLabels, DEFAULT_MAX_PARSED_BYTES,
};
use futures_util::StreamExt;
use ikigai_core::{Body, ByteStream, Bytes, Error, Replay};
use oxrdfio::{RdfFormat, RdfSerializer};
use std::sync::Arc;

const CHUNK: usize = 8192;

/// Text syntax to write when decoding a Jelly body.
#[derive(Clone, Copy, Debug)]
pub enum TextTarget {
    /// A single graph. Named graphs are refused; use [`TextTarget::NQuads`] for a dataset.
    Turtle,
    /// A dataset, including named graphs.
    NQuads,
    /// A dataset written as TriG, including named graphs.
    TriG,
}

#[derive(Clone)]
enum Conversion {
    Encode(Physical, JellyLimits, Option<String>, &'static str),
    Decode(TextTarget, JellyLimits, &'static str),
}

struct ConvertedReplay {
    input: Arc<dyn Replay>,
    conversion: Conversion,
}

impl Replay for ConvertedReplay {
    fn open(&self) -> ByteStream {
        convert(self.input.open(), self.conversion.clone())
    }

    fn resident_bytes(&self) -> Option<u64> {
        self.input.resident_bytes()
    }
}

fn body(input: Body, conversion: Conversion) -> Body {
    match input {
        Body::Replay(input) => Body::replay(ConvertedReplay { input, conversion }),
        Body::Bytes(bytes) => Body::replay(ConvertedReplay {
            input: Arc::new(BytesReplay(bytes)),
            conversion,
        }),
        Body::Once(input) => Body::Once(convert(input, conversion)),
    }
}

struct BytesReplay(Bytes);
impl Replay for BytesReplay {
    fn open(&self) -> ByteStream {
        let bytes = self.0.clone();
        Box::pin(futures_util::stream::once(async move { Ok(bytes) }))
    }

    fn resident_bytes(&self) -> Option<u64> {
        Some(self.0.len() as u64)
    }
}

/// Convert a Turtle-family byte body to delimited Jelly. A stable input remains replayable;
/// a one-shot input remains one-shot. Parser errors and upstream errors end the output as errors.
/// Choose `Quads` for N-Quads or TriG; `Triples` refuses a named graph. The encoder refuses
/// more than [`DEFAULT_MAX_PARSED_BYTES`] of input without a completed statement, and the same
/// budget for an estimate of blank-node labels counting every occurrence, including repeats.
pub fn encode_body(input: Body, physical: Physical, limits: JellyLimits) -> Body {
    encode_body_from(input, physical, limits, None, "content")
}

/// Decode delimited Jelly into Turtle, TriG or N-Quads, preserving replayability and errors.
/// The caller must consume until clean EOF and discard provisional output on failure when it
/// needs an all-or-nothing result. Default total limits apply across frames; see [`JellyLimits`].
pub fn decode_body(input: Body, target: TextTarget, limits: JellyLimits) -> Body {
    decode_body_from(input, target, limits, "content")
}

pub(crate) fn encode_body_from(
    input: Body,
    physical: Physical,
    limits: JellyLimits,
    base: Option<String>,
    arg: &'static str,
) -> Body {
    body(input, Conversion::Encode(physical, limits, base, arg))
}

pub(crate) fn decode_body_from(
    input: Body,
    target: TextTarget,
    limits: JellyLimits,
    arg: &'static str,
) -> Body {
    body(input, Conversion::Decode(target, limits, arg))
}

fn convert(input: ByteStream, conversion: Conversion) -> ByteStream {
    match conversion {
        Conversion::Encode(physical, limits, base, arg) => {
            encode(input, physical, limits, base, arg)
        }
        Conversion::Decode(target, limits, arg) => decode(input, target, limits, arg),
    }
}

struct EncoderState {
    input: ByteStream,
    chunk: Bytes,
    parser: TurtleFamilyParser,
    scan: TurtleNames<'static>,
    labels: BlankNodeLabels,
    encoder: Option<JellyEncoder>,
    ended: bool,
    pending: usize,
    blank_node_bytes: usize,
    arg: &'static str,
    physical: Physical,
}

fn encode(
    input: ByteStream,
    physical: Physical,
    limits: JellyLimits,
    base: Option<String>,
    arg: &'static str,
) -> ByteStream {
    let parser = match TurtleFamilyParser::new(base.as_deref()) {
        Ok(parser) => parser,
        Err(error) => return Box::pin(futures_util::stream::once(async { Err(error) })),
    };
    let state = EncoderState {
        input,
        chunk: Bytes::new(),
        parser,
        scan: TurtleNames::new(base.as_deref(), DEFAULT_MAX_PARSED_BYTES, arg),
        labels: BlankNodeLabels::new(),
        encoder: Some(JellyEncoder::with_limits(physical, limits)),
        ended: false,
        pending: 0,
        blank_node_bytes: 0,
        arg,
        physical,
    };
    Box::pin(futures_util::stream::try_unfold(
        state,
        |mut state| async move {
            loop {
                if state.encoder.is_none() {
                    return Ok(None);
                }
                let quads = state.parser.drain()?;
                if !quads.is_empty() {
                    state.pending = 0;
                    let mut out = Vec::new();
                    for quad in quads {
                        if state.physical == Physical::Triples
                            && !quad.graph_name.is_default_graph()
                        {
                            return Err(Error::InvalidArgument { name: state.arg.into(), detail: "a Jelly triples stream cannot contain a named graph; choose Physical::Quads or set from=application/n-quads".into() });
                        }
                        state.blank_node_bytes =
                            state.blank_node_bytes.saturating_add(blank_cost(&quad));
                        if state.blank_node_bytes > DEFAULT_MAX_PARSED_BYTES {
                            return Err(Error::OverBudget { detail: format!(
                                "{} has more than {DEFAULT_MAX_PARSED_BYTES} estimated bytes of blank node labels (DEFAULT_MAX_PARSED_BYTES), counting repeated occurrences. Split the document or use named nodes", state.arg
                            ) });
                        }
                        out.extend(
                            state
                                .encoder
                                .as_mut()
                                .expect("encoder")
                                .push(&state.labels.quad(quad))?,
                        );
                    }
                    if !out.is_empty() {
                        return Ok(Some((Bytes::from(out), state)));
                    }
                    continue;
                }
                if state.ended {
                    let out = state.encoder.take().expect("encoder").finish();
                    return Ok(Some((Bytes::from(out), state)));
                }
                if state.chunk.is_empty() {
                    match state.input.next().await {
                        Some(chunk) => state.chunk = chunk?,
                        None => {
                            state.parser.end();
                            state.ended = true;
                            continue;
                        }
                    }
                }
                let size = state.chunk.len().min(CHUNK);
                let chunk = state.chunk.split_to(size);
                state.pending = state.pending.saturating_add(chunk.len());
                if state.pending > DEFAULT_MAX_PARSED_BYTES {
                    return Err(Error::OverBudget { detail: format!(
                        "{} has more than {DEFAULT_MAX_PARSED_BYTES} input bytes without a completed RDF statement (DEFAULT_MAX_PARSED_BYTES). Shorten the statement or split the document", state.arg
                    ) });
                }
                state.scan.feed(&chunk)?;
                state.parser.extend_from_slice(&chunk);
            }
        },
    ))
}

// Each occurrence is charged, even if it repeats a label already in the relabeler. This
// conservative count bounds the relabeler's two maps without retaining a third set of labels.
fn blank_cost(quad: &oxrdf::Quad) -> usize {
    fn node(node: &oxrdf::BlankNode) -> usize {
        512usize.saturating_add(node.as_str().len().saturating_mul(4))
    }
    fn subject(subject: &oxrdf::NamedOrBlankNode) -> usize {
        match subject {
            oxrdf::NamedOrBlankNode::BlankNode(b) => node(b),
            _ => 0,
        }
    }
    fn object(term: &oxrdf::Term) -> usize {
        match term {
            oxrdf::Term::BlankNode(b) => node(b),
            #[cfg(feature = "rdf-12")]
            oxrdf::Term::Triple(t) => subject(&t.subject).saturating_add(object(&t.object)),
            _ => 0,
        }
    }
    let graph = match &quad.graph_name {
        oxrdf::GraphName::BlankNode(b) => node(b),
        _ => 0,
    };
    subject(&quad.subject)
        .saturating_add(object(&quad.object))
        .saturating_add(graph)
}

struct DecoderState {
    input: ByteStream,
    chunk: Bytes,
    decoder: Option<JellyDecoder>,
    target: TextTarget,
    arg: &'static str,
}

fn decode(
    input: ByteStream,
    target: TextTarget,
    limits: JellyLimits,
    arg: &'static str,
) -> ByteStream {
    let state = DecoderState {
        input,
        chunk: Bytes::new(),
        decoder: Some(JellyDecoder::new(limits, arg)),
        target,
        arg,
    };
    Box::pin(futures_util::stream::try_unfold(
        state,
        |mut state| async move {
            loop {
                if state.chunk.is_empty() {
                    match state.input.next().await {
                        Some(chunk) => state.chunk = chunk?,
                        None => {
                            state.decoder.take().expect("decoder").finish()?;
                            return Ok(None);
                        }
                    }
                }
                let size = state.chunk.len().min(CHUNK);
                let quads = state
                    .decoder
                    .as_mut()
                    .expect("decoder")
                    .feed(&state.chunk.split_to(size))?;
                if quads.is_empty() {
                    continue;
                }
                let format = match state.target {
                    TextTarget::Turtle => RdfFormat::Turtle,
                    TextTarget::NQuads => RdfFormat::NQuads,
                    TextTarget::TriG => RdfFormat::TriG,
                };
                let mut out = Vec::new();
                let mut serializer = RdfSerializer::from_format(format).for_writer(&mut out);
                for quad in quads {
                    if matches!(state.target, TextTarget::Turtle)
                        && !quad.graph_name.is_default_graph()
                    {
                        return Err(Error::InvalidArgument { name: state.arg.into(), detail: "the Jelly dataset contains named graphs, which Turtle cannot represent; choose application/trig or application/n-quads".into() });
                    }
                    serializer
                        .serialize_quad(&quad)
                        .map_err(|e| Error::Endpoint(format!("RDF serialize error in {}: {e}. Choose compatible RDF terms or another format", state.arg)))?;
                }
                serializer
                    .finish()
                    .map_err(|e| Error::Endpoint(format!("RDF serialize error in {}: {e}. Choose compatible RDF terms or another format", state.arg)))?;
                return Ok(Some((Bytes::from(out), state)));
            }
        },
    ))
}
