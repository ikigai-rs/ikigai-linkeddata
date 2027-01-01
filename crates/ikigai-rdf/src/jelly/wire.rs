//! Delimited frames, read incrementally with bounded length prefixes, and a preflight that walks
//! a frame's protobuf without recursion before prost decodes it.

use super::{malformed, over, MAX_PROTOBUF_NESTING};
use crate::MAX_TURTLE_NESTING;
use ikigai_core::Result;

/// The most bytes a length prefix may take: 5, enough for any `u32`. A longer varint, or one
/// whose value passes `u32`, is refused as malformed before any frame bytes are read.
pub const MAX_LENGTH_PREFIX_BYTES: usize = 5;

/// Where the reader is between chunks.
#[derive(Debug, Default)]
pub(crate) struct FrameReader {
    /// The bytes of a length prefix read so far.
    prefix: Vec<u8>,
    /// The declared length of the frame being read, once its prefix is complete.
    need: Option<usize>,
    /// The frame bytes read so far. Never more than `need`, so never more than the frame cap.
    body: Vec<u8>,
}

impl FrameReader {
    /// Whether the reader is between frames.
    pub(crate) fn at_boundary(&self) -> bool {
        self.prefix.is_empty() && self.need.is_none()
    }

    /// The bytes of the current frame still missing, when its length is known.
    pub(crate) fn missing(&self) -> Option<usize> {
        self.need.map(|need| need - self.body.len())
    }

    /// Read `input`, calling `frame` on each complete frame in order.
    pub(crate) fn feed(
        &mut self,
        mut input: &[u8],
        cap: usize,
        arg: &str,
        mut frame: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        while !input.is_empty() {
            match self.need {
                None => {
                    let b = input[0];
                    input = &input[1..];
                    self.prefix.push(b);
                    if b & 0x80 != 0 {
                        if self.prefix.len() >= MAX_LENGTH_PREFIX_BYTES {
                            return Err(malformed(
                                arg,
                                format!(
                                    "a frame's length prefix runs past {MAX_LENGTH_PREFIX_BYTES} \
                                     bytes (MAX_LENGTH_PREFIX_BYTES)"
                                ),
                            ));
                        }
                        continue;
                    }
                    let mut len: u64 = 0;
                    for (i, byte) in self.prefix.iter().enumerate() {
                        len |= u64::from(byte & 0x7f) << (7 * i);
                    }
                    self.prefix.clear();
                    if len > u64::from(u32::MAX) {
                        return Err(malformed(arg, "a frame's length prefix overflows 32 bits"));
                    }
                    let len = len as usize;
                    if len > cap {
                        return Err(over(format!(
                            "declares a frame of {len} bytes, more than the {cap} allowed here \
                             (JellyLimits::frame_bytes, by default MAX_FRAME_BYTES). Write \
                             smaller frames, or ask the host for a larger \
                             JellyLimits::frame_bytes"
                        )));
                    }
                    self.need = Some(len);
                    self.body.clear();
                }
                Some(need) => {
                    let take = (need - self.body.len()).min(input.len());
                    self.body.extend_from_slice(&input[..take]);
                    input = &input[take..];
                }
            }
            if self.need == Some(self.body.len()) {
                self.need = None;
                let body = std::mem::take(&mut self.body);
                frame(&body)?;
            }
        }
        Ok(())
    }
}

/// What a protobuf message in a frame is, for the preflight.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Frame,
    Row,
    Batch,
    Namespace,
    Column,
    TripleTerm,
    /// A message whose fields are all scalars or strings: options, IRI, literal, lookup entry,
    /// map entry.
    Leaf,
}

impl Kind {
    /// The kind of field `field` of this message, when it is a message.
    fn child(self, field: u64) -> Option<Kind> {
        match (self, field) {
            (Kind::Frame, 1) => Some(Kind::Row),
            (Kind::Frame, 2) => Some(Kind::Batch),
            (Kind::Frame, 15) => Some(Kind::Leaf),
            (Kind::Row, 1) => Some(Kind::Leaf),
            (Kind::Batch, 2..=4) => Some(Kind::Leaf),
            (Kind::Batch, 5) => Some(Kind::Namespace),
            (Kind::Batch, 6..=9) => Some(Kind::Column),
            (Kind::Namespace, 2) => Some(Kind::Leaf),
            (Kind::Column, 10) => Some(Kind::TripleTerm),
            (Kind::TripleTerm, 1 | 5 | 9 | 11) => Some(Kind::Leaf),
            (Kind::TripleTerm, 12) => Some(Kind::TripleTerm),
            _ => None,
        }
    }

    /// What prost allocates for one such message: its Rust size, rounded up.
    fn cost(self) -> usize {
        use super::proto::*;
        match self {
            Kind::Frame => std::mem::size_of::<RdfStreamFrame>(),
            Kind::Row => std::mem::size_of::<RdfStreamRow>(),
            Kind::Batch => std::mem::size_of::<RdfColumnBatch>(),
            Kind::Namespace => std::mem::size_of::<RdfNamespaceDeclaration>(),
            Kind::Column => std::mem::size_of::<RdfColumn>(),
            Kind::TripleTerm => std::mem::size_of::<RdfTripleTerm>() + 16,
            Kind::Leaf => std::mem::size_of::<RdfStreamOptions>(),
        }
    }
}

fn varint(bytes: &[u8], pos: &mut usize, arg: &str) -> Result<u64> {
    let mut value: u64 = 0;
    for i in 0..10 {
        let Some(&b) = bytes.get(*pos) else {
            return Err(malformed(arg, "a varint is cut off inside a frame"));
        };
        *pos += 1;
        if i == 9 && b > 1 {
            return Err(malformed(arg, "a varint overflows 64 bits"));
        }
        value |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(malformed(arg, "a varint runs past 10 bytes"))
}

/// Walk one frame's protobuf without recursion and without decoding it, and refuse it before
/// prost runs if it nests messages deeper than [`MAX_PROTOBUF_NESTING`], nests triple terms
/// deeper than [`MAX_TURTLE_NESTING`], would have prost allocate more than
/// `max` (see [`super::MAX_DECODED_FRAME_BYTES`]), uses protobuf groups, or carries a row of the Jelly 1.0/1.1 row
/// layout. Its time is linear in the frame and it allocates one small stack of at most
/// [`MAX_PROTOBUF_NESTING`] entries.
///
/// # Errors
///
/// `Error::InvalidArgument` naming `arg` for malformed protobuf or nesting too deep;
/// `Error::Unsupported` for the row layout; `Error::OverBudget` past the allocation estimate.
pub(crate) fn preflight_frame(frame: &[u8], max: usize, arg: &str) -> Result<()> {
    // (kind, end offset, triple-term depth)
    let mut stack: Vec<(Kind, usize, usize)> = Vec::with_capacity(8);
    stack.push((Kind::Frame, frame.len(), 0));
    let mut pos = 0;
    let mut cost = Kind::Frame.cost();
    loop {
        let Some(&(kind, end, terms)) = stack.last() else {
            return Ok(());
        };
        if pos == end {
            stack.pop();
            continue;
        }
        let key = varint(frame, &mut pos, arg)?;
        let (field, wire) = (key >> 3, key & 7);
        if field == 0 {
            return Err(malformed(arg, "a protobuf field number is 0"));
        }
        if kind == Kind::Row && field != 1 {
            return Err(super::unsupported(
                "uses the row layout of Jelly-RDF 1.0 and 1.1 (version tags 1 and 2). Only \
                 version tag 3 (Jelly-RDF 1.2, the column layout) is supported: convert the \
                 stream with a Jelly 1.2 writer",
            ));
        }
        match wire {
            0 => {
                varint(frame, &mut pos, arg)?;
                cost = cost.saturating_add(8);
            }
            1 => {
                pos = pos
                    .checked_add(8)
                    .filter(|&p| p <= end)
                    .ok_or_else(|| cut(arg))?
            }
            5 => {
                pos = pos
                    .checked_add(4)
                    .filter(|&p| p <= end)
                    .ok_or_else(|| cut(arg))?
            }
            2 => {
                let len = varint(frame, &mut pos, arg)?;
                let len = usize::try_from(len).map_err(|_| cut(arg))?;
                let inner_end = pos
                    .checked_add(len)
                    .filter(|&p| p <= end)
                    .ok_or_else(|| cut(arg))?;
                if let Some(child) = kind.child(field) {
                    let terms = terms + usize::from(child == Kind::TripleTerm);
                    if terms > MAX_TURTLE_NESTING {
                        return Err(malformed(
                            arg,
                            format!(
                                "it nests RDF 1.2 triple terms deeper than {MAX_TURTLE_NESTING} \
                                 (MAX_TURTLE_NESTING): the RDF library copies a nested triple \
                                 term recursively, where a stack overflow aborts the whole host"
                            ),
                        ));
                    }
                    if stack.len() >= MAX_PROTOBUF_NESTING {
                        return Err(malformed(
                            arg,
                            format!(
                                "it nests protobuf messages deeper than {MAX_PROTOBUF_NESTING} \
                                 (MAX_PROTOBUF_NESTING)"
                            ),
                        ));
                    }
                    cost = cost.saturating_add(child.cost());
                    stack.push((child, inner_end, terms));
                } else {
                    // Packed numbers keep at most four bytes (a u32) per byte read; a string or
                    // bytes keeps its own length, and 24 for its place in a list.
                    let packed = kind == Kind::Column && matches!(field, 2 | 3 | 4 | 6 | 8);
                    cost = cost
                        .saturating_add(if packed { len.saturating_mul(4) } else { len })
                        .saturating_add(24);
                    pos = inner_end;
                }
            }
            _ => {
                return Err(malformed(
                    arg,
                    format!("protobuf wire type {wire}, which Jelly does not use"),
                ))
            }
        }
        if cost > max {
            return Err(over(format!(
                "has a frame that would take more than {max} bytes to decode \
                 (MAX_DECODED_FRAME_BYTES, or 16 times JellyLimits::frame_bytes when that is \
                 more). Write smaller frames, or ask the host for a larger \
                 JellyLimits::frame_bytes"
            )));
        }
        if pos > end {
            return Err(cut(arg));
        }
    }
}

fn cut(arg: &str) -> ikigai_core::Error {
    malformed(arg, "a protobuf field runs past the end of its message")
}
