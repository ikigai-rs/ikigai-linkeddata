//! A bounded codec for [Jelly-RDF 1.2](https://w3id.org/jelly/dev/specification/serialization)
//! (version tag 3, the column layout) over oxrdf, behind the opt-in `jelly` feature.
//!
//! Supported: delimited streams of physical type `TRIPLES` (a graph) and `QUADS` (a dataset),
//! stream type `FLAT`, in both directions ([`JellyDecoder`], [`decode_jelly`], [`JellyEncoder`],
//! [`encode_jelly`]). [`JellyMessageDecoder`] reads `MESSAGES` with explicit boundaries. RDF 1.2
//! triple terms and directional language strings are preserved when this crate's `rdf-12`
//! feature is on, and refused otherwise, never rewritten.
//!
//! Refused, each with a message that says so: version tags 1 and 2 (Jelly-RDF 1.0 and 1.1, the
//! row layout) and any tag other than 3; physical type `GRAPHS`; stream type `MESSAGES` in
//! the flat decoder and text face;
//! `generalized_statements`, `rdf_star` and `logical_type`. With `transrept`, hosts may opt in to
//! `ikigai_rdf::space_with_jelly`; the default `ikigai_rdf::space` does not advertise Jelly.
//!
//! # Bounds
//!
//! A refusal names its limit and says which setting to raise or what to do instead; a stream
//! that is refused returns nothing from the frame it failed in. Where a test measures it with a
//! counting allocator (`src/jelly/tests.rs`), a bound is checked before the memory it bounds is
//! reserved: the copies a dictionary reference makes of a name, datatype, language tag or label,
//! names inside triple terms, a huge row count, more run values than rows, a batch of many short
//! values (refused at [`TRIPLE_COST`](crate::TRIPLE_COST) a row before its values are built),
//! and the tables a stream's options declare (held only once used). Nesting is
//! checked before any recursion. The other bounds are checked when the value they bound is
//! read, which prost has already allocated within [`MAX_DECODED_FRAME_BYTES`].
//!
//! With the defaults a stream may hold 64 MiB of [`JellyLimits::parsed_bytes`], at 256 bytes per
//! statement and its names: 200,000 triples of short names are read and 300,000 refused (a test
//! says so), fewer with longer names. A literal may be at
//! most 1 MiB ([`MAX_LITERAL_BYTES`]). A host raises them with [`JellyLimits`]'s setters; a
//! larger literal raises the frame limit with it. The default writer stops near 512 KiB: it puts
//! one statement in at most half of [`JellyLimits::frame_bytes`], so to write a literal of up to
//! 1 MiB, raise `frame_bytes` (or `literal_bytes`, which raises it too) on both ends.
//!
//! | Limit | Bounds |
//! |---|---|
//! | [`MAX_FRAME_BYTES`] (or [`JellyLimits::frame_bytes`]) | the bytes of one frame, checked on its length prefix before it is read |
//! | [`MAX_LENGTH_PREFIX_BYTES`] | the varint of a length prefix; a longer or overflowing one is malformed |
//! | [`MAX_DECODED_FRAME_BYTES`] (or 16 times [`JellyLimits::frame_bytes`], if more) | what prost may allocate for one frame, estimated from its bytes before prost runs: each message at its Rust size, a string at its length, packed numbers at four bytes per byte |
//! | [`MAX_PROTOBUF_NESTING`] | protobuf message nesting, checked without recursion before prost runs |
//! | [`MAX_TURTLE_NESTING`](crate::MAX_TURTLE_NESTING) | nested triple terms, inside that same check |
//! | [`MAX_NAME_TABLE`], [`MAX_PREFIX_TABLE`], [`MAX_DATATYPE_TABLE`] | dictionary entries a stream may declare |
//! | [`MAX_DICTIONARY_BYTES`] | the bytes of every dictionary entry in force together |
//! | [`MAX_IRI_BYTES`], [`MAX_LITERAL_BYTES`] (or [`JellyLimits::literal_bytes`]) | one IRI (prefix and name together) and one literal's lexical form; the encoder refuses both too |
//! | [`MAX_ROW_COUNT`] | the statements of one batch, as the specification sets |
//! | [`DEFAULT_MAX_NODES`] (or [`JellyLimits::nodes`]) | the RDF terms produced, across frames, nested triple components, repeats and namespace declarations included, in checked arithmetic |
//! | [`ParsedBytes`](crate::ParsedBytes) with [`JellyLimits::parsed_bytes`] | what the decoded statements hold, and each copy of a name, datatype, tag or label before it is made; namespace declarations count too |
//!
//! # The end of a stream
//!
//! The decoder knows whether it stopped at a frame boundary or inside a frame
//! ([`JellyDecoder::position`]); [`JellyDecoder::finish`] refuses a stream cut inside one. It
//! cannot know whether more frames were meant to follow: a stream cut exactly between two frames
//! looks like one that ended there. **The transport must say so**: a host that carries Jelly
//! ends a failed stream with an error (ikigai-web leaves out the final chunk of a failed chunked
//! answer; the wire leaves out `END`), and a consumer that needs all or nothing keeps what it
//! decoded until the transport has ended cleanly. [`decode_jelly`] decodes a whole body that way:
//! it answers every statement or none.
//!
//! # Blank nodes
//!
//! Jelly carries blank nodes as labels, and this codec keeps them: encoding writes each blank
//! node's label, and decoding gives back a blank node with that label. Nothing is skolemized,
//! because the format represents blank nodes and the graph is the caller's own. A label that is
//! not a valid blank node identifier is refused.
//!
//! # One term codec for three formats
//!
//! The dictionaries, terms and columns are in one private module, `terms`, which the Jelly-SPARQL
//! and Jelly-Patch codecs of this crate are to reuse rather than copy: see that module.

#[cfg(feature = "transrept")]
pub mod body;
mod messages;
/// The Jelly-RDF schema as prost generated it, unedited (see `jelly-proto/SOURCE.md`). Private:
/// no prost type is part of this crate's interface.
#[allow(
    clippy::all,
    clippy::pedantic,
    dead_code,
    reason = "generated code, committed unedited so a regeneration compares byte for byte"
)]
mod proto;
mod rdf;
mod terms;
#[cfg(test)]
mod tests;
mod wire;

pub use messages::{JellyMessageDecoder, MessageEvent};
pub use rdf::{
    decode_jelly, encode_jelly, JellyDataset, JellyDecoder, JellyEncoder, Physical, Position,
};
pub use wire::MAX_LENGTH_PREFIX_BYTES;

/// The largest frame accepted by default, and the largest [`JellyEncoder`] writes: 1 MiB, the
/// design note's proposal. A host may choose another in [`JellyLimits::frame_bytes`].
pub const MAX_FRAME_BYTES: usize = 1 << 20;

/// The most prost may allocate while it decodes one frame: 16 MiB. It is estimated from the
/// frame's bytes before prost runs (each message it would build at its Rust size, each string at
/// its length), so a frame of many small messages is refused before they exist.
pub const MAX_DECODED_FRAME_BYTES: usize = 16 << 20;

/// The deepest protobuf message nesting accepted: a frame, its batch, a column, then up to
/// [`MAX_TURTLE_NESTING`](crate::MAX_TURTLE_NESTING) triple terms, then an IRI or literal.
///
/// It is never the first limit a stream meets: a message nested this deep in the schema is a
/// triple term past [`MAX_TURTLE_NESTING`](crate::MAX_TURTLE_NESTING), which is refused first,
/// and a message the schema does not nest is skipped as bytes. It stays as a second guard for
/// the walk itself.
pub const MAX_PROTOBUF_NESTING: usize = 3 + crate::MAX_TURTLE_NESTING + 1;

/// The largest name table a stream may declare: 16,384 entries, the specification's default.
pub const MAX_NAME_TABLE: u32 = 16_384;

/// The largest prefix table a stream may declare: 4,096 entries.
pub const MAX_PREFIX_TABLE: u32 = 4_096;

/// The largest datatype table a stream may declare: 256 entries.
pub const MAX_DATATYPE_TABLE: u32 = 256;

/// The most bytes every dictionary entry in force may hold together: 8 MiB. An entry replaced
/// stops counting.
pub const MAX_DICTIONARY_BYTES: usize = 8 << 20;

/// The longest IRI, its prefix and name together: 64 KiB. Checked before the two are joined.
pub const MAX_IRI_BYTES: usize = 64 << 10;

/// The longest lexical form of a literal accepted by default: 1 MiB. A host may choose another
/// in [`JellyLimits::literal_bytes`]. The default writer stops near 512 KiB, because one
/// statement may fill at most half of [`JellyLimits::frame_bytes`]; raise that setting on both
/// ends to write longer literals.
pub const MAX_LITERAL_BYTES: usize = 1 << 20;

/// The most statements one batch may declare: 2^27 - 1, as the specification sets.
pub const MAX_ROW_COUNT: u32 = (1 << 27) - 1;

/// The most RDF terms one stream may produce by default: 1,000,000, the design note's proposal.
pub const DEFAULT_MAX_NODES: u64 = 1_000_000;

/// The limits a host chooses for one stream. The rest are the constants above.
///
/// ```
/// # use ikigai_rdf::jelly::JellyLimits;
/// let limits = JellyLimits::default().with_literal_bytes(5 << 20);
/// assert!(limits.frame_bytes > 5 << 20);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct JellyLimits {
    /// The largest frame, in bytes. Default [`MAX_FRAME_BYTES`].
    pub frame_bytes: usize,
    /// The most RDF terms the stream may produce, counted across frames. Default
    /// [`DEFAULT_MAX_NODES`].
    pub nodes: u64,
    /// The most bytes the decoded statements may hold, counted by
    /// [`ParsedBytes`](crate::ParsedBytes). Default
    /// [`DEFAULT_MAX_PARSED_BYTES`](crate::DEFAULT_MAX_PARSED_BYTES).
    pub parsed_bytes: usize,
    /// The longest lexical form of a literal. Default [`MAX_LITERAL_BYTES`].
    pub literal_bytes: usize,
    /// Estimated memory for distinct blank node labels in the text body encoder.
    /// Defaults to [`crate::DEFAULT_MAX_PARSED_BYTES`].
    pub blank_node_bytes: usize,
}

impl JellyLimits {
    /// The largest frame. A frame smaller than a literal allowed cannot carry that literal.
    #[must_use]
    pub fn with_frame_bytes(mut self, bytes: usize) -> Self {
        self.frame_bytes = bytes;
        self
    }

    /// The most RDF terms the stream may produce.
    #[must_use]
    pub fn with_nodes(mut self, nodes: u64) -> Self {
        self.nodes = nodes;
        self
    }

    /// The most bytes the decoded statements may hold.
    #[must_use]
    pub fn with_parsed_bytes(mut self, bytes: usize) -> Self {
        self.parsed_bytes = bytes;
        self
    }

    /// Limit the text body encoder's blank node label maps.
    #[must_use]
    pub fn with_blank_node_bytes(mut self, bytes: usize) -> Self {
        self.blank_node_bytes = bytes;
        self
    }

    /// The longest literal. The frame follows: when a statement with a literal this long would
    /// not fit in [`JellyLimits::frame_bytes`], the frame limit is raised to carry it.
    #[must_use]
    pub fn with_literal_bytes(mut self, bytes: usize) -> Self {
        self.literal_bytes = bytes;
        self.frame_bytes = self.frame_bytes.max(frame_for_literal(bytes));
        self
    }

    /// What prost may allocate for one frame: [`MAX_DECODED_FRAME_BYTES`], or more for a host
    /// that chose larger frames.
    pub(crate) fn decoded_frame_bytes(&self) -> usize {
        MAX_DECODED_FRAME_BYTES.max(self.frame_bytes.saturating_mul(16))
    }
}

/// The frame that carries one statement with a literal of `bytes`: the encoder spends at most
/// half a frame on one statement, and the rest of the statement is at most three IRIs.
fn frame_for_literal(bytes: usize) -> usize {
    bytes.saturating_add(4 * MAX_IRI_BYTES).saturating_mul(2)
}

impl Default for JellyLimits {
    fn default() -> Self {
        JellyLimits {
            frame_bytes: MAX_FRAME_BYTES,
            nodes: DEFAULT_MAX_NODES,
            parsed_bytes: crate::DEFAULT_MAX_PARSED_BYTES,
            literal_bytes: MAX_LITERAL_BYTES,
            blank_node_bytes: crate::DEFAULT_MAX_PARSED_BYTES,
        }
    }
}

use ikigai_core::Error;

/// Malformed input: the argument `arg` is not a valid Jelly stream.
pub(crate) fn malformed(arg: &str, why: impl std::fmt::Display) -> Error {
    Error::InvalidArgument {
        name: arg.to_string(),
        detail: format!("this is not a valid Jelly-RDF 1.2 stream: {why}"),
    }
}

/// A bound passed: `what` names the limit and says how to proceed.
pub(crate) fn over(what: impl std::fmt::Display) -> Error {
    Error::OverBudget {
        detail: format!("this Jelly stream {what}"),
    }
}

/// A valid stream this codec does not support.
pub(crate) fn unsupported(what: impl std::fmt::Display) -> Error {
    Error::Unsupported {
        verb: None,
        detail: format!("this Jelly stream {what}"),
    }
}

#[cfg(test)]
mod source {
    #[test]
    fn generated_code_names_its_source() {
        let generated = include_str!("proto.rs");
        assert!(generated.starts_with(
            "// @generated by tools/jelly-gen (prost-build 0.14.1, protox 0.9.0) from\n\
             // jelly-proto/rdf.proto (jelly-protobuf 9cf75ffba64d8e7001d0a4e962e83f38942a55eb)."
        ));
        let source = include_str!("../../jelly-proto/SOURCE.md");
        assert!(source.contains("9cf75ffba64d8e7001d0a4e962e83f38942a55eb"));
        let license = include_str!("../../jelly-proto/LICENSE");
        assert!(license.contains("Apache License"));
    }
}
