//! How many bytes RDF holds once it is parsed, bounded while it is parsed.
//!
//! A syntax with prefixes writes a name short and holds it in full, once per use, so what a
//! document holds once parsed is not its size. [`ParsedBytes`] counts it as the parser goes and
//! refuses at a maximum the caller chooses. For Turtle and TriG, [`ParsedBytes::for_turtle`]
//! first bounds what the parser itself keeps between triples: the IRIs of `@prefix` and `@base`,
//! and the names of every bracket still open. JSON-LD is bounded from its text, before the
//! parse: [`crate::check_json_ld_expansion`].

use crate::depth::{Lexing, TurtleNesting};
use ikigai_core::{Error, Result};
use oxrdf::{GraphNameRef, NamedOrBlankNodeRef, QuadRef, TermRef, TripleRef};
use std::collections::HashMap;

/// The maximum to give [`ParsedBytes`] and [`crate::check_json_ld_expansion`] when nothing else
/// suggests one: 64 MiB. A host that serves several writers at once, or knows how large its
/// documents are, chooses a smaller one; one that reads a large graph it trusts, a larger one.
pub const DEFAULT_MAX_PARSED_BYTES: usize = 64 << 20;

/// What [`ParsedBytes`] counts for each triple besides the bytes of its terms: 256. An
/// `oxrdf::Triple` is 144 bytes, each of its terms is an allocation of its own, and a `Vec` of
/// triples grows by doubling (measured on aarch64 with a counting allocator,
/// `tests/parsed_bytes.rs`).
pub const TRIPLE_COST: usize = 256;

/// What one live prefix costs besides its name and its IRI: its entry in the parser's map.
const PREFIX_COST: usize = 256;

/// What one open bracket costs besides the names it keeps.
const BRACKET_COST: usize = 256;

/// The most names an open bracket keeps: the subject, predicate and object around it, and a
/// reifier. An object that is a triple term counts as many again for each `<<` in it.
const BRACKET_NAMES: usize = 4;

/// Counts the bytes RDF holds once parsed, triple by triple, and refuses as soon as they pass a
/// maximum.
///
/// Feed it each quad or triple as the parser yields it, before keeping it. It counts the text of
/// every term in full (a subject, predicate, object, graph name, datatype, language tag and
/// blank node label, those inside a triple term too), and [`TRIPLE_COST`] per triple. The
/// maximum is on that count; the memory in use while a `Vec` of triples grows is up to about
/// twice it.
///
/// Start one with [`ParsedBytes::new`] for N-Triples, N-Quads and RDF/XML, and with
/// [`ParsedBytes::for_turtle`] for Turtle and TriG. JSON-LD needs
/// [`check_json_ld_expansion`](crate::check_json_ld_expansion) before the parse as well.
///
/// ```
/// use ikigai_rdf::{ParsedBytes, DEFAULT_MAX_PARSED_BYTES, TRIPLE_COST};
/// use oxttl::TurtleParser;
///
/// let read = |turtle: &str, max: usize| -> ikigai_core::Result<Vec<oxrdf::Triple>> {
///     let mut held = ParsedBytes::for_turtle(turtle, None, max, "content")?;
///     let mut triples = Vec::new();
///     for triple in TurtleParser::new().for_slice(turtle.as_bytes()) {
///         let triple = triple.map_err(|e| ikigai_core::Error::Endpoint(e.to_string()))?;
///         held.add_triple(&triple)?;
///         triples.push(triple);
///     }
///     Ok(triples)
/// };
/// let turtle = "@prefix ex: <urn:ex:> . ex:s ex:p ex:o, ex:q .";
/// assert_eq!(read(turtle, DEFAULT_MAX_PARSED_BYTES).unwrap().len(), 2);
/// let refusal = read(turtle, 2 * TRIPLE_COST).unwrap_err().to_string();
/// assert!(refusal.starts_with("over budget: "), "{refusal}");
///
/// // Two triples of three 8-byte names.
/// let mut held = ParsedBytes::new(2 * (TRIPLE_COST + 24));
/// for triple in read(turtle, DEFAULT_MAX_PARSED_BYTES).unwrap() {
///     held.add_triple(&triple).unwrap();
/// }
/// assert_eq!(held.bytes(), 2 * (TRIPLE_COST + 24));
/// ```
#[derive(Clone, Debug)]
pub struct ParsedBytes {
    max: usize,
    bytes: usize,
    /// The longest base IRI the document declares: what the parser may reserve, unused, behind
    /// each name inside a triple term.
    base: usize,
}

impl ParsedBytes {
    /// A count that starts at nothing and refuses past `max` bytes.
    pub fn new(max: usize) -> Self {
        ParsedBytes {
            max,
            bytes: 0,
            base: 0,
        }
    }

    /// Check what the parser of this Turtle (or TriG) will keep between triples, without parsing
    /// it, and answer the count for its triples, which starts at that.
    ///
    /// Kept at once, and bounded at `max` bytes together:
    ///
    /// - each prefix in force: its name, its IRI, the base when one is declared (a relative IRI
    ///   is resolved against it), and a fixed cost. A prefix declared again replaces itself, so
    ///   any number of documents that repeat their prefixes, one after another, hold them once;
    /// - the base, which a relative `@base` extends;
    /// - for every `[`, `(`, `{` and `<<` still open, the names around it, each as long as the
    ///   longest prefix or base may make it; for a `{|`, those of the statement's triple terms too.
    ///
    /// `base` is the base IRI the parser is given, if any. It also applies
    /// [`check_turtle_nesting`](crate::check_turtle_nesting), whose reading of the text it
    /// shares: one pass, no recursion, time linear in the text. A refusal names `arg`. It counts
    /// too much rather than too little: a word `prefix` or `base` after a `.` in a name counts.
    ///
    /// # Errors
    ///
    /// [`Error::OverBudget`] past `max`; [`Error::InvalidArgument`] for triple terms nested too
    /// deep. What does not parse is the parser's to refuse.
    pub fn for_turtle(text: &str, base: Option<&str>, max: usize, arg: &str) -> Result<Self> {
        let mut names = TurtleNames::new(base, max, arg);
        names.feed(text.as_bytes())?;
        Ok(ParsedBytes {
            max,
            bytes: names.peak,
            base: names.base,
        })
    }

    /// The bytes counted so far.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Count one quad.
    ///
    /// # Errors
    ///
    /// [`Error::OverBudget`] once the count is past the maximum.
    pub fn add_quad<'a>(&mut self, quad: impl Into<QuadRef<'a>>) -> Result<()> {
        let quad = quad.into();
        let graph = match quad.graph_name {
            GraphNameRef::NamedNode(node) => node.as_str().len(),
            GraphNameRef::BlankNode(node) => node.as_str().len(),
            GraphNameRef::DefaultGraph => 0,
        };
        self.add(graph.saturating_add(self.triple(quad.into())))
    }

    /// Count one triple.
    ///
    /// # Errors
    ///
    /// [`Error::OverBudget`] once the count is past the maximum.
    pub fn add_triple<'a>(&mut self, triple: impl Into<TripleRef<'a>>) -> Result<()> {
        self.add(self.triple(triple.into()))
    }

    /// Count `bytes` more, before they are reserved.
    #[cfg(feature = "jelly")]
    pub(crate) fn add_bytes(&mut self, bytes: usize) -> Result<()> {
        self.add(bytes)
    }

    /// Stop counting `bytes` that are no longer held.
    #[cfg(feature = "jelly")]
    pub(crate) fn release(&mut self, bytes: usize) {
        self.bytes = self.bytes.saturating_sub(bytes);
    }

    /// The maximum.
    #[cfg(feature = "jelly")]
    pub(crate) fn max(&self) -> usize {
        self.max
    }

    fn add(&mut self, bytes: usize) -> Result<()> {
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > self.max {
            return Err(Error::OverBudget {
                detail: format!(
                    "this RDF comes to more than {} bytes once parsed, the most allowed here, \
                     counting each triple's names in full and {TRIPLE_COST} bytes more per \
                     triple. Shorten the IRIs its prefixes stand for, or split it into smaller \
                     documents",
                    self.max
                ),
            });
        }
        Ok(())
    }

    /// One triple's bytes. No recursion: a triple term is only ever an object, so a loop follows
    /// it down.
    fn triple(&self, triple: TripleRef<'_>) -> usize {
        let subject = |node: NamedOrBlankNodeRef<'_>| match node {
            NamedOrBlankNodeRef::NamedNode(node) => node.as_str().len(),
            NamedOrBlankNodeRef::BlankNode(node) => node.as_str().len(),
        };
        // Without `rdf-12` neither is assigned again: only the arm for a triple term does that.
        #[cfg_attr(not(feature = "rdf-12"), allow(unused_mut))]
        let mut bytes = TRIPLE_COST
            .saturating_add(subject(triple.subject))
            .saturating_add(triple.predicate.as_str().len());
        #[cfg_attr(not(feature = "rdf-12"), allow(unused_mut))]
        let mut object = triple.object;
        // Without `rdf-12` this never comes round again: such a build cannot name the variant.
        #[cfg_attr(not(feature = "rdf-12"), allow(clippy::never_loop))]
        loop {
            match object {
                TermRef::NamedNode(node) => return bytes.saturating_add(node.as_str().len()),
                TermRef::BlankNode(node) => return bytes.saturating_add(node.as_str().len()),
                TermRef::Literal(literal) => {
                    return bytes
                        .saturating_add(literal.value().len())
                        .saturating_add(literal.language().map_or(0, str::len))
                        .saturating_add(literal.datatype().as_str().len())
                }
                #[cfg(feature = "rdf-12")]
                TermRef::Triple(inner) => {
                    bytes = bytes
                        .saturating_add(TRIPLE_COST)
                        .saturating_add(subject(inner.subject.as_ref()))
                        .saturating_add(inner.predicate.as_str().len())
                        .saturating_add(self.base.saturating_mul(BRACKET_NAMES));
                    object = inner.object.as_ref();
                }
                // Another crate's `oxrdf/rdf-12`, without this crate's feature: a triple term,
                // by the length of its text, which holds every name in full.
                #[cfg(not(feature = "rdf-12"))]
                #[allow(unreachable_patterns)]
                // reachable only when the build unifies it on
                other => {
                    let text = other.to_string();
                    let terms = text.matches("<<").count();
                    return bytes
                        .saturating_add(text.len())
                        .saturating_add(terms.saturating_mul(
                            TRIPLE_COST.saturating_add(self.base.saturating_mul(BRACKET_NAMES)),
                        ));
                }
            }
        }
    }
}

/// What the next IRI may declare: a `@prefix`, `PREFIX`, `@base` or `BASE` waits for it. Both, when
/// both words were read before it: `base` in `@prefix base.x:` is part of a name, and which word
/// is a keyword is the parser's to say.
#[derive(Default)]
struct Declaring {
    /// The text since the first `prefix`, which holds the prefix's name.
    prefix: Option<Vec<u8>>,
    base: bool,
}

/// Whether the IRI being read is absolute, decided from its first bytes.
#[derive(Clone, Copy, PartialEq)]
enum Scheme {
    /// Nothing read yet.
    Start,
    /// Letters, digits, `+`, `-` and `.` after a first letter: a scheme, if a `:` follows.
    Within,
    Absolute,
    /// Relative, or written with an escape before the `:`, which is taken as relative.
    Relative,
}

/// What a Turtle (or TriG) parser keeps between triples, counted **incrementally**: fed a
/// document in pieces, split anywhere, it refuses at the first piece that passes the maximum.
/// The reading is [`TurtleNesting`]'s, which it runs (so its bound applies too).
///
/// Every estimate only grows, except what closing a bracket gives back. A false declaration (the
/// word `base` in `_:x.base`) can then only add to the count, never hide a real one.
pub(crate) struct TurtleNames<'a> {
    nesting: TurtleNesting<'a>,
    arg: &'a str,
    max: usize,
    /// The word being read in code, in lower case: its first bytes, and its whole length.
    word: [u8; 6],
    word_len: usize,
    /// Whether the word follows an `@`.
    at: bool,
    declaring: Declaring,
    iri: usize,
    scheme: Scheme,
    prefixes: HashMap<Vec<u8>, usize>,
    /// The sum of what `prefixes` costs.
    declared: usize,
    base: usize,
    /// The longest IRI a prefix stands for.
    longest: usize,
    /// How many brackets' names each bracket still open keeps, and their sum.
    brackets: Vec<usize>,
    open: usize,
    /// The `<<` read in this statement, and whether the last byte of code was a `.`, which ends
    /// the statement unless a name or a number goes on after it.
    quoted: usize,
    dot: bool,
    peak: usize,
}

impl<'a> TurtleNames<'a> {
    pub(crate) fn new(base: Option<&str>, max: usize, arg: &'a str) -> Self {
        TurtleNames {
            nesting: TurtleNesting::new(arg),
            arg,
            max,
            word: [0; 6],
            word_len: 0,
            at: false,
            declaring: Declaring::default(),
            iri: 0,
            scheme: Scheme::Start,
            prefixes: HashMap::new(),
            declared: 0,
            base: base.map_or(0, str::len),
            longest: 0,
            brackets: Vec::new(),
            open: 0,
            quoted: 0,
            dot: false,
            peak: 0,
        }
    }

    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Result<()> {
        for &b in bytes {
            let before = self.nesting.state();
            self.nesting.step(b)?;
            match (before, self.nesting.state()) {
                // `<<`, and `>>`.
                (Lexing::Lt, Lexing::Code) if b == b'<' => {
                    self.quoted = self.quoted.saturating_add(1);
                    self.opened(1)?;
                }
                (Lexing::Gt, Lexing::Code) if b == b'>' => self.closed(),
                (Lexing::Lt | Lexing::Iri, Lexing::Code) => self.iri_ended()?,
                (Lexing::Lt | Lexing::Iri | Lexing::Escaped(_), Lexing::Iri)
                | (Lexing::Lt | Lexing::Iri, Lexing::Escaped(_)) => self.iri_byte(b),
                // A name's escape: the word is no keyword.
                (Lexing::Escaped(_), Lexing::Code) => self.word_len = usize::MAX,
                (Lexing::Code | Lexing::Gt, _) => self.code(b)?,
                (Lexing::Quotes(q, 2), _) if b != q => self.code(b)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// One byte of code.
    fn code(&mut self, b: u8) -> Result<()> {
        // `@prefix` and `@base` are language tags to the lexer, which end sooner than a name.
        let continues = b.is_ascii_alphanumeric()
            || b == b'-'
            || (!self.at && (matches!(b, b'_' | b':' | b'%') || b >= 0x80));
        if continues {
            if let Some(slot) = self.word.get_mut(self.word_len) {
                *slot = b.to_ascii_lowercase();
            }
            self.word_len = self.word_len.saturating_add(1);
        } else {
            self.word_ended();
            self.at = b == b'@';
            if self.dot && b != b'\\' {
                self.quoted = 0;
            }
        }
        self.dot = b == b'.';
        if let Some(name) = &mut self.declaring.prefix {
            if !matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'<' | b'#') {
                name.push(b);
            }
        }
        match b {
            b'[' | b'(' => self.opened(1),
            // A `{|` keeps the object it is about too, which may be triple terms.
            b'{' => self.opened(self.quoted.saturating_add(1)),
            b']' | b')' | b'}' => {
                self.closed();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn word_ended(&mut self) {
        match (self.word_len, &self.word) {
            (6, b"prefix") => {
                self.declaring.prefix.get_or_insert_default();
            }
            (4, [b'b', b'a', b's', b'e', ..]) => self.declaring.base = true,
            _ => {}
        }
        self.word_len = 0;
    }

    fn iri_byte(&mut self, b: u8) {
        self.iri += 1;
        self.scheme = match (self.scheme, b) {
            (Scheme::Start, b) if b.is_ascii_alphabetic() => Scheme::Within,
            (Scheme::Within, b':') => Scheme::Absolute,
            (Scheme::Within, b'+' | b'-' | b'.') => Scheme::Within,
            (Scheme::Within, b) if b.is_ascii_alphanumeric() => Scheme::Within,
            (Scheme::Absolute, _) => Scheme::Absolute,
            _ => Scheme::Relative,
        };
    }

    fn iri_ended(&mut self) -> Result<()> {
        let iri = std::mem::take(&mut self.iri);
        let absolute = std::mem::replace(&mut self.scheme, Scheme::Start) == Scheme::Absolute;
        let Declaring { prefix, base } = std::mem::take(&mut self.declaring);
        if prefix.is_none() && !base {
            return Ok(());
        }
        // With a base in force the parser reserves its length for an absolute IRI too.
        let within = iri.saturating_add(self.base);
        if base {
            self.base = if absolute { self.base.max(iri) } else { within };
        }
        if let Some(name) = prefix {
            self.longest = self.longest.max(within);
            let cost = PREFIX_COST
                .saturating_add(name.len())
                .saturating_add(within);
            let held = self.prefixes.entry(name).or_insert(0);
            if cost > *held {
                self.declared = self.declared.saturating_add(cost - *held);
                *held = cost;
            }
        }
        self.check()
    }

    fn opened(&mut self, keeps: usize) -> Result<()> {
        self.brackets.push(keeps);
        self.open = self.open.saturating_add(keeps);
        self.check()
    }

    fn closed(&mut self) {
        self.open -= self.brackets.pop().unwrap_or(0);
    }

    fn check(&mut self) -> Result<()> {
        // A prefixed name is built by appending to its prefix, which may double what it reserves.
        let name = self.longest.saturating_mul(2).max(self.base);
        let open = self
            .open
            .saturating_mul(BRACKET_COST.saturating_add(name.saturating_mul(BRACKET_NAMES)));
        let held = self.declared.saturating_add(self.base).saturating_add(open);
        self.peak = self.peak.max(held);
        if held > self.max {
            return Err(Error::OverBudget {
                detail: format!(
                    "the prefixes, the base and the open brackets of `{}` hold more than {} \
                     bytes at once, the most allowed here, counting each open bracket's names as \
                     long as the longest prefix or base. Shorten the IRIs of @prefix and @base, \
                     declare fewer prefixes, or nest fewer brackets",
                    self.arg, self.max
                ),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(turtle: &str, base: Option<&str>) -> usize {
        ParsedBytes::for_turtle(turtle, base, usize::MAX, "content")
            .unwrap()
            .bytes()
    }

    /// One prefix: its cost, its name with the colon, and its IRI.
    fn prefix(name: &str, iri: usize) -> usize {
        PREFIX_COST + name.len() + iri
    }

    #[test]
    fn every_way_to_write_a_declaration_is_read() {
        let one = prefix("ex:", 7);
        for turtle in [
            "@prefix ex: <urn:ex:> .",
            "@prefix ex:<urn:ex:>.",
            "PREFIX ex: <urn:ex:>",
            "prefix ex: <urn:ex:>",
            "PrEfIx\tex:\r\n<urn:ex:>",
            "@prefix # a comment\n ex: <urn:ex:> .",
            "<urn:s> <urn:p> 1 .@prefix ex: <urn:ex:> .",
        ] {
            assert_eq!(peak(turtle, None), one, "{turtle}");
        }
        for turtle in [
            "@base <urn:ex:> .",
            "BASE <urn:ex:>",
            "base<urn:ex:>",
            "@base # x\n<urn:ex:>.",
        ] {
            assert_eq!(peak(turtle, None), 7, "{turtle}");
        }
    }

    #[test]
    fn a_declaration_inside_other_text_is_not_read() {
        for turtle in [
            "# @prefix ex: <urn:ex:> .",
            "<urn:s> <urn:p> \"@prefix ex: <urn:ex:> .\" .",
            "<urn:s> <urn:p> \"\"\"@base <urn:ex:> .\"\"\" .",
            "<urn:s> <urn:p> 'PREFIX ex: <urn:ex:>' .",
            "<urn:prefix> <urn:base> <urn:o> .",
            "ex:prefix ex:base <urn:o> .",
            "<urn:s> <urn:p> \"x\"@en-base , <urn:o> .",
        ] {
            assert_eq!(peak(turtle, None), 0, "{turtle}");
        }
    }

    #[test]
    fn a_relative_iri_costs_the_base_and_a_repeated_prefix_costs_once() {
        let base = "http://e/";
        let given = peak("@prefix a: <#> .", Some(base));
        assert_eq!(given, 9 + prefix("a:", 1 + 9));
        // `<b/>` extends the base, `<urn:x:>` does not shorten it.
        let extended = peak("@base <b/> . @base <urn:x:> . @prefix a: <> .", Some(base));
        assert_eq!(extended, 11 + prefix("a:", 11));
        let twice = "@prefix a: <urn:a:> . @prefix b: <urn:b:> . ".repeat(2);
        assert_eq!(peak(&twice, None), 2 * prefix("a:", 6));
        // The longest is what it costs, in either order.
        let either = "@prefix a: <urn:a:b:> . @prefix a: <urn:a:> . ".repeat(2);
        assert_eq!(peak(&either, None), prefix("a:", 8));
    }

    #[test]
    fn open_brackets_cost_their_names_and_closed_ones_nothing() {
        let bracket = |name: usize| BRACKET_COST + BRACKET_NAMES * name;
        for (turtle, open) in [
            ("<urn:s> <urn:p> [ ] , [ ] , ( 1 2 ) .", 1),
            ("<urn:s> <urn:p> [ <urn:p> ( 1 ) ] .", 2),
            ("<urn:s> <urn:p> \"[ ( {\" . # [[[", 0),
            ("<urn:s> <urn:p> <<( <urn:s> <urn:p> 1 )>> .", 2),
        ] {
            assert_eq!(peak(turtle, None), open * bracket(0), "{turtle}");
        }
        assert_eq!(
            peak("@prefix a: <urn:a:> . a:s a:p [ a:p [ ] ] .", None),
            prefix("a:", 6) + 2 * bracket(2 * 6)
        );
    }

    #[test]
    fn a_document_fed_in_pieces_counts_what_it_counts_whole() {
        let docs = [
            "@base <http://e/x/> . @prefix a: <#> . a:s a:p [ a:q ( a:o \"[\" ) ] .",
            "PREFIX a: <urn:\\u0061:> a:s\\-base a:p '''it's [ @base <urn:> ''' ; a:q <<( a:s a:p 1 )>> .",
            "@prefix \u{e9}: <r> . BASE <b> # @prefix\n@prefix c: <d> . c:s c:p \"x\"@en .",
        ];
        for doc in docs {
            let whole = peak(doc, None);
            assert!(whole > 0);
            for size in [1, 2, 3, 7] {
                let mut names = TurtleNames::new(None, usize::MAX, "content");
                for piece in doc.as_bytes().chunks(size) {
                    names.feed(piece).unwrap();
                }
                assert_eq!(names.peak, whole, "pieces of {size}: {doc}");
            }
        }
    }
}
