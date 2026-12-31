//! [`check_json_ld_expansion`]: how many bytes JSON-LD holds once it is expanded, bounded from
//! its text, before the parse.
//!
//! A node object is expanded whole, since its `@context` may come last, so its size is worked
//! out from the text and not counted quad by quad. This reads the text twice, each time with no
//! recursion. The first pass gathers every context's
//! definitions into one graph of names and bounds how long each name may become; the second adds
//! up what the document's keys and values come to at those lengths. Both count too much rather
//! than too little.

use crate::json_scan::{components, keyword_form, prefixes, string};
use ikigai_core::{Error, Result};
use std::collections::HashMap;

/// What each string, number, boolean, null and object of the document costs besides its names:
/// the parser's events for it, its quad, and the quad's allocations.
const VALUE_COST: usize = 640;

/// What an object costs besides, and a string, which may become a node of its own.
const NODE_COST: usize = 384;

/// What each value costs besides when the document has a list: a list node's two quads for one.
const LIST_COST: usize = 640;

/// What each value costs besides when a term has a container that is more than a list or a set:
/// up to two more quads, for an index and its value.
const CONTAINER_COST: usize = 1280;

/// What each key costs besides its name.
const KEY_COST: usize = 128;

/// What each token costs while the parser holds the document's events.
const TOKEN_COST: usize = 64;

/// What each token costs besides for each object around it: the parser keeps an object's events
/// until it ends, and an object within it keeps its own again.
const NESTED_TOKEN_COST: usize = 208;

/// What one term costs in an active context besides its names.
const TERM_COST: usize = 768;

/// What one error costs besides twice the name it is about.
const ERROR_COST: usize = 320;

/// What an error costs besides for each scoped context around the one it is about.
const NESTED_ERROR_COST: usize = 64;

/// The containers a term may have.
const CONTAINERS: [&str; 7] = [
    "@graph",
    "@id",
    "@index",
    "@language",
    "@list",
    "@set",
    "@type",
];

/// What the parser holds for any document, however small.
const PARSER_COST: usize = 32 << 10;

/// The subject of an object with no `@id`: a blank node's label, or a list node's.
const BLANK: usize = 48;

/// The names every context has: `@vocab` and `@base`.
const VOCAB: usize = 0;
const BASE: usize = 1;

/// Refuse JSON-LD that may hold more than `max` bytes once it is expanded, without parsing it.
///
/// It bounds three things together: the active contexts the expander keeps (every term's IRI in
/// full, once for each context that may be in force at once, and what is said of a context that
/// is refused); the events it keeps for each object still open, once per object around them; and
/// the quads (every subject, predicate, object, graph name, datatype and language tag in full,
/// once per quad, and a fixed cost per value).
///
/// The names come from the document's own contexts. A term is at most as long as its own value
/// and the longest name that value's prefix may lead to; a relative name adds `@vocab` or the
/// base; terms that lead to one another across contexts, or a relative `@vocab` or `@base`
/// written more than once, add up. Every value counts each name it is written under, up to the
/// top of the document. So the count is an estimate that errs high, usually two to six times
/// what the parser holds (`tests/parsed_bytes.rs` holds it to the parser).
///
/// `base` is the base IRI the parser is given, if any. It first applies
/// [`check_json_nesting`](crate::check_json_nesting), so it reads only well-formed JSON nested
/// at most [`MAX_JSON_NESTING`](crate::MAX_JSON_NESTING) deep. Time is close to linear in the
/// text. A refusal names `arg`.
///
/// Give it [`DEFAULT_MAX_PARSED_BYTES`](crate::DEFAULT_MAX_PARSED_BYTES), a smaller maximum where
/// several writers are served at once, or a larger one for a large document you trust.
///
/// # Errors
///
/// [`Error::OverBudget`] past `max`; what `check_json_nesting` refuses, as it does.
///
/// ```
/// use ikigai_rdf::{check_json_ld_expansion, DEFAULT_MAX_PARSED_BYTES};
///
/// let doc = br#"{"@context": {"ex": "urn:ex:"}, "@id": "ex:s", "ex:p": ["a", "b"]}"#;
/// assert!(check_json_ld_expansion(doc, None, DEFAULT_MAX_PARSED_BYTES, "content").is_ok());
/// let refusal = check_json_ld_expansion(doc, None, 1000, "content").unwrap_err().to_string();
/// assert!(refusal.starts_with("over budget: `content`"), "{refusal}");
/// ```
pub fn check_json_ld_expansion(
    bytes: &[u8],
    base: Option<&str>,
    max: usize,
    arg: &str,
) -> Result<()> {
    crate::check_json_nesting(bytes, arg)?;
    if expansion(bytes, base, max) > max {
        return Err(Error::OverBudget {
            detail: format!(
                "`{arg}` may hold more than {max} bytes once its JSON-LD is expanded, the most \
                 allowed here, counting the IRIs of its contexts' terms in full, and every name a \
                 value is written under once per value. Shorten the IRIs its terms, @vocab and \
                 @base stand for, or split it into smaller documents"
            ),
        });
    }
    Ok(())
}

/// What `bytes` may hold once expanded; once past `max`, any number past it. `bytes` is JSON
/// `check_json_nesting` accepts.
fn expansion(bytes: &[u8], base: Option<&str>, max: usize) -> usize {
    let names = Names::read(bytes, base.map_or(0, str::len));
    document(bytes, &names, max)
}

enum Token {
    /// `{` (true) or `[`.
    Open(bool),
    Close,
    Key(String),
    Text(String),
    /// A number, `true`, `false` or `null`, by its length.
    Scalar(usize),
}

/// The tokens of well-formed JSON.
struct Tokens<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Tokens<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        let at = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            3
        } else {
            0
        };
        Tokens { bytes, at }
    }

    fn space(&mut self, skip: &[u8]) {
        while self.bytes.get(self.at).is_some_and(|b| skip.contains(b)) {
            self.at += 1;
        }
    }
}

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        self.space(b" \t\r\n,:");
        Some(match *self.bytes.get(self.at)? {
            open @ (b'{' | b'[') => {
                self.at += 1;
                Token::Open(open == b'{')
            }
            b'}' | b']' => {
                self.at += 1;
                Token::Close
            }
            b'"' => {
                let (text, next) = string(self.bytes, self.at)?;
                self.at = next;
                self.space(b" \t\r\n");
                match self.bytes.get(self.at) {
                    Some(b':') => Token::Key(text),
                    _ => Token::Text(text),
                }
            }
            _ => {
                let start = self.at;
                while self
                    .bytes
                    .get(self.at)
                    .is_some_and(|b| !b" \t\r\n,:]}".contains(b))
                {
                    self.at += 1;
                }
                Token::Scalar(self.at - start)
            }
        })
    }
}

/// Where in the document the first pass is.
#[derive(Clone, Copy)]
enum Place {
    Document,
    /// A `@context` value, or an array of them; `scope` is the scoped context it is within.
    Context {
        scope: Option<usize>,
    },
    /// The object that defines the term `name`.
    Term {
        name: usize,
        scope: Option<usize>,
    },
    /// Anything else inside a context.
    Raw {
        scope: Option<usize>,
    },
}

/// What a string of a context says about a name.
#[derive(Clone, Copy, PartialEq)]
enum Says {
    /// What the term stands for.
    Mapping,
    /// The term itself, which is what it stands for when nothing else says.
    Key,
    Type,
    Index,
    Vocab,
    Base,
}

struct Definition {
    name: usize,
    says: Says,
    text: String,
    scope: Option<usize>,
}

/// One scoped context, and what its definitions hold.
struct Scope {
    term: usize,
    within: Option<usize>,
    held: usize,
    /// How many null contexts it has.
    nulls: usize,
    /// How many scoped contexts it is within.
    level: usize,
}

impl Scope {
    /// A context of `term`'s own that costs `held` bytes so far, within another or not.
    fn new(scopes: &[Self], term: usize, within: Option<usize>, held: usize) -> Self {
        Self {
            term,
            within,
            held,
            nulls: 0,
            level: within.map_or(0, |scope| scopes[scope].level + 1),
        }
    }
}

/// Every name the contexts of one document define, taken together whichever context defines it,
/// and how long each may become.
#[derive(Default)]
struct Names {
    ids: HashMap<String, usize>,
    /// The longest IRI each may stand for.
    longest: Vec<usize>,
    /// What reading each term's scoped contexts once may hold.
    scoped: Vec<usize>,
    /// Whether each may be an alias of `@id` or `@nest`.
    alias: Vec<bool>,
    /// Whether a prefix or `@vocab` could spell a keyword (it ends in `@`), so any key may be
    /// one.
    odd: bool,
    datatype: usize,
    index: usize,
    language: usize,
    list: bool,
    /// Whether a term has a container that is more than a list or a set.
    container: bool,
    /// What the contexts hold, all copies of them.
    contexts: usize,
}

impl Names {
    fn id_of(&mut self, name: &str) -> usize {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.ids.len();
        self.ids.insert(name.to_string(), id);
        id
    }

    fn read(bytes: &[u8], base: usize) -> Names {
        struct Frame {
            place: Place,
            object: bool,
            key: String,
            /// Whether this object has a `@context`, and how many objects inside it that have
            /// one are within one another.
            context: bool,
            below: usize,
        }
        let mut names = Names::default();
        assert_eq!((names.id_of("@vocab"), names.id_of("@base")), (VOCAB, BASE));
        let mut definitions: Vec<Definition> = Vec::new();
        let mut scopes: Vec<Scope> = Vec::new();
        let (mut held, mut tokens, mut depth, mut nested) = (0usize, 0usize, 0usize, 0usize);
        let mut stack: Vec<Frame> = Vec::new();
        let two_bases = base.saturating_mul(2);
        // A null context over protected terms is an error about each of them.
        let (mut nulls, mut protected, mut errors, mut named) = (0usize, false, 0usize, 0usize);
        let mut hold = |scopes: &mut Vec<Scope>, scope: Option<usize>, bytes: usize| match scope {
            Some(scope) => {
                let scope = &mut scopes[scope];
                scope.held = scope
                    .held
                    .saturating_add(bytes)
                    .saturating_add(scope.level * NESTED_ERROR_COST);
            }
            None => held = held.saturating_add(bytes),
        };
        for token in Tokens::new(bytes) {
            tokens += 1;
            match token {
                Token::Open(object) => {
                    let place = match stack.last() {
                        None => Place::Document,
                        Some(parent) => match (parent.place, parent.object) {
                            (Place::Document, true) if parent.key == "@context" => {
                                Place::Context { scope: None }
                            }
                            (Place::Document, _) => Place::Document,
                            (Place::Context { scope }, false) => Place::Context { scope },
                            (Place::Context { scope }, true) if keyword_form(&parent.key) => {
                                Place::Raw { scope }
                            }
                            (Place::Context { scope }, true) => Place::Term {
                                name: names.id_of(&parent.key),
                                scope,
                            },
                            (Place::Term { name, scope }, true) if parent.key == "@context" => {
                                // Its definition keeps the base it is read against.
                                scopes.push(Scope::new(&scopes, name, scope, base));
                                Place::Context {
                                    scope: Some(scopes.len() - 1),
                                }
                            }
                            (Place::Term { scope, .. } | Place::Raw { scope }, _) => {
                                Place::Raw { scope }
                            }
                        },
                    };
                    // An array in a list of contexts, or anything that is not a name within a
                    // term's list, is an error, each time a scoped context is read. The list of
                    // a term's containers is not one by itself.
                    let containers = matches!(
                        stack.last(),
                        Some(Frame { place: Place::Term { .. }, key, .. }) if key == "@container"
                    );
                    if let (Place::Context { scope }, false) | (Place::Raw { scope }, _) =
                        (place, object)
                    {
                        let error = if containers { TOKEN_COST } else { ERROR_COST };
                        hold(&mut scopes, scope, error);
                    }
                    // An array's strings are its key's. Only `@container` is asked about, so no
                    // other key is copied, however long it is or many the arrays under it.
                    let key = match (place, stack.last()) {
                        (Place::Raw { .. }, Some(parent))
                            if !object && parent.key == "@container" =>
                        {
                            parent.key.clone()
                        }
                        _ => String::new(),
                    };
                    stack.push(Frame {
                        place,
                        object,
                        key,
                        context: false,
                        below: 0,
                    });
                    depth = depth.max(stack.len());
                }
                Token::Close => {
                    if let Some(frame) = stack.pop() {
                        let below = frame.below + usize::from(frame.context);
                        match stack.last_mut() {
                            Some(parent) => parent.below = parent.below.max(below),
                            None => nested = nested.max(below),
                        }
                    }
                }
                Token::Key(key) => {
                    let Some(frame) = stack.last_mut() else {
                        continue;
                    };
                    match frame.place {
                        Place::Document => {
                            frame.context |= key == "@context";
                            names.list |= key == "@list";
                        }
                        Place::Context { scope } => {
                            hold(&mut scopes, scope, TERM_COST);
                            protected |= key == "@protected";
                            if !keyword_form(&key) {
                                named += 1;
                                errors = errors
                                    .saturating_add(ERROR_COST)
                                    .saturating_add(key.len().saturating_mul(2));
                                names.odd |= key.ends_with('@');
                                definitions.push(Definition {
                                    name: names.id_of(&key),
                                    says: Says::Key,
                                    text: key.clone(),
                                    scope,
                                });
                            }
                        }
                        Place::Term { scope, .. } | Place::Raw { scope } => {
                            protected |= key == "@protected";
                            hold(&mut scopes, scope, TOKEN_COST + key.len());
                        }
                    }
                    frame.key = key;
                }
                Token::Text(text) => {
                    names.list |= text == "@list";
                    let Some(frame) = stack.last() else { continue };
                    names.container |=
                        matches!(frame.place, Place::Term { .. } | Place::Raw { .. })
                            && frame.key == "@container"
                            && !matches!(text.as_str(), "@list" | "@set");
                    let (name, says, scope) = match (frame.place, frame.object) {
                        (Place::Document, _) => continue,
                        (Place::Context { scope }, true) => match frame.key.as_str() {
                            "@vocab" => (VOCAB, Says::Vocab, scope),
                            "@base" => (BASE, Says::Base, scope),
                            key if keyword_form(key) => {
                                if key == "@language" {
                                    names.language = names.language.max(text.len());
                                }
                                hold(&mut scopes, scope, TOKEN_COST + text.len());
                                continue;
                            }
                            key => (names.id_of(key), Says::Mapping, scope),
                        },
                        (Place::Term { name, scope }, true) => match frame.key.as_str() {
                            "@id" | "@reverse" => (name, Says::Mapping, scope),
                            "@type" => (name, Says::Type, scope),
                            "@index" => (name, Says::Index, scope),
                            // A scoped context that is a name, not an object or an array: its
                            // definition keeps the base it is read against too.
                            "@context" => {
                                let kept = two_bases.saturating_add(TOKEN_COST + text.len());
                                scopes.push(Scope::new(&scopes, name, scope, kept));
                                continue;
                            }
                            key => {
                                if key == "@language" {
                                    names.language = names.language.max(text.len());
                                }
                                hold(&mut scopes, scope, TOKEN_COST + text.len());
                                continue;
                            }
                        },
                        (Place::Raw { scope }, _) if CONTAINERS.contains(&&*text) => {
                            hold(&mut scopes, scope, TOKEN_COST + text.len());
                            continue;
                        }
                        (Place::Context { scope }, false) | (Place::Raw { scope }, _) => {
                            let error = ERROR_COST.saturating_add(text.len().saturating_mul(2));
                            hold(&mut scopes, scope, error);
                            continue;
                        }
                        (Place::Term { scope, .. }, _) => {
                            hold(&mut scopes, scope, TOKEN_COST + text.len());
                            continue;
                        }
                    };
                    names.odd |= text.ends_with('@');
                    definitions.push(Definition {
                        name,
                        says,
                        text,
                        scope,
                    });
                }
                Token::Scalar(length) => {
                    let Some(frame) = stack.last() else { continue };
                    let kept = TOKEN_COST + length;
                    match (frame.place, frame.object) {
                        (Place::Document, _) => {
                            nulls += usize::from(frame.object && frame.key == "@context");
                        }
                        // A null context starts a new one, and may keep the one before it: each
                        // has its base, and the document's. So does a term's.
                        (Place::Context { scope }, false) => {
                            match scope {
                                Some(scope) => scopes[scope].nulls += 1,
                                None => nulls += 1,
                            }
                            let null = TERM_COST.saturating_add(two_bases);
                            hold(&mut scopes, scope, null.saturating_add(kept));
                        }
                        (Place::Term { name, scope }, true) if frame.key == "@context" => {
                            let kept = two_bases.saturating_add(kept);
                            let null = Scope::new(&scopes, name, scope, kept);
                            scopes.push(Scope { nulls: 1, ..null });
                        }
                        (Place::Raw { scope }, _) => hold(&mut scopes, scope, ERROR_COST),
                        (Place::Context { scope } | Place::Term { scope, .. }, _) => {
                            hold(&mut scopes, scope, kept);
                        }
                    }
                }
            }
        }
        if !protected {
            errors = 0;
        }
        for scope in &mut scopes {
            let nested = named.saturating_mul(scope.level * NESTED_ERROR_COST);
            let errors = scope.nulls.saturating_mul(errors.saturating_add(nested));
            scope.held = scope
                .held
                .saturating_add(if protected { errors } else { 0 });
        }
        // A scoped context is read again for each value it applies to.
        let repeats = if scopes.is_empty() { 1 } else { tokens };
        names.measure(&definitions, base, repeats);
        for definition in &definitions {
            let length = names
                .before(&definition.text, definition.says == Says::Base)
                .saturating_add(definition.text.len());
            match definition.says {
                Says::Type if !keyword_form(&definition.text) => {
                    names.datatype = names.datatype.max(length);
                }
                Says::Index => names.index = names.index.max(length),
                _ => {}
            }
            hold(
                &mut scopes,
                definition.scope,
                length.saturating_add(definition.text.len()),
            );
        }
        // A scoped context is made after the one it is within, so its sum is complete here.
        names.scoped = vec![0; names.longest.len()];
        for i in (0..scopes.len()).rev() {
            let Scope {
                term,
                within,
                held: bytes,
                ..
            } = scopes[i];
            names.scoped[term] = names.scoped[term].saturating_add(bytes);
            hold(&mut scopes, within, bytes);
        }
        // The contexts in force at once: the empty one and the one being built; one for each
        // object within another that has a `@context`; and where a term has a scoped context, up
        // to three for each level (its property's, its type's, and the one to return to).
        let copies = 2 + nested + if scopes.is_empty() { 0 } else { 3 * depth };
        names.contexts = held
            .saturating_add(names.longest[VOCAB])
            .saturating_add(names.longest[BASE])
            .saturating_add(base)
            .saturating_mul(copies)
            .saturating_add(nulls.saturating_mul(errors));
        names
    }

    /// How long each name may become: its own longest text and the longest name that text may
    /// lead to. Names that lead to one another (possible only across contexts), and a relative
    /// `@vocab` or `@base`, which extends the one before it, add up every text they are given,
    /// `repeats` times.
    fn measure(&mut self, definitions: &[Definition], base: usize, repeats: usize) {
        let n = self.ids.len();
        let (mut own, mut sum) = (vec![0usize; n], vec![0usize; n]);
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut extends = vec![false; n];
        self.alias = vec![false; n];
        own[BASE] = base;
        sum[BASE] = base;
        for definition in definitions {
            let (name, text) = (definition.name, definition.text.as_str());
            if matches!(definition.says, Says::Type | Says::Index) {
                continue;
            }
            own[name] = own[name].max(text.len());
            sum[name] = sum[name].saturating_add(text.len());
            if definition.says == Says::Base {
                extends[BASE] |= !absolute(text);
                continue;
            }
            if keyword_form(text) {
                self.alias[name] |= matches!(text, "@id" | "@nest");
                continue;
            }
            if definition.says != Says::Key {
                if let Some(&other) = self.ids.get(text) {
                    // Possibly an alias of an alias.
                    if other != name {
                        self.alias[name] = true;
                        edges[name].push(other);
                    }
                }
            } else if text.contains('/') {
                edges[name].push(BASE);
            }
            // A term is never its own prefix.
            edges[name].extend(
                prefixes(text)
                    .filter_map(|prefix| self.ids.get(prefix))
                    .filter(|&&other| other != name),
            );
            if !absolute(text) {
                match name {
                    // It extends the one before it, or is resolved against the base.
                    VOCAB => {
                        extends[VOCAB] = true;
                        edges[VOCAB].push(BASE);
                    }
                    _ => edges[name].push(VOCAB),
                }
            }
        }
        let (groups, group_of) = components(&edges);
        self.longest = vec![0; n];
        for (id, group) in groups.iter().enumerate() {
            let before = group
                .iter()
                .flat_map(|&name| &edges[name])
                .filter(|&&other| group_of[other] != id)
                .map(|&other| self.longest[other])
                .max()
                .unwrap_or(0);
            let within = match group.as_slice() {
                [one] if !extends[*one] => own[*one],
                many => many
                    .iter()
                    .fold(0usize, |total, &name| total.saturating_add(sum[name]))
                    .saturating_mul(repeats),
            };
            for &name in group {
                self.longest[name] = within.saturating_add(before);
            }
        }
    }

    /// The longest name `text` may be put after: what its prefix, or the whole of it, stands for,
    /// or for a relative name `@vocab`, or the base when it is resolved `against_base`. A keyword
    /// stands for itself, but under a container it may be a name like any other.
    fn before(&self, text: &str, against_base: bool) -> usize {
        if keyword_form(text) && !(self.container && against_base) {
            return 0;
        }
        let named = std::iter::once(text)
            .chain(prefixes(text))
            .filter_map(|name| self.ids.get(name))
            .map(|&id| self.longest[id])
            .max()
            .unwrap_or(0);
        let relative = match (self.longest[VOCAB], self.longest[BASE]) {
            (0, 0) => 0,
            _ if absolute(text) => 0,
            (vocab, base) if against_base || text.contains('/') => vocab.max(base),
            (vocab, _) => vocab,
        };
        named.max(relative)
    }

    /// Whether `key` may be written for `keyword`, which is `@id` or `@nest`.
    fn may_be(&self, key: &str, keyword: &str) -> bool {
        key == keyword || self.odd || self.ids.get(key).is_some_and(|&id| self.alias[id])
    }

    fn scoped(&self, name: &str) -> usize {
        // Twice: a definition that is not valid is told about in up to two errors, which the
        // parser keeps for each value.
        self.ids
            .get(name)
            .map_or(0, |&id| self.scoped[id].saturating_mul(2))
    }
}

/// Whether the parser leaves `text` as it is when no term or prefix claims it: an absolute IRI,
/// or a blank node.
fn absolute(text: &str) -> bool {
    text.starts_with("_:") || oxrdf::NamedNode::new(text).is_ok()
}

/// The second pass: what the document holds, its contexts included.
fn document(bytes: &[u8], names: &Names, max: usize) -> usize {
    struct Frame {
        object: bool,
        /// What the key being read costs each value under it.
        key: usize,
        may_be_id: bool,
        /// Whether the object under the key may be this one's own members, its `@id` among them.
        may_be_nest: bool,
        /// The values under this key, and under the keys before it.
        under_key: usize,
        values: usize,
        subject: usize,
        /// The events inside, and the most the objects inside keep at once.
        events: usize,
        deepest: usize,
    }
    let mut total = PARSER_COST
        .saturating_add(names.contexts)
        .saturating_add(bytes.len());
    let every = names
        .index
        .saturating_add(match (names.container, names.list) {
            (true, _) => VALUE_COST + CONTAINER_COST,
            (false, true) => VALUE_COST + LIST_COST,
            (false, false) => VALUE_COST,
        });
    // The quads a value may come to, each with the graph's name: a list or a container adds some.
    // Under a container a key may be that name.
    let quads = match (names.container, names.list) {
        (true, _) => 3,
        (false, true) => 2,
        (false, false) => 1,
    };
    // And there each value may have the key twice: what it is about, or its type.
    let keys = match (names.container, names.list) {
        (true, true) => 3,
        (true, false) => 2,
        (false, _) => 1,
    };
    let mut stack: Vec<Frame> = Vec::new();
    // Inside a `@context`: how many brackets are open, or that its value is next.
    let mut skipping: Option<usize> = None;
    let mut nested = 0;
    for token in Tokens::new(bytes) {
        total = total.saturating_add(TOKEN_COST);
        if let Some(frame) = stack.last_mut() {
            frame.events += NESTED_TOKEN_COST;
        }
        if total > max {
            return total;
        }
        if let Some(open) = &mut skipping {
            match token {
                Token::Open(_) => *open += 1,
                Token::Close => *open -= 1,
                _ => {}
            }
            if *open == 0 {
                skipping = None;
            }
            continue;
        }
        match token {
            Token::Open(object) => stack.push(Frame {
                object,
                key: 0,
                may_be_id: false,
                may_be_nest: !object && stack.last().is_some_and(|parent| parent.may_be_nest),
                under_key: 0,
                values: 0,
                subject: BLANK,
                events: 0,
                deepest: 0,
            }),
            Token::Close => {
                let Some(mut frame) = stack.pop() else {
                    continue;
                };
                total = total.saturating_add(frame.under_key.saturating_mul(frame.key));
                frame.values += frame.under_key;
                if frame.object {
                    // The object is a value too.
                    frame.values += 1;
                    total = total
                        .saturating_add(every)
                        .saturating_add(NODE_COST)
                        .saturating_add(
                            frame
                                .values
                                .saturating_mul(frame.subject)
                                .saturating_mul(quads),
                        );
                } else if names.list {
                    // An array may be a list, inside another list too, and an empty one has nodes.
                    frame.values += 1;
                    total = total.saturating_add(every);
                }
                // Objects side by side are not kept at once, only those within one another.
                let kept =
                    frame
                        .deepest
                        .saturating_add(if frame.object { frame.events } else { 0 });
                match stack.last_mut() {
                    Some(parent) => {
                        parent.under_key += frame.values;
                        parent.events += frame.events;
                        parent.deepest = parent.deepest.max(kept);
                        if parent.may_be_nest {
                            parent.subject = parent.subject.max(frame.subject);
                        }
                    }
                    None => nested = nested.max(kept),
                }
            }
            Token::Key(key) => {
                let Some(frame) = stack.last_mut() else {
                    continue;
                };
                total = total.saturating_add(frame.under_key.saturating_mul(frame.key));
                frame.values += std::mem::take(&mut frame.under_key);
                if key == "@context" {
                    frame.key = 0;
                    skipping = Some(0);
                    continue;
                }
                // Under a container a key may be an `@id`, which is resolved against the base.
                let before = names.before(&key, names.container);
                let length = before.saturating_add(key.len());
                // The parser may reserve twice what it puts a name after.
                total = total
                    .saturating_add(length)
                    .saturating_add(before)
                    .saturating_add(KEY_COST);
                frame.key = length
                    .saturating_mul(keys)
                    .saturating_add(names.scoped(&key));
                frame.may_be_id = names.may_be(&key, "@id");
                frame.may_be_nest = names.may_be(&key, "@nest");
            }
            Token::Text(text) => {
                let before = names.before(&text, true);
                let length = before.saturating_add(text.len());
                total = total
                    .saturating_add(every)
                    .saturating_add(NODE_COST)
                    .saturating_add(length)
                    .saturating_add(before)
                    .saturating_add(names.datatype)
                    .saturating_add(names.language)
                    .saturating_add(names.scoped(&text));
                if let Some(frame) = stack.last_mut() {
                    frame.under_key += 1;
                    if frame.object && frame.may_be_id {
                        frame.subject = frame.subject.max(length);
                    }
                }
            }
            Token::Scalar(length) => {
                total = total
                    .saturating_add(every)
                    .saturating_add(length)
                    .saturating_add(names.datatype);
                if let Some(frame) = stack.last_mut() {
                    frame.under_key += 1;
                }
            }
        }
    }
    total.saturating_add(nested)
}
