# Jelly RDF: representation and streaming design spike

2026-12-16. Status: recommendation for Brian, not an implementation or a conformance claim.

## Decisions for Brian

1. Approve Jelly as an **opt-in** first-class RDF transreptor face once the gates below pass; do not make it the default. `application/x-jelly-rdf` is a binary representation, not text or a SPARQL result format. Do not advertise it before both directions work.
2. Prefer a bounded prost codec over oxrdf, initially Jelly 1.2 flat graphs and datasets, with explicit rejection of unsupported features and versions. This avoids a second term model in the production path. Revisit if a pinned jelly_rs can demonstrate equivalent bounds, RDF 1.2 fidelity, wasm support and lower maintenance cost.
3. Deliver a frame-at-a-time body after the binary stream contract can signal errors to the host; enable feed and store export only after fidelity, interoperability and representative measurements. LDES is not a prerequisite to the generic face; an LDES page profile is a separate decision.
4. Do not approve production on the measurements here. They reproduce a working Jelly graph round trip and compare two synthetic shapes, but are neither an ikigai benchmark nor the requested realistic layer feed measurement.

## Evidence and scope

Jelly 1.2 uses Protobuf, version tag 3 and column batches. Versions 1 and 2 use a different row layout. The [serialization specification](https://w3id.org/jelly/dev/specification/serialization) specifies the stream options, terms, boundaries, wire framing and security considerations. The [test suite](https://jelly-rdf.github.io/dev/conformance/rdf-test-cases/) defines positive and negative cases; passing applicable cases and publishing a report is required for a conformance claim. The brief's assertion that frame boundaries carry RDF Message boundaries is inaccurate for 1.2: `message_lengths` marks message ends within a batch; a message may span frames and several may fit in one frame. End of stream also closes a nonempty pending message. Do not infer a message boundary from a chunk or frame.

The local transreptor already handles N-Quads and Turtle and emits a fallible `Body::Once` stream for its supported line formats ([transrept.rs](../../crates/ikigai-rdf/src/transrept.rs)). Its parser uses oxrdf/oxrdfio; RDF 1.2 term support depends on the `rdf-12` feature. The 64-level scan exists because copying nested triple terms can overflow the stack ([depth.rs](../../crates/ikigai-rdf/src/depth.rs)). Jelly is absent from the current format list. The pyjelly experiment below independently serialized and parsed the same graph in Jelly: it supports the feasibility claim, not a claim about an ikigai codec.

## Face and fidelity

Use delimited Jelly for files and HTTP bodies, including a single frame, as the specification requires. Select a graph (`TRIPLES`, `FLAT`) for Turtle and a dataset (`QUADS`, `FLAT`) for N-Quads; quad graph slots preserve default and named graph membership, including blank-node graph names. Round trips preserve RDF graph/dataset meaning, literal lexical forms, language/datatype, IRI identity, and blank-node identity within the document up to renaming, for the supported common subset. They do not preserve prefixes, whitespace, ordering, duplicate statements as graph-set identity, or source bytes. Empty named graphs cannot be reconstructed from a quad-only representation. Turtle has no named graphs: reject a dataset containing named graphs when converting to Turtle, rather than unioning or discarding them. N-Quads to Jelly and back retains quad membership, subject to the empty-graph limitation.

Jelly 1.2 represents nested triple terms and direction-bearing language strings; use the 1.2 term encoding recursively, never assert the quoted triple as a separate statement. Preserve it only when both parser/serializer and oxrdf build support that exact term; otherwise reject, never silently rewrite. RDF 1.2 directional literals must likewise be preserved end to end or refused. The first release should explicitly state its supported subset and gate triple terms on `rdf-12`; prove supported conversions using nested triple terms, blank nodes and named graphs. Refuse generalized RDF and unsupported options, rather than silently flattening them. Jelly Messages and their boundaries cannot be represented by ordinary Turtle or N-Quads alone; use a separate message-aware API, not a conversion that claims to preserve them.

## Streams and failure

Maintain encoder state across frames and produce each complete length-varint plus encoded `RdfStreamFrame` as a byte chunk as soon as it is ready. Chunk boundaries are an optimization, not an API guarantee: a transport may split or coalesce them. The decoder incrementally reads a bounded varint and then exactly the declared frame bytes; retain options and lookup tables in order across frames, including their resets on restated options. Do not treat frames as independently decodable or replayable. Flush the final frame before clean end; propagate cancellation/backpressure instead of buffering the entire graph. A single large statement must also obey the frame cap.

A cut inside a varint or frame is a truncation error; upstream errors remain error items, never clean EOF. Complete earlier frames may already have produced provisional statements. A cut exactly at a frame boundary is indistinguishable from a valid clean EOF from bytes alone: in `MESSAGES`, the specification can close the pending nonempty message at EOF. Hosts must convey abnormal transport termination as an error and consumers needing all-or-nothing results must stage until a successful end or use a separately authenticated expected length/digest or completion protocol. Do not promise rollback, complete message delivery, or independently decodable frames. Test cuts at every byte, transport errors at frame boundaries, and normal EOF, including message boundaries crossing frames.

## Build choice and acceptance gates

[jelly_rs](https://github.com/Jelly-RDF/jelly_rs) uses Sophia rather than oxrdf and is a Git dependency, so adapting it adds two term models, conversion and feature/version coordination. Its capabilities and bounds need an audit at a pinned commit; activity alone is not proof of 1.2 support. A prost codec removes that bridge but owns the protocol state machine, security, maintenance and both layout versions. Recommend prost with generated schema and bounded decoding; initially refuse tags 1 and 2 explicitly rather than interpreting them as tag 3. Add older readers only after their separate test suites pass. Pin the [jelly-protobuf](https://github.com/Jelly-RDF/jelly-protobuf) schema and vectors together at commit `9cf75ffba64d8e7001d0a4e962e83f38942a55eb` (HEAD observed 2026-12-16); verify its 1.2 and 1.1 vector availability and licenses before vendoring. A pin is an input to future work, not a claim that these vectors have run.

Implement and gate on: (1) frame parsing, stream options, dictionaries, quads and triple terms; (2) positive and negative vectors for every advertised feature and version, with unsupported cases reported; (3) bidirectional differential round trips against pinned [rdfjs-jelly](https://github.com/KNowledgeOnWebScale/rdfjs-jelly) and [pyjelly](https://github.com/Jelly-RDF/pyjelly), comparing RDF dataset isomorphism and explicit message boundaries, not byte equality; (4) malformed varints, missing state, resets, empty input, split frames and cancellation; (5) native and wasm builds and feature combinations; (6) measurements below repeated with the actual Rust codec. Record implementation versions, input hashes, failures and limitations; only then consider a conformance report.

Before decoding untrusted input, enforce a configurable frame byte cap (initial proposal 1 MiB), reject oversized/overflowing length prefixes before allocation, and cap total bytes and time via the host budget. Independently cap dictionary entries and their cumulative bytes, decompressed columns, literal/IRI lengths and protobuf nesting before allocating or recursively decoding. Count **all produced nodes**, including nested triple components and repeated terms, with checked arithmetic across frames; refuse at a host-configured per-request limit (initial proposal 1 million), before constructing the next node. Limit nested triple terms to 64, including protobuf nesting before prost can recurse; test this on the smallest supported stack. The numbers are proposed limits, not measured safety guarantees. Adversarial compressed repeats, huge row counts, deeply nested terms, oversized tables and frame boundaries require tests; if the protobuf library cannot enforce limits before allocation/recursion, use a bounded preflight or another decoder. Emit an actionable named-limit error and never return a successful partial result.

## Measurements

Reproducible exploratory script: [jelly_measure.py](experiments/jelly_measure.py). On 2026-12-16, Linux x86-64, Intel Core i7-11800H, Python 3.12.3, pyjelly 0.8.1, RDFLib 7.1.4, protobuf 7.37.0. It builds graphs with three triples per synthetic observation, serializes once per format without compression, and parses each in memory into a fresh RDFLib Graph three times; times include graph insertion, not disk I/O or serialization. Report medians in seconds. NT is valid N-Quads for a default-graph-only dataset, but this is not a named-graph workload. Hashes and individual times are printed by the script; generated ordering and hashes may vary by run. Counts check cardinality, not graph isomorphism.

| Workload | Triples | Jelly bytes / seconds | N-Quads-compatible NT bytes / seconds | Turtle bytes / seconds |
|---|---:|---:|---:|---:|
| Synthetic feed-shaped | 15,000 | 447,566 / 0.183 | 1,261,120 / 0.223 | 608,379 / 0.352 |
| Synthetic large graph | 150,000 | 5,585,995 / 2.420 | 12,761,170 / 2.275 | 6,133,429 / 4.044 |

These shapes repeat simple IRIs and literals, so compression is favorable and neither represents a real layer feed. The large Jelly samples were 4.202, 2.267 and 2.420 seconds; variability and different libraries prevent a general speed claim. No Rust parser, cross-implementation comparison, cold-start cost, memory, genuine layer feed or named-graph dataset was measured. Re-run with an authorized representative layer export and a large real graph, document provenance, hashes, data characteristics, warmup, versions, peak RSS and repetitions, and compare semantic results before making a shipping decision.

## Hosts, faces and deferred work

- A layer feed host could offer Jelly for its RDF data when requested, subject to its actual feed contract and authorization; this repository does not establish that contract. The separate `ikigai-feed` RSS/Atom lifter currently produces Turtle. A store export can stream QUADS to preserve graph names. Verify layer boundaries, host negotiation and byte-body support before declaring either face.
- TypeScript and Python clients can use their native Jelly libraries, with pinned compatible versions and explicit media-type negotiation. A host binding must carry binary chunks and errors without UTF-8 conversion. Neither client integration is implemented here.
- LDES page boundaries, pagination metadata, caching and member semantics depend on the separate LDES spike; generic RDF support does not. Do not claim LDES 2.0 interoperability until that profile and its tests exist.

| Deferred item | Trigger | Check by |
|---|---|---|
| Representative layer feed and large real graph measurements | Approved export or redistributable representative fixtures available | 2027-01-31 |
| Codec and bounded decoder | Brian approves implementation and host limits | 2027-02-28 |
| Pinned vectors and two-way JS/Python interoperability | Codec implements advertised subset | 2027-02-28 |
| Tag 1/2 compatibility | A target consumer requires older Jelly | 2027-03-31 |
| Layer, store, TypeScript and Python faces | Codec, binary streams and host negotiation pass gates | 2027-03-31 |
| LDES page profile | LDES spike reaches a decision and representative pages exist | 2027-03-31 |

These are review dates, not delivery promises. Reassess the recommendation if a trigger is unmet or the protocol or implementation changes.
