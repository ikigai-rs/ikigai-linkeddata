//! `ikigai-sparql` — SPARQL query as ikigai resources.
//!
//! `urn:sparql:select` / `:ask` / `:describe` / `:construct` run a `query=<sparql>` over
//! one or more `graph=<uri>` **sources resolved through the kernel** — a graph can be any
//! resolvable resource (a remote document via `urn:http:get`, a file, a store's named
//! graph). Federation is just listing graphs: `graph=` takes a comma/space-separated list,
//! each loaded as a named graph (named by its URI) with the query's default graph set to
//! their union — so simple queries span all of them and `GRAPH <uri> { … }` addresses one.
//! A query that states its own dataset (`FROM <uri>`, `FROM NAMED <uri>`) gets exactly that
//! dataset instead, on both variants (ledger #840; see `evaluate`). The bundled
//! vocabulary below is then in the default graph only if a `FROM <urn:ikigai:vocab>` names it.
//!
//! The **ikigai vocabulary** (`urn:ikigai:vocab` — the `ns#` ontology: `ik:Transreptor
//! rdfs:subClassOf ik:Endpoint` and the property defs) is loaded by default as a named
//! graph and folded into the union default graph, so a catalog query can join endpoint
//! *instances* against the *schema* with no extra `graph=` — e.g.
//! `?e rdf:type/rdfs:subClassOf* ik:Endpoint` walks the class hierarchy (Oxigraph has no
//! reasoner, so the `subClassOf` axiom is traversed explicitly via a property path).
//! Because `graph=` is therefore optional, a query may run against the vocabulary alone.
//! Pass `dataset=listed` to load only the sources in `graph=`, with no bundled vocabulary.
//! An omitted or empty `graph=` then gives an empty dataset.
//!
//! Results content-negotiate via `as=`: SELECT/ASK serialize as `application/sparql-
//! results+json` (default) / `+xml` / `text/csv` / `text/tab-separated-values`;
//! CONSTRUCT/DESCRIBE serialize as RDF (`text/turtle` default / N-Triples / …), which
//! composes with `urn:rdf:transrept` for an HTML view.
//!
//! A source served in a type the loader does not parse is **transrepted** to RDF first, through
//! a transreptor chain the kernel selects from its type (ledger #1442; see `parseable`), so an
//! ikigai-log segment or a gzipped graph is listed like any other.
//!
//! The result is `.cacheable()` and — because each graph is resolved with `inv.source` —
//! depends on every source's golden thread, so it is cached and auto-invalidated when any
//! source changes. Built on Oxigraph's in-memory store (no rocksdb); runs in the browser.
//!
//! **Shared-store variant**: [`space_with_store`] binds the same four IRIs over a
//! caller-owned `Arc<`[`Store`]`>` — the seam that makes a host's live RDF (an explanation
//! archive, annotation graphs) SPARQL-able as ONE shared graph — **plus a fifth,
//! `urn:sparql:update`**: a `Verb::Sink` that applies a SPARQL 1.1 UPDATE to that store
//! in one transaction. It is the only writing verb in `urn:sparql:*`, and the first
//! write to this crate's stores that goes THROUGH the kernel rather than around it (see
//! [`UPDATE_THREAD`] for what that does and does not buy). The caller owns the store's
//! contents and lifecycle (nothing auto-loaded; [`load_vocabulary`] is the opt-in),
//! `graph=` is not offered, and results are uncacheable (live data, and still a
//! partially-covered golden thread). Reads require [`CAP_QUERY`]; writes require
//! [`CAP_UPDATE`]. [`space_with_store_at`] mounts these endpoints under a caller-owned
//! prefix. [`space`]'s behavior is unchanged.
//!
//! **Caller SPARQL is bounded before it is parsed** (ledger #962). Oxigraph's parser and
//! evaluator are recursive and a stack overflow aborts the whole host, so every door that
//! parses caller text refuses one over [`limits::MAX_SPARQL_BYTES`] or nested deeper than
//! [`limits::MAX_SPARQL_NESTING`], and parses, evaluates and serializes the rest on a thread
//! whose stack is sized from the text ([`limits::on_sparql_stack`]). See [`limits`].
//! **So is every `graph=` source** (ledger #1043): the RDF parsers recurse too, on nested
//! RDF 1.2 triple terms and on nested JSON-LD node objects, so each source is scanned with
//! ikigai-rdf's depth scan for the syntax it will be parsed as, refused on `graph` past the
//! bound, and loaded on a sized thread. **And so is every triple term an update leaves in the
//! shared store** (ledger #1326): an update that could build one commits only if no stored term
//! nests deeper than ikigai-rdf's `MAX_TURTLE_NESTING`, since a term grown an update at a time
//! has no other limit and a deep one aborts whatever reads it.
//!
//! **And every evaluation runs under a TIME budget** (ledger #964). A watchdog cancels
//! oxigraph's [`budget::CancellationToken`] when the budget expires, the serialization loop
//! checks it once per row, and a query that crosses its deadline is refused with
//! [`Error::Timeout`]. oxigraph's query planner cannot be cancelled and is super-linear, so a
//! parsed query is also refused when its algebra exceeds [`budget::MAX_JOIN_OPERANDS`] or
//! [`budget::MAX_ALGEBRA_NODES`]. The host sets the budget's ceiling when it builds the space
//! ([`space_with_budget`], [`space_with_store_and_budget`]); a request's `budget=` can only
//! lower it. See [`budget`] for what it does not cover.
//!
//! **And every answer is bounded in SIZE** (ledger #970): at most [`budget::DEFAULT_MAX_ROWS`]
//! rows (solutions, or triples) and [`budget::DEFAULT_MAX_BYTES`] serialized bytes, counted
//! during serialization (after conversion for JSON-LD) and refused past either limit. `ASK` is exempt. The
//! host raises the bound, up to [`budget::AnswerBound::CEILING`], when it builds the space
//! ([`space_with_bounds`], [`space_with_store_and_bounds`]); a request's `max_rows=` and
//! `max_bytes=` can only lower it. Every bounding argument is read inline or refused
//! ([`budget::inline_bound`]).

#![forbid(unsafe_code)]

mod bindings;
pub mod budget;
mod egress;
pub mod limits;
mod stored;

use async_trait::async_trait;
use ikigai_core::{
    space_iri, ArgRef, ArgSpec, Description, Endpoint, EndpointSpace, Error, Exact, Invocation,
    Iri, ReprType, Representation, Request, Result, Verb,
};
use ikigai_rdf::{canonical_triples, BlankNodeLabels};
use oxigraph::io::{RdfFormat, RdfParser, RdfSerializer};
use oxigraph::model::{
    Dataset, GraphName, GraphNameRef, NamedNodeRef, Quad, QuadRef, Term, Variable,
};
use oxigraph::sparql::results::{QueryResultsFormat, QueryResultsSerializer};
use oxigraph::sparql::{CancellationToken, QueryResults};
use spargebra::SparqlParser;
use std::sync::Arc;
use std::time::Duration;

// Re-exported so downstream hosts can name ONE canonical store type: the
// `Arc<Store>` a host hands to `space_with_store` must be the *same* `Store` type
// other modules (e.g. ikigai-browse's explanation archive) hold — Rust unifies
// them only when everyone resolves the same oxigraph version. Depending on
// `ikigai_sparql::Store` instead of a direct oxigraph dep makes that alignment
// structural rather than coincidental.
pub use oxigraph::store::Store;

/// The four SPARQL **query** verbs as resources. All four resolve identically — the query
/// form (SELECT/ASK/CONSTRUCT/DESCRIBE) determines the result shape — but they're
/// distinct, discoverable IRIs, each carrying a UNIQUE description id (`sparql-{form}`)
/// so their catalog subjects and any id-keyed projection (an MCP tool name) don't collide.
///
/// **`urn:sparql:update` is deliberately NOT bound here** — only [`space_with_store`]
/// binds it. This space builds a fresh dataset per query from the `graph=` list and drops
/// it when the call returns, so an update against it would write into a store that is
/// thrown away microseconds later: a silent no-op wearing the costume of a write. Leaving
/// the IRI unbound turns that into an honest `Error::Unresolved` at the kernel, and keeps
/// the action manifold from offering something that can never take effect.
///
/// Every evaluation runs under [`budget::DEFAULT_BUDGET`]; [`space_with_budget`] sets another.
///
/// This is the one configuration-free constructor here, so it is the one that names itself
/// [`SPACE_ID`]. Every `space_with_*` stays anonymous, `space_with_budget(DEFAULT_BUDGET)`
/// included: a name is a claim that every space carrying it holds the same doors, and a
/// parameterized constructor's doors (a ceiling, a bound, a store) are known only to the host
/// that chose them, so the host names those.
pub fn space() -> EndpointSpace {
    space_with_budget(budget::DEFAULT_BUDGET).named(space_iri("sparql"))
}

/// The name [`space`] claims: `urn:iki:space:sparql`.
pub const SPACE_ID: &str = "urn:iki:space:sparql";

/// [`space`] with a time budget `ceiling` other than [`budget::DEFAULT_BUDGET`]: no query
/// these endpoints evaluate runs longer, and a request's `budget=` milliseconds can only
/// lower it (see [`budget::effective_budget`]). A host serving anonymous callers builds its
/// space with a ceiling it can afford, or stamps a small `budget=` at that door.
pub fn space_with_budget(ceiling: Duration) -> EndpointSpace {
    space_with_bounds(ceiling, budget::AnswerBound::DEFAULT)
}

/// [`space_with_budget`] with an answer-size bound other than [`budget::AnswerBound::DEFAULT`]:
/// no answer these endpoints serialize holds more than `answer`'s rows or bytes, and a
/// request's `max_rows=` and `max_bytes=` can only lower it (see [`budget::effective_answer`]).
/// The bound itself is at most [`budget::AnswerBound::CEILING`]: [`budget::AnswerBound::new`]
/// refuses more. This is how a host RAISES the bound, for a trusted door; a host serving
/// anonymous callers keeps the default, or stamps smaller `max_rows=`/`max_bytes=` at that door.
pub fn space_with_bounds(ceiling: Duration, answer: budget::AnswerBound) -> EndpointSpace {
    let mut space = EndpointSpace::new();
    for (verb, id) in FORMS {
        space = space.bind(
            Exact::new(format!("urn:sparql:{verb}")),
            SparqlEndpoint {
                verb,
                id: id.to_string(),
                shared: None,
                ceiling,
                answer,
            },
        );
    }
    space
}

/// The four SPARQL query verbs **and `urn:sparql:update`** over a **shared,
/// caller-owned store** — the seam that makes a host's live RDF (ikigai-browse's
/// explanation archive, annotation graphs, …) SPARQL-able *and writable* through
/// `urn:sparql:*`: every module holding a clone of the same `Arc<Store>` and this
/// space see ONE graph.
///
/// Contract (deliberately different from [`space`]):
///
/// - **The caller owns the store's contents and lifecycle.** Nothing is auto-loaded —
///   not even the ikigai vocabulary (call [`load_vocabulary`] if schema joins are
///   wanted). Writes happen through the raw handle (or other endpoints holding it),
///   or — new — through `urn:sparql:update`, the one writing verb in this crate.
/// - **No `graph=` argument, on any of the five.** Loading kernel-resolved sources
///   would mutate the shared store permanently; per-query federation is [`space`]'s
///   job. Passing `graph=` is an error, and `describe()` doesn't offer it (the
///   manifold must not over-offer).
/// - **All four queries require [`CAP_QUERY`]**, granting read access to the entire store.
///   Existing scoped callers must add this scope; federated [`space`] is unchanged.
/// - **`urn:sparql:update` is capability-gated** on [`CAP_UPDATE`], and that scope is
///   coarse on purpose — read its docs before handing it out; it includes `DROP ALL`.
/// - **Query semantics differ from update semantics, by design.** A *query*'s default
///   graph is the union of all graphs in the store, so triples in named graphs are
///   visible to plain queries and `GRAPH <uri> { … }` still addresses one — the same
///   as [`space`], and like it, a query that states `FROM` / `FROM NAMED` gets exactly that
///   dataset instead. An *update* gets plain SPARQL 1.1 semantics: no union, so
///   `DELETE WHERE { ?s ?p ?o }` touches the real default graph only and named graphs
///   need an explicit `GRAPH ?g`. ⚠ That asymmetry is a trap worth knowing (SELECT
///   sees a quad the twin DELETE will not remove), and it is still the right call:
///   unioning an update's WHERE while its DELETE template writes to the real default
///   graph would match everything and delete nothing, silently. See
///   the private `SparqlUpdateEndpoint`.
/// - **Results are uncacheable — and `urn:sparql:update` does not yet change that.**
///   This is the sentence that used to read "no golden thread covers it", and it is
///   now false in its premise and true in its conclusion, so it is worth stating
///   precisely. The kernel DOES cut a thread when an update is sunk through it (see
///   [`UPDATE_THREAD`]) — that mechanism now exists and this crate tests it. What is
///   still missing is *coverage*: the raw `Arc<Store>` handle remains a writer the
///   kernel cannot see (ikigai-browse's annotate path is the live example), so a
///   reader depending on that thread would be invalidated on kernel writes and NOT on
///   raw ones. A thread that is right on some writes and wrong on others is worse
///   than no thread at all — it converts "always fresh" into "fresh until someone
///   writes the other way, then stale with no bound and no signal", which is exactly
///   the stale-cache shape this ecosystem has already paid for twice. So reads stay
///   `Expiry::Always`. The flip is one line the day every writer to a given store
///   goes through the kernel, or a freshness watcher cuts [`UPDATE_THREAD`] on any
///   change to it.
///
/// Use [`space_with_store_at`] to choose another endpoint namespace.
///
/// Every evaluation, the update's included, runs under [`budget::DEFAULT_BUDGET`];
/// [`space_with_store_and_budget`] sets another.
pub fn space_with_store(store: Arc<Store>) -> EndpointSpace {
    space_with_store_and_budget(store, budget::DEFAULT_BUDGET)
}

/// [`space_with_store`] with a time budget `ceiling` other than [`budget::DEFAULT_BUDGET`],
/// for all five endpoints. A request's `budget=` milliseconds can only lower it.
pub fn space_with_store_and_budget(store: Arc<Store>, ceiling: Duration) -> EndpointSpace {
    space_with_store_and_bounds(store, ceiling, budget::AnswerBound::DEFAULT)
}

/// [`space_with_store_and_budget`] with an answer-size bound other than
/// [`budget::AnswerBound::DEFAULT`] for the four query forms (an update's answer is a one-line
/// receipt, and is not bounded). See [`space_with_bounds`].
pub fn space_with_store_and_bounds(
    store: Arc<Store>,
    ceiling: Duration,
    answer: budget::AnswerBound,
) -> EndpointSpace {
    space_with_store_at_and_bounds("urn:sparql:", store, ceiling, answer)
}

/// Mount the five shared-store endpoints under a caller-owned IRI prefix.
///
/// The form name is appended verbatim: `"urn:host:store:"` binds
/// `urn:host:store:select`, `:ask`, `:construct`, `:describe`, and `:update`.
/// Include the desired separator in `prefix`; no separator is added or removed.
/// Descriptions have mount-specific kebab-case identities (`sparql-{hex-prefix}-{form}`),
/// so multiple stores can be composed without catalog collisions. The default prefix
/// retains the existing identities.
///
/// All shared-store constructors require [`CAP_QUERY`] for reads and [`CAP_UPDATE`]
/// for writes, regardless of prefix. These are coarse scopes across all mounts in a
/// kernel, not per-store permissions. A host needing per-store authorization must
/// enforce that policy at its boundary rather than minting these scopes to callers.
/// Results, dataset semantics, and store ownership follow [`space_with_store`].
/// A successful update cuts the thread named after its mounted target IRI, not
/// necessarily [`UPDATE_THREAD`]. This space is anonymous, like other `space_with_*`.
pub fn space_with_store_at(prefix: &str, store: Arc<Store>) -> EndpointSpace {
    space_with_store_at_and_budget(prefix, store, budget::DEFAULT_BUDGET)
}

/// [`space_with_store_at`] with a host-selected time budget ceiling.
pub fn space_with_store_at_and_budget(
    prefix: &str,
    store: Arc<Store>,
    ceiling: Duration,
) -> EndpointSpace {
    space_with_store_at_and_bounds(prefix, store, ceiling, budget::AnswerBound::DEFAULT)
}

/// [`space_with_store_at_and_budget`] with a host-selected answer-size bound.
/// Requests can only lower these limits; see [`space_with_bounds`].
pub fn space_with_store_at_and_bounds(
    prefix: &str,
    store: Arc<Store>,
    ceiling: Duration,
    answer: budget::AnswerBound,
) -> EndpointSpace {
    let mut space = EndpointSpace::new();
    for (verb, id) in FORMS {
        space = space.bind(
            Exact::new(format!("{prefix}{verb}")),
            SparqlEndpoint {
                verb,
                id: mounted_id(prefix, verb, id),
                shared: Some(Arc::clone(&store)),
                ceiling,
                answer,
            },
        );
    }
    space.bind(
        Exact::new(format!("{prefix}update")),
        SparqlUpdateEndpoint {
            id: mounted_id(prefix, "update", "sparql-update"),
            store,
            ceiling,
        },
    )
}

fn mounted_id(prefix: &str, form: &str, default: &str) -> String {
    if prefix == "urn:sparql:" {
        default.to_owned()
    } else {
        // Encode every byte rather than replacing punctuation: prefixes that differ
        // only in separators must not collapse to the same catalog/tool identity.
        let namespace: String = prefix.bytes().map(|byte| format!("{byte:02x}")).collect();
        format!("sparql-{namespace}-{form}")
    }
}

/// Read authority for the entire caller-owned store, enforced by the kernel from
/// the shared-store query endpoints' declarations. This includes every named graph
/// and applies to all shared-store mounts, regardless of prefix. Grant it only to
/// callers allowed to read all of those stores. It grants no write authority.
///
/// Migration: callers of existing shared-store constructors now need this scope
/// (or root authority). Federated [`space`] queries do not require it: their sources
/// are resolved through the kernel under the caller's own capabilities instead.
/// Direct invocation outside the kernel does not enforce capability declarations.
pub const CAP_QUERY: &str = "urn:cap:sparql:query";

/// The capability `urn:sparql:update` requires — and the kernel enforces, because it is
/// declared (`Description::requires` ⇒ `enforce_requires`, checked before `invoke` and
/// before any cache lookup). The ablation is one line: delete the `.requires` from
/// the private `SparqlUpdateEndpoint::describe` and `a_caller_without_the_capability_is_denied`
/// fails.
///
/// ★ **One coarse scope, and it is the keys to the store.** Say so out loud rather than
/// letting the omission say it: SPARQL UPDATE is not a family of small permissions.
/// `DROP ALL`, `CLEAR ALL` and a bare `DELETE WHERE { ?s ?p ?o }` each empty the store,
/// and `INSERT DATA` writes any triple into any graph. Holding this scope is therefore
/// equivalent to holding write-everything-and-erase-everything on whatever store the
/// host bound. The name is deliberately unqualified so nothing about it suggests
/// otherwise. The scope applies across all shared-store mounts in a kernel, including
/// those built with [`space_with_store_at`]; a prefix does not narrow this authority.
///
/// A finer shape is designable — the parsed update exposes its operation list, so an
/// endpoint could gate `DROP`/`CLEAR`/`LOAD` apart from `INSERT`, or hold a graph
/// allow-list. It is **not** v1, for two reasons. A partial gate is theater: refusing
/// `DROP ALL` while admitting `DELETE WHERE { ?s ?p ?o }` denies a spelling, not an act.
/// And graph-level write policy belongs to the store's owner — the host that called
/// [`space_with_store`] and chooses whether to bind this endpoint at all, under which
/// IRI, and to whom it mints the scope. Coarse and honestly labelled beats fine and
/// leaky. Revisit when a host actually needs to hand out a narrower write.
pub const CAP_UPDATE: &str = "urn:cap:sparql:update";

/// The golden thread a successful `urn:sparql:update` cuts.
///
/// # Does an update cut a thread, and which one?
///
/// **Yes, and it is this one — for free, with no extra code.** The kernel cuts the
/// thread named after a mutating request's target on success, so sinking
/// `urn:sparql:update` bumps the generation of the thread `"urn:sparql:update"`. Any
/// cacheable representation that declared `depends_on(UPDATE_THREAD)` recomputes on its
/// next read. `update_cuts_a_thread_a_cacheable_reader_can_depend_on` proves that end to
/// end through a real kernel. This is the first write in this crate's history the kernel
/// can see at all.
///
/// # Then why are this crate's own reads still uncacheable?
///
/// Because the cut is **correct but not complete**, and a partially-correct thread is
/// worse than none:
///
/// - [`space_with_store`]'s store is caller-owned and, by its documented contract,
///   written through the raw `Arc<Store>` handle by other modules — ikigai-browse's
///   annotate path is the live example. Those writes never reach the kernel and cut
///   nothing.
/// - So `.cacheable().depends_on(UPDATE_THREAD)` on a SELECT would be invalidated by
///   kernel writes and silently NOT by raw ones. A read would go from "always fresh" to
///   "fresh until someone writes the other way, then stale forever" — an unbounded,
///   signal-free wrong answer, where today's cost is only a recomputation.
/// - Note what is *not* the objection: bluntness. A store-wide cut invalidating every
///   derivation at once is coarse but honest, and would be perfectly acceptable. The
///   objection is coverage, and coverage is not this crate's to fix — the raw writers
///   live in other repos.
///
/// The flip is one line (`.cacheable().depends_on(UPDATE_THREAD)` in
/// `SparqlEndpoint::invoke`'s shared-store arm) the day either holds: every writer to a
/// given store goes through the kernel, or a freshness watcher over the store cuts this
/// same thread on any change. Until then, don't cache.
///
/// # Why the thread is named after the endpoint
///
/// Because that is what the kernel's automatic cut uses — the request target's IRI. A
/// state-naming thread (`urn:sparql:store`) would read better, but an endpoint cannot
/// cut an arbitrary thread except by resolving `urn:kernel:cut`, which requires
/// `urn:cap:kernel:cut` — a *system-wide* cache-invalidation authority, strictly broader
/// than "write this one store", and one every updater would then have to hold. Paying
/// that for a nicer name, on a cut nothing depends on yet, is a bad trade for v1.
///
/// ⚠ Two consequences of that choice, stated so they are not rediscovered: mount the
/// endpoint at an alias and the cut is named after the alias, not this constant; and two
/// distinct shared stores in one process share this one thread name, so a cut on either
/// invalidates readers of both. Both are fixed by the same future work (an explicit,
/// store-named cut) and neither bites while reads are uncacheable.
pub const UPDATE_THREAD: &str = "urn:sparql:update";

/// The XSD `string` datatype IRI — the `class` of every by-value input here: query and
/// update text, a media type, and `graph=` (a list of IRIs — see its ArgSpec for why
/// that is a string and not `xsd:anyURI`).
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// The XSD `positiveInteger` datatype IRI — the `class` of `budget=` (milliseconds).
const XSD_POSITIVE_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#positiveInteger";

/// What SELECT and ASK serialize as — the SPARQL 1.1 results formats `as=` selects.
/// The first is the default.
const RESULTS_OUTPUTS: [&str; 4] = [
    "application/sparql-results+json",
    "application/sparql-results+xml",
    "text/csv",
    "text/tab-separated-values",
];

/// What CONSTRUCT and DESCRIBE serialize as — RDF faces, every one an `as=` value
/// [`rdf_format`] accepts. The first is the default. Declared per form because a
/// description that says `sparql-results+json` over a Turtle-producing action hides the
/// RDF face from every consumer that reads outputs — a conformance walk included.
const GRAPH_OUTPUTS: [&str; 6] = [
    "text/turtle",
    "application/n-triples",
    "application/n-quads",
    "application/trig",
    "application/rdf+xml",
    "application/ld+json",
];

/// The four query forms and their UNIQUE description ids (see [`SparqlEndpoint`]).
const FORMS: [(&str, &str); 4] = [
    ("select", "sparql-select"),
    ("ask", "sparql-ask"),
    ("describe", "sparql-describe"),
    ("construct", "sparql-construct"),
];

/// Load the bundled ikigai vocabulary (`ikigai_vocab::VOCABULARY`) into `store` as the
/// named graph `urn:ikigai:vocab`. [`space`] does this automatically into its private
/// per-query store; a shared store ([`space_with_store`]) gets NOTHING automatically —
/// the caller owns its contents — so this is the explicit opt-in for hosts that want
/// schema joins (`?e a/rdfs:subClassOf* ik:Endpoint`) over their shared graph.
pub fn load_vocabulary(store: &Store) -> Result<()> {
    let vocab_graph = NamedNodeRef::new(ikigai_vocab::VOCAB_IRI)
        .map_err(|e| Error::Endpoint(format!("vocab graph name: {e}")))?;
    store
        .load_from_slice(
            RdfParser::from_format(RdfFormat::Turtle).with_default_graph(vocab_graph),
            ikigai_vocab::VOCABULARY.as_bytes(),
        )
        .map_err(|e| Error::Endpoint(format!("loading the ikigai vocabulary: {e}")))?;
    Ok(())
}

/// A fresh store holding only the vocabulary, as the per-query store starts.
#[cfg(test)]
fn store_with_vocabulary(labels: &mut BlankNodeLabels) -> Result<Store> {
    let mut loaded = Loaded::new()?;
    load_vocabulary_relabeled(labels, &mut loaded)?;
    Ok(loaded.store)
}

/// Seed the per-query store in `loaded` with the bundled ikigai vocabulary, loaded as the
/// named graph `urn:ikigai:vocab`. Bundled (`include_str!` via `ikigai_vocab::VOCABULARY`)
/// rather than resolved through the kernel, so the schema is present even when no host
/// mounts `urn:ikigai:vocab`; it's static, so it carries no golden thread and doesn't
/// affect cacheability. Callers add their `graph=` sources on top, then union the default
/// graph — so `?e rdf:type/rdfs:subClassOf* ik:Endpoint` joins instances to this schema.
///
/// Loaded through `labels` (see [`load_relabeled`]), unlike the public [`load_vocabulary`],
/// so this store's every blank node carries a label `labels` issued. Its quads stay in
/// `loaded` for [`merge_into_default_graph`], with the sources'.
fn load_vocabulary_relabeled(labels: &mut BlankNodeLabels, loaded: &mut Loaded) -> Result<()> {
    let vocab_graph = NamedNodeRef::new(ikigai_vocab::VOCAB_IRI)
        .map_err(|e| Error::Endpoint(format!("vocab graph name: {e}")))?;
    load_relabeled(
        loaded,
        RdfParser::from_format(RdfFormat::Turtle).with_default_graph(vocab_graph),
        ikigai_vocab::VOCABULARY.as_bytes(),
        labels,
    )
    .map_err(|e| Error::Endpoint(format!("loading the ikigai vocabulary: {e}")))?;
    Ok(())
}

/// The per-query store and every quad loaded into it, in the order each was inserted, as
/// [`load_relabeled`] relabeled it. [`merge_into_default_graph`] copies them into the default
/// graph from here instead of reading them back out of the store (ledger #4673).
struct Loaded {
    store: Store,
    quads: Vec<Quad>,
}

impl Loaded {
    fn new() -> Result<Self> {
        Ok(Self {
            store: Store::new().map_err(|e| Error::Endpoint(format!("store init: {e}")))?,
            quads: Vec::new(),
        })
    }
}

/// Load one document into the per-query `store`, its blank nodes relabeled through `labels` in
/// document order (ledger #1566). `Store::load_from_slice` renames every blank node to a RANDOM
/// label, so an answer that showed one (a selected anonymous node, a DESCRIBE of a subject with
/// a `[ … ]`) differed on every fresh store, under a `.cacheable()` that promises it does not.
/// Each document starts a new one in `labels`, so a label two sources share names two nodes,
/// as the rename did: RDF merge, not union by label.
///
/// Only for the PER-QUERY store, where `labels` issued every label in it. A shared store holds
/// the caller's own blank nodes, and a label issued here could collide with one of them.
///
/// The quads stay in `loaded` after the store has them, for [`merge_into_default_graph`]. A
/// document that fails to parse inserts nothing, as before: the caller refuses the request.
fn load_relabeled(
    loaded: &mut Loaded,
    parser: RdfParser,
    bytes: &[u8],
    labels: &mut BlankNodeLabels,
) -> std::result::Result<usize, String> {
    labels.new_document();
    let start = loaded.quads.len();
    for quad in parser.for_slice(bytes) {
        match quad {
            Ok(quad) => loaded.quads.push(labels.quad(quad)),
            Err(e) => {
                loaded.quads.truncate(start);
                return Err(e.to_string());
            }
        }
    }
    let mut transaction = loaded
        .store
        .start_transaction()
        .map_err(|e| e.to_string())?;
    transaction.extend(&loaded.quads[start..]);
    transaction.commit().map_err(|e| e.to_string())?;
    Ok(loaded.quads.len() - start)
}

/// Copy every named graph's triples into the per-query `store`'s default graph, which is then
/// the RDF merge of the vocabulary and the sources: a SET, so a triple two sources share is one
/// triple of it (ledger #2715). [`evaluate`] queries it as the default graph of a query that
/// states no dataset.
///
/// oxigraph's `set_default_graph_as_union` is a BAG: it scans every named graph's quads and
/// drops only their graph names, so a triple in two sources matched twice, and a join through
/// shared nodes (a feed's category node, a link target) multiplied its rows by every source that
/// held each of them. Each source still loads as its own named graph, so `GRAPH <g>` and
/// `GRAPH ?g` see exactly what they did.
///
/// The cost: the store holds each distinct triple once more. That is most of what a CONSTRUCT
/// over one large source costs beyond its load: measured 2026-12-01 (ledger #4673, release
/// build, `examples/construct_bookmarks.rs`), about 11.5 ms of a 38 ms request over 2,000
/// bookmarks, of which about 4 ms was reading every quad back out of the store and decoding
/// it. So the copies are made from the quads `loaded` holds, inserted by reference, whenever
/// that yields the very store the read-back would: when no quad was loaded twice, the store
/// lists its quads in the order they were inserted, newest first, which is `loaded`'s order
/// reversed. A quad loaded twice (a triple a document states twice, or two TriG sources put
/// in one named graph) is listed once, where it was first inserted; then the store is read
/// back as before. Either way the default graph's order, and every answer's, is unchanged.
fn merge_into_default_graph(loaded: &Loaded) -> Result<()> {
    let store = &loaded.store;
    if store.len().map_err(merging)? != loaded.quads.len() {
        return merge_by_reading_back(store);
    }
    let mut transaction = store.start_transaction().map_err(merging)?;
    for quad in loaded.quads.iter().rev() {
        transaction.insert(QuadRef::new(
            &quad.subject,
            &quad.predicate,
            &quad.object,
            GraphNameRef::DefaultGraph,
        ));
    }
    transaction.commit().map_err(merging)
}

/// The default graph's copies made from the store's own quads, read back in its order: the
/// way [`merge_into_default_graph`] makes them when a quad was loaded twice.
fn merge_by_reading_back(store: &Store) -> Result<()> {
    let merged = store
        .iter()
        .map(|quad| {
            quad.map(|quad| {
                Quad::new(
                    quad.subject,
                    quad.predicate,
                    quad.object,
                    GraphName::DefaultGraph,
                )
            })
        })
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(merging)?;
    store.extend(merged).map_err(merging)
}

fn merging(e: oxigraph::store::StorageError) -> Error {
    Error::Endpoint(format!("merging the sources: {e}"))
}

/// One SPARQL query form bound to `urn:sparql:{verb}`. Resolution is identical across all
/// four (the query itself carries the form); only the *identity* differs — `id` is a
/// unique, mount-specific description id (`sparql-{form}` at the default prefix) so the catalog
/// subject (`urn:ikigai:endpoint:{id}`) and any id-keyed projection (an MCP tool name)
/// stay distinct. `verb` is the bare form, used only to label the title.
struct SparqlEndpoint {
    verb: &'static str,
    id: String,
    /// `Some` = the shared-store variant ([`space_with_store`]): query the given live
    /// store, uncacheable, no `graph=`. `None` = the classic per-query dataset.
    shared: Option<Arc<Store>>,
    /// The most time one evaluation may take; a request's `budget=` can only lower it.
    ceiling: Duration,
    /// The largest answer one evaluation may serialize; a request's `max_rows=` and
    /// `max_bytes=` can only lower it.
    answer: budget::AnswerBound,
}

#[async_trait]
impl Endpoint for SparqlEndpoint {
    async fn invoke(&self, inv: &Invocation<'_>) -> Result<Representation> {
        // Core's typed refusal, unchanged: `MissingArgument` when `query` is absent,
        // `InvalidArgument` when it is not inline or not UTF-8, so a caller can tell its own
        // omission from a failure of the endpoint.
        let query_str = inv.inline_str("query")?;
        // Before anything else, `graph=` sources included: a text the parser cannot be
        // trusted with is refused without costing a single resolution (ledger #962).
        limits::check_sparql(query_str, "query")?;
        let budget = budget::effective_budget(budget::inline_bound(inv, "budget")?, self.ceiling)?;
        let answer = budget::effective_answer(
            budget::inline_bound(inv, "max_rows")?,
            budget::inline_bound(inv, "max_bytes")?,
            self.answer,
        )?;
        let as_type = inv.optional_str("as")?;
        // Read before any `graph=` source is resolved, so a malformed one costs no resolution.
        let bound = bindings::from_request(inv)?;

        // The shared-store variant: run the query over the caller-owned live store.
        // Uncacheable — raw-handle writes carry no golden thread, so a cached result
        // could never be invalidated (Expiry::Always is Representation's default).
        if let Some(store) = &self.shared {
            if inv.optional_str("dataset")?.is_some() {
                return Err(Error::InvalidArgument {
                    name: "dataset".to_string(),
                    detail:
                        "Use `dataset` with a per-query space; a shared store owns its dataset."
                            .to_string(),
                });
            }
            if inv
                .optional_str("graph")?
                .is_some_and(|g| !g.trim().is_empty())
            {
                return Err(Error::Endpoint(
                    "`graph=` is not supported over a shared store: loading sources would \
                     mutate the caller-owned store. Write through its handle instead, or \
                     mount ikigai_sparql::space() for per-query federation."
                        .to_string(),
                ));
            }
            let (media, bytes) =
                query_within_budget(query_str, &bound, store, as_type, budget, answer, None)?;
            return Ok(Representation::new(utf8_repr(&media), bytes));
        }

        let include_vocabulary = match inv.optional_str("dataset")? {
            None | Some("default") => true,
            Some("listed") => false,
            Some(_) => return Err(Error::InvalidArgument {
                name: "dataset".to_string(),
                detail: "Use `default` to include the bundled vocabulary, or `listed` to query only the graph sources.".to_string(),
            }),
        };
        let graph_list = inv.optional_str("graph")?.unwrap_or("");

        // Build the dataset, optionally seeded with the bundled ikigai vocabulary (see
        // `load_vocabulary_relabeled`). Each listed source is resolved through the kernel and
        // loaded as a named graph (named by its URI). `inv.source` records the source's
        // golden thread, so the cached result invalidates when any source changes.
        //
        // Each source is scanned for depth as soon as it arrives, so a refusal costs no further
        // resolution, and all of them are loaded together on a sized thread: oxigraph's parsers
        // recurse, and a stack overflow aborts the host (ledger #1043, see `check_source`).
        // One relabeler for the whole store: every blank node in it gets a label issued here,
        // which is what lets a CONSTRUCT's answer tell the template's fresh nodes from the
        // sources' (see `serialize_results`).
        let mut labels = BlankNodeLabels::new();
        let mut loaded = Loaded::new()?;
        if include_vocabulary {
            load_vocabulary_relabeled(&mut labels, &mut loaded)?;
        }
        let mut sources = Vec::new();
        // A source listed twice is the same source (ledger #2715): resolved and loaded once, in
        // the order it first appears. Loaded again it would be a second document, whose blank
        // nodes are relabeled apart from the first's, so each would count twice.
        let mut listed: Vec<&str> = Vec::new();
        for uri in graph_list
            .split([',', ' ', '\n', '\t'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if listed.contains(&uri) {
                continue;
            }
            listed.push(uri);
            let (format, source) = parseable(inv, uri, resolve_graph(inv, uri).await?).await?;
            let graph = NamedNodeRef::new(uri)
                .map_err(|e| Error::Endpoint(format!("graph name `{uri}` is not an IRI: {e}")))?;
            check_source(uri, format, &source.bytes)?;
            let plain_json =
                media_base(source.repr_type.media_type.as_str()).eq_ignore_ascii_case(PLAIN_JSON);
            sources.push((graph, format, source, plain_json));
        }
        if !sources.is_empty() {
            // The thread's floor, `STACK_BASE`, is the stack the load needs: no query text is
            // parsed here, so none is passed to size it by (see the assertion after `check_source`).
            limits::on_sparql_stack("", || {
                for (graph, format, source, plain_json) in &sources {
                    let count = load_relabeled(
                        &mut loaded,
                        RdfParser::from_format(*format).with_default_graph(*graph),
                        &source.bytes,
                        &mut labels,
                    )
                    .map_err(|e| Error::Endpoint(format!("loading <{}>: {e}", graph.as_str())))?;
                    if *plain_json && count == 0 {
                        return Err(refuse_empty_json(graph.as_str()));
                    }
                }
                Ok(())
            })?;
        }
        merge_into_default_graph(&loaded)?;
        let store = loaded.store;

        let answered = query_within_budget(
            query_str,
            &bound,
            &store,
            as_type,
            budget,
            answer,
            Some(&labels),
        );
        // Only this dataset tracks source cuts. Its answer bounds come from the space
        // and request. Source failures return earlier. Timeouts have a separate error type.
        budget::expire_too_large(inv, &answered);
        let (media, bytes) = answered?;
        Ok(Representation::new(utf8_repr(&media), bytes).cacheable())
    }

    fn name(&self) -> &str {
        &self.id
    }

    fn describe(&self) -> Description {
        // CONSTRUCT and DESCRIBE answer with a graph; SELECT and ASK with a result set.
        // The form is fixed by the IRI, so the default `as=` and the outputs are too.
        let graph_form = matches!(self.verb, "construct" | "describe");
        let outputs: &[&str] = if graph_form {
            &GRAPH_OUTPUTS
        } else {
            &RESULTS_OUTPUTS
        };
        let desc = Description::new(&self.id)
            .title(format!("SPARQL {}", self.verb.to_uppercase()))
            .verb(Verb::Source)
            .verb(Verb::Meta)
            .input(
                ArgSpec::new("query")
                    .summary("the SPARQL query (SELECT/ASK/DESCRIBE/CONSTRUCT)")
                    .class(XSD_STRING),
            );
        // The two variants offer DIFFERENT arguments: the shared-store form has no
        // `graph=` (it would mutate the caller-owned store), and advertising it here
        // would make the manifold over-offer.
        let desc = if self.shared.is_some() {
            desc.requires(CAP_QUERY).summary(
                "Run a SPARQL query over the host's shared live RDF store (the graph other \
                 modules write through the same store handle). Live data: uncacheable.",
            )
        } else {
            desc.summary(
                "Run a SPARQL query over one or more resolvable, cacheable graphs \
                 (federation by listing graphs). The ikigai vocabulary (urn:ikigai:vocab) \
                 is loaded by default, so endpoint instances can join the class/property schema.",
            )
            .input(
                ArgSpec::new("graph")
                    .summary(
                        "optional: one or more graph source IRIs, comma- or space-separated; \
                         each resolved through the kernel, transrepted to RDF when its type is \
                         not an RDF syntax and a transreptor converts it, and loaded as a named \
                         graph. Omit to query the bundled ikigai vocabulary alone by default.",
                    )
                    // A LIST of IRIs, and an ArgSpec has no way to say "many": `xsd:anyURI`
                    // would tell a validator that `a, b` is malformed, which it is not.
                    .class(XSD_STRING)
                    .optional(),
            )
            .input(
                ArgSpec::new("dataset")
                    .summary("Use `listed` to load only graph sources, or `default` to also load the bundled vocabulary. An omitted graph list with `listed` is empty.")
                    .class(XSD_STRING)
                    .one_of(["default", "listed"])
                    .default_value("default")
                    .optional(),
            )
        };
        let desc = desc.input(
            ArgSpec::new("bindings")
                .summary(
                    "optional: values for variables in the query, as a JSON object of name → \
                     value, bound into the PARSED query so a value is a term and never SPARQL \
                     syntax. A bare JSON string is a plain literal; a number, an `xsd:integer` \
                     or `xsd:double`; `true`/`false`, an `xsd:boolean`; and the SPARQL-results \
                     term shape (`{\"type\":\"uri\",\"value\":…}`) names an IRI or a typed or \
                     language-tagged literal. Every bound variable must appear in the query's \
                     projection (`SELECT *` if in doubt), and a binding the query does not \
                     mention is refused, not ignored.",
                )
                .class(XSD_STRING)
                .optional(),
        );
        let desc = answer_args(desc.input(budget_arg(self.ceiling)), self.answer).input(
            ArgSpec::new("as")
                .summary(
                    "result representation: SELECT/ASK → application/sparql-results+json \
                         (default), +xml, text/csv, text/tab-separated-values; \
                         CONSTRUCT/DESCRIBE → text/turtle (default), application/n-triples, …",
                )
                .class(XSD_STRING)
                .default_value(outputs[0]),
        );
        outputs.iter().fold(desc, |desc, media| desc.output(*media))
    }
}

/// `urn:sparql:update` — the one **writing** verb in `urn:sparql:*`, bound only by
/// [`space_with_store`].
///
/// A `Verb::Sink` that applies a SPARQL 1.1 UPDATE (`INSERT DATA`, `DELETE … INSERT …
/// WHERE`, `CLEAR`, `DROP`, …) to the caller-owned live store. Before this existed the
/// ecosystem could query its graphs from anywhere and could only *change* them through
/// bespoke Rust — which is why a namespace rename shipped as a one-shot binary
/// (`ikigai-browse`'s `migrate-annotation-ns`); with this bound, that whole transform is
/// one `DELETE … INSERT … WHERE`, and
/// `the_browse_namespace_migration_is_now_one_query` in this crate's tests is that
/// query, run against a store shaped like the real one.
///
/// Three things worth knowing, all of them tested:
///
/// - **Atomic.** Parse first, then run every operation of the update inside ONE
///   transaction, committed only if all of them succeed. A `;`-separated update that
///   fails halfway leaves the store exactly as it was — no partially-applied rename,
///   which for a namespace move is the one outcome worse than not running.
/// - **Plain SPARQL dataset semantics — deliberately NOT the query endpoints' union.**
///   The default graph is the store's real default graph; named graphs need `GRAPH ?g`.
///   Unioning the WHERE clause while the DELETE/INSERT templates still target the real
///   default graph would produce an update that matches everything and writes nothing,
///   silently. Better a documented asymmetry than a silent no-op. ⚠ So a SELECT can see
///   a quad that the identically-worded DELETE will not remove.
/// - **`graph=` is refused, not ignored.** Same reason as the query endpoints: this
///   store is the caller's, and there is nothing per-query to write to.
///
/// ⚠ **`LOAD <url>` and `SERVICE` are refused**, and that is a capability property, not an
/// oversight. Either fetch would be oxigraph's own, which never passes through
/// `urn:http:get`, so it is invisible to the kernel and ungated by `urn:cap:net:*`: it would
/// silently upgrade [`CAP_UPDATE`] into "arbitrary outbound HTTP from inside the store", a
/// much larger grant than the scope's name claims. This crate's own build has no HTTP client,
/// but a HOST's build can (Cargo unifies `oxigraph/http-client` in from rudof, ledger #1083),
/// so the refusal is code, not a missing feature: the parsed update is checked before the
/// transaction opens, and a `LOAD` or `SERVICE` anywhere is an `InvalidArgument` naming the
/// argument, with nothing applied (see the private `egress` module). The ikigai way to pull a
/// remote graph in is to resolve it through the kernel, where the net capability applies:
/// `urn:http:get` on the query side, or a host that sources the document and sinks an
/// `INSERT DATA` built from it.
///
/// The result is uncacheable (a Sink's result is never cached anyway) and the kernel
/// cuts the mounted update target's thread on success ([`UPDATE_THREAD`] at the default prefix).
struct SparqlUpdateEndpoint {
    id: String,
    store: Arc<Store>,
    /// The most time one update may take; a request's `budget=` can only lower it.
    ceiling: Duration,
}

#[async_trait]
impl Endpoint for SparqlUpdateEndpoint {
    async fn invoke(&self, inv: &Invocation<'_>) -> Result<Representation> {
        // Refuse `graph=` loudly rather than ignoring it: a caller passing it has a
        // per-query federation model in mind, and this endpoint has none to offer.
        if inv
            .optional_str("graph")?
            .is_some_and(|g| !g.trim().is_empty())
        {
            return Err(Error::Endpoint(
                "`graph=` is not supported by SPARQL UPDATE: an update writes to the \
                 caller-owned shared store, and a per-query dataset would be discarded when \
                 the call returns. Drop `graph=`, or address a named graph from inside the \
                 update with `GRAPH <uri> { … }`."
                    .to_string(),
            ));
        }

        // `update=` is the SPARQL 1.1 Protocol's name for update text (the siblings' arg
        // is `query=`, and this is not a query); piped `content` is the pipeline form,
        // which is also what the bare `sink urn:sparql:update <text>` REPL shape produces.
        let (update_str, arg) = match inv.optional_str("update")? {
            Some(update) => (update, "update"),
            None => (
                inv.optional_str("content")?.ok_or_else(|| {
                    Error::MissingArgument(
                        "update (the SPARQL UPDATE text, or pipe it in as content)".to_string(),
                    )
                })?,
                "content",
            ),
        };

        limits::check_sparql(update_str, arg)?;
        bindings::refuse(inv, inv.request.target.as_str())?;
        let budget = budget::effective_budget(budget::inline_bound(inv, "budget")?, self.ceiling)?;

        let before = self
            .store
            .len()
            .map_err(|e| Error::Endpoint(format!("store size: {e}")))?;

        // Parse, then execute, both on a stack sized for the text: the update's WHERE is
        // evaluated as recursively as a query's. `on_store` opens a transaction and
        // `execute` commits it only after every operation succeeds — so a syntax error
        // applies nothing, and a multi-operation update that fails halfway rolls the whole
        // thing back. A cancellation at the deadline is one such failure, which is what makes
        // a timed-out update leave the store exactly as it was.
        let (applied, fired) = budget::with_deadline(budget, |token| {
            limits::on_sparql_stack(update_str, || {
                let update = SparqlParser::new()
                    .parse_update(update_str)
                    .map_err(|e| Error::Endpoint(format!("SPARQL UPDATE syntax error: {e}")))?;
                budget::check_update(&update, arg)?;
                egress::check_update(&update, arg)?;
                let prepared = egress::evaluator()
                    .with_cancellation_token(token.clone())
                    .for_update(update);
                let evaluated = |e: oxigraph::sparql::UpdateEvaluationError| {
                    Error::Endpoint(format!("update evaluation error: {e}"))
                };
                if !stored::may_construct_triple_term(update_str) {
                    return prepared.on_store(&self.store).execute().map_err(evaluated);
                }
                // An update that can build a triple term commits only once the store, as it
                // left it, holds none deeper than the bound (ledger #1326, see `stored`).
                // Dropping the transaction uncommitted applies nothing.
                let mut transaction = self
                    .store
                    .start_transaction()
                    .map_err(|e| Error::Endpoint(format!("update transaction: {e}")))?;
                prepared
                    .on_transaction(&mut transaction)
                    .execute()
                    .map_err(evaluated)?;
                stored::check_transaction(
                    &transaction,
                    egress::evaluator().with_cancellation_token(token.clone()),
                    arg,
                )?;
                transaction
                    .commit()
                    .map_err(|e| Error::Endpoint(format!("update commit: {e}")))
            })
        })?;
        match applied {
            // The deadline fired and the update failed: it was cancelled, and its transaction
            // was never committed. Say so, rather than the evaluator's "unexpected" error.
            Err(_) if fired => {
                return Err(budget::timeout(
                    budget,
                    "this SPARQL update (nothing was applied: the transaction was not committed)",
                ))
            }
            // An update that finished anyway is COMMITTED, however late: refusing it now would
            // report a write that happened as one that did not.
            other => other?,
        }

        let after = self
            .store
            .len()
            .map_err(|e| Error::Endpoint(format!("store size: {e}")))?;

        // A stable, pinned one-line receipt (`update_reports_the_quad_delta_and_is
        // _uncacheable`): the quad
        // count before and after. Useful precisely where this endpoint replaces a
        // migration script, whose whole reason for a dry run was "how much did I move?".
        Ok(Representation::new(
            ReprType::new("text/plain").with_param("charset", "utf-8"),
            format!("updated: {before} -> {after} quads\n").into_bytes(),
        ))
    }

    fn name(&self) -> &str {
        &self.id
    }

    fn describe(&self) -> Description {
        Description::new(&self.id)
            .title("SPARQL UPDATE")
            .summary(
                "Apply a SPARQL 1.1 UPDATE to the host's shared live RDF store, in one \
                 transaction (all operations commit, or none do). The store's writing endpoint. \
                 Plain SPARQL dataset semantics: the default graph is the \
                 store's default graph, not the union the query endpoints use — address a \
                 named graph with GRAPH <uri> { … }.",
            )
            .verb(Verb::Sink)
            .verb(Verb::Meta)
            // ★ Single-verb endpoint, so it authors flat: `Description::action_specs()`
            // synthesizes the Sink ActionSpec and carries this `requires` into it, which
            // is what `Kernel::issue` enforces before `invoke` ever runs. Declared here =
            // enforced there; see CAP_UPDATE for why the scope is coarse and what it
            // grants (short version: DROP ALL — this is the keys to the store).
            .requires(CAP_UPDATE)
            .input(
                ArgSpec::new("update")
                    .summary(
                        "the SPARQL UPDATE text (INSERT DATA / DELETE … INSERT … WHERE / \
                         CLEAR / DROP / …); falls back to piped `content` — one of the two \
                         must be present",
                    )
                    .class(XSD_STRING)
                    .optional(),
            )
            .input(
                ArgSpec::new("content")
                    .summary("the SPARQL UPDATE text as piped content")
                    .class(XSD_STRING)
                    .optional(),
            )
            .input(budget_arg(self.ceiling))
            .output("text/plain;charset=utf-8")
    }
}

/// Refuse a `graph=` source that nests deeper than the parser it is about to meet can be
/// trusted with, before it is loaded (ledger #1043): the scan for `format`, the format the
/// source WILL be parsed as, from ikigai-rdf, whose doors read the same syntaxes with the same
/// strict parsers (`RdfParser::from_format`, no `.lenient()`). RDF/XML is scanned for nested
/// `rdf:parseType` elements and JSON-LD for nested objects and arrays; everything else oxigraph
/// reads here (Turtle, TriG, N-Triples, N-Quads, N3) is Turtle's lexical family and gets the
/// `<<` scan, exactly as ikigai-rdf's `urn:rdf:transrept` dispatches them.
///
/// Refused as a typed `InvalidArgument` on `graph`, naming the source, since one `graph=` may
/// list several. Each scan is one pass with no recursion.
///
/// The bound alone does not make a debug build safe on a small thread: a JSON-LD document at
/// [`ikigai_rdf::MAX_JSON_NESTING`] needs ~4.5 MiB of stack there. So the load itself runs on a
/// thread of [`limits::STACK_BASE`], which is asserted at compile time to be at least
/// [`ikigai_rdf::JSON_LD_STACK`].
fn check_source(uri: &str, format: RdfFormat, bytes: &[u8]) -> Result<()> {
    let scanned = match format {
        RdfFormat::RdfXml => ikigai_rdf::check_rdfxml_nesting(bytes, "graph"),
        RdfFormat::JsonLd { .. } => ikigai_rdf::check_json_nesting(bytes, "graph"),
        _ => ikigai_rdf::check_turtle_nesting(&String::from_utf8_lossy(bytes), "graph"),
    };
    scanned.map_err(|e| match e {
        Error::InvalidArgument { name, detail } => Error::InvalidArgument {
            name,
            detail: format!("the source <{uri}>: {detail}"),
        },
        other => other,
    })
}

// The `graph=` load runs on `limits::on_sparql_stack`'s floor, `limits::STACK_BASE`, and that
// floor must hold what ikigai-rdf gives its own JSON-LD parse, `ikigai_rdf::JSON_LD_STACK`: the
// stack a debug build needs to expand JSON-LD at the bound, with room to spare. Checked when
// this crate compiles, so lowering one below the other fails the build rather than a host.
const _: () = assert!(limits::STACK_BASE >= ikigai_rdf::JSON_LD_STACK);

/// The HTTP module's GET, by the name ikigai-http 0.2.0 gave it (ledger #11).
const HTTP_GET: &str = "urn:http:get";

/// The name ikigai-http 0.1.x binds GET at. 0.2.x keeps it as a deprecated alias of
/// [`HTTP_GET`] until 0.3.0. This crate has no Cargo edge to ikigai-http, so nothing stops a
/// host on 0.1.x from taking this release: [`resolve_graph`] asks for [`HTTP_GET`] and comes
/// here only when the kernel says that name is not bound at all. Remove it once no supported
/// host binds ikigai-http below 0.2.0.
const HTTP_GET_BEFORE_0_2: &str = "urn:httpGet";

/// Resolve a graph source through the kernel. An `http(s)://` URL is fetched via the
/// HTTP module ([`HTTP_GET`], or [`HTTP_GET_BEFORE_0_2`] on a host that binds only that) —
/// a bare URL isn't itself a bound resource — while a `urn:`/`file:` graph resolves directly.
/// Either way the kernel records the source's golden thread, so the query result is cacheable
/// and invalidates when the graph changes.
///
/// Only [`Error::Unresolved`] for [`HTTP_GET`] itself falls back: a refused capability, a
/// failed fetch or anything else from a bound GET is the answer. A host that binds neither
/// name gets the error for [`HTTP_GET`], the name to bind.
async fn resolve_graph(inv: &Invocation<'_>, uri: &str) -> Result<Representation> {
    if uri.starts_with("http://") || uri.starts_with("https://") {
        let get = |name: &str| {
            let iri = Iri::parse(name).expect("the HTTP GET names are valid IRIs");
            Request::new(Verb::Source, iri).with_arg("url", ArgRef::Inline(uri.as_bytes().to_vec()))
        };
        match inv.issue(get(HTTP_GET)).await {
            Err(Error::Unresolved(iri)) if iri.as_str() == HTTP_GET => {
                match inv.issue(get(HTTP_GET_BEFORE_0_2)).await {
                    Err(Error::Unresolved(_)) => Err(Error::Unresolved(iri)),
                    answer => answer,
                }
            }
            answer => answer,
        }
    } else {
        let iri =
            Iri::parse(uri).map_err(|e| Error::Endpoint(format!("bad graph IRI `{uri}`: {e}")))?;
        inv.source(&iri).await
    }
}

/// Plain JSON, which oxigraph reads as JSON-LD. Most JSON is not JSON-LD: with no `@context`
/// and no IRI keys it expands to NO triples, so a source whose default face is JSON loaded as
/// an empty graph with no error (ledger #4101). A source of this type is asked for an RDF face
/// first ([`rdf_face`]), and is refused if it still yields nothing ([`refuse_empty_json`]).
const PLAIN_JSON: &str = "application/json";

/// The RDF faces [`rdf_face`] asks a plain-JSON source for, in order of preference.
const RDF_FACES: [&str; 2] = ["text/turtle", "application/n-triples"];

/// Ask a `urn:`/`file:` source whose default face is plain JSON for an RDF face, by issuing
/// the same `Source` request with `as=` naming each of [`RDF_FACES`] in turn. The first answer
/// whose type names an RDF syntax other than JSON is the source to load; `None` when the
/// source offers none (it ignored `as=`, answered JSON again, or refused it), so the caller
/// goes on with the JSON it has. Each request is issued through the kernel, which records it
/// as a dependency like the source itself.
///
/// Not for `http(s)://` sources, which are fetched through the HTTP module rather than issued
/// directly: those meet only [`refuse_empty_json`].
async fn rdf_face(inv: &Invocation<'_>, uri: &str) -> Result<Option<(RdfFormat, Representation)>> {
    if uri.starts_with("http://") || uri.starts_with("https://") {
        return Ok(None);
    }
    let iri =
        Iri::parse(uri).map_err(|e| Error::Endpoint(format!("bad graph IRI `{uri}`: {e}")))?;
    for face in RDF_FACES {
        let request = Request::new(Verb::Source, iri.clone())
            .with_arg("as", ArgRef::Inline(face.as_bytes().to_vec()));
        let Ok(answer) = inv.issue(request).await else {
            continue;
        };
        let media = media_base(answer.repr_type.media_type.as_str());
        if media.eq_ignore_ascii_case(PLAIN_JSON) {
            continue;
        }
        if let Some(format) = rdf_format(media) {
            return Ok(Some((format, answer)));
        }
    }
    Ok(None)
}

/// Refuse a `graph=` source served as plain JSON that loaded no triples: it is almost surely
/// JSON that is not JSON-LD, and loading it as an empty graph would make every pattern over it
/// answer "none" with no error (ledger #4101). Refused as a typed `InvalidArgument` on `graph`,
/// naming the source and its type, remedy first.
fn refuse_empty_json(uri: &str) -> Error {
    Error::InvalidArgument {
        name: "graph".to_owned(),
        detail: format!(
            "List a source that serves RDF (Turtle, N-Triples, or JSON-LD with a @context), or \
             bind a transreptor from its JSON to RDF: the source <{uri}> answered {PLAIN_JSON} \
             with no triples in it and offered no {} face, so it would load as an empty graph.",
            RDF_FACES.join(" or ")
        ),
    }
}

/// The RDF types a `graph=` source is transrepted TO when its own type is not one the loader
/// parses, in order of preference: Turtle, the kernel's canonical hub and so the type a
/// transreptor is likeliest to reach, then N-Quads, for a source whose natural form is a dataset.
const TRANSREPTION_TARGETS: [&str; 2] = ["text/turtle", "application/n-quads"];

/// A `graph=` source as something the loader can parse: the source itself when its type names
/// an RDF syntax ([`rdf_format`]), else the source TRANSREPTED to RDF through the kernel when
/// a transreptor chain reaches one of [`TRANSREPTION_TARGETS`] (ledger #1442), else the source
/// with its syntax [`sniff`]ed, as every unparseable source was before. A source served as
/// plain `application/json` is first asked for an RDF face ([`rdf_face`]), since most JSON is
/// not JSON-LD and would load as an empty graph.
///
/// ⚠ **The kernel does not transrept a `Source` answer because the request carries `as=`**:
/// `as=` is an argument the TARGET may or may not honor, so asking for Turtle on the request
/// would reach only sources that already serve it. Transreption is the caller's to select
/// ([`Invocation::select_transreptor`], lossless steps only) and to drive, one step at a time
/// through the kernel, which records each step as a dependency like the source itself. So the
/// answer is exactly as cacheable as its least cacheable step, and an uncacheable transreptor
/// is named by `urn:kernel:uncached` as the reason.
///
/// Only a source that needs it pays: a source already in an RDF syntax is returned untouched,
/// and so is one whose type says nothing about its syntax (none, or `application/octet-stream`),
/// which is sniffed rather than planned, since a plan from "any bytes" is a guess and the sniff
/// is the loader's own guess at no request's cost. A type with no route to RDF is sniffed too:
/// this adds a route and takes none away. The transrepted bytes then meet the same depth scan
/// and the same sized load as any other source; a step's own time and size are the
/// transreptor's to bound, as resolving the source is the source's (see [`budget`]).
async fn parseable(
    inv: &Invocation<'_>,
    uri: &str,
    source: Representation,
) -> Result<(RdfFormat, Representation)> {
    let media = media_base(source.repr_type.media_type.as_str()).to_string();
    if media.eq_ignore_ascii_case(PLAIN_JSON) {
        if let Some(face) = rdf_face(inv, uri).await? {
            return Ok(face);
        }
    }
    if let Some(format) = rdf_format(&media) {
        return Ok((format, source));
    }
    if !(media.is_empty() || media == "application/octet-stream") {
        for target in TRANSREPTION_TARGETS {
            let Some(plan) = inv.select_transreptor(&media, target) else {
                continue;
            };
            let mut current = source;
            for step in plan {
                let iri = Iri::parse(&step.endpoint).map_err(|e| {
                    Error::Endpoint(format!("bad transreptor IRI `{}`: {e}", step.endpoint))
                })?;
                let request = Request::new(Verb::Source, iri)
                    .with_arg("content", ArgRef::Inline(current.bytes))
                    .with_arg("as", ArgRef::Inline(step.to.clone().into_bytes()));
                current = inv.issue(request).await.map_err(|e| match e {
                    Error::Endpoint(detail) => Error::Endpoint(format!(
                        "transrepting the source <{uri}> from {media} to {} through <{}>: \
                         {detail}",
                        step.to, step.endpoint
                    )),
                    other => other,
                })?;
            }
            let format = rdf_format(current.repr_type.media_type.as_str())
                .unwrap_or_else(|| sniff(&current.bytes));
            return Ok((format, current));
        }
    }
    let format = sniff(&source.bytes);
    Ok((format, source))
}

/// The `budget=` argument every endpoint declares: milliseconds, at most the space's ceiling.
fn budget_arg(ceiling: Duration) -> ArgSpec {
    ArgSpec::new("budget")
        .summary(format!(
            "optional: the most milliseconds this evaluation may take before it is stopped and \
             refused as a timeout. It can only LOWER this space's budget ({} ms), never raise \
             it; a host serving anonymous callers stamps a small one at that door",
            ceiling.as_millis()
        ))
        .class(XSD_POSITIVE_INTEGER)
        .optional()
}

/// The `max_rows=` and `max_bytes=` arguments every query form declares: at most the space's
/// answer bound. Declared on `urn:sparql:ask` too, because the query text, not the IRI, decides
/// the form, and only an `ASK` answer is exempt.
fn answer_args(desc: Description, bound: budget::AnswerBound) -> Description {
    desc.input(
        ArgSpec::new("max_rows")
            .summary(format!(
                "optional: the most rows the answer may hold (solutions of a SELECT, triples of a \
                 CONSTRUCT or DESCRIBE; an ASK is exempt). A larger answer is refused, never \
                 truncated. It can only LOWER this space's bound ({} rows), never raise it",
                bound.rows()
            ))
            .class(XSD_POSITIVE_INTEGER)
            .optional(),
    )
    .input(
        ArgSpec::new("max_bytes")
            .summary(format!(
                "optional: the most serialized bytes the answer may hold (an ASK is exempt). A \
                 larger answer is refused, never truncated. It can only LOWER this space's \
                 bound ({} bytes), never raise it",
                bound.bytes()
            ))
            .class(XSD_POSITIVE_INTEGER)
            .optional(),
    )
}

/// Parse, evaluate and serialize `query_str` over `store` on a thread whose stack is sized
/// for the text ([`limits::on_sparql_stack`]), within `budget`. All three steps recurse, and
/// evaluation is lazy — rows are produced while they are serialized — so all three run there,
/// under one deadline. The caller has already passed the text through
/// [`limits::check_sparql`].
///
/// A query the deadline catches is refused whatever it returned: it either stopped part-way
/// (and a partial answer is not an answer) or finished late, past a bound that refuses. An
/// answer that grows past `bound` is refused the same way, as it grows (ledger #970).
///
/// `stable` is the relabeler that loaded a per-query store, whose answer is cacheable and so
/// must be one set of bytes: see [`serialize_results`]. `None` for a shared store.
fn query_within_budget(
    query_str: &str,
    bindings: &[(Variable, Term)],
    store: &Store,
    as_type: Option<&str>,
    budget: Duration,
    bound: budget::AnswerBound,
    stable: Option<&BlankNodeLabels>,
) -> Result<(String, Vec<u8>)> {
    let (answer, fired) = budget::with_deadline(budget, |token| {
        limits::on_sparql_stack(query_str, || {
            serialize_results(
                evaluate(query_str, bindings, store, token, stable.is_some())?,
                as_type,
                token,
                bound,
                stable,
            )
        })
    })?;
    if fired {
        return Err(budget::timeout(budget, "this SPARQL query"));
    }
    answer
}

/// Parse and run a query over `store`. A query that states no dataset gets the union of all
/// the store's graphs as its default graph — so it spans every graph, and `GRAPH <uri> { … }`
/// still addresses one. Both variants share these semantics.
///
/// ★ **A query that DOES state a dataset gets exactly that dataset** (ledger #840). `FROM <g>`
/// makes `g` the default graph, `FROM NAMED <g>` limits what `GRAPH` can reach, and
/// `FROM NAMED` alone leaves the default graph EMPTY (SPARQL 1.1 section 13.2). This used to
/// apply the union unconditionally, which overwrote the default graph the clause had set: `FROM
/// <g>` answered with every graph's rows and no error, a wrong answer that looks right.
///
/// Honored rather than refused, unlike `ikigai-store`'s scoped doors, because the reason those
/// refuse does not hold here. A scoped door CONFINES the dataset to the graph its caller's
/// capability names, so it cannot honor `FROM <other>`, and answering it with the confined
/// graph's rows would be the same wrong answer this was; refusing is the honest outcome there.
/// Neither variant here confines anything: the caller of a shared-store query already
/// reads every graph through `GRAPH <g>` or the union, and the per-query dataset holds only
/// the sources the caller listed. `FROM` narrows what the caller can already see; it never
/// widens it. So the clause gets its standard meaning, which oxigraph implements, and a
/// federation can name one of its own `graph=` sources as the default graph.
///
/// Parsed with spargebra directly, so the algebra can be measured against the budget's
/// bounds BEFORE oxigraph plans it: planning cannot be cancelled (see [`budget`]).
///
/// `per_query` is the per-query store, whose answer is cacheable: a query that names no
/// `FROM NAMED` is handed the store's named graphs as an explicit list, in N-Triples text order
/// (ledger #1574). The SET is the store's own, so `GRAPH ?g` reaches exactly what it did; only
/// the ORDER is fixed. Without the list, `GRAPH ?g {}` (and any empty group inside a `GRAPH ?g`,
/// which sparopt lowers to the same graph scan) walks oxigraph's in-memory graph map, a
/// `DashMap` under a per-store `RandomState`, so it gave a different row order on every fresh
/// store, under a `.cacheable()` that promises one set of bytes. Loading the graphs in a fixed
/// order does not help: they already load in one order (the vocabulary, then each `graph=` in
/// turn), and the map's iteration does not follow it. The rows themselves are not sorted, so a
/// `LIMIT` without `ORDER BY` picks the same rows on every store.
///
/// The cost: one pass over the store's named graphs and a sort, per query. And a `GRAPH ?g { … }`
/// pattern is now evaluated graph by graph in that order, where it was one scan of every quad;
/// a pattern with a selective term (`GRAPH ?g { <s> ?p ?o }`) then costs a lookup per named
/// graph instead of one. Measured 2026-10-15 (release build, a TriG source of N named graphs of
/// 10 triples each, the whole request, median of 15 fresh kernels): within 0.1 to 0.4 ms of the
/// old cost at N = 1 and 100, and about 82 ms becoming about 86 ms at N = 10,000, where loading
/// the source dominates both.
fn evaluate<'a>(
    query_str: &str,
    bound: &[(Variable, Term)],
    store: &'a Store,
    token: &CancellationToken,
    per_query: bool,
) -> Result<QueryResults<'a>> {
    let query = SparqlParser::new()
        .parse_query(query_str)
        .map_err(|e| Error::Endpoint(format!("SPARQL syntax error: {e}")))?;
    budget::check_query(&query, "query")?;
    egress::check_query(&query, "query")?;
    let evaluator = egress::evaluator().with_cancellation_token(token.clone());
    // ASK yields no rows to our serializer, so only dataset touches check cancellation.
    // Oxigraph's optimized filtered cross product can spend seconds between those touches
    // (sparql_time_budget's PRODUCT_ASK with vocab 0.2.0). Keep ASK in parsed order:
    // the same probe then returns near its deadline. Other forms retain optimization;
    // their serialized rows are checked individually. This does not close every upstream
    // cancellation gap (see budget's documented limits).
    let evaluator = if matches!(query, spargebra::Query::Ask { .. }) {
        evaluator.without_optimizations()
    } else {
        evaluator
    };
    let mut prepared = evaluator.for_query(query);
    // `for_query` seeds the dataset from the query's own FROM / FROM NAMED, so the union is
    // the right default only when there were none. The per-query store's own default graph
    // already IS the union, as a set (see `merge_into_default_graph`); oxigraph's union is a
    // bag, so it stays only over a shared store, whose default graph is the caller's own.
    if !per_query && prepared.dataset().is_default_dataset() {
        prepared.dataset_mut().set_default_graph_as_union();
    }
    // After the union: the list would make the dataset read as stated. A query's own
    // `FROM NAMED` (or a bare `FROM`, which states an empty list) already fixed this.
    if per_query && prepared.dataset().available_named_graphs().is_none() {
        let mut graphs = store
            .named_graphs()
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| Error::Endpoint(format!("listing the named graphs: {e}")))?;
        graphs.sort_by_cached_key(|graph| graph.to_string());
        prepared.dataset_mut().set_available_named_graphs(graphs);
    }
    // ★ `bindings=` (ledger #2517): each term is substituted into the PARSED query, so its
    // bytes never reach the parser, and a variable the query does not project is oxigraph's
    // refusal, made one naming `bindings` (see the `bindings` module).
    let mut prepared = prepared.on_store(store);
    for (variable, term) in bound {
        prepared = prepared.substitute_variable(variable.clone(), term.clone());
    }
    prepared
        .execute()
        .map_err(|e| bindings::refusal(e.to_string(), bound))
}

/// What a serialization loop returns when the deadline has passed. The caller sees the
/// [`budget::timeout`] that [`query_within_budget`] makes of it, never this.
fn stopped() -> Error {
    Error::Endpoint("stopped at the time budget's deadline".to_string())
}

/// Serialize query results by their kind, honoring the `as` representation, checking the
/// budget's `token` once per row or triple: oxigraph checks it only where it touches the
/// dataset, and a join can produce many rows between two touches.
///
/// And counting the answer against `bound` as it is produced (ledger #970): the row past
/// `bound.rows()` is refused before it is serialized. A [`budget::CappedWriter`] enforces
/// `bound.bytes()` on writes. JSON-LD returns a complete string, so check its length before
/// returning it. Either way an oversized answer is
/// [`budget::too_large`] and nothing of it is returned. `ASK` is exempt: one boolean.
///
/// With `stable` (the per-query store, whose answers are cacheable), a CONSTRUCT or DESCRIBE
/// graph is held and written in ONE order (ledger #1566): sorted, with the blank nodes the
/// query minted (a template's `_:x` or `[ ]`, a `BNODE()`), which carry random labels, labeled
/// by structure; the nodes `stable` issued while loading keep theirs. The store's own order
/// follows its hashing, which is fresh on every store. A SELECT's rows are left in the order the
/// query produced: a query that wants an order says `ORDER BY`, and no sort here could repair a
/// `LIMIT` that chose different rows. Without `stable` (a shared store, uncacheable) the graph
/// streams as it is produced except for JSON-LD, which needs the entire dataset.
fn serialize_results(
    results: QueryResults,
    as_type: Option<&str>,
    token: &CancellationToken,
    bound: budget::AnswerBound,
    stable: Option<&BlankNodeLabels>,
) -> Result<(String, Vec<u8>)> {
    let io = |e: std::io::Error| Error::Endpoint(format!("serialize: {e}"));
    match results {
        QueryResults::Solutions(solutions) => {
            let format = results_format_or_default(as_type)?;
            let variables = solutions.variables().to_vec();
            let mut out = budget::CappedWriter::new(bound.bytes());
            let written = (|| {
                let mut serializer = QueryResultsSerializer::from_format(format)
                    .serialize_solutions_to_writer(&mut out, variables)
                    .map_err(io)?;
                let mut rows: u64 = 0;
                for solution in solutions {
                    if token.is_cancelled() {
                        return Err(stopped());
                    }
                    rows += 1;
                    if rows > bound.rows() {
                        return Err(budget::too_large(budget::Measure::Rows, bound.rows()));
                    }
                    let solution = solution.map_err(|e| Error::Endpoint(format!("query: {e}")))?;
                    serializer.serialize(&solution).map_err(io)?;
                }
                serializer.finish().map_err(io)?;
                Ok(())
            })();
            capped(written, out, bound).map(|bytes| (format.media_type().to_string(), bytes))
        }
        QueryResults::Boolean(value) => {
            let format = results_format_or_default(as_type)?;
            let bytes = QueryResultsSerializer::from_format(format)
                .serialize_boolean_to_writer(Vec::new(), value)
                .map_err(io)?;
            Ok((format.media_type().to_string(), bytes))
        }
        QueryResults::Graph(triples) => {
            let format = graph_format_or_default(as_type)?;
            let triples = triples.enumerate().map(|(index, triple)| {
                if token.is_cancelled() {
                    return Err(stopped());
                }
                if index as u64 >= bound.rows() {
                    return Err(budget::too_large(budget::Measure::Triples, bound.rows()));
                }
                triple.map_err(|e| Error::Endpoint(format!("query: {e}")))
            });
            let triples: Box<dyn Iterator<Item = Result<_>>> = if let Some(labels) = stable {
                let held = triples.collect::<Result<Vec<_>>>()?;
                Box::new(
                    canonical_triples(held, |node| labels.is_issued(node))
                        .into_iter()
                        .map(Ok),
                )
            } else {
                Box::new(triples)
            };
            let quads = triples.map(|triple| {
                if token.is_cancelled() {
                    return Err(stopped());
                }
                Ok(triple?.in_graph(GraphName::DefaultGraph))
            });
            if matches!(format, RdfFormat::JsonLd { .. }) {
                let dataset = quads.collect::<Result<Dataset>>()?;
                let json = ikigai_jsonld::from_rdf(&dataset)
                    .map_err(|e| Error::Endpoint(format!("serialize: {e}")))?;
                if token.is_cancelled() {
                    return Err(stopped());
                }
                if json.len() as u64 > bound.bytes() {
                    return Err(budget::too_large(budget::Measure::Bytes, bound.bytes()));
                }
                return Ok((format.media_type().to_string(), json.into_bytes()));
            }
            let mut out = budget::CappedWriter::new(bound.bytes());
            let written = (|| {
                let mut serializer = RdfSerializer::from_format(format).for_writer(&mut out);
                for quad in quads {
                    serializer.serialize_quad(&quad?).map_err(io)?;
                }
                serializer.finish().map_err(io)?;
                Ok(())
            })();
            capped(written, out, bound).map(|bytes| (format.media_type().to_string(), bytes))
        }
    }
}

/// The answer a serialization into `out` produced: its bytes, or the byte bound's refusal when
/// `out` refused a write, whatever error the serializer made of that refusal.
fn capped(
    written: Result<()>,
    out: budget::CappedWriter,
    bound: budget::AnswerBound,
) -> Result<Vec<u8>> {
    if out.over() {
        return Err(budget::too_large(budget::Measure::Bytes, bound.bytes()));
    }
    written.map(|()| out.into_bytes())
}

/// The SELECT/ASK format for an `as` the caller either gave or did not.
///
/// **A bound must refuse, not substitute.** Absent an `as=` this picks the declared
/// default; given one it cannot serve, it *errors* rather than quietly answering in some
/// other format. Substituting made the declared `outputs` list true by accident instead of
/// by contract — `as=text/turtle` on a SELECT returned JSON, and a typo (`as=jsno`) came
/// back as a plausible answer in the wrong syntax with nothing said. `urn:rdf:transrept`
/// has always refused the same way; these two arms were the outliers.
fn results_format_or_default(as_type: Option<&str>) -> Result<QueryResultsFormat> {
    let Some(spec) = as_type else {
        return Ok(QueryResultsFormat::Json);
    };
    results_format(Some(spec)).ok_or_else(|| Error::InvalidArgument {
        name: "as".to_string(),
        detail: format!(
            "SPARQL SELECT/ASK: unknown target `{spec}` — try \
             application/sparql-results+json, application/sparql-results+xml, text/csv, \
             or text/tab-separated-values (short aliases json, xml, csv, tsv are accepted). \
             A graph syntax is not one of them: only CONSTRUCT and DESCRIBE answer with a graph"
        ),
    })
}

/// The CONSTRUCT/DESCRIBE format for an `as` the caller either gave or did not — the graph
/// half of [`results_format_or_default`], refusing on the same terms and for the same reason.
fn graph_format_or_default(as_type: Option<&str>) -> Result<RdfFormat> {
    let Some(spec) = as_type else {
        return Ok(RdfFormat::Turtle);
    };
    rdf_format(spec).ok_or_else(|| Error::InvalidArgument {
        name: "as".to_string(),
        detail: format!(
            "SPARQL CONSTRUCT/DESCRIBE: unknown target `{spec}` — try text/turtle, \
             application/n-triples, application/n-quads, application/trig, \
             application/rdf+xml, or application/ld+json (short aliases ttl, nt, nq, trig, \
             rdfxml, jsonld are accepted). A results syntax is not one of them: only SELECT \
             and ASK answer with a result set"
        ),
    })
}

/// SELECT/ASK result format from an `as` media type or short alias.
fn results_format(as_type: Option<&str>) -> Option<QueryResultsFormat> {
    let media = media_base(as_type?);
    if let Some(format) = QueryResultsFormat::from_media_type(media) {
        return Some(format);
    }
    Some(match media {
        "json" => QueryResultsFormat::Json,
        "xml" => QueryResultsFormat::Xml,
        "csv" => QueryResultsFormat::Csv,
        "tsv" => QueryResultsFormat::Tsv,
        _ => return None,
    })
}

/// RDF format (for CONSTRUCT/DESCRIBE output and for loading a source) from a media type
/// or short alias.
fn rdf_format(spec: &str) -> Option<RdfFormat> {
    let media = media_base(spec);
    if let Some(format) = RdfFormat::from_media_type(media) {
        return Some(format);
    }
    Some(match media {
        "turtle" | "ttl" => RdfFormat::Turtle,
        "ntriples" | "nt" | "n-triples" => RdfFormat::NTriples,
        "nquads" | "nq" | "n-quads" => RdfFormat::NQuads,
        "trig" => RdfFormat::TriG,
        "rdfxml" | "rdf/xml" | "xml" => RdfFormat::RdfXml,
        "jsonld" | "json-ld" | "json" => {
            RdfFormat::from_media_type("application/ld+json").expect("ld+json")
        }
        _ => return None,
    })
}

/// The bare media type (strip parameters and surrounding whitespace).
fn media_base(media: &str) -> &str {
    media.split(';').next().unwrap_or(media).trim()
}

/// The representation type for a serializer's media type: the bare type, its parameters
/// carried as *parameters*, and UTF-8 — with nothing written twice.
///
/// ⚠ **A serializer's `media_type()` is not necessarily bare, and `ReprType::new` stores
/// whatever it is handed verbatim.** `sparesults` returns `text/csv; charset=utf-8` and
/// `text/tab-separated-values; charset=utf-8` for CSV and TSV while `Xml`/`Json` carry no
/// parameter at all, so the obvious `ReprType::new(fmt.media_type()).with_param("charset",
/// "utf-8")` canonicalized a CSV answer to `text/csv; charset=utf-8;charset=utf-8` — a
/// media type no consumer matching it against the declared `text/csv` can recognize, and
/// one that every tolerant comparison around it was blind to (this crate's `media_base`
/// splits at the first `;`; ikigai-conformance's OUTPUTS check strips `;charset=`).
/// Splitting the parameters off and setting them where they belong makes appending
/// `charset` replace an equal value instead of adding a second one.
fn utf8_repr(media: &str) -> ReprType {
    let mut repr = ReprType::new(media_base(media));
    for param in media.split(';').skip(1) {
        if let Some((key, value)) = param.split_once('=') {
            repr = repr.with_param(
                key.trim().to_ascii_lowercase(),
                value.trim().trim_matches('"'),
            );
        }
    }
    // Everything this crate serializes is UTF-8; a format that already said so re-sets the
    // same value rather than adding a second one.
    repr.with_param("charset", "utf-8")
}

/// Sniff an input graph's syntax when its content-type isn't a known RDF media type:
/// `{`/`[` ⇒ JSON-LD; a leading IRI `<scheme:…>` ⇒ Turtle; a leading XML element ⇒
/// RDF/XML; else Turtle (subsumes N-Triples). Same discriminator as ikigai-rdf.
fn sniff(bytes: &[u8]) -> RdfFormat {
    let rest = &bytes[bytes.iter().take_while(|b| b.is_ascii_whitespace()).count()..];
    match rest.first() {
        Some(b'{') | Some(b'[') => {
            RdfFormat::from_media_type("application/ld+json").expect("ld+json")
        }
        Some(b'<') if angle_token_is_iri(rest) => RdfFormat::Turtle,
        Some(b'<') => RdfFormat::RdfXml,
        _ => RdfFormat::Turtle,
    }
}

/// How many opening bytes the `<…>` test scans for the closing bracket.
const ANGLE_SCAN: usize = 2048;

/// For a leading `<…>` token, whether it is a Turtle/N-Triples IRI subject rather than an
/// XML start tag — the whole of the distinction, since both syntaxes open with `<`.
///
/// The test used to be "does the token contain `://`?", which asks about an *authority*,
/// not a scheme — so every `urn:` IRI (the scheme ikigai names all of its resources with)
/// read as an element tag, and a Turtle document went to the RDF/XML parser to die as
/// `Unknown prefix urn:`. Three cheap signals replace it, all on the bracketed token:
///
/// 1. it closes within the scan window with no character Turtle's `IRIREF` production
///    forbids before the `>` — which rules out every start tag carrying attributes, plus
///    `<?xml …?>` and `<!DOCTYPE …>`;
/// 2. the text before its first `:` is a URI scheme ([`is_uri_scheme`]) with something
///    after the colon — `<doc>` and `<html>` carry no scheme at all;
/// 3. it is not *also* a well-formed XML QName ([`is_xml_qname`]). This is the tie-break
///    `://` was standing in for: an XML name admits only letters, digits, `.`, `-`, `_`
///    and the one prefix colon, so an attribute-less `<rdf:RDF>` satisfies (1) and (2) and
///    is resolved as markup, while `urn:demo:a`'s second colon and `http://ex/a`'s slashes
///    cannot occur in one.
///
/// The residue is a single-colon, all-name-character IRI such as `<urn:x>`, which reads as
/// a tag: nothing in the token separates the two shapes, and ikigai's own URNs are
/// `urn:nid:nss`. Kept in step with the copies in `ikigai-sniff` and `ikigai-rdf`.
fn angle_token_is_iri(rest: &[u8]) -> bool {
    let window = &rest[1..rest.len().min(ANGLE_SCAN)];
    let Some(end) = window.iter().position(|&b| b == b'>') else {
        return false; // unterminated within the window: not an IRI reference
    };
    let token = &window[..end];
    if !token.iter().all(|&b| is_iri_char(b)) {
        return false;
    }
    let Some(colon) = token.iter().position(|&b| b == b':') else {
        return false;
    };
    let (scheme, after_scheme) = token.split_at(colon);
    is_uri_scheme(scheme) && after_scheme.len() > 1 && !is_xml_qname(token)
}

/// Whether a byte may appear inside a Turtle `IRIREF`. The production excludes the ASCII
/// control range, the space, and ``"<>\^`{|}`` — the same set RFC 3987 keeps out of an IRI.
/// (A single quote is *not* excluded; an attribute written with them, `xmlns='…'`, is
/// caught by the space in front of it.)
fn is_iri_char(b: u8) -> bool {
    !(b <= 0x20
        || b == 0x7F
        || matches!(
            b,
            b'"' | b'<' | b'>' | b'\\' | b'^' | b'`' | b'{' | b'|' | b'}'
        ))
}

/// Whether the bytes are a URI scheme: `[A-Za-z][A-Za-z0-9+.-]*` (RFC 3986 §3.1).
fn is_uri_scheme(bytes: &[u8]) -> bool {
    matches!(bytes.first(), Some(b) if b.is_ascii_alphabetic())
        && bytes[1..]
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

/// Whether the token is *also* a well-formed XML QName — `prefix:local`, where both parts
/// are XML names — which is the shape an RDF/XML root tag takes when it carries no
/// attributes (`<rdf:RDF>`). ASCII-only: a non-ASCII name character puts the token outside
/// the overlap this has to arbitrate, and [`is_iri_char`] has already admitted it.
fn is_xml_qname(token: &[u8]) -> bool {
    token.iter().filter(|&&b| b == b':').count() == 1
        && token
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_query_and_update_arguments_reject_unreadable_values() {
        use futures::executor::block_on;
        use ikigai_core::{Bindings, Capability, ContentId};
        let bindings = Bindings::new();
        let capability = Capability::root();
        let store = Arc::new(Store::new().unwrap());
        for shared in [None, Some(Arc::clone(&store))] {
            let endpoint = SparqlEndpoint {
                verb: "select",
                id: "test".into(),
                shared,
                ceiling: Duration::from_secs(5),
                answer: budget::AnswerBound::DEFAULT,
            };
            for name in ["as", "graph"] {
                for value in [
                    ArgRef::Inline(vec![0xff]),
                    ArgRef::Reference(Iri::parse("urn:test:value").unwrap()),
                    ArgRef::Content(ContentId::of(b"value")),
                ] {
                    let request = Request::new(Verb::Source, Iri::parse("urn:test:query").unwrap())
                        .with_arg("query", ArgRef::Inline(b"SELECT * WHERE {}".to_vec()))
                        .with_arg(name, value);
                    let inv = Invocation::detached(&request, &bindings, &capability);
                    let result = block_on(endpoint.invoke(&inv));
                    assert!(
                        matches!(result, Err(Error::InvalidArgument { name: ref n, ref detail }) if n == name && !detail.is_empty()),
                        "{name}: {result:?}"
                    );
                }
            }
        }
        let endpoint = SparqlUpdateEndpoint {
            id: "test".into(),
            store,
            ceiling: Duration::from_secs(5),
        };
        for name in ["graph", "update", "content"] {
            for value in [
                ArgRef::Inline(vec![0xff]),
                ArgRef::Reference(Iri::parse("urn:test:value").unwrap()),
                ArgRef::Content(ContentId::of(b"value")),
            ] {
                let mut request =
                    Request::new(Verb::Source, Iri::parse("urn:test:update").unwrap());
                if name == "graph" {
                    request =
                        request.with_arg("update", ArgRef::Inline(b"INSERT DATA {}".to_vec()));
                }
                if name == "update" {
                    request =
                        request.with_arg("content", ArgRef::Inline(b"INSERT DATA {}".to_vec()));
                }
                request = request.with_arg(name, value);
                let inv = Invocation::detached(&request, &bindings, &capability);
                let result = block_on(endpoint.invoke(&inv));
                assert!(
                    matches!(result, Err(Error::InvalidArgument { name: ref n, ref detail }) if n == name && !detail.is_empty()),
                    "{name}: {result:?}"
                );
            }
        }
    }

    const A: &str = r#"@prefix ex: <http://ex/> . ex:a ex:name "Ada" ; ex:knows ex:b ."#;
    const B: &str = r#"@prefix ex: <http://ex/> . ex:b ex:name "Bob" ."#;

    /// Test helper: load named graphs from inline Turtle, run a query, return (media, body).
    /// Pre-seeds the bundled vocabulary exactly as production does (`store_with_vocabulary`).
    fn run(graphs: &[(&str, &str)], query: &str, as_type: Option<&str>) -> (String, String) {
        let store = store_with_vocabulary(&mut BlankNodeLabels::new()).unwrap();
        for (uri, ttl) in graphs {
            store
                .load_from_slice(
                    RdfParser::from_format(RdfFormat::Turtle)
                        .with_default_graph(NamedNodeRef::new(uri).unwrap()),
                    ttl.as_bytes(),
                )
                .unwrap();
        }
        let token = CancellationToken::new();
        let results = evaluate(query, &[], &store, &token, false).unwrap();
        let (media, bytes) =
            serialize_results(results, as_type, &token, budget::AnswerBound::DEFAULT, None)
                .unwrap();
        (media, String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn jsonld_type_in_construct_uses_keyword() {
        let (_, output) = run(
            &[],
            "CONSTRUCT { <urn:ada> a <urn:Person> } WHERE {}",
            Some("application/ld+json"),
        );
        let nodes: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(
            nodes[0]["@type"],
            serde_json::json!(["urn:Person"]),
            "{output}"
        );
    }

    #[test]
    fn a_urn_subject_is_sniffed_as_turtle_not_rdfxml() {
        // A `graph=` source that arrives without a known RDF media type is sniffed here,
        // so the same `://` bug landed a `urn:`-named graph in the RDF/XML parser. Every
        // ikigai resource is named `urn:…`, which is exactly the shape it got wrong.
        assert_eq!(
            sniff(b"<urn:demo:a> <urn:demo:p> <urn:demo:b> .\n"),
            RdfFormat::Turtle
        );
        assert_eq!(sniff(b"<http://ex/a> <http://ex/p> 1 ."), RdfFormat::Turtle);
        assert_eq!(
            sniff(b"@prefix ex: <urn:demo:> . ex:a ex:p 1 ."),
            RdfFormat::Turtle
        );
        assert_eq!(
            sniff(br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/>"#),
            RdfFormat::RdfXml
        );
        assert_eq!(sniff(b"<rdf:RDF></rdf:RDF>"), RdfFormat::RdfXml);
        assert_eq!(sniff(br#"{"@id":"urn:demo:a"}"#).to_string(), "JSON-LD");
    }

    #[test]
    fn a_urn_named_graph_is_queryable_when_its_media_type_is_unknown() {
        // End to end through the same path production takes: an untyped source, sniffed,
        // loaded as a named graph, queried. Before the fix the load failed outright.
        let store = store_with_vocabulary(&mut BlankNodeLabels::new()).unwrap();
        let ttl = "<urn:demo:a> <urn:demo:p> \"Ada\" .\n";
        assert_eq!(sniff(ttl.as_bytes()), RdfFormat::Turtle);
        store
            .load_from_slice(
                RdfParser::from_format(sniff(ttl.as_bytes()))
                    .with_default_graph(NamedNodeRef::new("urn:demo:graph").unwrap()),
                ttl.as_bytes(),
            )
            .unwrap();
        let token = CancellationToken::new();
        let results = evaluate(
            "SELECT ?o WHERE { GRAPH <urn:demo:graph> { <urn:demo:a> <urn:demo:p> ?o } }",
            &[],
            &store,
            &token,
            false,
        )
        .unwrap();
        let (_, bytes) = serialize_results(
            results,
            Some("text/csv"),
            &token,
            budget::AnswerBound::DEFAULT,
            None,
        )
        .unwrap();
        assert!(String::from_utf8(bytes).unwrap().contains("Ada"));
    }

    /// All five endpoints offer `budget=`: optional, typed, and saying in its summary that it
    /// can only lower the space's ceiling (ledger #964).
    #[test]
    fn every_endpoint_declares_an_optional_budget() {
        let store = Arc::new(Store::new().unwrap());
        let ceiling = Duration::from_millis(1234);
        let mut descriptions: Vec<Description> = FORMS
            .iter()
            .flat_map(|(verb, id)| {
                [None, Some(Arc::clone(&store))].map(|shared| {
                    SparqlEndpoint {
                        verb,
                        id: id.to_string(),
                        shared,
                        ceiling,
                        answer: budget::AnswerBound::DEFAULT,
                    }
                    .describe()
                })
            })
            .collect();
        descriptions.push(
            SparqlUpdateEndpoint {
                id: "sparql-update".to_owned(),
                store,
                ceiling,
            }
            .describe(),
        );
        for desc in descriptions {
            let arg = desc
                .inputs
                .iter()
                .find(|a| a.name == "budget")
                .unwrap_or_else(|| panic!("{} offers no budget=", desc.id));
            assert!(!arg.required, "{}", desc.id);
            assert_eq!(arg.class.as_deref(), Some(XSD_POSITIVE_INTEGER));
            assert!(arg.summary.contains("1234 ms"), "{}", arg.summary);
        }
    }

    /// The four query forms offer an optional `bindings=` on both variants (ledger #2517); the
    /// update, which oxigraph cannot bind into, does not, and refuses one.
    #[test]
    fn every_query_form_declares_bindings_and_the_update_does_not() {
        let store = Arc::new(Store::new().unwrap());
        for (verb, id) in FORMS {
            for shared in [None, Some(Arc::clone(&store))] {
                let desc = SparqlEndpoint {
                    verb,
                    id: id.to_string(),
                    shared,
                    ceiling: budget::DEFAULT_BUDGET,
                    answer: budget::AnswerBound::DEFAULT,
                }
                .describe();
                let arg = desc
                    .inputs
                    .iter()
                    .find(|a| a.name == "bindings")
                    .unwrap_or_else(|| panic!("{} offers no bindings=", desc.id));
                assert!(!arg.required, "{}", desc.id);
                assert_eq!(arg.class.as_deref(), Some(XSD_STRING));
            }
        }
        let update = SparqlUpdateEndpoint {
            id: "sparql-update".to_owned(),
            store,
            ceiling: budget::DEFAULT_BUDGET,
        }
        .describe();
        assert!(!update.inputs.iter().any(|a| a.name == "bindings"));
    }

    /// The four query forms offer `max_rows=` and `max_bytes=`: optional, typed, and saying the
    /// space's bound (ledger #970). The update, whose answer is a one-line receipt, does not.
    #[test]
    fn every_query_form_declares_its_answer_bounds_and_the_update_does_not() {
        let store = Arc::new(Store::new().unwrap());
        let answer = budget::AnswerBound::new(4321, 8765).unwrap();
        for (verb, id) in FORMS {
            for shared in [None, Some(Arc::clone(&store))] {
                let desc = SparqlEndpoint {
                    verb,
                    id: id.to_string(),
                    shared,
                    ceiling: budget::DEFAULT_BUDGET,
                    answer,
                }
                .describe();
                for (name, says) in [("max_rows", "4321 rows"), ("max_bytes", "8765 bytes")] {
                    let arg = desc
                        .inputs
                        .iter()
                        .find(|a| a.name == name)
                        .unwrap_or_else(|| panic!("{} offers no {name}=", desc.id));
                    assert!(!arg.required, "{}", desc.id);
                    assert_eq!(arg.class.as_deref(), Some(XSD_POSITIVE_INTEGER));
                    assert!(arg.summary.contains(says), "{}", arg.summary);
                }
            }
        }
        let update = SparqlUpdateEndpoint {
            id: "sparql-update".to_owned(),
            store,
            ceiling: budget::DEFAULT_BUDGET,
        }
        .describe();
        assert!(update
            .inputs
            .iter()
            .all(|a| a.name != "max_rows" && a.name != "max_bytes"));
    }

    /// Every bound `urn:sparql:{verb}` must project a DISTINCT description id (and name) —
    /// else all four collide to one catalog subject and one MCP tool (the 4× dupe that F4
    /// fixed). Guards against the single-constant id regressing back in.
    #[test]
    fn each_form_has_a_unique_id_and_name() {
        let endpoints: Vec<SparqlEndpoint> = FORMS
            .iter()
            .map(|(verb, id)| SparqlEndpoint {
                verb,
                id: id.to_string(),
                shared: None,
                ceiling: budget::DEFAULT_BUDGET,
                answer: budget::AnswerBound::DEFAULT,
            })
            .collect();
        // describe().id and name() agree, and all four are distinct.
        let ids: Vec<String> = endpoints.iter().map(|e| e.describe().id).collect();
        for (e, id) in endpoints.iter().zip(&ids) {
            assert_eq!(e.name(), id, "name() must match describe().id");
        }
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "sparql form ids collide: {ids:?}");
    }

    #[test]
    fn graph_and_as_are_optional_only_query_is_required() {
        // Over MCP the required list becomes the inputSchema `required` — `graph` and `as`
        // both have working defaults, so only `query` may be required (F5).
        let desc = SparqlEndpoint {
            verb: "select",
            id: "sparql-select".to_owned(),
            shared: None,
            ceiling: budget::DEFAULT_BUDGET,
            answer: budget::AnswerBound::DEFAULT,
        }
        .describe();
        let required: Vec<&str> = desc
            .inputs
            .iter()
            .filter(|a| a.required)
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(
            required,
            vec!["query"],
            "only query is required: {required:?}"
        );
    }

    #[test]
    fn select_over_a_graph_returns_json_solutions() {
        let (media, body) = run(
            &[("http://g/a", A)],
            "SELECT ?name WHERE { ?s <http://ex/name> ?name }",
            None,
        );
        assert!(media.contains("sparql-results+json"));
        assert!(body.contains("Ada"));
    }

    #[test]
    fn ask_returns_a_boolean() {
        let (_, yes) = run(
            &[("http://g/a", A)],
            "ASK { ?s <http://ex/name> \"Ada\" }",
            None,
        );
        assert!(yes.contains("true"));
        let (_, no) = run(
            &[("http://g/a", A)],
            "ASK { ?s <http://ex/name> \"Nope\" }",
            None,
        );
        assert!(no.contains("false"));
    }

    /// Like [`run`], but hands back the `Result` so a refusal is observable.
    fn try_run(graphs: &[(&str, &str)], query: &str, as_type: Option<&str>) -> Result<String> {
        let store = store_with_vocabulary(&mut BlankNodeLabels::new()).unwrap();
        for (uri, ttl) in graphs {
            store
                .load_from_slice(
                    RdfParser::from_format(RdfFormat::Turtle)
                        .with_default_graph(NamedNodeRef::new(uri).unwrap()),
                    ttl.as_bytes(),
                )
                .unwrap();
        }
        let token = CancellationToken::new();
        let results = evaluate(query, &[], &store, &token, false).unwrap();
        serialize_results(results, as_type, &token, budget::AnswerBound::DEFAULT, None)
            .map(|(media, _)| media)
    }

    #[test]
    fn an_unknown_as_is_refused_not_substituted() {
        // A bound must refuse, not substitute. Each of these used to serialize in the
        // default format and say nothing, which made a typo indistinguishable from a
        // deliberate choice and the declared `outputs` list true only by accident.
        let graphs = &[("http://g/a", A)][..];
        let select = "SELECT ?name WHERE { ?s <http://ex/name> ?name }";
        let ask = "ASK { ?s <http://ex/name> \"Ada\" }";
        let construct = "CONSTRUCT { ?s <http://ex/label> ?n } WHERE { ?s <http://ex/name> ?n }";

        for (query, bad) in [(select, "jsno"), (ask, "application/nonsense")] {
            let err = format!("{}", try_run(graphs, query, Some(bad)).unwrap_err());
            assert!(
                err.contains("unknown target") && err.contains(bad),
                "SELECT/ASK must name the target it refused: {err}"
            );
        }
        let err = format!("{}", try_run(graphs, construct, Some("ttl2")).unwrap_err());
        assert!(
            err.contains("unknown target") && err.contains("ttl2"),
            "{err}"
        );
    }

    #[test]
    fn a_cross_form_as_is_refused_rather_than_silently_ignored() {
        // The sharpest case, because it looks like a legitimate request: a graph syntax
        // asked of SELECT, or a results syntax asked of CONSTRUCT. Both are well-formed
        // media types the *other* form serves, and both used to come back in the default
        // format — the caller's `as=` silently dropped on the floor.
        let graphs = &[("http://g/a", A)][..];
        let err = format!(
            "{}",
            try_run(
                graphs,
                "SELECT ?name WHERE { ?s <http://ex/name> ?name }",
                Some("text/turtle"),
            )
            .unwrap_err()
        );
        assert!(err.contains("CONSTRUCT and DESCRIBE"), "{err}");
        let err = format!(
            "{}",
            try_run(
                graphs,
                "CONSTRUCT { ?s <http://ex/label> ?n } WHERE { ?s <http://ex/name> ?n }",
                Some("application/sparql-results+json"),
            )
            .unwrap_err()
        );
        assert!(err.contains("SELECT and ASK"), "{err}");
    }

    #[test]
    fn every_declared_output_is_actually_servable() {
        // The other direction of the same contract: refusing an unknown `as=` is only
        // honest if everything the manifold announces is accepted. Walks both declared
        // lists through the real serializer.
        let graphs = &[("http://g/a", A)][..];
        for media in RESULTS_OUTPUTS {
            let got = try_run(
                graphs,
                "SELECT ?name WHERE { ?s <http://ex/name> ?name }",
                Some(media),
            )
            .unwrap_or_else(|e| panic!("declared output `{media}` is refused: {e}"));
            assert_eq!(media_base(&got), media, "served what was asked for");
        }
        for media in GRAPH_OUTPUTS {
            let got = try_run(
                graphs,
                "CONSTRUCT { ?s <http://ex/label> ?n } WHERE { ?s <http://ex/name> ?n }",
                Some(media),
            )
            .unwrap_or_else(|e| panic!("declared output `{media}` is refused: {e}"));
            assert_eq!(media_base(&got), media, "served what was asked for");
        }
    }

    #[test]
    fn an_absent_as_still_takes_the_declared_default() {
        // Refusing must not swallow the no-`as=` case: absent an `as=`, each form serves
        // the first entry of its own declared list, which is what `default_value` promises.
        let graphs = &[("http://g/a", A)][..];
        assert_eq!(
            media_base(
                &try_run(
                    graphs,
                    "SELECT ?name WHERE { ?s <http://ex/name> ?name }",
                    None
                )
                .unwrap()
            ),
            RESULTS_OUTPUTS[0]
        );
        assert_eq!(
            media_base(
                &try_run(
                    graphs,
                    "CONSTRUCT { ?s <http://ex/label> ?n } WHERE { ?s <http://ex/name> ?n }",
                    None,
                )
                .unwrap()
            ),
            GRAPH_OUTPUTS[0]
        );
    }

    #[test]
    fn the_served_repr_type_is_exactly_the_declared_output() {
        // ⚠ **The tolerant comparison must not be the only one.** Every other check around
        // this one compares media types loosely, and each for a good reason —
        // `every_declared_output_is_actually_servable` goes through `media_base` (it asks
        // "which format", not "which exact string"), and ikigai-conformance's OUTPUTS walk
        // strips `;charset=` (a served type legitimately carries a charset a declaration
        // does not). Together those tolerances hid a CSV answer served as
        // `text/csv; charset=utf-8;charset=utf-8` for as long as CSV has been declared. A
        // consumer matching `repr_type.media_type` against a declared output — the ordinary
        // way to consume a declaration — gets no tolerance at all, so this test has none
        // either: both spaces, every declared output, string equality.
        use futures::executor::block_on;
        use ikigai_core::{Capability, Kernel};

        const SELECT: &str = "SELECT ?s WHERE { ?s ?p ?o } LIMIT 1";
        const CONSTRUCT: &str = "CONSTRUCT { ?s ?p ?o } WHERE { ?s ?p ?o } LIMIT 1";

        for (which, space) in [
            ("space", space()),
            (
                "space_with_store",
                space_with_store(Arc::new(Store::new().unwrap())),
            ),
        ] {
            let kernel = Kernel::new(Arc::new(space));
            for (iri, query, declared) in [
                ("urn:sparql:select", SELECT, &RESULTS_OUTPUTS[..]),
                ("urn:sparql:construct", CONSTRUCT, &GRAPH_OUTPUTS[..]),
            ] {
                for media in declared {
                    let request = Request::new(Verb::Source, Iri::parse(iri).unwrap())
                        .with_arg("query", ArgRef::Inline(query.as_bytes().to_vec()))
                        .with_arg("as", ArgRef::Inline(media.as_bytes().to_vec()));
                    let repr = block_on(kernel.issue(request, &Capability::root()))
                        .unwrap_or_else(|e| panic!("{which} {iri} as={media}: {e}"));
                    assert_eq!(
                        repr.repr_type.media_type, *media,
                        "{which} {iri}: the served media type must BE the declared string"
                    );
                    assert_eq!(
                        repr.repr_type.canonical(),
                        format!("{media};charset=utf-8"),
                        "{which} {iri}: one charset, and only the declared type before it"
                    );
                }
            }
        }
    }

    #[test]
    fn a_format_that_carries_its_own_charset_is_not_given_a_second_one() {
        // The unit-level statement of the same thing, against the upstream strings that
        // caused it: `sparesults` parameterizes CSV and TSV and leaves XML and JSON bare,
        // so a helper that assumes either shape is wrong for half the formats.
        assert_eq!(
            QueryResultsFormat::Csv.media_type(),
            "text/csv; charset=utf-8"
        );
        assert_eq!(
            QueryResultsFormat::Json.media_type(),
            "application/sparql-results+json"
        );
        for format in [
            QueryResultsFormat::Json,
            QueryResultsFormat::Xml,
            QueryResultsFormat::Csv,
            QueryResultsFormat::Tsv,
        ] {
            let repr = utf8_repr(format.media_type());
            assert_eq!(repr.media_type, media_base(format.media_type()));
            assert_eq!(
                repr.params.get("charset").map(String::as_str),
                Some("utf-8")
            );
            assert_eq!(
                repr.canonical(),
                format!("{};charset=utf-8", media_base(format.media_type())),
                "{format:?}"
            );
        }
    }

    #[test]
    fn construct_emits_rdf_for_transreption() {
        let (media, ttl) = run(
            &[("http://g/a", A)],
            "CONSTRUCT { ?s <http://ex/label> ?n } WHERE { ?s <http://ex/name> ?n }",
            Some("text/turtle"),
        );
        assert!(media.contains("turtle"));
        assert!(ttl.contains("http://ex/label"));
        assert!(ttl.contains("Ada"));
    }

    #[test]
    fn federation_unions_graphs_yet_keeps_them_addressable() {
        // The union default graph spans both sources…
        let (_, both) = run(
            &[("http://g/a", A), ("http://g/b", B)],
            "SELECT ?name WHERE { ?s <http://ex/name> ?name }",
            Some("text/csv"),
        );
        assert!(
            both.contains("Ada") && both.contains("Bob"),
            "union default spans graphs"
        );
        // …and each graph stays addressable by its URI.
        let (_, only_b) = run(
            &[("http://g/a", A), ("http://g/b", B)],
            "SELECT ?name WHERE { GRAPH <http://g/b> { ?s <http://ex/name> ?name } }",
            Some("text/csv"),
        );
        assert!(
            only_b.contains("Bob") && !only_b.contains("Ada"),
            "named graph isolates"
        );
    }

    /// A catalog-like graph holds endpoint *instances*; the always-loaded vocabulary holds
    /// the `ik:Transreptor rdfs:subClassOf ik:Endpoint` axiom. A property-path query joins
    /// them — finding the transreptor as an ik:Endpoint with no reasoner and no extra graph.
    const CATALOG: &str = r#"@prefix ik: <https://ikigai-rs.dev/ns#> .
        <urn:fn:toUpper>     a ik:Endpoint ; ik:id "toUpper" .
        <urn:rdf:transrept>  a ik:Endpoint, ik:Transreptor ; ik:id "rdf-transrept" ;
                             ik:transreptsFrom "text/turtle" ; ik:transreptsTo "text/html" ."#;

    #[test]
    fn vocabulary_is_always_present_for_schema_queries() {
        // No `graph=` at all: the bundled vocabulary alone answers a schema question.
        let (_, body) = run(
            &[],
            "PREFIX ik: <https://ikigai-rs.dev/ns#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
             ASK { ik:Transreptor rdfs:subClassOf ik:Endpoint }",
            None,
        );
        assert!(
            body.contains("true"),
            "vocab carries the subClassOf axiom: {body}"
        );
    }

    #[test]
    fn subclass_path_finds_transreptors_as_endpoints() {
        // Walk rdf:type/rdfs:subClassOf*: every endpoint, transreptors included, via the
        // axiom from the always-present vocabulary joined to the catalog instances.
        let (_, all) = run(
            &[("urn:kernel:catalog", CATALOG)],
            "PREFIX ik: <https://ikigai-rs.dev/ns#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
             SELECT ?id WHERE { ?e a/rdfs:subClassOf* ik:Endpoint ; ik:id ?id }",
            Some("text/csv"),
        );
        assert!(all.contains("toUpper"), "plain endpoint: {all}");
        assert!(
            all.contains("rdf-transrept"),
            "transreptor counts as an endpoint: {all}"
        );

        // And the transreptor is selectable by its declared conversion.
        let (_, html_producers) = run(
            &[("urn:kernel:catalog", CATALOG)],
            "PREFIX ik: <https://ikigai-rs.dev/ns#> \
             SELECT ?id WHERE { ?e a ik:Transreptor ; ik:id ?id ; ik:transreptsTo \"text/html\" }",
            Some("text/csv"),
        );
        assert!(
            html_producers.contains("rdf-transrept") && !html_producers.contains("toUpper"),
            "only the transreptor that produces text/html: {html_producers}"
        );
    }

    /// The shared-store seam (`space_with_store`): one caller-owned `Arc<Store>` written
    /// through its raw handle, queried live through `urn:sparql:*`.
    mod shared_store {
        use super::super::*;
        use futures::executor::block_on;
        use ikigai_core::{ArgRef, Capability, Expiry, Kernel, Request};
        use oxigraph::model::{GraphName, Literal, NamedNode, Quad};

        fn name_quad(subject: &str, name: &str, graph: GraphName) -> Quad {
            Quad::new(
                NamedNode::new(subject).unwrap(),
                NamedNode::new("http://ex/name").unwrap(),
                Literal::new_simple_literal(name),
                graph,
            )
        }

        fn kernel_over(store: &Arc<Store>) -> Kernel {
            Kernel::new(Arc::new(space_with_store(Arc::clone(store))))
        }

        fn issue(kernel: &Kernel, iri: &str, args: &[(&str, &str)]) -> Result<Representation> {
            let mut request = Request::new(Verb::Source, Iri::parse(iri).unwrap());
            for (k, v) in args {
                request = request.with_arg(*k, ArgRef::Inline(v.as_bytes().to_vec()));
            }
            block_on(kernel.issue(request, &Capability::root()))
        }

        fn select_names(kernel: &Kernel) -> String {
            let out = issue(
                kernel,
                "urn:sparql:select",
                &[
                    ("query", "SELECT ?name WHERE { ?s <http://ex/name> ?name }"),
                    ("as", "text/csv"),
                ],
            )
            .unwrap();
            String::from_utf8(out.bytes).unwrap()
        }

        #[test]
        fn raw_handle_writes_are_visible_through_the_endpoint() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);

            // Live freshness, not a cache: the same query straddles the write.
            assert!(!select_names(&kernel).contains("Ada"), "starts empty");
            store
                .insert(&name_quad("http://ex/a", "Ada", GraphName::DefaultGraph))
                .unwrap();
            assert!(select_names(&kernel).contains("Ada"), "write is visible");

            // A named-graph write is visible too (union default graph)…
            let annotations = NamedNode::new("urn:test:annotations").unwrap();
            store
                .insert(&name_quad("http://ex/b", "Bob", annotations.into()))
                .unwrap();
            let names = select_names(&kernel);
            assert!(names.contains("Ada") && names.contains("Bob"), "{names}");

            // …and the named graph stays individually addressable.
            let out = issue(
                &kernel,
                "urn:sparql:select",
                &[
                    (
                        "query",
                        "SELECT ?name WHERE { GRAPH <urn:test:annotations> { ?s <http://ex/name> ?name } }",
                    ),
                    ("as", "text/csv"),
                ],
            )
            .unwrap();
            let only = String::from_utf8(out.bytes).unwrap();
            assert!(only.contains("Bob") && !only.contains("Ada"), "{only}");
        }

        #[test]
        fn two_spaces_over_one_arc_see_each_others_writes() {
            // Two independent hosts (kernels) over ONE Arc: the store is shared state,
            // not copied per space — a write lands in both views.
            let store = Arc::new(Store::new().unwrap());
            let (a, b) = (kernel_over(&store), kernel_over(&store));
            store
                .insert(&name_quad("http://ex/a", "Ada", GraphName::DefaultGraph))
                .unwrap();
            assert!(select_names(&a).contains("Ada"), "space A sees the write");
            assert!(select_names(&b).contains("Ada"), "space B sees the write");
        }

        #[test]
        fn results_over_a_live_store_are_uncacheable() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            let out = issue(&kernel, "urn:sparql:ask", &[("query", "ASK { ?s ?p ?o }")]).unwrap();
            // Raw-handle writes carry no golden thread, so a cached result could never
            // be invalidated: the representation must stay Expiry::Always.
            assert!(
                matches!(out.expiry, Expiry::Always),
                "live shared store must not cache: {:?}",
                out.expiry
            );
        }

        #[test]
        fn graph_arg_is_rejected_and_not_offered() {
            // Runtime: loading a source would mutate the caller-owned store.
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            let err = issue(
                &kernel,
                "urn:sparql:select",
                &[
                    ("query", "SELECT * WHERE { ?s ?p ?o }"),
                    ("graph", "http://ex/some.ttl"),
                ],
            )
            .unwrap_err();
            assert!(
                err.to_string().contains("shared store"),
                "clear rejection: {err}"
            );

            // Manifold: the shared-store describe() must not offer `graph=` (over-offer).
            let desc = SparqlEndpoint {
                verb: "select",
                id: "sparql-select".to_owned(),
                shared: Some(Arc::clone(&store)),
                ceiling: budget::DEFAULT_BUDGET,
                answer: budget::AnswerBound::DEFAULT,
            }
            .describe();
            assert!(
                !desc.inputs.iter().any(|a| a.name == "graph"),
                "shared-store manifold must not offer graph="
            );
            assert!(!desc.inputs.iter().any(|a| a.name == "dataset"));
            let per_query = SparqlEndpoint {
                verb: "select",
                id: "sparql-select".to_owned(),
                shared: None,
                ceiling: budget::DEFAULT_BUDGET,
                answer: budget::AnswerBound::DEFAULT,
            }
            .describe();
            let dataset = per_query
                .inputs
                .iter()
                .find(|a| a.name == "dataset")
                .expect("a per-query space offers dataset=");
            assert_eq!(dataset.one_of, ["default", "listed"]);
            assert_eq!(dataset.default.as_deref(), Some("default"));
        }

        #[test]
        fn nothing_is_autoloaded_and_vocabulary_is_opt_in() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            let schema_ask = &[(
                "query",
                "PREFIX ik: <https://ikigai-rs.dev/ns#> \
                 PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> \
                 ASK { ik:Transreptor rdfs:subClassOf ik:Endpoint }",
            )][..];

            // The caller owns the store's contents: no vocabulary sneaks in.
            let before = issue(&kernel, "urn:sparql:ask", schema_ask).unwrap();
            assert!(String::from_utf8(before.bytes).unwrap().contains("false"));

            // Opt-in via load_vocabulary, visible immediately (live store).
            load_vocabulary(&store).unwrap();
            let after = issue(&kernel, "urn:sparql:ask", schema_ask).unwrap();
            assert!(String::from_utf8(after.bytes).unwrap().contains("true"));
        }
    }

    /// `urn:sparql:update` — the first write in this crate that goes THROUGH the kernel,
    /// and the golden-thread question that forces (see [`UPDATE_THREAD`]).
    mod update {
        use super::super::*;
        use futures::executor::block_on;
        use ikigai_core::{ArgRef, Capability, Expiry, Kernel, Request};
        use oxigraph::model::{GraphName, Literal, NamedNode, Quad};
        use std::sync::atomic::{AtomicUsize, Ordering};

        const INSERT_ADA: &str = r#"INSERT DATA { <http://ex/a> <http://ex/name> "Ada" }"#;
        const NAMES: &str = "SELECT ?n WHERE { ?s <http://ex/name> ?n }";

        fn kernel_over(store: &Arc<Store>) -> Kernel {
            Kernel::new(Arc::new(space_with_store(Arc::clone(store))))
        }

        fn issue_as(
            kernel: &Kernel,
            verb: Verb,
            iri: &str,
            args: &[(&str, &str)],
            cap: &Capability,
        ) -> Result<Representation> {
            let mut request = Request::new(verb, Iri::parse(iri).unwrap());
            for (k, v) in args {
                request = request.with_arg(*k, ArgRef::Inline(v.as_bytes().to_vec()));
            }
            block_on(kernel.issue(request, cap))
        }

        /// Sink an update as root; return the receipt line.
        fn update(kernel: &Kernel, text: &str) -> Result<String> {
            issue_as(
                kernel,
                Verb::Sink,
                "urn:sparql:update",
                &[("update", text)],
                &Capability::root(),
            )
            .map(|r| String::from_utf8(r.bytes).unwrap())
        }

        /// Read back THROUGH THE KERNEL — never the raw handle. That is the whole point
        /// of `update_then_select_sees_the_change_through_the_kernel`.
        fn select_csv(kernel: &Kernel, query: &str) -> String {
            let out = issue_as(
                kernel,
                Verb::Source,
                "urn:sparql:select",
                &[("query", query), ("as", "text/csv")],
                &Capability::root(),
            )
            .unwrap();
            String::from_utf8(out.bytes).unwrap()
        }

        #[test]
        fn update_then_select_sees_the_change_through_the_kernel() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);

            assert!(!select_csv(&kernel, NAMES).contains("Ada"), "starts empty");
            update(&kernel, INSERT_ADA).unwrap();
            assert!(
                select_csv(&kernel, NAMES).contains("Ada"),
                "an INSERT sunk through the kernel is visible to a SELECT through the kernel"
            );

            // …and it round-trips: the delete is a kernel write too.
            update(
                &kernel,
                "DELETE WHERE { <http://ex/a> <http://ex/name> ?n }",
            )
            .unwrap();
            assert!(!select_csv(&kernel, NAMES).contains("Ada"), "DELETE lands");
        }

        #[test]
        fn update_writes_into_a_named_graph_and_select_finds_it() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            update(
                &kernel,
                r#"INSERT DATA { GRAPH <urn:test:g> { <http://ex/b> <http://ex/name> "Bob" } }"#,
            )
            .unwrap();
            // The query endpoints union the default graph, so a plain SELECT sees it…
            assert!(select_csv(&kernel, NAMES).contains("Bob"));
            // …and it is still individually addressable.
            let only = select_csv(
                &kernel,
                "SELECT ?n WHERE { GRAPH <urn:test:g> { ?s <http://ex/name> ?n } }",
            );
            assert!(only.contains("Bob"), "{only}");
        }

        /// ★ The gate — and it has been watched to fail, not assumed to work.
        ///
        /// Ablation performed 2026-09-04: delete `.requires(CAP_UPDATE)` from
        /// `SparqlUpdateEndpoint::describe` and this test does not merely lose an error
        /// string — the unauthorized `Capability::scoped(["urn:cap:sparql:query"])`
        /// **succeeds**, returning `updated: 0 -> 1 quads`. An ungated write actually
        /// lands. `the_sink_action_declares_the_scope_the_kernel_enforces` fails in the
        /// same run, from the manifold's side.
        ///
        /// That is the shape of the enforcement: the declaration is the ONLY input to
        /// `Kernel::issue`'s `enforce_requires`, which runs before `invoke` and before
        /// the cache lookup. There is no second, redundant runtime check inside
        /// `invoke` — deliberately, since the scope is coarse and unparameterized (an
        /// ACL-style module like ikigai-fs keeps a finer runtime ceiling on top because
        /// its policy depends on arguments; this one's does not). One consequence worth
        /// stating: a host that invokes this endpoint OUTSIDE a kernel, via
        /// `Invocation::detached`, gets no gate at all.
        #[test]
        fn a_caller_without_the_capability_is_denied_permanently() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);

            let err = issue_as(
                &kernel,
                Verb::Sink,
                "urn:sparql:update",
                &[("update", INSERT_ADA)],
                // A capability that can read but not write.
                &Capability::scoped(["urn:cap:sparql:query"]),
            )
            .unwrap_err();

            assert!(
                matches!(err, Error::Denied(_)),
                "a missing capability must be Denied, not a generic endpoint error: {err:?}"
            );
            assert!(!matches!(err, Error::OverBudget { .. }));
            assert!(
                !err.is_transient(),
                "a denial is PERMANENT — retrying the same request must never be advised"
            );
            assert!(
                err.to_string().contains(CAP_UPDATE),
                "the denial names the scope it wanted: {err}"
            );
            assert_eq!(
                store.len().unwrap(),
                0,
                "a denied update must not have touched the store"
            );

            // The scope itself is sufficient — the gate refuses the caller, not everyone.
            issue_as(
                &kernel,
                Verb::Sink,
                "urn:sparql:update",
                &[("update", INSERT_ADA)],
                &Capability::scoped([CAP_UPDATE]),
            )
            .unwrap();
            assert_eq!(store.len().unwrap(), 1, "the granted caller wrote");
        }

        /// Declared = enforced, from the manifold's side: the Sink action the catalog
        /// projects must carry the same scope the kernel enforces. If these ever drift,
        /// the manifold lies about what a capability can do.
        #[test]
        fn the_sink_action_declares_the_scope_the_kernel_enforces() {
            let store = Arc::new(Store::new().unwrap());
            let desc = SparqlUpdateEndpoint {
                id: "sparql-update".to_owned(),
                store,
                ceiling: budget::DEFAULT_BUDGET,
            }
            .describe();
            let sink: Vec<_> = desc
                .action_specs()
                .into_iter()
                .filter(|a| a.verb == Verb::Sink)
                .collect();
            assert_eq!(sink.len(), 1, "exactly one Sink action");
            assert_eq!(
                sink[0].requires,
                vec![CAP_UPDATE.to_string()],
                "the projected action's requires IS the enforced floor"
            );
            assert_eq!(
                desc.id, "sparql-update",
                "distinct catalog subject / tool name"
            );
        }

        #[test]
        fn a_malformed_update_applies_nothing() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);

            // A syntax error anywhere fails the whole text at parse time.
            let err = update(&kernel, "INSERT DATA { <http://ex/a> <http://ex/name> ").unwrap_err();
            assert!(err.to_string().contains("syntax error"), "{err}");
            assert_eq!(store.len().unwrap(), 0, "nothing applied");

            // …including when a VALID operation precedes the broken one, which is the
            // case that actually matters: a half-applied rename is worse than none.
            let err = update(
                &kernel,
                &format!("{INSERT_ADA} ; INSERT DATA {{ <http://ex/b> ??? }}"),
            )
            .unwrap_err();
            assert!(err.to_string().contains("syntax error"), "{err}");
            assert_eq!(
                store.len().unwrap(),
                0,
                "the leading valid operation must NOT have been applied"
            );

            // And a store that already holds data is left exactly as it was.
            update(&kernel, INSERT_ADA).unwrap();
            let before = store.len().unwrap();
            assert!(update(&kernel, "DELETE WHERE { ?s ?p").is_err());
            assert_eq!(
                store.len().unwrap(),
                before,
                "unchanged after a failed update"
            );
        }

        /// The harder half of "fails cleanly": an update whose operations all PARSE, and
        /// which fails partway through EVALUATION. A non-`SILENT` `DROP GRAPH` of a graph
        /// that does not exist is the trigger, in every build. (It used to be `LOAD`, which
        /// failed only because this crate's build has no HTTP client: a host's build can,
        /// and `LOAD` is now refused before evaluation, ledger #1083.) It proves the
        /// transaction, not just the parser: the `INSERT DATA` that already ran is rolled
        /// back, not committed.
        #[test]
        fn a_mid_update_failure_rolls_the_whole_transaction_back() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            update(&kernel, INSERT_ADA).unwrap();

            let err = update(
                &kernel,
                r#"INSERT DATA { <http://ex/b> <http://ex/name> "Bob" } ;
                   DROP GRAPH <http://example.invalid/absent>"#,
            )
            .unwrap_err();
            assert!(err.to_string().contains("evaluation error"), "{err}");
            assert!(
                !select_csv(&kernel, NAMES).contains("Bob"),
                "the operation that SUCCEEDED before the failure must be rolled back"
            );
            assert!(
                select_csv(&kernel, NAMES).contains("Ada"),
                "and Ada survives"
            );
            assert_eq!(store.len().unwrap(), 1, "exactly the pre-update store");
        }

        #[test]
        fn graph_is_refused_and_not_offered() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);

            let err = issue_as(
                &kernel,
                Verb::Sink,
                "urn:sparql:update",
                &[("update", INSERT_ADA), ("graph", "http://ex/some.ttl")],
                &Capability::root(),
            )
            .unwrap_err();
            assert!(
                err.to_string().contains("`graph=` is not supported"),
                "a clean refusal, not a silent ignore: {err}"
            );
            assert_eq!(store.len().unwrap(), 0, "refused before writing");

            // The manifold must not offer it either.
            let desc = SparqlUpdateEndpoint {
                id: "sparql-update".to_owned(),
                store: Arc::clone(&store),
                ceiling: budget::DEFAULT_BUDGET,
            }
            .describe();
            assert!(
                !desc.inputs.iter().any(|a| a.name == "graph"),
                "urn:sparql:update must not advertise graph="
            );
        }

        /// `space()` builds and drops a dataset per query, so an update against it would
        /// be a silent no-op. It is unbound there instead — an honest resolution failure.
        #[test]
        fn the_per_query_space_does_not_bind_update() {
            let kernel = Kernel::new(Arc::new(space()));
            let err = issue_as(
                &kernel,
                Verb::Sink,
                "urn:sparql:update",
                &[("update", INSERT_ADA)],
                &Capability::root(),
            )
            .unwrap_err();
            assert!(
                matches!(err, Error::Unresolved(_)),
                "unbound, not a no-op write: {err:?}"
            );
        }

        #[test]
        fn the_update_text_can_arrive_as_piped_content() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            issue_as(
                &kernel,
                Verb::Sink,
                "urn:sparql:update",
                &[("content", INSERT_ADA)],
                &Capability::root(),
            )
            .unwrap();
            assert!(select_csv(&kernel, NAMES).contains("Ada"));

            // Neither argument at all is a MissingArgument, not a silent success.
            let err = issue_as(
                &kernel,
                Verb::Sink,
                "urn:sparql:update",
                &[],
                &Capability::root(),
            )
            .unwrap_err();
            assert!(matches!(err, Error::MissingArgument(_)), "{err:?}");
        }

        /// The receipt line's shape, pinned: it leaves the process, so a test owns it
        /// rather than the doc comment.
        #[test]
        fn update_reports_the_quad_delta_and_is_uncacheable() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            assert_eq!(
                update(&kernel, INSERT_ADA).unwrap(),
                "updated: 0 -> 1 quads\n"
            );
            assert_eq!(
                update(&kernel, "DELETE WHERE { ?s ?p ?o }").unwrap(),
                "updated: 1 -> 0 quads\n"
            );

            let out = issue_as(
                &kernel,
                Verb::Sink,
                "urn:sparql:update",
                &[("update", INSERT_ADA)],
                &Capability::root(),
            )
            .unwrap();
            assert!(matches!(out.expiry, Expiry::Always), "{:?}", out.expiry);
        }

        /// ⚠ Query semantics union the graphs; update semantics do not. Documented on
        /// [`SparqlUpdateEndpoint`], pinned here so the asymmetry cannot drift silently
        /// into "SELECT and DELETE disagree and nobody wrote it down".
        #[test]
        fn update_uses_plain_dataset_semantics_not_the_query_union() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            update(
                &kernel,
                r#"INSERT DATA { GRAPH <urn:test:g> { <http://ex/b> <http://ex/name> "Bob" } }"#,
            )
            .unwrap();

            // SELECT sees it (union default graph)…
            assert!(select_csv(&kernel, NAMES).contains("Bob"));
            // …but the identically-worded DELETE does not touch it: the update's default
            // graph is the store's real default graph.
            update(&kernel, "DELETE WHERE { ?s ?p ?o }").unwrap();
            assert!(
                select_csv(&kernel, NAMES).contains("Bob"),
                "a default-graph DELETE must not reach into named graphs"
            );
            // Naming the graph is how you reach it.
            update(&kernel, "DELETE WHERE { GRAPH ?g { ?s ?p ?o } }").unwrap();
            assert!(!select_csv(&kernel, NAMES).contains("Bob"));
        }

        // --- the golden-thread question -------------------------------------------

        /// A cacheable reader that declares [`UPDATE_THREAD`] — standing in for what a
        /// shared-store SELECT would become the day every writer to a store goes through
        /// the kernel. It counts its own invocations, so a cache hit is observable.
        struct Probe(Arc<AtomicUsize>);

        #[async_trait]
        impl Endpoint for Probe {
            async fn invoke(&self, _inv: &Invocation<'_>) -> Result<Representation> {
                let n = self.0.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(
                    Representation::new(ReprType::new("text/plain"), n.to_string().into_bytes())
                        .cacheable()
                        .depends_on(UPDATE_THREAD),
                )
            }
            fn name(&self) -> &str {
                "probe"
            }
            fn describe(&self) -> Description {
                Description::new("probe").verb(Verb::Source)
            }
        }

        /// ★★ The answer to "does an update cut a thread, and which one", executable.
        ///
        /// First half: it does. Sinking `urn:sparql:update` cuts [`UPDATE_THREAD`] (the
        /// kernel's automatic cut of a mutating request's target), and a cacheable
        /// reader that declared it recomputes. That mechanism did not exist in this
        /// crate before — every write was raw.
        ///
        /// Second half, and the reason shared-store reads STAY uncacheable: a raw
        /// `Arc<Store>` write cuts nothing, so the very same reader goes stale and
        /// stays stale, with no signal. Coverage, not bluntness, is what is missing.
        #[test]
        fn update_cuts_a_thread_but_a_raw_handle_write_does_not() {
            let store = Arc::new(Store::new().unwrap());
            let hits = Arc::new(AtomicUsize::new(0));
            let kernel = Kernel::new(Arc::new(
                space_with_store(Arc::clone(&store))
                    .bind(Exact::new("urn:test:probe"), Probe(Arc::clone(&hits))),
            ));
            let read = |k: &Kernel| {
                let out =
                    issue_as(k, Verb::Source, "urn:test:probe", &[], &Capability::root()).unwrap();
                String::from_utf8(out.bytes).unwrap()
            };

            assert_eq!(read(&kernel), "1", "first read computes");
            assert_eq!(read(&kernel), "1", "second read is a cache hit");

            // A kernel write cuts the thread: the reader recomputes.
            update(&kernel, INSERT_ADA).unwrap();
            assert_eq!(
                read(&kernel),
                "2",
                "urn:sparql:update cut UPDATE_THREAD and the cached reader was invalidated"
            );
            assert_eq!(read(&kernel), "2", "and it re-cached");

            // A RAW write does not. This is the whole argument for keeping shared-store
            // reads uncacheable: the thread would be right here and wrong there.
            store
                .insert(&Quad::new(
                    NamedNode::new("http://ex/b").unwrap(),
                    NamedNode::new("http://ex/name").unwrap(),
                    Literal::new_simple_literal("Bob"),
                    GraphName::DefaultGraph,
                ))
                .unwrap();
            assert_eq!(
                read(&kernel),
                "2",
                "a raw-handle write cuts nothing — a reader depending on this thread \
                 would now be serving a stale answer with no bound and no signal"
            );
        }

        /// The shared-store query endpoints must NOT have quietly become cacheable on the
        /// strength of the cut above. This is the decision itself, machine-checked.
        #[test]
        fn shared_store_reads_stay_uncacheable_despite_the_cut() {
            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);
            let out = issue_as(
                &kernel,
                Verb::Source,
                "urn:sparql:ask",
                &[("query", "ASK { ?s ?p ?o }")],
                &Capability::root(),
            )
            .unwrap();
            assert!(
                matches!(out.expiry, Expiry::Always),
                "raw-handle writers still bypass the kernel: see UPDATE_THREAD. {:?}",
                out.expiry
            );
        }

        // --- the acceptance test --------------------------------------------------

        /// ★ The reason this endpoint exists.
        ///
        /// `ikigai-browse`'s `migrate-annotation-ns` is a one-shot BINARY whose own module
        /// doc says: "when `urn:sparql:update` exists this is one `DELETE … INSERT …
        /// WHERE` against a bound store, and this file should be deleted rather than
        /// generalized." This is that query, run through the kernel over a store shaped
        /// like the real one — including the three things that make the rewrite awkward:
        /// IRIs move in EVERY position (subject, predicate, object and graph name), a
        /// LITERAL that merely quotes the old prefix must NOT move, and the whole thing
        /// must be atomic.
        #[test]
        fn the_browse_namespace_migration_is_now_one_query() {
            const OLD: &str = "urn:annotation:";
            const NEW: &str = "urn:iki:annotation:";

            let store = Arc::new(Store::new().unwrap());
            let kernel = kernel_over(&store);

            // A browse-shaped store: an annotation, its selector (object position), an
            // incoming prov:generated reference (object position, subject does NOT move),
            // a quad living in a graph NAMED under the old prefix, and — the trap — an
            // oa:exact literal that quotes a line of source mentioning the old prefix.
            update(
                &kernel,
                r#"
                PREFIX oa: <http://www.w3.org/ns/oa#>
                PREFIX prov: <http://www.w3.org/ns/prov#>
                INSERT DATA {
                    <urn:annotation:m0> a oa:Annotation ;
                        oa:hasSelector <urn:annotation:m0:sel> ;
                        oa:exact "const OLD_PREFIX: &str = \"urn:annotation:\";" .
                    <urn:review:r0> prov:generated <urn:annotation:m0> .
                    GRAPH <urn:annotation:graph> { <urn:annotation:m1> a oa:Annotation }
                }"#,
            )
            .unwrap();
            let total = store.len().unwrap();

            // ONE update, two operations (default graph, then named graphs), one
            // transaction. `isIRI` is the guard that leaves the literal alone.
            let mv = |v: &str| {
                format!(
                    "IF(isIRI(?{v}) && STRSTARTS(STR(?{v}), \"{OLD}\"), \
                     IRI(CONCAT(\"{NEW}\", STRAFTER(STR(?{v}), \"{OLD}\"))), ?{v})"
                )
            };
            let migration = format!(
                "DELETE {{ ?s ?p ?o }} INSERT {{ ?s2 ?p2 ?o2 }} WHERE {{
                     ?s ?p ?o .
                     BIND({s} AS ?s2) BIND({p} AS ?p2) BIND({o} AS ?o2)
                     FILTER(!sameTerm(?s, ?s2) || !sameTerm(?p, ?p2) || !sameTerm(?o, ?o2))
                 }} ;
                 DELETE {{ GRAPH ?g {{ ?s ?p ?o }} }} INSERT {{ GRAPH ?g2 {{ ?s2 ?p2 ?o2 }} }} WHERE {{
                     GRAPH ?g {{ ?s ?p ?o }}
                     BIND({s} AS ?s2) BIND({p} AS ?p2) BIND({o} AS ?o2) BIND({g} AS ?g2)
                     FILTER(!sameTerm(?s, ?s2) || !sameTerm(?p, ?p2)
                            || !sameTerm(?o, ?o2) || !sameTerm(?g, ?g2))
                 }}",
                s = mv("s"),
                p = mv("p"),
                o = mv("o"),
                g = mv("g"),
            );
            update(&kernel, &migration).unwrap();

            // Nothing under the old prefix survives in an IRI position…
            let leftover = select_csv(
                &kernel,
                &format!(
                    "SELECT ?s WHERE {{ {{ ?s ?p ?o }} UNION {{ GRAPH ?g {{ ?s ?p ?o }} }} \
                     FILTER(STRSTARTS(STR(?s), \"{OLD}\") || STRSTARTS(STR(?p), \"{OLD}\") \
                     || (isIRI(?o) && STRSTARTS(STR(?o), \"{OLD}\"))) }}"
                ),
            );
            assert_eq!(
                leftover.lines().count(),
                1,
                "header only — no IRI left under the old prefix: {leftover}"
            );

            // …the annotation, its selector and the incoming reference all moved together…
            for expected in [
                "urn:iki:annotation:m0",
                "urn:iki:annotation:m0:sel",
                "urn:iki:annotation:m1",
            ] {
                let found = select_csv(
                    &kernel,
                    &format!(
                        "SELECT ?p WHERE {{ {{ <{expected}> ?p ?o }} UNION \
                         {{ GRAPH ?g {{ <{expected}> ?p ?o }} }} UNION \
                         {{ ?x ?p <{expected}> }} }}"
                    ),
                );
                assert!(found.lines().count() > 1, "{expected} is missing: {found}");
            }

            // …the graph NAME moved too…
            let named = select_csv(
                &kernel,
                "SELECT ?s WHERE { GRAPH <urn:iki:annotation:graph> { ?s ?p ?o } }",
            );
            assert!(named.contains("urn:iki:annotation:m1"), "{named}");

            // …the literal that merely QUOTES the old prefix did not move…
            let quoted = select_csv(
                &kernel,
                "PREFIX oa: <http://www.w3.org/ns/oa#> SELECT ?e WHERE { ?a oa:exact ?e }",
            );
            assert!(
                quoted.contains("urn:annotation:"),
                "the quoted source text is data, not an identifier: {quoted}"
            );

            // …and nothing was gained or lost on the way.
            assert_eq!(store.len().unwrap(), total, "quad count preserved");
        }
    }

    /// A query form called without `query` is refused as core's typed `MissingArgument`
    /// naming it, never an untyped endpoint error: the caller's omission, not this module's
    /// failure (ikigai-conformance 0.8.0's REQUIRED check). Text that is not UTF-8 is an
    /// `InvalidArgument` naming `query`. Both spaces, all four forms.
    #[test]
    fn a_missing_or_unusable_query_is_a_typed_refusal() {
        use futures::executor::block_on;
        use ikigai_core::{Capability, Kernel};

        for (which, space) in [
            ("space", space()),
            (
                "space_with_store",
                space_with_store(Arc::new(Store::new().unwrap())),
            ),
        ] {
            let kernel = Kernel::new(Arc::new(space));
            for form in ["select", "ask", "describe", "construct"] {
                let iri = format!("urn:sparql:{form}");
                let request = Request::new(Verb::Source, Iri::parse(&iri).unwrap());
                match block_on(kernel.issue(request, &Capability::root())) {
                    Err(Error::MissingArgument(name)) => assert_eq!(name, "query", "{which} {iri}"),
                    other => panic!(
                        "{which} {iri} without `query`: expected MissingArgument, got {other:?}"
                    ),
                }
                let request = Request::new(Verb::Source, Iri::parse(&iri).unwrap())
                    .with_arg("query", ArgRef::Inline(vec![0xff, 0xfe]));
                match block_on(kernel.issue(request, &Capability::root())) {
                    Err(Error::InvalidArgument { name, .. }) => {
                        assert_eq!(name, "query", "{which} {iri}")
                    }
                    other => panic!("{which} {iri} with non-UTF-8 `query`: expected InvalidArgument, got {other:?}"),
                }
            }
        }
    }

    /// Size refusals over a per-query dataset expire after five minutes or a source cut.
    mod failure_expiry {
        use super::super::*;
        use futures::executor::block_on;
        use ikigai_core::{Capability, Clock, IssueContext, Kernel, Time};
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

        /// Counts the invocations of the endpoint it wraps, so a cache hit is observable.
        struct Counted<E>(E, Arc<AtomicUsize>);

        #[async_trait]
        impl<E: Endpoint> Endpoint for Counted<E> {
            async fn invoke(&self, inv: &Invocation<'_>) -> Result<Representation> {
                self.1.fetch_add(1, Ordering::SeqCst);
                self.0.invoke(inv).await
            }
            fn name(&self) -> &str {
                self.0.name()
            }
            fn describe(&self) -> Description {
                self.0.describe()
            }
        }

        /// A cacheable Turtle source of three subjects: its answer, and so a query's, hangs
        /// from the thread named after it.
        struct River;

        #[async_trait]
        impl Endpoint for River {
            async fn invoke(&self, inv: &Invocation<'_>) -> Result<Representation> {
                let ttl = "<urn:a> <urn:p> 1 . <urn:b> <urn:p> 2 . <urn:c> <urn:p> 3 .";
                let _held = inv.memory_budget().unwrap().reserve(ttl.len() as u64)?;
                Ok(
                    Representation::new(ReprType::new("text/turtle"), ttl.as_bytes().to_vec())
                        .cacheable(),
                )
            }
            fn name(&self) -> &str {
                "river"
            }
            fn describe(&self) -> Description {
                Description::new("river").verb(Verb::Source)
            }
        }

        /// A clock a test moves.
        struct Moving(AtomicU64);

        impl Clock for Moving {
            fn now(&self) -> Time {
                Time::from_millis(self.0.load(Ordering::SeqCst))
            }
        }

        fn endpoint(shared: Option<Arc<Store>>) -> SparqlEndpoint {
            SparqlEndpoint {
                verb: "select",
                id: "sparql-select".to_owned(),
                shared,
                ceiling: Duration::from_secs(60),
                answer: budget::AnswerBound::DEFAULT,
            }
        }

        fn kernel(
            shared: Option<Arc<Store>>,
            calls: &Arc<AtomicUsize>,
            clock: &Arc<Moving>,
        ) -> Kernel {
            let space = EndpointSpace::new()
                .bind(
                    Exact::new("urn:sparql:select"),
                    Counted(endpoint(shared), Arc::clone(calls)),
                )
                .bind(Exact::new("urn:test:river"), River);
            Kernel::new(Arc::new(space)).with_clock(Arc::clone(clock) as Arc<dyn Clock>)
        }

        fn request(args: &[(&str, &str)]) -> Request {
            args.iter().fold(
                Request::new(Verb::Source, Iri::parse("urn:sparql:select").unwrap()),
                |req, (name, value)| req.with_arg(*name, ArgRef::Inline(value.as_bytes().to_vec())),
            )
        }

        fn select(kernel: &Kernel, args: &[(&str, &str)]) -> Result<Representation> {
            block_on(kernel.issue(request(args), &Capability::root()))
        }

        const RIVER: [(&str, &str); 3] = [
            ("query", "SELECT * { GRAPH <urn:test:river> { ?s ?p ?o } }"),
            ("graph", "urn:test:river"),
            ("max_rows", "2"),
        ];

        fn assert_too_large(outcome: Result<Representation>) {
            match outcome {
                Err(error) => assert!(budget::is_too_large(&error), "{error:?}"),
                Ok(rep) => panic!("expected a refusal by size, got {} bytes", rep.bytes.len()),
            }
        }

        #[test]
        fn a_refusal_by_size_is_served_again_until_a_cut_or_its_expiry() {
            let calls = Arc::new(AtomicUsize::new(0));
            let clock = Arc::new(Moving(AtomicU64::new(1_000)));
            let kernel = kernel(None, &calls, &clock);
            assert_too_large(select(&kernel, &RIVER));
            assert_too_large(select(&kernel, &RIVER));
            assert_eq!(
                calls.load(Ordering::SeqCst),
                1,
                "the second read recomputed"
            );

            // A cut of the `graph=` source's thread drops the cached refusal.
            kernel.cut("urn:test:river");
            assert_too_large(select(&kernel, &RIVER));
            assert_eq!(
                calls.load(Ordering::SeqCst),
                2,
                "the cut did not drop the refusal"
            );
            assert_too_large(select(&kernel, &RIVER));
            assert_eq!(calls.load(Ordering::SeqCst), 2);

            // Bounded: just inside the expiry it is still served, at it it recomputes.
            assert_eq!(budget::TOO_LARGE_EXPIRY, Duration::from_secs(300));
            let expiry = budget::TOO_LARGE_EXPIRY.as_millis() as u64;
            clock.0.fetch_add(expiry - 1, Ordering::SeqCst);
            assert_too_large(select(&kernel, &RIVER));
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            clock.0.fetch_add(1, Ordering::SeqCst);
            assert_too_large(select(&kernel, &RIVER));
            assert_eq!(calls.load(Ordering::SeqCst), 3, "served past its expiry");

            // The bound is in the key: a request that allows the rows is answered.
            let rows = [RIVER[0], RIVER[1], ("max_rows", "3")];
            assert!(select(&kernel, &rows).is_ok());
            // The byte bound's refusal is cached the same way.
            let bytes = [RIVER[0], RIVER[1], ("max_bytes", "64")];
            assert_too_large(select(&kernel, &bytes));
            assert_too_large(select(&kernel, &bytes));
            assert_eq!(calls.load(Ordering::SeqCst), 5);
        }

        #[test]
        fn graph_refusals_are_cached_for_host_and_request_bounds() {
            let calls = Arc::new(AtomicUsize::new(0));
            let construct = SparqlEndpoint {
                verb: "construct",
                id: "sparql-construct".to_owned(),
                answer: budget::AnswerBound::new(3, 64).unwrap(),
                ..endpoint(None)
            };
            let space = EndpointSpace::new().bind(
                Exact::new("urn:sparql:construct"),
                Counted(construct, Arc::clone(&calls)),
            );
            let kernel =
                Kernel::new(Arc::new(space)).with_clock(Arc::new(Moving(AtomicU64::new(1_000))));
            let query =
                "CONSTRUCT { ?s <urn:p> 1 } WHERE { VALUES ?s { <urn:a> <urn:b> <urn:c> } }";
            let req = Request::new(Verb::Source, Iri::parse("urn:sparql:construct").unwrap())
                .with_arg("query", ArgRef::Inline(query.as_bytes().to_vec()))
                .with_arg("as", ArgRef::Inline(b"application/ld+json".to_vec()));
            let fewer = req
                .clone()
                .with_arg("max_rows", ArgRef::Inline(b"2".to_vec()));
            for (request, bound) in [(fewer, "2 triples"), (req, "64 bytes")] {
                for _ in 0..2 {
                    let result = block_on(kernel.issue(request.clone(), &Capability::root()));
                    assert!(
                        matches!(result, Err(Error::OverBudget { detail }) if detail.contains(bound))
                    );
                }
            }
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }

        #[test]
        fn a_callers_memory_refusal_does_not_poison_the_same_query() {
            let calls = Arc::new(AtomicUsize::new(0));
            let clock = Arc::new(Moving(AtomicU64::new(1_000)));
            let kernel = kernel(None, &calls, &clock);
            // Only the run's byte pool changes. The graph source must reserve its Turtle.
            let read = |bytes| {
                block_on(kernel.issue_with_context(
                    request(&RIVER[..2]),
                    &Capability::root(),
                    IssueContext::new().with_memory_limit(bytes),
                ))
            };
            assert!(matches!(read(1), Err(Error::OverBudget { .. })));
            assert!(read(1024).is_ok());
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }

        #[cfg(not(target_family = "wasm"))]
        #[test]
        fn a_timeout_is_retried_and_a_larger_budget_can_finish() {
            let calls = Arc::new(AtomicUsize::new(0));
            let clock = Arc::new(Moving(AtomicU64::new(1_000)));
            let kernel = kernel(None, &calls, &clock);
            // Enough rows to outlast the watchdog, bounded even if it never fires.
            let query = ("query", "SELECT ?a { ?a ?b ?c . ?d ?e ?f } LIMIT 50000");
            let short = [query, ("as", "text/csv"), ("budget", "1")];
            for _ in 0..2 {
                assert!(matches!(select(&kernel, &short), Err(Error::Timeout(_))));
            }
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            assert!(select(&kernel, &short[..2]).is_ok());
            assert_eq!(calls.load(Ordering::SeqCst), 3);
        }

        /// A shared store's writes through its raw handle cut no thread, so nothing could drop
        /// a cached refusal over it when the store shrinks: its refusals state no expiry.
        #[test]
        fn a_refusal_by_size_over_a_shared_store_is_never_cached() {
            let store = Arc::new(Store::new().unwrap());
            let calls = Arc::new(AtomicUsize::new(0));
            let clock = Arc::new(Moving(AtomicU64::new(1_000)));
            let kernel = kernel(Some(store), &calls, &clock);
            // The vocabulary is not loaded into a shared store; VALUES makes the rows.
            let args = [
                ("query", "SELECT * { VALUES ?v { 1 2 3 } }"),
                ("max_rows", "2"),
            ];
            assert_too_large(select(&kernel, &args));
            assert_too_large(select(&kernel, &args));
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }

        /// Other refusals are not cached by this: an algebra bound costs nothing to recompute.
        #[test]
        fn a_refusal_that_is_not_by_size_states_no_expiry() {
            let calls = Arc::new(AtomicUsize::new(0));
            let clock = Arc::new(Moving(AtomicU64::new(1_000)));
            let kernel = kernel(None, &calls, &clock);
            let args = [("query", "SELECT * { ?s ?p }"), ("graph", "urn:test:river")];
            assert!(select(&kernel, &args).is_err());
            assert!(select(&kernel, &args).is_err());
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        }
    }

    /// The default graph's copies made from the loaded quads build the very store that reading
    /// them back out of it builds (ledger #4673): the same quads, listed in the same order, so
    /// every answer over it is unchanged.
    mod default_graph_merge {
        use super::super::*;

        const A: &str = r#"@prefix ex: <urn:ex:> .
ex:a1 a ex:Item ; ex:link ex:shared ; ex:note [ ex:text "a's note" ] .
ex:shared ex:title "Shared" .
ex:a1 ex:says <<( ex:a1 ex:link ex:shared )>> .
"#;
        const B: &str = r#"@prefix ex: <urn:ex:> .
ex:b1 a ex:Item ; ex:link ex:shared .
ex:shared ex:title "Shared" .
"#;
        /// States one triple twice, so the store lists it once.
        const TWICE: &str = r#"@prefix ex: <urn:ex:> .
ex:c1 ex:title "Twice" .
ex:c1 a ex:Item .
ex:c1 ex:title "Twice" .
"#;

        fn load(sources: &[(&str, &str)]) -> Loaded {
            let mut labels = BlankNodeLabels::new();
            let mut loaded = Loaded::new().unwrap();
            load_vocabulary_relabeled(&mut labels, &mut loaded).unwrap();
            for (graph, ttl) in sources {
                let graph = NamedNodeRef::new(graph).unwrap();
                load_relabeled(
                    &mut loaded,
                    RdfParser::from_format(RdfFormat::Turtle).with_default_graph(graph),
                    ttl.as_bytes(),
                    &mut labels,
                )
                .unwrap();
            }
            loaded
        }

        fn listed(store: &Store) -> Vec<Quad> {
            store.iter().collect::<std::result::Result<_, _>>().unwrap()
        }

        fn assert_same_store(sources: &[(&str, &str)]) {
            let fast = load(sources);
            merge_into_default_graph(&fast).unwrap();
            let read_back = load(sources);
            merge_by_reading_back(&read_back.store).unwrap();
            let (fast, read_back) = (listed(&fast.store), listed(&read_back.store));
            assert!(fast.iter().any(|q| q.graph_name.is_default_graph()));
            assert_eq!(fast, read_back);
        }

        #[test]
        fn copies_from_the_loaded_quads_list_as_the_read_back_does() {
            let sources = [("urn:test:a", A), ("urn:test:b", B)];
            let loaded = load(&sources);
            // Distinct quads, so the copies come from `loaded`: a triple both sources hold is
            // two quads, one per named graph, and one triple of the default graph.
            assert_eq!(loaded.store.len().unwrap(), loaded.quads.len());
            assert_same_store(&sources);
        }

        #[test]
        fn a_quad_loaded_twice_is_read_back_and_lists_as_before() {
            let sources = [("urn:test:a", A), ("urn:test:twice", TWICE)];
            let loaded = load(&sources);
            assert_eq!(loaded.store.len().unwrap() + 1, loaded.quads.len());
            assert_same_store(&sources);
        }

        #[test]
        fn a_source_that_fails_to_parse_holds_no_quads() {
            let mut labels = BlankNodeLabels::new();
            let mut loaded = Loaded::new().unwrap();
            load_vocabulary_relabeled(&mut labels, &mut loaded).unwrap();
            let held = loaded.quads.len();
            let graph = NamedNodeRef::new("urn:test:broken").unwrap();
            let broken = "<urn:ex:a> <urn:ex:p> <urn:ex:b> .\n<urn:ex:a> <urn:ex:p> .";
            assert!(load_relabeled(
                &mut loaded,
                RdfParser::from_format(RdfFormat::Turtle).with_default_graph(graph),
                broken.as_bytes(),
                &mut labels,
            )
            .is_err());
            assert_eq!(loaded.quads.len(), held);
            assert_eq!(loaded.store.len().unwrap(), held);
        }
    }
}
