//! The one pass [`crate::check_json_nesting`] makes over caller JSON-LD: it reads the JSON
//! grammar as a parser that reads as it goes does, bounds the nesting of objects and arrays,
//! and builds the dependency graph of every JSON-LD context's terms, which it bounds after.
//!
//! No recursion: the open objects and arrays are a `Vec`, at most `MAX_JSON_NESTING` long, and
//! the graph is walked with an explicit stack. Time is linear in the body, plus a hash lookup
//! per term reference.

use crate::depth::{MAX_JSON_LD_CONTEXT_DEPTH, MAX_JSON_NESTING};
use ikigai_core::{Error, Result};
use std::collections::HashMap;

/// What a JSON value is to the context rule, decided when the value begins.
#[derive(Clone)]
enum Role {
    /// A document value: an `@context` key in an object here opens a context.
    Doc,
    /// The value of `@value` (a JSON literal is data), or a value the rule ignores.
    Ignore,
    /// A context, or an array of contexts. `parent` is the term whose scoped context it is.
    Context { parent: Option<usize> },
    /// The object defining a term: `node` in context `ctx`, named `term`.
    TermDef {
        node: usize,
        ctx: usize,
        term: String,
    },
}

#[derive(PartialEq)]
enum Expect {
    /// After `{`: a key or `}`.
    KeyOrEnd,
    /// After `,` in an object.
    Key,
    Colon,
    /// After `[`: a value or `]`.
    ValueOrEnd,
    /// After `:` or `,` in an array.
    Value,
    CommaOrEnd,
}

struct Frame {
    object: bool,
    role: Role,
    expect: Expect,
    /// The key just read, in an object.
    key: String,
    /// The context this object defines, when its role is `Context`.
    ctx: Option<usize>,
}

/// One context object: its terms by name (a repeated term is one node, with every
/// definition's dependencies), and the references its definitions make, resolved when the
/// object closes and every term in it is known.
#[derive(Default)]
struct Ctx {
    terms: HashMap<String, usize>,
    /// `(node, value, whole)`: `whole` is a mapping that may name a term outright, or by its
    /// prefix; otherwise only the prefix can (a term does not depend on itself).
    refs: Vec<(usize, String, bool)>,
}

#[derive(Default)]
struct Graph {
    edges: Vec<Vec<usize>>,
    contexts: Vec<Ctx>,
}

pub(crate) fn scan(bytes: &[u8], arg: &str) -> Result<()> {
    let mut graph = Graph::default();
    let mut stack: Vec<Frame> = Vec::new();
    let mut done = false;
    let mut i = 0;
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }
    let bad = |at: usize, what: &str| Error::InvalidArgument {
        name: arg.to_string(),
        detail: format!(
            "this JSON-LD is not well-formed JSON: {what} at byte {at}. Correct the JSON and \
             send it again"
        ),
    };
    while i < bytes.len() {
        let c = bytes[i];
        if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
            continue;
        }
        if done {
            return Err(bad(i, "text after the end of the document"));
        }
        // Punctuation that is not a value.
        if let Some(top) = stack.last_mut() {
            match (&top.expect, c) {
                (Expect::Colon, b':') => {
                    top.expect = Expect::Value;
                    i += 1;
                    continue;
                }
                (Expect::Colon, _) => return Err(bad(i, "a missing `:` after a key")),
                (Expect::CommaOrEnd, b',') => {
                    top.expect = if top.object {
                        Expect::Key
                    } else {
                        Expect::Value
                    };
                    i += 1;
                    continue;
                }
                (Expect::CommaOrEnd | Expect::KeyOrEnd, b'}') if top.object => {
                    let frame = stack.pop().unwrap();
                    if let Some(ctx) = frame.ctx {
                        graph.resolve(ctx);
                    }
                    finish(&mut stack, &mut done);
                    i += 1;
                    continue;
                }
                (Expect::CommaOrEnd | Expect::ValueOrEnd, b']') if !top.object => {
                    stack.pop();
                    finish(&mut stack, &mut done);
                    i += 1;
                    continue;
                }
                (Expect::CommaOrEnd, _) => return Err(bad(i, "a missing `,`")),
                (Expect::Key | Expect::KeyOrEnd, b'"') => {
                    let (key, next) = string(bytes, i).ok_or_else(|| bad(i, "a broken key"))?;
                    top.key = key;
                    top.expect = Expect::Colon;
                    i = next;
                    continue;
                }
                (Expect::Key | Expect::KeyOrEnd, _) => return Err(bad(i, "a missing key")),
                (Expect::Value | Expect::ValueOrEnd, _) => {}
            }
        }
        // A value begins here: decide its role from where it is.
        let role = match stack.last() {
            None => Role::Doc,
            Some(parent) => graph.role(parent),
        };
        match c {
            b'{' | b'[' => {
                if stack.len() >= MAX_JSON_NESTING {
                    return Err(Error::InvalidArgument {
                        name: arg.to_string(),
                        detail: format!(
                            "this JSON-LD nests JSON objects and arrays deeper than \
                             {MAX_JSON_NESTING} (MAX_JSON_NESTING): the JSON-LD expander \
                             recurses once per nested node object, where a stack overflow aborts \
                             the whole host, and re-reads a node's content once per level. Real \
                             JSON-LD nests about 10 deep at most; flatten this one"
                        ),
                    });
                }
                let object = c == b'{';
                let ctx = match (&role, object) {
                    (Role::Context { .. }, true) => {
                        graph.contexts.push(Ctx::default());
                        Some(graph.contexts.len() - 1)
                    }
                    _ => None,
                };
                if let Some(parent) = stack.last() {
                    graph.object_value(parent, object);
                }
                stack.push(Frame {
                    object,
                    role,
                    expect: if object {
                        Expect::KeyOrEnd
                    } else {
                        Expect::ValueOrEnd
                    },
                    key: String::new(),
                    ctx,
                });
                i += 1;
                continue;
            }
            b'"' => {
                let (value, next) = string(bytes, i).ok_or_else(|| bad(i, "a broken string"))?;
                if let Some(parent) = stack.last() {
                    graph.string_value(parent, value);
                }
                i = next;
            }
            b'-' | b'0'..=b'9' => i = number(bytes, i).ok_or_else(|| bad(i, "a broken number"))?,
            _ => {
                let rest = &bytes[i..];
                let word = [&b"true"[..], b"false", b"null"]
                    .into_iter()
                    .find(|w| rest.starts_with(w))
                    .ok_or_else(|| bad(i, "an unexpected character"))?;
                i += word.len();
            }
        }
        // A scalar value ended.
        finish(&mut stack, &mut done);
    }
    if !done {
        return Err(bad(bytes.len(), "the end of the text inside a value"));
    }
    graph.check(arg)
}

/// A value ended: its container now expects a comma or its end; at the top, the document ended.
fn finish(stack: &mut [Frame], done: &mut bool) {
    match stack.last_mut() {
        Some(top) => top.expect = Expect::CommaOrEnd,
        None => *done = true,
    }
}

impl Graph {
    fn node(&mut self) -> usize {
        self.edges.push(Vec::new());
        self.edges.len() - 1
    }

    /// The role of a value beginning in `parent` (for an object, under `parent.key`). A term
    /// key in a context object gets its node here, before its value is read.
    fn role(&mut self, parent: &Frame) -> Role {
        match (&parent.role, parent.object) {
            (Role::Doc, false) => Role::Doc,
            (Role::Doc, true) => match parent.key.as_str() {
                "@context" => Role::Context { parent: None },
                "@value" => Role::Ignore,
                _ => Role::Doc,
            },
            (Role::Ignore, _) => Role::Ignore,
            (Role::Context { parent }, false) => Role::Context { parent: *parent },
            (Role::Context { parent: scope }, true) => {
                let key = parent.key.as_str();
                if keyword_form(key) {
                    return Role::Ignore;
                }
                let ctx = parent.ctx.expect("a context object has a context");
                let node = match self.contexts[ctx].terms.get(key) {
                    Some(&node) => node,
                    None => {
                        let node = self.node();
                        self.contexts[ctx].terms.insert(key.to_string(), node);
                        node
                    }
                };
                // Every definition, repeated or not, is a call from the scoping term.
                if let Some(scope) = scope {
                    self.edges[*scope].push(node);
                }
                Role::TermDef {
                    node,
                    ctx,
                    term: key.to_string(),
                }
            }
            (Role::TermDef { node, .. }, true) => match parent.key.as_str() {
                "@context" => Role::Context {
                    parent: Some(*node),
                },
                _ => Role::Ignore,
            },
            (Role::TermDef { .. }, false) => Role::Ignore,
        }
    }

    /// An object or array begins in `parent`. A term defined by an object depends on its prefix.
    fn object_value(&mut self, parent: &Frame, object: bool) {
        if let (Role::Context { .. }, true, true) = (&parent.role, parent.object, object) {
            self.term_prefix(parent);
        }
    }

    /// A string value in `parent`.
    fn string_value(&mut self, parent: &Frame, value: String) {
        match (&parent.role, parent.object) {
            (Role::Context { .. }, true) => {
                self.term_prefix(parent);
                if value != parent.key {
                    if let Some((ctx, node)) = self.term(parent) {
                        self.contexts[ctx].refs.push((node, value, true));
                    }
                }
            }
            (Role::TermDef { node, ctx, term }, true) => {
                let key = parent.key.as_str();
                // `@id` equal to the term is not expanded; the others still are.
                if matches!(key, "@id" | "@type" | "@reverse" | "@index")
                    && !(key == "@id" && value == *term)
                {
                    self.contexts[*ctx].refs.push((*node, value, true));
                }
            }
            _ => {}
        }
    }

    /// The term `parent.key` names in the context object `parent`; `None` for a keyword, which
    /// [`Graph::role`] gave no node.
    fn term(&self, parent: &Frame) -> Option<(usize, usize)> {
        let ctx = parent.ctx?;
        let node = *self.contexts[ctx].terms.get(parent.key.as_str())?;
        Some((ctx, node))
    }

    fn term_prefix(&mut self, parent: &Frame) {
        if let Some((ctx, node)) = self.term(parent) {
            self.contexts[ctx]
                .refs
                .push((node, parent.key.clone(), false));
        }
    }

    /// A context object closed: every term in it is known, so its references resolve.
    fn resolve(&mut self, ctx: usize) {
        let Ctx { terms, refs } = std::mem::take(&mut self.contexts[ctx]);
        for (node, value, whole) in refs {
            // Every term the value could lead to is a dependency, whichever one wins: counting
            // too many is the safe direction.
            let exact = whole.then_some(value.as_str());
            for name in exact.into_iter().chain(prefixes(&value)) {
                if let Some(&dependency) = terms.get(name) {
                    self.edges[node].push(dependency);
                }
            }
        }
    }

    // COPY: the traversal is ikigai-jsonld's `context_depth::Graph::check`
    // (`src/context_depth.rs`, 0.6.3), which is private and reads a parsed value, with its
    // component walk moved out to `components` below. Change both together.
    fn check(&self, arg: &str) -> Result<()> {
        // Collapse cycles first, weighting each component by its size, an upper bound on a simple
        // call path inside it.
        let (components, component) = components(&self.edges);
        if components
            .iter()
            .any(|group| group.len() > MAX_JSON_LD_CONTEXT_DEPTH)
        {
            return Err(too_deep(arg));
        }
        // Tarjan emits sinks first, so every dependency outside a component has its depth.
        let mut depths = vec![0; components.len()];
        for (id, group) in components.iter().enumerate() {
            let mut dependency_depth = 0;
            for &node in group {
                for &child in &self.edges[node] {
                    let dependency = component[child];
                    if dependency != id {
                        dependency_depth = dependency_depth.max(depths[dependency]);
                    }
                }
            }
            depths[id] = group.len() + dependency_depth;
            if depths[id] > MAX_JSON_LD_CONTEXT_DEPTH {
                return Err(too_deep(arg));
            }
        }
        Ok(())
    }
}

/// The strongly connected components of a graph, sinks first (every edge out of a component leads
/// to an earlier one), and each node's component. Tarjan's algorithm with an explicit stack.
pub(crate) fn components(edges: &[Vec<usize>]) -> (Vec<Vec<usize>>, Vec<usize>) {
    let n = edges.len();
    let mut index = vec![None; n];
    let mut low = vec![0; n];
    let mut pending = vec![false; n];
    let mut component = vec![usize::MAX; n];
    let mut members = Vec::new();
    let mut components: Vec<Vec<usize>> = Vec::new();
    let mut serial = 0;
    for root in 0..n {
        if index[root].is_some() {
            continue;
        }
        index[root] = Some(serial);
        low[root] = serial;
        serial += 1;
        members.push(root);
        pending[root] = true;
        let mut stack = vec![(root, 0)];
        while let Some(&mut (node, ref mut next)) = stack.last_mut() {
            if let Some(&child) = edges[node].get(*next) {
                *next += 1;
                if let Some(child_index) = index[child] {
                    if pending[child] {
                        low[node] = low[node].min(child_index);
                    }
                } else {
                    index[child] = Some(serial);
                    low[child] = serial;
                    serial += 1;
                    members.push(child);
                    pending[child] = true;
                    stack.push((child, 0));
                }
            } else {
                stack.pop();
                if let Some(&(parent, _)) = stack.last() {
                    low[parent] = low[parent].min(low[node]);
                }
                if Some(low[node]) == index[node] {
                    let mut group = Vec::new();
                    loop {
                        let member = members.pop().unwrap();
                        pending[member] = false;
                        component[member] = components.len();
                        group.push(member);
                        if member == node {
                            break;
                        }
                    }
                    components.push(group);
                }
            }
        }
    }
    (components, component)
}

/// Whether a processor reads `text` as a keyword, defined or not: `@` and ASCII letters. Any
/// other name is a term, `@1` too.
pub(crate) fn keyword_form(text: &str) -> bool {
    text.strip_prefix('@')
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// The names a value's or a term's prefix may have: what is before the first colon, and, when
/// that is empty (`:p:rest`), what is before the second.
pub(crate) fn prefixes(text: &str) -> impl Iterator<Item = &str> {
    let (first, rest) = text.split_once(':').unwrap_or(("", ""));
    let second = match first {
        "" => rest.split_once(':').map(|(second, _)| second),
        _ => None,
    };
    [Some(first), second]
        .into_iter()
        .flatten()
        .filter(|name| !name.is_empty())
}

fn too_deep(arg: &str) -> Error {
    Error::InvalidArgument {
        name: arg.to_string(),
        detail: format!(
            "this JSON-LD has a context whose terms lead to one another more than \
             {MAX_JSON_LD_CONTEXT_DEPTH} deep (MAX_JSON_LD_CONTEXT_DEPTH), counting `@id`, \
             `@type`, `@reverse`, `@index`, a prefix before a colon and scoped contexts. Map those terms \
             to full IRIs to shorten the chain"
        ),
    }
}

/// The string opening at `bytes[at]` (a `"`), with its escapes decoded, and the index past its
/// closing quote; `None` for a bad escape or no closing quote.
pub(crate) fn string(bytes: &[u8], at: usize) -> Option<(String, usize)> {
    let mut out = Vec::new();
    let mut i = at + 1;
    loop {
        match *bytes.get(i)? {
            b'"' => return Some((String::from_utf8_lossy(&out).into_owned(), i + 1)),
            b'\\' => {
                let e = *bytes.get(i + 1)?;
                i += 2;
                let simple = match e {
                    b'"' => b'"',
                    b'\\' => b'\\',
                    b'/' => b'/',
                    b'b' => 0x08,
                    b'f' => 0x0C,
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'u' => {
                        let mut unit = hex4(bytes, i)?;
                        i += 4;
                        if (0xD800..0xDC00).contains(&unit)
                            && bytes.get(i) == Some(&b'\\')
                            && bytes.get(i + 1) == Some(&b'u')
                        {
                            if let Some(low) = hex4(bytes, i + 2) {
                                if (0xDC00..0xE000).contains(&low) {
                                    unit = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                                    i += 6;
                                }
                            }
                        }
                        let ch = char::from_u32(unit).unwrap_or('\u{FFFD}');
                        let mut buf = [0; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        continue;
                    }
                    _ => return None,
                };
                out.push(simple);
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
}

fn hex4(bytes: &[u8], at: usize) -> Option<u32> {
    let digits = bytes.get(at..at + 4)?;
    let text = std::str::from_utf8(digits).ok()?;
    if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(text, 16).ok()
}

/// The index past the JSON number at `at`, or `None` if it is not one. Its size is not
/// checked: `1e999` is a number to the grammar, and the scan reads on past it.
fn number(bytes: &[u8], at: usize) -> Option<usize> {
    let digits = |mut i: usize| {
        let start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        (i > start).then_some(i)
    };
    let mut i = at;
    if bytes[i] == b'-' {
        i += 1;
    }
    if bytes.get(i) == Some(&b'0') {
        i += 1;
    } else {
        i = digits(i)?;
    }
    if bytes.get(i) == Some(&b'.') {
        i = digits(i + 1)?;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        i = digits(i)?;
    }
    Some(i)
}
