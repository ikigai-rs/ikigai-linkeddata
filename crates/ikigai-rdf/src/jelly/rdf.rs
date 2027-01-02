//! Jelly-RDF 1.2 flat streams of triples and quads, over [`super::terms`].

use super::proto::{
    rdf_stream_row, PhysicalStreamType, RdfColumnBatch, RdfStreamFrame, RdfStreamOptions,
    RdfStreamRow, RdfStreamType, RdfVersion,
};
use super::terms::{
    check_encodable, decode_column, names_in, parsed_over, table_bytes, Budget, ColumnEncoder,
    Dictionaries, DictionaryEncoder, Sink, Table,
};
use super::wire::{preflight_frame, FrameReader};
use super::{malformed, over, unsupported, JellyLimits, MAX_DICTIONARY_BYTES, MAX_ROW_COUNT};
use crate::ParsedBytes;
use ikigai_core::Result;
#[cfg(feature = "rdf-12")]
use oxrdf::NamedOrBlankNode;
use oxrdf::{GraphNameRef, Quad, QuadRef, Term, TermRef};
use prost::Message;

/// The version tag of Jelly-RDF 1.2, the only one supported.
const VERSION: u32 = 3;

/// The physical type of a stream: a graph or a dataset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Physical {
    /// `PHYSICAL_STREAM_TYPE_TRIPLES`: statements of one graph.
    Triples,
    /// `PHYSICAL_STREAM_TYPE_QUADS`: statements with their graph names.
    Quads,
}

impl Physical {
    fn wire(self) -> PhysicalStreamType {
        match self {
            Physical::Triples => PhysicalStreamType::Triples,
            Physical::Quads => PhysicalStreamType::Quads,
        }
    }
}

/// Where a decoder stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Position {
    /// Between frames: the stream may have ended here, or been cut here. Only the transport
    /// can tell which.
    AtFrameBoundary,
    /// Inside a frame: the stream was cut. `missing` is how many bytes of the frame are still
    /// to come, when its length prefix was complete.
    InsideFrame {
        /// The frame bytes still missing, if known.
        missing: Option<usize>,
    },
    /// The decoder refused the stream, and reads no more of it.
    Refused,
}

/// What [`decode_jelly`] answers: every statement of a stream.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct JellyDataset {
    /// Whether the stream was a graph or a dataset; `None` for a stream with no frames or only
    /// empty ones, which the specification reads as an empty graph.
    pub physical: Option<Physical>,
    /// The statements, in stream order. In a `TRIPLES` stream every graph name is the default
    /// graph.
    pub quads: Vec<Quad>,
}

#[derive(Debug)]
struct Stream {
    physical: Physical,
    dict: Dictionaries,
}

/// An incremental decoder of one delimited Jelly-RDF 1.2 stream.
///
/// Feed it the stream's bytes in chunks of any size; it answers the statements of each frame
/// once that frame is complete and valid, never part of one. Statements answered from earlier
/// frames are provisional: a later frame may still fail. Once it has failed it refuses
/// everything after, and [`JellyDecoder::position`] says [`Position::Refused`]. Dropping it
/// cancels the stream.
///
/// One call to [`JellyDecoder::feed`] answers all or nothing: when a chunk completes a good
/// frame and then a bad one, the refusal is answered and the good frame's statements are lost
/// with it. A caller that wants each good frame's statements feeds one frame's bytes at a time.
#[derive(Debug)]
#[non_exhaustive]
pub struct JellyDecoder {
    limits: JellyLimits,
    arg: String,
    reader: FrameReader,
    stream: Option<Stream>,
    budget: Budget,
    held: ParsedBytes,
    frames: u64,
    failed: bool,
}

impl JellyDecoder {
    /// A decoder with these limits; refusals name the argument `arg`.
    pub fn new(limits: JellyLimits, arg: &str) -> Self {
        JellyDecoder {
            limits,
            arg: arg.to_string(),
            reader: FrameReader::default(),
            stream: None,
            budget: Budget::new(limits.nodes),
            held: ParsedBytes::new(limits.parsed_bytes),
            frames: 0,
            failed: false,
        }
    }

    /// The stream's physical type, once its options are read.
    pub fn physical(&self) -> Option<Physical> {
        self.stream.as_ref().map(|s| s.physical)
    }

    /// The complete frames read so far.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The RDF terms produced so far.
    pub fn nodes(&self) -> u64 {
        self.budget.used()
    }

    /// Where the decoder stands: between frames, inside one, or refused.
    pub fn position(&self) -> Position {
        if self.failed {
            Position::Refused
        } else if self.reader.at_boundary() {
            Position::AtFrameBoundary
        } else {
            Position::InsideFrame {
                missing: self.reader.missing(),
            }
        }
    }

    /// Read the next chunk, and answer the statements of the frames it completes.
    ///
    /// # Errors
    ///
    /// The first refusal of any frame, naming its limit or reason; every call after it is
    /// refused too.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<Quad>> {
        if self.failed {
            return Err(malformed(
                &self.arg,
                "the decoder already refused this stream; start a new one",
            ));
        }
        let mut out = Vec::new();
        let cap = self.limits.frame_bytes;
        let arg = self.arg.clone();
        let mut reader = std::mem::take(&mut self.reader);
        let result = reader.feed(chunk, cap, &arg, |frame| {
            let quads = self.frame(frame)?;
            out.extend(quads);
            Ok(())
        });
        self.reader = reader;
        match result {
            Ok(()) => Ok(out),
            Err(e) => {
                self.failed = true;
                Err(e)
            }
        }
    }

    /// End the stream, refusing one cut inside a frame. An `Ok` says the bytes ended between
    /// frames; whether the stream was meant to end there is for the transport to say.
    ///
    /// # Errors
    ///
    /// `Error::InvalidArgument` when the stream ends inside a frame or after a refusal.
    pub fn finish(self) -> Result<Position> {
        if self.failed {
            return Err(malformed(
                &self.arg,
                "the decoder already refused this stream",
            ));
        }
        match self.position() {
            Position::AtFrameBoundary => Ok(Position::AtFrameBoundary),
            Position::Refused => unreachable!("a refused decoder answered above"),
            Position::InsideFrame { missing } => Err(malformed(
                &self.arg,
                match missing {
                    Some(n) => format!("it ends inside a frame, {n} bytes short: it was cut off"),
                    None => "it ends inside a frame's length prefix: it was cut off".to_string(),
                },
            )),
        }
    }

    fn frame(&mut self, bytes: &[u8]) -> Result<Vec<Quad>> {
        let arg = &self.arg.clone();
        preflight_frame(bytes, self.limits.decoded_frame_bytes(), arg)?;
        let frame = RdfStreamFrame::decode(bytes)
            .map_err(|e| malformed(arg, format!("a frame is not valid protobuf: {e}")))?;
        self.frames += 1;
        if frame.rows.len() > 1 {
            return Err(malformed(
                arg,
                format!("a frame has {} rows", frame.rows.len()),
            ));
        }
        if let Some(RdfStreamRow { row }) = frame.rows.into_iter().next() {
            match row {
                Some(rdf_stream_row::Row::Options(options)) => self.options(options)?,
                Some(_) => unreachable!("preflight_frame refuses every other row"),
                None => {}
            }
        }
        let Some(batch) = frame.columns else {
            return Ok(Vec::new());
        };
        let Some(stream) = self.stream.as_mut() else {
            return Err(malformed(
                arg,
                "a column batch comes before any stream options",
            ));
        };
        batch_quads(
            stream,
            batch,
            &mut self.budget,
            &mut self.held,
            self.limits.literal_bytes,
            arg,
        )
    }

    fn options(&mut self, o: RdfStreamOptions) -> Result<()> {
        let arg = self.arg.as_str();
        match o.version {
            0 => return Err(malformed(arg, "its version tag is 0")),
            1 | 2 => {
                return Err(unsupported(format!(
                    "has version tag {} (Jelly-RDF 1.{}, the row layout). Only version tag 3 \
                     (Jelly-RDF 1.2) is supported: convert the stream with a Jelly 1.2 writer",
                    o.version,
                    o.version - 1
                )))
            }
            VERSION => {}
            v => {
                return Err(unsupported(format!(
                    "has version tag {v}. Only version tag 3 (Jelly-RDF 1.2) is supported"
                )))
            }
        }
        for (set, name) in [
            (o.generalized_statements, "generalized_statements"),
            (o.rdf_star, "rdf_star"),
            (o.logical_type != 0, "logical_type"),
        ] {
            if set {
                return Err(malformed(
                    arg,
                    format!("{name} is set, but it is used only in Jelly-RDF 1.0 and 1.1"),
                ));
            }
        }
        let physical = match PhysicalStreamType::try_from(o.physical_type) {
            Ok(PhysicalStreamType::Triples) => Physical::Triples,
            Ok(PhysicalStreamType::Quads) => Physical::Quads,
            Ok(PhysicalStreamType::Unspecified) => {
                return Err(malformed(arg, "its physical_type is unspecified"))
            }
            Ok(PhysicalStreamType::Graphs) => {
                return Err(malformed(
                    arg,
                    "its physical_type is GRAPHS, which is used only in Jelly-RDF 1.0 and 1.1",
                ))
            }
            Err(_) => {
                return Err(malformed(
                    arg,
                    format!("unknown physical_type {}", o.physical_type),
                ))
            }
        };
        match RdfStreamType::try_from(o.stream_type) {
            Ok(RdfStreamType::Flat) => {}
            Ok(RdfStreamType::Messages) => {
                return Err(unsupported(
                    "is a MESSAGES stream. Only FLAT streams are supported yet: RDF message \
                     boundaries need a message-aware reader, which is not built",
                ))
            }
            Err(_) => {
                return Err(malformed(
                    arg,
                    format!("unknown stream_type {}", o.stream_type),
                ))
            }
        }
        if RdfVersion::try_from(o.rdf_version).is_err() {
            return Err(malformed(
                arg,
                format!("unknown rdf_version {}", o.rdf_version),
            ));
        }
        if let Some(stream) = &self.stream {
            if stream.physical != physical {
                return Err(malformed(
                    arg,
                    "restated stream options change the physical_type of the stream",
                ));
            }
        }
        // Restated options empty the lookups.
        let dict = Dictionaries::new(
            o.max_name_table_size,
            o.max_prefix_table_size,
            o.max_datatype_table_size,
            arg,
        )?;
        self.stream = Some(Stream { physical, dict });
        Ok(())
    }
}

fn batch_quads(
    stream: &mut Stream,
    mut b: RdfColumnBatch,
    budget: &mut Budget,
    held: &mut ParsedBytes,
    literal_bytes: usize,
    arg: &str,
) -> Result<Vec<Quad>> {
    let n = b.row_count;
    if n > MAX_ROW_COUNT {
        return Err(malformed(
            arg,
            format!("row_count {n} is larger than 2^27 - 1 (MAX_ROW_COUNT)"),
        ));
    }
    // Each row is counted at this price when its statement is built. Refuse a batch that cannot
    // fit before its values are, so many short values hold no more than the limit.
    if held
        .bytes()
        .saturating_add((n as usize).saturating_mul(crate::TRIPLE_COST))
        > held.max()
    {
        budget.take(u64::from(n))?;
        return Err(parsed_over(held.max()));
    }
    stream.dict.apply(Table::Names, &mut b.names, arg)?;
    stream.dict.apply(Table::Prefixes, &mut b.prefixes, arg)?;
    stream.dict.apply(Table::Datatypes, &mut b.datatypes, arg)?;
    // Namespace declarations are cosmetic: their IRIs are checked, then dropped. Each is counted
    // as a term and its bytes as held, before its IRI is joined, so many of them are refused
    // rather than checked one by one without end.
    let (mut prefix, mut name) = (0u32, 0u32);
    let mut declared = Sink::new(held, literal_bytes);
    for ns in &b.namespaces {
        budget.take(1)?;
        declared.hold(ns.name.len())?;
        let iri = ns.value.unwrap_or_default();
        prefix = if iri.prefix_id == 0 {
            prefix
        } else {
            iri.prefix_id
        };
        name = if iri.name_id == 0 {
            name.saturating_add(1)
        } else {
            iri.name_id
        };
        stream.dict.iri(prefix, name, &mut declared, arg)?;
    }
    if !b.message_lengths.is_empty() {
        return Err(malformed(arg, "a FLAT stream has message_lengths"));
    }
    if stream.physical == Physical::Triples && b.graphs.is_some() {
        return Err(malformed(
            arg,
            "a stream of physical type TRIPLES has a graphs column",
        ));
    }
    let mut sink = Sink::new(held, literal_bytes);
    let mut column = |c: Option<super::proto::RdfColumn>, name: &str, n: u32| {
        let c = c.unwrap_or_default();
        if n > 0
            && c.layouts.is_empty()
            && c.name_ids.is_empty()
            && c.lex_values.is_empty()
            && c.bnodes.is_empty()
            && c.triple_terms.is_empty()
            && name != "graphs"
        {
            return Err(malformed(
                arg,
                format!("an unbound cell in the {name} column"),
            ));
        }
        decode_column(c, n, &stream.dict, budget, &mut sink, arg)
    };
    let subjects = column(b.subjects.take(), "subjects", n)?;
    let predicates = column(b.predicates.take(), "predicates", n)?;
    let objects = column(b.objects.take(), "objects", n)?;
    let graphs = match b.graphs.take() {
        Some(g) => Some(column(Some(g), "graphs", n)?),
        None => None,
    };
    // The run values are dropped with this function; what they held stops counting then.
    let values = sink.counted();
    let n = n as usize;
    let mut quads = Vec::new();
    for i in 0..n {
        let subject = match cell(&subjects, i, "subjects", arg)?.as_ref() {
            TermRef::NamedNode(node) => oxrdf::NamedOrBlankNodeRef::NamedNode(node),
            TermRef::BlankNode(node) => oxrdf::NamedOrBlankNodeRef::BlankNode(node),
            other => return Err(misplaced(other, "subjects", arg)),
        };
        let predicate = match cell(&predicates, i, "predicates", arg)?.as_ref() {
            TermRef::NamedNode(node) => node,
            other => return Err(misplaced(other, "predicates", arg)),
        };
        let object = cell(&objects, i, "objects", arg)?.as_ref();
        let graph_name = match graphs
            .as_ref()
            .and_then(|g| g.cells[i].map(|v| &g.values[v as usize]))
        {
            None => GraphNameRef::DefaultGraph,
            Some(Term::NamedNode(node)) => GraphNameRef::NamedNode(node.as_ref()),
            Some(Term::BlankNode(node)) => GraphNameRef::BlankNode(node.as_ref()),
            Some(other) => return Err(misplaced(other.as_ref(), "graphs", arg)),
        };
        let quad = QuadRef::new(subject, predicate, object, graph_name);
        // Counted before it is copied out: each name in full, however often a reference repeats it.
        held.add_quad(quad).map_err(|_| parsed_over(held.max()))?;
        if quads.capacity() == quads.len() {
            quads.reserve(quads.len().max(16).min(n - i));
        }
        quads.push(quad.into_owned());
    }
    held.release(values);
    Ok(quads)
}

fn cell<'c>(c: &'c super::terms::Cells, i: usize, name: &str, arg: &str) -> Result<&'c Term> {
    c.cells[i]
        .map(|v| &c.values[v as usize])
        .ok_or_else(|| malformed(arg, format!("an unbound cell in the {name} column")))
}

fn misplaced(term: TermRef<'_>, column: &str, arg: &str) -> ikigai_core::Error {
    let kind = match term {
        TermRef::NamedNode(_) => "an IRI",
        TermRef::BlankNode(_) => "a blank node",
        TermRef::Literal(_) => "a literal",
        #[allow(
            unreachable_patterns,
            reason = "the triple-term variant exists only with rdf-12"
        )]
        _ => "a triple term",
    };
    malformed(arg, format!("{kind} in the {column} column"))
}

/// Decode a whole delimited Jelly-RDF 1.2 stream: every statement, or a refusal. A body that
/// ends inside a frame is refused. An empty body is an empty graph, as the specification says.
///
/// The transport must still say whether the body it delivered was complete: a body cut exactly
/// between two frames, or cut to nothing, decodes like one that ended there (see the module
/// documentation). Only the delimited variant is read, not a single non-delimited frame.
///
/// # Errors
///
/// Any refusal of [`JellyDecoder::feed`] or [`JellyDecoder::finish`]. A stream of frames with
/// no statements needs no stream options: it is an empty graph. A column batch before any
/// stream options is refused.
pub fn decode_jelly(bytes: &[u8], limits: JellyLimits, arg: &str) -> Result<JellyDataset> {
    let mut decoder = JellyDecoder::new(limits, arg);
    let quads = decoder.feed(bytes)?;
    let physical = decoder.physical();
    decoder.finish()?;
    Ok(JellyDataset { physical, quads })
}

// --- encoding ---------------------------------------------------------------------------------

/// The name table size the encoder declares.
const NAME_TABLE: u32 = 4_096;
/// The datatype table size the encoder declares.
const DATATYPE_TABLE: u32 = 32;
/// The most statements the encoder puts in one batch.
const BATCH_ROWS: usize = 1_024;
/// Bytes kept free in a frame for protobuf framing, per term.
const TERM_OVERHEAD: usize = 24;

/// An incremental encoder of one delimited Jelly-RDF 1.2 `FLAT` stream.
///
/// It writes no prefix table (each IRI is a whole name) and no repeated-value runs. Each chunk
/// it answers is whole frames, each a length prefix and a frame of at most
/// [`JellyLimits::frame_bytes`]. The first carries the stream options, and they are stated again
/// whenever the tables would otherwise hold more than
/// [`MAX_DICTIONARY_BYTES`](super::MAX_DICTIONARY_BYTES), which empties them.
///
/// What it accepts, a [`JellyDecoder`] with the same limits reads back, for each statement and
/// each frame, but not for the totals: the encoder does not count [`JellyLimits::nodes`] or
/// [`JellyLimits::parsed_bytes`], so a long stream can be written and then refused (300,000
/// small triples are, at the defaults). It also needs valid terms: oxrdf's `new_unchecked`
/// constructors can build terms the reader refuses, and a language tag is read back in lower
/// case.
#[derive(Debug)]
#[non_exhaustive]
pub struct JellyEncoder {
    physical: Physical,
    limits: JellyLimits,
    names: DictionaryEncoder,
    datatypes: DictionaryEncoder,
    columns: [ColumnEncoder; 4],
    rows: usize,
    bytes: usize,
    options_sent: bool,
    /// The most the datatype table has held since the batch began: a reader applies a batch's
    /// names first, while the datatypes this batch replaces still count.
    datatypes_peak: usize,
}

impl JellyEncoder {
    /// An encoder of a graph ([`Physical::Triples`]) or a dataset ([`Physical::Quads`]), with
    /// the default limits.
    pub fn new(physical: Physical) -> Self {
        Self::with_limits(physical, JellyLimits::default())
    }

    /// An encoder that writes nothing a [`JellyDecoder`] with `limits` would refuse for its
    /// size: frames of at most [`JellyLimits::frame_bytes`], literals of at most
    /// [`JellyLimits::literal_bytes`].
    pub fn with_limits(physical: Physical, limits: JellyLimits) -> Self {
        JellyEncoder {
            physical,
            limits,
            names: DictionaryEncoder::new(NAME_TABLE),
            datatypes: DictionaryEncoder::new(DATATYPE_TABLE),
            columns: Default::default(),
            rows: 0,
            bytes: 0,
            options_sent: false,
            datatypes_peak: 0,
        }
    }

    /// Add one statement; answer the frames it completes (often none).
    ///
    /// # Errors
    ///
    /// `Error::InvalidArgument` for a named graph in a `TRIPLES` stream, and for a literal typed
    /// `rdf:langString` or `rdf:dirLangString` with no language tag. `Error::OverBudget` for an
    /// IRI longer than [`MAX_IRI_BYTES`](super::MAX_IRI_BYTES); a literal longer than
    /// [`JellyLimits::literal_bytes`]; one statement larger than half of
    /// [`JellyLimits::frame_bytes`]; one statement naming more than
    /// [`MAX_DICTIONARY_BYTES`](super::MAX_DICTIONARY_BYTES) of IRIs, too large for the tables;
    /// and triple terms nested past [`MAX_TURTLE_NESTING`](crate::MAX_TURTLE_NESTING).
    /// `Error::Unsupported` for RDF 1.2 terms without `rdf-12`. After a refusal the encoder is
    /// unchanged and may go on.
    pub fn push<'a>(&mut self, quad: impl Into<QuadRef<'a>>) -> Result<Vec<u8>> {
        let quad = quad.into();
        if self.physical == Physical::Triples && !quad.graph_name.is_default_graph() {
            return Err(ikigai_core::Error::InvalidArgument {
                name: "graph".into(),
                detail: "a Jelly TRIPLES stream is one graph and has no named graphs: write the \
                         dataset as QUADS instead"
                    .into(),
            });
        }
        let terms: [Option<TermRef<'_>>; 4] = [
            Some(quad.subject.into()),
            Some(quad.predicate.into()),
            Some(quad.object),
            match quad.graph_name {
                GraphNameRef::DefaultGraph => None,
                GraphNameRef::NamedNode(n) => Some(n.into()),
                GraphNameRef::BlankNode(n) => Some(n.into()),
            },
        ];
        let (mut names, mut datatypes, mut size, mut table) = (0u32, 0u32, 0usize, 0usize);
        for term in terms.iter().flatten() {
            check_depth(*term)?;
            check_encodable(*term, self.limits.literal_bytes)?;
            let (n, d) = names_in(*term);
            names = names.saturating_add(n);
            datatypes = datatypes.saturating_add(d);
            size = size.saturating_add(term_bytes(*term));
            table = table.saturating_add(table_bytes(*term));
        }
        let room = self.limits.frame_bytes / 2;
        if size > room {
            return Err(over(format!(
                "would have a statement of about {size} bytes, more than the {room} one frame \
                 may carry (half of JellyLimits::frame_bytes). Shorten its terms, or choose a \
                 larger JellyLimits::frame_bytes for both ends"
            )));
        }
        if table > MAX_DICTIONARY_BYTES {
            return Err(over(format!(
                "would have a statement naming {table} bytes of IRIs, more than the \
                 {MAX_DICTIONARY_BYTES} a reader's tables hold at once (MAX_DICTIONARY_BYTES). \
                 Use shorter IRIs, or nest fewer triple terms in one statement"
            )));
        }
        let mut out = Vec::new();
        if self.rows >= BATCH_ROWS
            || self.bytes + size > room
            || names > self.names.room()
            || datatypes > self.datatypes.room()
        {
            self.flush(&mut out);
        }
        // A reader refuses tables that hold more than MAX_DICTIONARY_BYTES together. Before they
        // would, the stream options are stated again, which empties the tables on both ends.
        if self.names.bytes() + self.datatypes_peak.max(self.datatypes.bytes()) + table
            > MAX_DICTIONARY_BYTES
        {
            self.flush(&mut out);
            self.names = DictionaryEncoder::new(NAME_TABLE);
            self.datatypes = DictionaryEncoder::new(DATATYPE_TABLE);
            self.options_sent = false;
            self.datatypes_peak = 0;
        }
        let columns = if self.physical == Physical::Quads {
            4
        } else {
            3
        };
        for (column, term) in self.columns.iter_mut().zip(terms).take(columns) {
            column.push(term, &mut self.names, &mut self.datatypes)?;
        }
        self.rows += 1;
        self.bytes += size;
        self.datatypes_peak = self.datatypes_peak.max(self.datatypes.bytes());
        Ok(out)
    }

    /// The last frames: the pending batch, or the stream options alone for an empty stream.
    pub fn finish(mut self) -> Vec<u8> {
        let mut out = Vec::new();
        self.flush(&mut out);
        out
    }

    fn flush(&mut self, out: &mut Vec<u8>) {
        let mut frame = RdfStreamFrame::default();
        if !self.options_sent {
            self.options_sent = true;
            frame.rows.push(RdfStreamRow {
                row: Some(rdf_stream_row::Row::Options(RdfStreamOptions {
                    physical_type: self.physical.wire() as i32,
                    stream_type: RdfStreamType::Flat as i32,
                    rdf_version: if cfg!(feature = "rdf-12") {
                        RdfVersion::RdfVersion12 as i32
                    } else {
                        RdfVersion::RdfVersion11 as i32
                    },
                    max_name_table_size: NAME_TABLE,
                    max_prefix_table_size: 0,
                    max_datatype_table_size: DATATYPE_TABLE,
                    version: VERSION,
                    ..Default::default()
                })),
            });
        }
        if self.rows > 0 {
            let [s, p, o, g] = std::mem::take(&mut self.columns);
            frame.columns = Some(RdfColumnBatch {
                row_count: self.rows as u32,
                names: self.names.take_batch(),
                datatypes: self.datatypes.take_batch(),
                subjects: Some(s.finish()),
                predicates: Some(p.finish()),
                objects: Some(o.finish()),
                graphs: (self.physical == Physical::Quads).then(|| g.finish()),
                ..Default::default()
            });
            self.rows = 0;
            self.bytes = 0;
            self.datatypes_peak = self.datatypes.bytes();
        }
        if frame.rows.is_empty() && frame.columns.is_none() {
            return;
        }
        frame.encode_length_delimited(out).expect("a Vec grows");
    }
}

fn term_bytes(term: TermRef<'_>) -> usize {
    match term {
        TermRef::NamedNode(n) => n.as_str().len() + TERM_OVERHEAD,
        TermRef::BlankNode(n) => n.as_str().len() + TERM_OVERHEAD,
        TermRef::Literal(l) => {
            l.value().len()
                + l.language().map_or(0, str::len)
                + l.datatype().as_str().len()
                + 2 * TERM_OVERHEAD
        }
        #[cfg(feature = "rdf-12")]
        TermRef::Triple(t) => {
            let s = match &t.subject {
                NamedOrBlankNode::NamedNode(n) => n.as_str().len(),
                NamedOrBlankNode::BlankNode(n) => n.as_str().len(),
            };
            s + t.predicate.as_str().len() + 3 * TERM_OVERHEAD + term_bytes(t.object.as_ref())
        }
        #[allow(
            unreachable_patterns,
            reason = "the triple-term variant exists only with rdf-12"
        )]
        _ => TERM_OVERHEAD,
    }
}

/// Refuse a term nesting triple terms past [`crate::MAX_TURTLE_NESTING`], without recursion.
fn check_depth(term: TermRef<'_>) -> Result<()> {
    #[cfg(feature = "rdf-12")]
    {
        let mut depth = 0;
        let mut term = term;
        while let TermRef::Triple(t) = term {
            depth += 1;
            if depth > crate::MAX_TURTLE_NESTING {
                return Err(over(format!(
                    "would nest RDF 1.2 triple terms deeper than {} (MAX_TURTLE_NESTING)",
                    crate::MAX_TURTLE_NESTING
                )));
            }
            term = t.object.as_ref();
        }
    }
    #[cfg(not(feature = "rdf-12"))]
    let _ = term;
    Ok(())
}

/// Encode statements as one delimited Jelly-RDF 1.2 stream.
///
/// # Errors
///
/// Any refusal of [`JellyEncoder::push`].
pub fn encode_jelly<'a, Q: Into<QuadRef<'a>>>(
    physical: Physical,
    quads: impl IntoIterator<Item = Q>,
) -> Result<Vec<u8>> {
    let mut encoder = JellyEncoder::new(physical);
    let mut out = Vec::new();
    for quad in quads {
        out.extend(encoder.push(quad)?);
    }
    out.extend(encoder.finish());
    Ok(out)
}
