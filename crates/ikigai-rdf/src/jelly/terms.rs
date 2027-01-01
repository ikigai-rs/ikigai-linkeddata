//! The term, dictionary and column codec Jelly-RDF, Jelly-SPARQL and Jelly-Patch share.
//!
//! One copy, used by all three (the design note's decision 2). It knows nothing of statements,
//! streams or messages: it turns the lookup entries of [`RdfLookupEntryPacked`] into
//! [`Dictionaries`], an [`RdfColumn`] into a run of cells ([`decode_column`]), and a run of cells
//! back into a column ([`ColumnEncoder`]), each bounded.
//!
//! What the other two codecs need from it:
//!
//! - **Jelly-SPARQL** (query results): one column per variable, where an unbound cell is a
//!   variable with no value, so it uses [`decode_column`] with unbound cells allowed and
//!   [`ColumnEncoder::push`] with `None`; the same [`Dictionaries`] from its own stream options;
//!   and [`Budget`] across a whole result, so a solution sequence is bounded like a graph.
//! - **Jelly-Patch**: the row messages it keeps from Jelly 1.1 (`RdfTriple`, `RdfQuad`) still
//!   name IRIs through the same dictionaries, so it uses [`Dictionaries::iri`],
//!   [`Dictionaries::datatype`] and the literal checks here, with its own row walker. Its rows
//!   recurse through `RdfTriple`, so it must extend `super::wire::preflight_frame`'s schema walk to
//!   its messages before prost decodes them.
//!
//! A counting allocator in `src/jelly/tests.rs` shows that a copy a reference makes is counted
//! against [`ParsedBytes`] before it is made, that more run values than rows are refused before
//! any is built, and that a declared table holds nothing until its entries are used.

use super::proto::{rdf_literal, RdfColumn, RdfLiteral, RdfLookupEntryPacked};
#[cfg(feature = "rdf-12")]
use super::proto::{rdf_triple_term, RdfIri, RdfTripleTerm};
use super::{
    malformed, over, unsupported, MAX_DATATYPE_TABLE, MAX_DICTIONARY_BYTES, MAX_IRI_BYTES,
    MAX_NAME_TABLE, MAX_PREFIX_TABLE,
};
use crate::ParsedBytes;
use ikigai_core::Result;
use oxrdf::vocab::{rdf, xsd};
use oxrdf::{BlankNode, Literal, NamedNode, Term, TermRef};
use std::collections::HashMap;

/// `rdf:dirLangString`, named here because oxrdf names it only with `rdf-12`.
const DIR_LANG_STRING: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#dirLangString";

/// What decoded terms hold, counted by [`ParsedBytes`] before each copy is made, and the
/// longest literal accepted.
#[derive(Debug)]
pub struct Sink<'a> {
    held: &'a mut ParsedBytes,
    counted: usize,
    literal_bytes: usize,
}

impl<'a> Sink<'a> {
    /// Count into `held`; literals longer than `literal_bytes` are refused.
    pub fn new(held: &'a mut ParsedBytes, literal_bytes: usize) -> Self {
        Sink {
            held,
            counted: 0,
            literal_bytes,
        }
    }

    /// The bytes this sink counted.
    pub fn counted(&self) -> usize {
        self.counted
    }

    /// Count `bytes` more, before they are copied.
    ///
    /// # Errors
    ///
    /// `Error::OverBudget` past [`JellyLimits::parsed_bytes`](super::JellyLimits::parsed_bytes).
    pub fn hold(&mut self, bytes: usize) -> Result<()> {
        hold(self.held, bytes)?;
        self.counted = self.counted.saturating_add(bytes);
        Ok(())
    }
}

/// Count `bytes` into `held`, refusing with a sentence about Jelly.
///
/// # Errors
///
/// `Error::OverBudget` past the maximum.
pub fn hold(held: &mut ParsedBytes, bytes: usize) -> Result<()> {
    held.add_bytes(bytes).map_err(|_| parsed_over(held.max()))
}

/// The refusal past [`JellyLimits::parsed_bytes`](super::JellyLimits::parsed_bytes).
pub fn parsed_over(max: usize) -> ikigai_core::Error {
    over(format!(
        "holds more than {max} bytes once decoded, the most allowed here \
         (JellyLimits::parsed_bytes), counting every copy of a name, datatype, language tag or \
         label that a reference repeats, and each statement. Split the stream into smaller \
         ones, or ask the host for a larger JellyLimits::parsed_bytes"
    ))
}

/// The smallest name table the specification allows a stream to declare.
pub const MIN_NAME_TABLE: u32 = 128;

/// One lookup table of a stream: names, prefixes or datatypes.
#[derive(Debug)]
struct Lookup {
    what: &'static str,
    limit: &'static str,
    size: u32,
    entries: HashMap<u32, String>,
    last_id: u32,
}

impl Lookup {
    fn size(&self) -> u32 {
        self.size
    }

    fn get(&self, id: u32, arg: &str) -> Result<&str> {
        let size = self.size();
        if id < 1 || id > size {
            return Err(malformed(
                arg,
                format!(
                    "{} id {id} is outside of the {} table (size {size})",
                    self.what, self.what
                ),
            ));
        }
        self.entries.get(&id).map(String::as_str).ok_or_else(|| {
            malformed(
                arg,
                format!("{} id {id} refers to an empty lookup entry", self.what),
            )
        })
    }
}

/// The name, prefix and datatype tables of one stream, and the bytes they hold together.
#[derive(Debug)]
pub struct Dictionaries {
    names: Lookup,
    prefixes: Lookup,
    datatypes: Lookup,
    bytes: usize,
}

/// Which table a batch of lookup entries is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    /// The name table.
    Names,
    /// The prefix table.
    Prefixes,
    /// The datatype table.
    Datatypes,
}

impl Dictionaries {
    /// Empty tables of the sizes a stream's options declare, refused past
    /// [`MAX_NAME_TABLE`], [`MAX_PREFIX_TABLE`] and [`MAX_DATATYPE_TABLE`] before they are
    /// allocated, and a name table below [`MIN_NAME_TABLE`] as malformed.
    ///
    /// # Errors
    ///
    /// `Error::OverBudget` or `Error::InvalidArgument` naming `arg`, as above.
    pub fn new(names: u32, prefixes: u32, datatypes: u32, arg: &str) -> Result<Self> {
        if names < MIN_NAME_TABLE {
            return Err(malformed(
                arg,
                format!("max_name_table_size {names} is below the minimum of {MIN_NAME_TABLE}"),
            ));
        }
        for (size, max, limit, what) in [
            (
                names,
                MAX_NAME_TABLE,
                "MAX_NAME_TABLE",
                "max_name_table_size",
            ),
            (
                prefixes,
                MAX_PREFIX_TABLE,
                "MAX_PREFIX_TABLE",
                "max_prefix_table_size",
            ),
            (
                datatypes,
                MAX_DATATYPE_TABLE,
                "MAX_DATATYPE_TABLE",
                "max_datatype_table_size",
            ),
        ] {
            if size > max {
                return Err(over(format!(
                    "declares {what} {size}, more than the {max} accepted here ({limit}). \
                     Write the stream with a smaller table"
                )));
            }
        }
        let table = |what, limit, size: u32| Lookup {
            what,
            limit,
            size,
            entries: HashMap::new(),
            last_id: 0,
        };
        Ok(Dictionaries {
            names: table("name", "MAX_NAME_TABLE", names),
            prefixes: table("prefix", "MAX_PREFIX_TABLE", prefixes),
            datatypes: table("datatype", "MAX_DATATYPE_TABLE", datatypes),
            bytes: 0,
        })
    }

    /// Apply a batch's entries to one table, in order. The strings are moved out of `entries`,
    /// not copied.
    ///
    /// # Errors
    ///
    /// `Error::InvalidArgument` for an id outside the table; `Error::OverBudget` for one entry
    /// longer than [`MAX_IRI_BYTES`] or entries in force past [`MAX_DICTIONARY_BYTES`].
    pub fn apply(
        &mut self,
        table: Table,
        entries: &mut [RdfLookupEntryPacked],
        arg: &str,
    ) -> Result<()> {
        let lookup = match table {
            Table::Names => &mut self.names,
            Table::Prefixes => &mut self.prefixes,
            Table::Datatypes => &mut self.datatypes,
        };
        let size = lookup.size();
        for entry in entries {
            let mut id = if entry.id == 0 {
                lookup.last_id.saturating_add(1)
            } else {
                entry.id
            };
            for value in entry.values.iter_mut() {
                if size == 0 {
                    return Err(malformed(
                        arg,
                        format!(
                            "it has a {} lookup entry, but its {} lookup is disabled",
                            lookup.what, lookup.what
                        ),
                    ));
                }
                if id < 1 || id > size {
                    return Err(malformed(
                        arg,
                        format!(
                            "{} lookup entry id {id} is outside of the table (size {size}, at \
                             most {})",
                            lookup.what, lookup.limit
                        ),
                    ));
                }
                if value.len() > MAX_IRI_BYTES {
                    return Err(over(format!(
                        "has a {} of {} bytes, more than the {MAX_IRI_BYTES} allowed here \
                         (MAX_IRI_BYTES). Shorten the IRI",
                        lookup.what,
                        value.len()
                    )));
                }
                let old = lookup.entries.get(&id).map_or(0, String::len);
                let bytes = self.bytes - old + value.len();
                if bytes > MAX_DICTIONARY_BYTES {
                    return Err(over(format!(
                        "holds more than {MAX_DICTIONARY_BYTES} bytes of lookup entries at once \
                         (MAX_DICTIONARY_BYTES). Write it with smaller lookup tables"
                    )));
                }
                self.bytes = bytes;
                lookup.entries.insert(id, std::mem::take(value));
                lookup.last_id = id;
                id = id.saturating_add(1);
            }
        }
        Ok(())
    }

    /// The IRI of a prefix id (0 for none) and a name id, refused past [`MAX_IRI_BYTES`]
    /// before the two are joined.
    ///
    /// # Errors
    ///
    /// `Error::InvalidArgument` for an unknown id or an invalid IRI; `Error::OverBudget` for
    /// one too long.
    pub fn iri(&self, prefix: u32, name: u32, sink: &mut Sink<'_>, arg: &str) -> Result<NamedNode> {
        let prefix = if prefix == 0 {
            ""
        } else {
            self.prefixes.get(prefix, arg)?
        };
        let name = self.names.get(name, arg)?;
        let len = prefix.len().saturating_add(name.len());
        if len > MAX_IRI_BYTES {
            return Err(over(format!(
                "has an IRI of {len} bytes, more than the {MAX_IRI_BYTES} allowed here \
                 (MAX_IRI_BYTES). Shorten the IRI, or write it as a literal"
            )));
        }
        sink.hold(len)?;
        let mut iri = String::with_capacity(len);
        iri.push_str(prefix);
        iri.push_str(name);
        NamedNode::new(iri).map_err(|e| malformed(arg, format!("an IRI is invalid: {e}")))
    }

    /// The datatype of a datatype id, which may not be `rdf:langString` or `rdf:dirLangString`.
    ///
    /// # Errors
    ///
    /// `Error::InvalidArgument` for an unknown id or one of those two.
    pub fn datatype(&self, id: u32, sink: &mut Sink<'_>, arg: &str) -> Result<NamedNode> {
        let dt = self.datatypes.get(id, arg)?;
        sink.hold(dt.len())?;
        if dt == rdf::LANG_STRING.as_str() || dt == DIR_LANG_STRING {
            return Err(malformed(
                arg,
                format!("a literal has the datatype {dt}, which needs a language tag"),
            ));
        }
        NamedNode::new(dt).map_err(|e| malformed(arg, format!("a datatype IRI is invalid: {e}")))
    }
}

/// The RDF terms a stream may still produce, counted across frames in checked arithmetic.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    used: u64,
    max: u64,
}

impl Budget {
    /// A budget of `max` terms.
    pub fn new(max: u64) -> Self {
        Budget { used: 0, max }
    }

    /// The terms produced so far.
    pub fn used(&self) -> u64 {
        self.used
    }

    /// Count `n` more terms, before they are made.
    ///
    /// # Errors
    ///
    /// `Error::OverBudget` past the maximum.
    pub fn take(&mut self, n: u64) -> Result<()> {
        match self.used.checked_add(n) {
            Some(used) if used <= self.max => {
                self.used = used;
                Ok(())
            }
            _ => Err(over(format!(
                "produces more than {} RDF terms, the most allowed here (JellyLimits::nodes, \
                 DEFAULT_MAX_NODES), counting every term of every statement, those repeated and \
                 those inside triple terms too. Split the stream, or ask the host for a larger \
                 limit",
                self.max
            ))),
        }
    }
}

/// The terms of one column: its run values, and for each cell the index of its value, or
/// `None` where the cell is unbound.
#[derive(Debug)]
pub struct Cells {
    /// The run values, in order.
    pub values: Vec<Term>,
    /// One entry per cell.
    pub cells: Vec<Option<u32>>,
}

/// How many terms a value is: 1, and for a triple term its components too.
pub fn weight(term: TermRef<'_>) -> u64 {
    #[allow(unused_mut, reason = "only a triple term adds to it")]
    let mut weight = 1;
    #[cfg(feature = "rdf-12")]
    if let TermRef::Triple(triple) = term {
        let mut triple: &oxrdf::Triple = triple;
        loop {
            weight += 3;
            match &triple.object {
                Term::Triple(inner) => triple = inner,
                _ => break,
            }
        }
    }
    #[cfg(not(feature = "rdf-12"))]
    let _ = term;
    weight
}

/// Decode a column of `n` cells, counting every cell against `budget` before the cells are
/// allocated, and each repeated triple term's components before it is repeated.
///
/// # Errors
///
/// `Error::InvalidArgument` naming `arg` for a column that breaks the specification;
/// `Error::OverBudget` past a bound; `Error::Unsupported` for RDF 1.2 terms without `rdf-12`.
pub fn decode_column(
    column: RdfColumn,
    n: u32,
    dict: &Dictionaries,
    budget: &mut Budget,
    sink: &mut Sink<'_>,
    arg: &str,
) -> Result<Cells> {
    let RdfColumn {
        kinds,
        layouts,
        name_ids,
        prefix_ids,
        lex_values,
        literal_kinds,
        langtags,
        langtag_directions,
        bnodes,
        triple_terms,
    } = column;
    // Nothing is built before these two: more run values than rows is malformed, and every cell
    // is counted before any value exists.
    let m = name_ids
        .len()
        .saturating_add(lex_values.len())
        .saturating_add(bnodes.len())
        .saturating_add(triple_terms.len());
    if m > n as usize {
        return Err(malformed(
            arg,
            format!("a column has {m} run values for {n} rows"),
        ));
    }
    budget.take(u64::from(n))?;
    let lists: [Vec<Term>; 4] = [
        iri_list(&name_ids, &prefix_ids, dict, sink, arg)?,
        literal_list(
            lex_values,
            &literal_kinds,
            &langtags,
            &langtag_directions,
            dict,
            sink,
            arg,
        )?,
        bnodes
            .into_iter()
            .map(|label| {
                sink.hold(label.len())?;
                blank(label, arg).map(Term::from)
            })
            .collect::<Result<_>>()?,
        triple_list(triple_terms, dict, budget, sink, arg)?,
    ];
    let values = merge(lists, &kinds, arg)?;
    let cells = layout(values.len(), &layouts, n as usize, arg)?;
    // A triple term's parts were counted as it was built: count them again from its second cell.
    let mut last = None;
    for index in cells.iter().flatten() {
        if last.replace(*index) != Some(*index) {
            continue;
        }
        let extra = weight(values[*index as usize].as_ref()) - 1;
        if extra > 0 {
            budget.take(extra)?;
        }
    }
    Ok(Cells { values, cells })
}

fn blank(label: String, arg: &str) -> Result<BlankNode> {
    BlankNode::new(label).map_err(|e| {
        malformed(
            arg,
            format!("a blank node label is not a valid blank node identifier: {e}"),
        )
    })
}

fn iri_list(
    names: &[u32],
    prefixes: &[u32],
    dict: &Dictionaries,
    sink: &mut Sink<'_>,
    arg: &str,
) -> Result<Vec<Term>> {
    let m = names.len();
    if !matches!(prefixes.len(), 0 | 1) && prefixes.len() != m {
        return Err(malformed(
            arg,
            format!("prefix_ids has {} entries for {m} IRIs", prefixes.len()),
        ));
    }
    let mut out = Vec::with_capacity(m);
    let (mut prev_name, mut prev_prefix) = (0u32, 0u32);
    for (j, &name) in names.iter().enumerate() {
        let name = if name == 0 {
            prev_name.saturating_add(1)
        } else {
            name
        };
        prev_name = name;
        let prefix = match prefixes.len() {
            0 => 0,
            1 => prefixes[0],
            _ => {
                let p = if prefixes[j] == 0 {
                    prev_prefix
                } else {
                    prefixes[j]
                };
                prev_prefix = p;
                p
            }
        };
        out.push(dict.iri(prefix, name, sink, arg)?.into());
    }
    Ok(out)
}

fn lex(value: String, sink: &mut Sink<'_>) -> Result<String> {
    let max = sink.literal_bytes;
    if value.len() > max {
        return Err(over(format!(
            "has a literal of {} bytes, more than the {max} allowed here \
             (JellyLimits::literal_bytes, by default MAX_LITERAL_BYTES). Ask the host for a \
             larger JellyLimits::literal_bytes, or carry the value outside the stream",
            value.len()
        )));
    }
    sink.hold(value.len())?;
    Ok(value)
}

fn tagged(
    lex: String,
    tag: &str,
    direction: u32,
    sink: &mut Sink<'_>,
    arg: &str,
) -> Result<Literal> {
    sink.hold(tag.len())?;
    let bad =
        |e: oxrdf::LanguageTagParseError| malformed(arg, format!("a language tag is invalid: {e}"));
    match direction {
        0 => Literal::new_language_tagged_literal(lex, tag).map_err(bad),
        #[cfg(feature = "rdf-12")]
        1 | 2 => {
            let dir = if direction == 1 {
                oxrdf::BaseDirection::Ltr
            } else {
                oxrdf::BaseDirection::Rtl
            };
            Literal::new_directional_language_tagged_literal(lex, tag, dir).map_err(bad)
        }
        #[cfg(not(feature = "rdf-12"))]
        1 | 2 => Err(unsupported(
            "carries an RDF 1.2 directional language string, which this build does not \
             preserve. Build ikigai-rdf with its `rdf-12` feature to read it",
        )),
        other => Err(malformed(arg, format!("unknown base direction {other}"))),
    }
}

fn literal_list(
    lex_values: Vec<String>,
    kinds: &[u32],
    langtags: &[String],
    dirs: &[u32],
    dict: &Dictionaries,
    sink: &mut Sink<'_>,
    arg: &str,
) -> Result<Vec<Term>> {
    let m = lex_values.len();
    if !matches!(kinds.len(), 0 | 1) && kinds.len() != m {
        return Err(malformed(
            arg,
            format!("literal_kinds has {} entries for {m} literals", kinds.len()),
        ));
    }
    if !dirs.is_empty() && dirs.len() != langtags.len() {
        return Err(malformed(
            arg,
            format!(
                "langtag_directions has {} entries for {} language tags",
                dirs.len(),
                langtags.len()
            ),
        ));
    }
    let mut out = Vec::with_capacity(m);
    for (j, value) in lex_values.into_iter().enumerate() {
        let value = lex(value, sink)?;
        let k = match kinds.len() {
            0 => 0,
            1 => kinds[0],
            _ => kinds[j],
        };
        let literal = if k == 0 {
            Literal::new_simple_literal(value)
        } else if k % 2 == 1 {
            Literal::new_typed_literal(value, dict.datatype(k.div_ceil(2), sink, arg)?)
        } else {
            let index = (k / 2 - 1) as usize;
            let Some(tag) = langtags.get(index) else {
                return Err(malformed(
                    arg,
                    format!(
                        "literal kind {k} refers to language tag {index}, but the column has {}",
                        langtags.len()
                    ),
                ));
            };
            tagged(value, tag, dirs.get(index).copied().unwrap_or(0), sink, arg)?
        };
        out.push(literal.into());
    }
    Ok(out)
}

/// A single literal of a triple term.
#[cfg_attr(
    not(feature = "rdf-12"),
    allow(dead_code, reason = "only a triple term holds a single literal")
)]
fn literal(
    lit: RdfLiteral,
    dict: &Dictionaries,
    sink: &mut Sink<'_>,
    arg: &str,
) -> Result<Literal> {
    let value = lex(lit.lex, sink)?;
    let direction = u32::try_from(lit.direction).unwrap_or(u32::MAX);
    match lit.literal_kind {
        Some(rdf_literal::LiteralKind::Datatype(0)) => {
            Err(malformed(arg, "a literal has datatype 0, which is invalid"))
        }
        Some(rdf_literal::LiteralKind::Datatype(_)) if direction != 0 => {
            Err(malformed(arg, "a literal sets direction without langtag"))
        }
        Some(rdf_literal::LiteralKind::Datatype(id)) => Ok(Literal::new_typed_literal(
            value,
            dict.datatype(id, sink, arg)?,
        )),
        Some(rdf_literal::LiteralKind::Langtag(tag)) => tagged(value, &tag, direction, sink, arg),
        None if direction != 0 => Err(malformed(arg, "a literal sets direction without langtag")),
        None => Ok(Literal::new_simple_literal(value)),
    }
}

#[cfg(not(feature = "rdf-12"))]
fn triple_list(
    terms: Vec<super::proto::RdfTripleTerm>,
    _: &Dictionaries,
    _: &mut Budget,
    _: &mut Sink<'_>,
    _: &str,
) -> Result<Vec<Term>> {
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    Err(unsupported(
        "carries RDF 1.2 triple terms, which this build does not preserve. Build ikigai-rdf \
         with its `rdf-12` feature to read them",
    ))
}

#[cfg(feature = "rdf-12")]
fn triple_list(
    terms: Vec<RdfTripleTerm>,
    dict: &Dictionaries,
    budget: &mut Budget,
    sink: &mut Sink<'_>,
    arg: &str,
) -> Result<Vec<Term>> {
    let mut state = (0u32, 0u32);
    let mut out = Vec::with_capacity(terms.len());
    for term in terms {
        out.push(Term::Triple(Box::new(triple(
            term, &mut state, 1, dict, budget, sink, arg,
        )?)));
    }
    Ok(out)
}

#[cfg(feature = "rdf-12")]
fn triple_iri(
    iri: RdfIri,
    state: &mut (u32, u32),
    dict: &Dictionaries,
    sink: &mut Sink<'_>,
    arg: &str,
) -> Result<NamedNode> {
    let prefix = if iri.prefix_id == 0 {
        state.0
    } else {
        iri.prefix_id
    };
    let name = if iri.name_id == 0 {
        state.1.saturating_add(1)
    } else {
        iri.name_id
    };
    *state = (prefix, name);
    dict.iri(prefix, name, sink, arg)
}

/// One triple term. Recursion is bounded: `super::wire::preflight_frame` refused nesting past
/// [`crate::MAX_TURTLE_NESTING`] before prost built these, and `depth` checks it again.
#[cfg(feature = "rdf-12")]
fn triple(
    t: RdfTripleTerm,
    state: &mut (u32, u32),
    depth: usize,
    dict: &Dictionaries,
    budget: &mut Budget,
    sink: &mut Sink<'_>,
    arg: &str,
) -> Result<oxrdf::Triple> {
    use rdf_triple_term::{Object, Subject};
    if depth > crate::MAX_TURTLE_NESTING {
        return Err(malformed(
            arg,
            format!(
                "it nests RDF 1.2 triple terms deeper than {} (MAX_TURTLE_NESTING)",
                crate::MAX_TURTLE_NESTING
            ),
        ));
    }
    // Its three components, counted before they are built.
    budget.take(3)?;
    let subject: oxrdf::NamedOrBlankNode = match t.subject {
        Some(Subject::SIri(iri)) => triple_iri(iri, state, dict, sink, arg)?.into(),
        Some(Subject::SBnode(label)) => {
            sink.hold(label.len())?;
            blank(label, arg)?.into()
        }
        None => return Err(malformed(arg, "a triple term has no subject")),
    };
    let Some(p) = t.p_iri else {
        return Err(malformed(arg, "a triple term has no predicate"));
    };
    let predicate = triple_iri(p, state, dict, sink, arg)?;
    let object: Term = match t.object {
        Some(Object::OIri(iri)) => triple_iri(iri, state, dict, sink, arg)?.into(),
        Some(Object::OBnode(label)) => {
            sink.hold(label.len())?;
            blank(label, arg)?.into()
        }
        Some(Object::OLiteral(lit)) => literal(lit, dict, sink, arg)?.into(),
        Some(Object::OTripleTerm(inner)) => Term::Triple(Box::new(triple(
            *inner,
            state,
            depth + 1,
            dict,
            budget,
            sink,
            arg,
        )?)),
        None => return Err(malformed(arg, "a triple term has no object")),
    };
    Ok(oxrdf::Triple::new(subject, predicate, object))
}

const TYPE_NAMES: [&str; 4] = ["IRIs", "literals", "blank nodes", "triple terms"];

fn merge(lists: [Vec<Term>; 4], kinds: &[u8], arg: &str) -> Result<Vec<Term>> {
    let total: usize = lists.iter().map(Vec::len).sum();
    let used = lists.iter().filter(|l| !l.is_empty()).count();
    if kinds.is_empty() && used <= 1 {
        return Ok(lists
            .into_iter()
            .find(|l| !l.is_empty())
            .unwrap_or_default());
    }
    if kinds.len() != total.div_ceil(4) {
        return Err(malformed(
            arg,
            format!("kinds has {} bytes for {total} values", kinds.len()),
        ));
    }
    if !total.is_multiple_of(4) && kinds[kinds.len() - 1] >> (2 * (total % 4)) != 0 {
        return Err(malformed(
            arg,
            "the unused bits of the last byte of kinds are not 0",
        ));
    }
    let mut iters = lists.map(Vec::into_iter);
    let mut out = Vec::with_capacity(total);
    for j in 0..total {
        let k = ((kinds[j / 4] >> (2 * (j % 4))) & 3) as usize;
        let Some(value) = iters[k].next() else {
            return Err(malformed(
                arg,
                format!("kinds refers to more {} than the column has", TYPE_NAMES[k]),
            ));
        };
        out.push(value);
    }
    Ok(out)
}

fn corrupt(arg: &str, why: &str) -> ikigai_core::Error {
    malformed(arg, format!("corrupt layout: {why}"))
}

/// Expand `m` run values into `n` cells by the sequence layout. `n` is counted against the
/// budget before this allocates it.
fn layout(m: usize, layouts: &[u32], n: usize, arg: &str) -> Result<Vec<Option<u32>>> {
    let more = "the column decodes to more than row_count cells";
    let mut cells: Vec<Option<u32>> = Vec::with_capacity(n);
    let (mut i, mut k) = (0usize, 0usize);
    while k < layouts.len() {
        let token = layouts[k];
        k += 1;
        let (skip, repeat, code) = ((token >> 5) as usize, (token >> 4) & 1 == 0, token & 15);
        let length = if code == 15 {
            let Some(&ext) = layouts.get(k) else {
                return Err(corrupt(arg, "len_code 15 without an extension varint"));
            };
            k += 1;
            (ext as usize).saturating_add(15)
        } else {
            code as usize
        };
        if i.saturating_add(skip) > m {
            return Err(corrupt(arg, "skip runs past the last run value"));
        }
        if cells.len().saturating_add(skip) > n {
            return Err(corrupt(arg, more));
        }
        cells.extend((i..i + skip).map(|v| Some(v as u32)));
        i += skip;
        let (count, value) = if repeat {
            if i == m {
                return Err(corrupt(arg, "a repeat run starts past the last run value"));
            }
            i += 1;
            (length.saturating_add(2), Some((i - 1) as u32))
        } else {
            (length.saturating_add(1), None)
        };
        if cells.len().saturating_add(count) > n {
            return Err(corrupt(arg, more));
        }
        cells.extend(std::iter::repeat_n(value, count));
    }
    if cells.len() + (m - i) > n {
        return Err(corrupt(arg, more));
    }
    cells.extend((i..m).map(|v| Some(v as u32)));
    cells.resize(n, None);
    Ok(cells)
}

// --- encoding ---------------------------------------------------------------------------------

/// One lookup table on the writing side: each value has an id, and ids are reused in turn once
/// the table is full, never one that the batch being written still refers to.
#[derive(Debug)]
pub struct DictionaryEncoder {
    size: u32,
    ids: HashMap<String, u32>,
    owners: Vec<Option<String>>,
    next: u32,
    in_batch: Vec<bool>,
    batch_count: u32,
    pending: Vec<RdfLookupEntryPacked>,
    bytes: usize,
}

impl DictionaryEncoder {
    /// A table of `size` entries, at least one.
    pub fn new(size: u32) -> Self {
        let size = size.max(1);
        DictionaryEncoder {
            size,
            ids: HashMap::new(),
            owners: vec![None; size as usize + 1],
            next: 1,
            in_batch: vec![false; size as usize + 1],
            batch_count: 0,
            pending: Vec::new(),
            bytes: 0,
        }
    }

    /// The bytes of every entry in force, as a reader counts them against
    /// [`MAX_DICTIONARY_BYTES`].
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// How many more values the batch being written may use.
    pub fn room(&self) -> u32 {
        self.size - self.batch_count
    }

    /// The id of `value`, adding an entry when it has none. The caller checks
    /// [`DictionaryEncoder::room`] first.
    ///
    /// # Errors
    ///
    /// `Error::OverBudget` when every entry is in use by the batch being written.
    pub fn id(&mut self, value: &str) -> Result<u32> {
        let id = match self.ids.get(value) {
            Some(&id) => id,
            None => {
                if self.batch_count >= self.size {
                    return Err(over(format!(
                        "would need more than the {} table entries one batch may use. Write \
                         smaller batches",
                        self.size
                    )));
                }
                let mut id = self.next;
                while self.in_batch[id as usize] {
                    id = if id == self.size { 1 } else { id + 1 };
                }
                self.next = if id == self.size { 1 } else { id + 1 };
                if let Some(old) = self.owners[id as usize].take() {
                    self.bytes -= old.len();
                    self.ids.remove(&old);
                }
                self.bytes += value.len();
                self.owners[id as usize] = Some(value.to_owned());
                self.ids.insert(value.to_owned(), id);
                self.pending.push(RdfLookupEntryPacked {
                    id,
                    values: vec![value.to_owned()],
                });
                id
            }
        };
        if !self.in_batch[id as usize] {
            self.in_batch[id as usize] = true;
            self.batch_count += 1;
        }
        Ok(id)
    }

    /// The entries the batch must declare, and a fresh batch.
    pub fn take_batch(&mut self) -> Vec<RdfLookupEntryPacked> {
        self.in_batch.fill(false);
        self.batch_count = 0;
        std::mem::take(&mut self.pending)
    }
}

/// Builds one column, cell by cell.
#[derive(Debug, Default)]
pub struct ColumnEncoder {
    column: RdfColumn,
    kinds: Vec<u8>,
    values: usize,
    used: [bool; 4],
    langtags: HashMap<(String, u32), u32>,
    any_direction: bool,
    directions: Vec<u32>,
    bound: usize,
    unbound: usize,
}

impl ColumnEncoder {
    /// Add one cell: a term, or `None` for an unbound cell.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for an RDF 1.2 term this build cannot write.
    pub fn push(
        &mut self,
        term: Option<TermRef<'_>>,
        names: &mut DictionaryEncoder,
        datatypes: &mut DictionaryEncoder,
    ) -> Result<()> {
        let Some(term) = term else {
            self.unbound += 1;
            return Ok(());
        };
        self.flush_unbound();
        self.bound += 1;
        let kind = match term {
            TermRef::NamedNode(node) => {
                self.column.name_ids.push(names.id(node.as_str())?);
                0
            }
            TermRef::Literal(lit) => {
                self.push_literal(lit, datatypes)?;
                1
            }
            TermRef::BlankNode(node) => {
                self.column.bnodes.push(node.as_str().to_owned());
                2
            }
            #[cfg(feature = "rdf-12")]
            TermRef::Triple(triple) => {
                self.column
                    .triple_terms
                    .push(encode_triple(triple, names, datatypes)?);
                3
            }
            #[allow(
                unreachable_patterns,
                reason = "the triple-term variant exists only with rdf-12"
            )]
            _ => return Err(rdf12_unsupported()),
        };
        self.used[kind] = true;
        if self.values.is_multiple_of(4) {
            self.kinds.push(0);
        }
        let last = self.kinds.len() - 1;
        self.kinds[last] |= (kind as u8) << (2 * (self.values % 4));
        self.values += 1;
        Ok(())
    }

    fn push_literal(
        &mut self,
        lit: oxrdf::LiteralRef<'_>,
        datatypes: &mut DictionaryEncoder,
    ) -> Result<()> {
        let kind = literal_kind(lit)?;
        let k = match kind {
            LitKind::Simple => 0,
            LitKind::Typed => 2 * datatypes.id(lit.datatype().as_str())? - 1,
            LitKind::Tagged(tag, direction) => {
                let next = self.langtags.len() as u32;
                let index = *self
                    .langtags
                    .entry((tag.to_owned(), direction))
                    .or_insert_with(|| {
                        self.column.langtags.push(tag.to_owned());
                        self.directions.push(direction);
                        next
                    });
                self.any_direction |= direction != 0;
                2 * (index + 1)
            }
        };
        self.column.lex_values.push(lit.value().to_owned());
        self.column.literal_kinds.push(k);
        Ok(())
    }

    fn flush_unbound(&mut self) {
        if self.unbound > 0 {
            let length = self.unbound - 1;
            let skip = std::mem::take(&mut self.bound) as u32;
            if length < 15 {
                self.column
                    .layouts
                    .push((skip << 5) | (1 << 4) | length as u32);
            } else {
                self.column.layouts.push((skip << 5) | (1 << 4) | 15);
                self.column.layouts.push((length - 15) as u32);
            }
            self.unbound = 0;
        }
    }

    /// The finished column. A trailing run of unbound cells is left out, as the specification
    /// advises: a reader fills the rest of the rows with unbound cells.
    pub fn finish(mut self) -> RdfColumn {
        if self.used.iter().filter(|u| **u).count() > 1 {
            self.column.kinds = self.kinds;
        }
        if self.any_direction {
            self.column.langtag_directions = self.directions;
        }
        self.column
    }
}

enum LitKind<'a> {
    Simple,
    Typed,
    Tagged(&'a str, u32),
}

fn rdf12_unsupported() -> ikigai_core::Error {
    unsupported(
        "would carry an RDF 1.2 triple term or directional language string, which this build \
         does not preserve. Build ikigai-rdf with its `rdf-12` feature to write it",
    )
}

fn literal_kind(lit: oxrdf::LiteralRef<'_>) -> Result<LitKind<'_>> {
    if lit.datatype().as_str() == DIR_LANG_STRING {
        #[cfg(feature = "rdf-12")]
        if let (Some(tag), Some(dir)) = (lit.language(), lit.direction()) {
            let dir = match dir {
                oxrdf::BaseDirection::Ltr => 1,
                oxrdf::BaseDirection::Rtl => 2,
            };
            return Ok(LitKind::Tagged(tag, dir));
        }
        if cfg!(feature = "rdf-12") {
            return Err(ikigai_core::Error::InvalidArgument {
                name: "literal".into(),
                detail: "a literal typed rdf:dirLangString has no language tag or direction, so \
                         no reader could read it back: give it both, or another datatype"
                    .into(),
            });
        }
        return Err(rdf12_unsupported());
    }
    if let Some(tag) = lit.language() {
        return Ok(LitKind::Tagged(tag, 0));
    }
    if lit.datatype() == rdf::LANG_STRING {
        return Err(ikigai_core::Error::InvalidArgument {
            name: "literal".into(),
            detail: "a literal typed rdf:langString has no language tag, so no reader could \
                     read it back: give it a language tag, or another datatype"
                .into(),
        });
    }
    if lit.datatype() == xsd::STRING {
        return Ok(LitKind::Simple);
    }
    Ok(LitKind::Typed)
}

fn check_iri(iri: &str) -> Result<()> {
    if iri.len() > MAX_IRI_BYTES {
        return Err(over(format!(
            "would have an IRI of {} bytes, more than the {MAX_IRI_BYTES} a reader accepts \
             (MAX_IRI_BYTES). Shorten the IRI, or write it as a literal",
            iri.len()
        )));
    }
    Ok(())
}

/// Refuse a term this build cannot write, or that a reader with the same limits would refuse,
/// before anything of its statement is written, so a refusal leaves the encoder as it was.
///
/// # Errors
///
/// `Error::Unsupported` for an RDF 1.2 term without `rdf-12`; `Error::OverBudget` for an IRI
/// past [`MAX_IRI_BYTES`] or a literal past `literal_bytes`; `Error::InvalidArgument` for a
/// language string with no tag.
pub fn check_encodable(term: TermRef<'_>, literal_bytes: usize) -> Result<()> {
    // Without `rdf-12` the loop never comes round again: such a build cannot name the variant.
    #[cfg_attr(
        not(feature = "rdf-12"),
        allow(unused_mut, reason = "only a triple term's object is assigned")
    )]
    let mut term = term;
    #[cfg_attr(
        not(feature = "rdf-12"),
        allow(clippy::never_loop, reason = "without rdf-12 no term nests another")
    )]
    loop {
        match term {
            TermRef::NamedNode(node) => return check_iri(node.as_str()),
            TermRef::BlankNode(_) => return Ok(()),
            TermRef::Literal(lit) => {
                if lit.value().len() > literal_bytes {
                    return Err(over(format!(
                        "would have a literal of {} bytes, more than the {literal_bytes} a \
                         reader accepts (JellyLimits::literal_bytes, by default \
                         MAX_LITERAL_BYTES). Choose a larger JellyLimits::literal_bytes for both \
                         ends, or carry the value outside the stream",
                        lit.value().len()
                    )));
                }
                check_iri(lit.datatype().as_str())?;
                return literal_kind(lit).map(|_| ());
            }
            #[cfg(feature = "rdf-12")]
            TermRef::Triple(t) => {
                if let oxrdf::NamedOrBlankNode::NamedNode(node) = &t.subject {
                    check_iri(node.as_str())?;
                }
                check_iri(t.predicate.as_str())?;
                term = t.object.as_ref();
            }
            #[allow(
                unreachable_patterns,
                reason = "the triple-term variant exists only with rdf-12"
            )]
            _ => return Err(rdf12_unsupported()),
        }
    }
}

/// The most bytes a term may add to the tables: each IRI and datatype it names, in full.
pub fn table_bytes(term: TermRef<'_>) -> usize {
    match term {
        TermRef::NamedNode(n) => n.as_str().len(),
        TermRef::Literal(l) => l.datatype().as_str().len(),
        #[cfg(feature = "rdf-12")]
        TermRef::Triple(t) => {
            let s = match &t.subject {
                oxrdf::NamedOrBlankNode::NamedNode(n) => n.as_str().len(),
                oxrdf::NamedOrBlankNode::BlankNode(_) => 0,
            };
            s + t.predicate.as_str().len() + table_bytes(t.object.as_ref())
        }
        #[allow(
            unreachable_patterns,
            reason = "the triple-term variant exists only with rdf-12"
        )]
        _ => 0,
    }
}

/// How many distinct names and datatypes a term may need in the tables.
pub fn names_in(term: TermRef<'_>) -> (u32, u32) {
    match term {
        TermRef::NamedNode(_) => (1, 0),
        TermRef::Literal(_) => (0, 1),
        #[cfg(feature = "rdf-12")]
        TermRef::Triple(t) => {
            let (n, d) = names_in(t.object.as_ref());
            (n + 2, d)
        }
        #[allow(
            unreachable_patterns,
            reason = "the triple-term variant exists only with rdf-12"
        )]
        _ => (0, 0),
    }
}

#[cfg(feature = "rdf-12")]
fn encode_triple(
    t: &oxrdf::Triple,
    names: &mut DictionaryEncoder,
    datatypes: &mut DictionaryEncoder,
) -> Result<RdfTripleTerm> {
    use rdf_triple_term::{Object, Subject};
    let iri = |names: &mut DictionaryEncoder, node: &NamedNode| -> Result<RdfIri> {
        Ok(RdfIri {
            prefix_id: 0,
            name_id: names.id(node.as_str())?,
        })
    };
    let subject = match &t.subject {
        oxrdf::NamedOrBlankNode::NamedNode(node) => Subject::SIri(iri(names, node)?),
        oxrdf::NamedOrBlankNode::BlankNode(node) => Subject::SBnode(node.as_str().to_owned()),
    };
    let p_iri = Some(iri(names, &t.predicate)?);
    let object = match &t.object {
        Term::NamedNode(node) => Object::OIri(iri(names, node)?),
        Term::BlankNode(node) => Object::OBnode(node.as_str().to_owned()),
        Term::Literal(lit) => {
            let lit = lit.as_ref();
            let (literal_kind, direction) = match literal_kind(lit)? {
                LitKind::Simple => (None, 0),
                LitKind::Typed => (
                    Some(rdf_literal::LiteralKind::Datatype(
                        datatypes.id(lit.datatype().as_str())?,
                    )),
                    0,
                ),
                LitKind::Tagged(tag, dir) => (
                    Some(rdf_literal::LiteralKind::Langtag(tag.to_owned())),
                    dir as i32,
                ),
            };
            Object::OLiteral(RdfLiteral {
                lex: lit.value().to_owned(),
                literal_kind,
                direction,
            })
        }
        Term::Triple(inner) => {
            Object::OTripleTerm(Box::new(encode_triple(inner, names, datatypes)?))
        }
    };
    Ok(RdfTripleTerm {
        subject: Some(subject),
        p_iri,
        object: Some(object),
    })
}
