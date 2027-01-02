//! Message-aware Jelly decoding, preserving boundaries separately from RDF text conversion.

use super::proto::{rdf_stream_row, RdfStreamFrame, RdfStreamType};
use super::wire::{preflight_frame, FrameReader};
use super::{malformed, over, JellyDecoder, JellyLimits, Position};
use ikigai_core::Result;
use oxrdf::Quad;
use prost::Message;

/// One statement or the end of an RDF Message. Statements before a later error are provisional.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MessageEvent {
    /// A statement in the current RDF Message.
    Statement(Quad),
    /// The current RDF Message ended. Consecutive ends represent empty messages.
    End,
}

/// A bounded, message-aware decoder for delimited Jelly-RDF 1.2 `MESSAGES` streams.
/// Its dictionaries and term decoding are the same codec as [`JellyDecoder`]. Feed chunks in
/// order and call [`finish`](Self::finish) only after the transport ends successfully. A failure
/// at a frame boundary must be reported by the transport, not by this decoder.
pub struct JellyMessageDecoder {
    reader: FrameReader,
    decoder: JellyDecoder,
    limits: JellyLimits,
    arg: String,
    messages: bool,
    pending: u64,
    failed: bool,
}

impl std::fmt::Debug for JellyMessageDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JellyMessageDecoder")
            .finish_non_exhaustive()
    }
}

impl JellyMessageDecoder {
    /// Create a decoder with the same frame, node and parsed-byte limits as a flat decoder.
    pub fn new(limits: JellyLimits, arg: &str) -> Self {
        Self {
            reader: FrameReader::default(),
            decoder: JellyDecoder::new(limits, arg),
            limits,
            arg: arg.into(),
            messages: false,
            pending: 0,
            failed: false,
        }
    }

    /// Feed bytes and return the complete frames' statements and message ends in order.
    ///
    /// # Errors
    ///
    /// A malformed frame, unsupported option, or bound violation poisons this decoder. As with
    /// [`JellyDecoder::feed`], if a chunk completes a good frame and then a bad one, the call
    /// returns the error and discards the good frame's events. The returned event vector is
    /// bounded by `JellyLimits::parsed_bytes` per feed, including ends of empty messages.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<MessageEvent>> {
        if self.failed {
            return Err(malformed(
                &self.arg,
                "the decoder already refused this stream; start a new one",
            ));
        }
        let mut events = Vec::new();
        let event_limit = self.limits.parsed_bytes / std::mem::size_of::<MessageEvent>();
        let add = |events: &mut Vec<MessageEvent>, event: MessageEvent| -> Result<()> {
            if events.len() >= event_limit {
                return Err(over(format!(
                    "produces more than {event_limit} message events in one feed (JellyLimits::parsed_bytes). Feed smaller chunks or ask the host for a larger JellyLimits::parsed_bytes"
                )));
            }
            events.push(event);
            Ok(())
        };
        let mut reader = std::mem::take(&mut self.reader);
        let arg = self.arg.clone();
        let result = reader.feed(chunk, self.limits.frame_bytes, &arg, |bytes| {
            preflight_frame(bytes, self.limits.decoded_frame_bytes(), &arg)?;
            let mut frame = RdfStreamFrame::decode(bytes).map_err(|e| malformed(&arg, format!("a frame is not valid protobuf: {e}. Send a valid Jelly stream")))?;
            for row in &mut frame.rows {
                if let Some(rdf_stream_row::Row::Options(options)) = &mut row.row {
                    if options.stream_type != RdfStreamType::Messages as i32 {
                        return Err(malformed(&arg, "this message-aware reader requires stream_type MESSAGES; use JellyDecoder for a FLAT stream"));
                    }
                    if self.messages && self.pending > 0 {
                        add(&mut events, MessageEvent::End)?;
                        self.pending = 0;
                    }
                    options.stream_type = RdfStreamType::Flat as i32;
                    self.messages = true;
                }
            }
            let lengths = if let Some(batch) = &mut frame.columns {
                if !self.messages { return Err(malformed(&arg, "a column batch comes before MESSAGES stream options; write the options first")); }
                let mut used = 0u64;
                for &length in &batch.message_lengths {
                    used = used.saturating_add(u64::from(length));
                    if used > u64::from(batch.row_count) { return Err(malformed(&arg, "message_lengths exceed the available statements; correct the message lengths")); }
                }
                std::mem::take(&mut batch.message_lengths)
            } else { Vec::new() };
            // The existing bounded flat decoder remains the only term and dictionary codec.
            let quads = self.decoder.feed(&frame.encode_length_delimited_to_vec())?;
            let mut quads = quads.into_iter();
            for length in lengths {
                let remaining = u64::from(length);
                for quad in quads.by_ref().take(remaining as usize) {
                    add(&mut events, MessageEvent::Statement(quad))?;
                }
                add(&mut events, MessageEvent::End)?;
                self.pending = 0;
            }
            for quad in quads { self.pending = self.pending.saturating_add(1); add(&mut events, MessageEvent::Statement(quad))?; }
            Ok(())
        });
        self.reader = reader;
        if let Err(error) = result {
            self.failed = true;
            return Err(error);
        }
        Ok(events)
    }

    /// Finish at clean transport EOF. A nonempty pending message ends here.
    ///
    /// # Errors
    ///
    /// A cut inside a frame or a previous refusal is an error.
    pub fn finish(self) -> Result<Vec<MessageEvent>> {
        if self.failed {
            return Err(malformed(
                &self.arg,
                "the decoder already refused this stream; start a new one",
            ));
        }
        if !self.reader.at_boundary() {
            return Err(malformed(
                &self.arg,
                "the stream ends inside a frame: it was cut off; send the complete stream",
            ));
        }
        let Position::AtFrameBoundary = self.decoder.finish()? else {
            unreachable!("flat decoder ended between frames")
        };
        Ok(if self.pending > 0 {
            vec![MessageEvent::End]
        } else {
            Vec::new()
        })
    }
}
