# Jelly-SPARQL results face: design spike

2026-12-16. This is a decision proposal, not an implementation or conformance claim.

## Decisions for Brian

1. Defer a production face until a named consumer needs large binary SELECT results and the gates below pass. The sample saves bytes, but does not prove end-to-end value. Keep JSON the default.
2. If approved, implement one bounded Jelly term/column codec shared with the RDF work, with a results adapter beside sparesults. SELECT and ASK share the opt-in face. Do not add it to descriptions before both directions and the applicable conformance suite pass.
3. Start with FLAT, tag 1 and the common oxrdf term subset; reject unsupported versions, PUNCTUATED and unsupported RDF features explicitly. Add streaming as a separately tested change to today's buffered, all-or-nothing result contract.

## Evidence and sources

Read 2026-12-16: [Jelly-SPARQL draft](https://w3id.org/jelly/dev/specification/sparql), dated 2026-10-25, CC BY 4.0; [conformance cases](https://jelly-rdf.github.io/dev/conformance/sparql-test-cases/); [RDF serialization](https://w3id.org/jelly/dev/specification/serialization); [Patch specification](https://jelly-rdf.github.io/dev/specification/patch/); [rdfjs-jelly](https://github.com/KNowledgeOnWebScale/rdfjs-jelly/tree/016d04952de96fe4d4b2d95e3da4bbcbd8a4e4be); [resource design](https://github.com/ikigai-rs/ikigai-gonk-starter/blob/main/docs/resource-design.md); [SPARQL algebra spike PR 108](https://github.com/ikigai-rs/ikigai-linkeddata/pull/108), head `3f7439c256edea26245ee155be8b13832d2aee75`; and [Jelly RDF spike PR 107](https://github.com/ikigai-rs/ikigai-linkeddata/pull/107), merged head `c2e724446d81b98075764b3d6e2b162f59d25cfc`, also [here](jelly.md). The algebra spike recommends a guarded printer and shared traversal, not another query grammar. Results encoding operates on evaluated terms, and must not depend on printing or rewriting the query.

The draft specifies independent results version tag 1, delimited `application/x-jelly-sparql` / `.jellys`, a column per projected variable and a trailer. It supports solution sequences and ASK. This is a separate format from Jelly-RDF; RDF tag 3 and results tag 1 are not interchangeable. The JavaScript implementation at the pinned commit reads and writes results; this does not establish a Rust implementation or conformance.

## Where answers leave today

Source inspection reproduces the brief's premise: these result faces have no Jelly branch. Links pin external repositories to the inspected commits; line numbers are in those files. Streaming below concerns result serialization, not whether an HTTP transport can chunk an already buffered body.

| Place | Current result output and behavior |
| --- | --- |
| ikigai-sparql | JSON (default), XML, CSV, TSV for SELECT/ASK ([lib.rs:402](../../crates/ikigai-sparql/src/lib.rs#L402)); sparesults writes SELECT to a capped `Vec`, ASK to a `Vec`, returning after completion ([lib.rs:1422](../../crates/ikigai-sparql/src/lib.rs#L1422)). No result streaming. |
| ikigai-store | Same four and JSON default ([endpoints.rs:350](https://github.com/ikigai-rs/ikigai-store/blob/eb025d531894d3efccf925380bf9ad1d04ccc999/src/endpoints.rs#L350)); capped `Vec` and deadline checked per row ([endpoints.rs:2715](https://github.com/ikigai-rs/ikigai-store/blob/eb025d531894d3efccf925380bf9ad1d04ccc999/src/endpoints.rs#L2715)). Its [sparql.rs:295](https://github.com/ikigai-rs/ikigai-store/blob/eb025d531894d3efccf925380bf9ad1d04ccc999/src/sparql.rs#L295) also serializes one directional literal as JSON internally for bindings, not a result face. |
| standalone ikigai-web `/sparql` | Forwards to the query endpoint; accepts JSON, XML, CSV, TSV for results, and its HTML editor requests TSV for SELECT and CSV for ASK ([sparql.rs:149](https://github.com/ikigai-rs/ikigai-web/blob/79f7027753a60d501e5fb6e4cbfdfae2e7c632bb/src/sparql.rs#L149), [sparql.rs:398](https://github.com/ikigai-rs/ikigai-web/blob/79f7027753a60d501e5fb6e4cbfdfae2e7c632bb/src/sparql.rs#L398)). The face returns buffered bytes; this is not an incremental result serializer. |
| gonk | Its four SPARQL names forward to scoped store names, do not serialize themselves, and declare those same four result formats ([sparql.rs:1](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/sparql.rs#L1), [sparql.rs:102](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/sparql.rs#L102)). The store result is buffered. Other internal consumers explicitly request and parse JSON, e.g. [backup.rs:1289](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/backup.rs#L1289). |

The generic CLI HTTP door can negotiate declared faces and stream binary bodies; that does not make these producers streaming ([lib.rs:1930](https://github.com/ikigai-rs/ikigai-cli/blob/88c7bc21cbdf3cd243e3ecd4691982172a213e18/crates/ikigai-web/src/lib.rs#L1930)).

## Fit and measurement

TypeScript can use the pinned rdfjs-jelly result reader after its binding can carry binary bytes and completion/errors; the Python face needs a verified results reader (the RDF spike's pyjelly RDF support alone is no evidence of one). ikigai-nl explicitly requests JSON ([check.rs:73](https://github.com/ikigai-rs/ikigai-nl/blob/8f48c59cd89ac2057db336278ca5f5fd026e59dc/src/check.rs#L73)); change only with a measured preview workload. ikigai-knowledge currently uses CONSTRUCT in its graph path ([graph.rs:229](https://github.com/ikigai-rs/ikigai-knowledge/blob/0e5709ef1f8e4cc7aa7d39e481099bf359e33ec3/src/graph.rs#L229)), so a SELECT/ASK face does not directly help that path. A SPARQL 1.2 Protocol client that implements this media type could request it via Accept; ordinary clients need JSON. These are potential consumers, not confirmed demand.

[Experiment](experiments/jelly_sparql_measure.cjs): the first 150,000 triple lines of [RiverBench DBpedia Live flat 10K](https://w3id.org/riverbench/datasets/dbpedia-live/dev/files/flat_10K.nt.gz), January 2014 DBpedia additions, [CC BY-SA 3.0 and attribution](https://github.com/RiverBench/dataset-dbpedia-live). Gzip SHA-256 `91cc940941fb78831d0b7be49e867e5924feb1afb73f37a9412890c59a5f61d5`; selected text SHA-256 `2148039ed6e8ff83efe8e9756e860190d5d763422fb1d5499d2289212fe1dc5b`. Deduplication produces 141,891 graph statements. The script materializes the equivalent of `SELECT ?s ?p ?o WHERE { ?s ?p ?o } LIMIT 10000`, 10,000 rows, without ORDER BY; it is a graph scan, not a representative application join. Selection order depends on N3's store. It checks Jelly's result count and complete trailer, not full term equality.

On Linux 7.2.15 x86-64, Node 22.14.0, rdfjs-jelly commit `016d04952de96fe4d4b2d95e3da4bbcbd8a4e4be`, N3 1.26.0: one warm-up, seven in-memory encodes, medians below. Install the pinned Git commit and N3 in a local `node_modules`; run `node docs/design/experiments/jelly_sparql_measure.cjs flat_10K.nt.gz`. The package declares Node >=24; this run used 22, a limitation. JSON and TSV are small experiment encoders, not sparesults; query, parse, network, compression, decoding time and memory are excluded. Runs share a process and GC noise. No conclusion about a Rust implementation's latency follows.

| Format | Bytes | Median encode ms |
| --- | ---: | ---: |
| Jelly | 505,402 | 13.92 |
| SPARQL JSON | 2,505,933 | 14.57 |
| TSV | 1,581,862 | 9.70 |

Jelly is about 80% smaller than JSON and 68% smaller than TSV here; it is not faster than TSV in this run. This supports prototyping, not a face without a consumer and real end-to-end measurements.

## Codec, streams and bounds

Build on [the RDF spike](jelly.md)'s prost and oxrdf decision: one crate/module owns generated `rdf.proto`, dictionaries, term and column encode/decode and bounds; RDF frames and `sparql.proto` frames are adapters calling it. sparesults remains the implementation of JSON/XML/CSV/TSV; dispatch Jelly beside its format enum, converting to/from its solution variables and oxrdf terms. Do not fork sparesults or maintain a second private term codec. Pin schema and vectors together, confirm licenses and API compatibility; do not claim upstream sparesults integration without agreement. Preserve variable and row order, unbound cells, duplicates, blank node scope and supported RDF 1.2 terms; reject unsupported features rather than rewriting. ASK has one frame and its trailer. FLAT zero-variable SELECT can have rows but no columns.

The [core body contract](https://github.com/ikigai-rs/ikigai-core/blob/main/crates/ikigai-core/src/body.rs) has Bytes for a buffered answer, Replay only for a genuinely repeatable stable source, and Once for a live single-use stream. An Err item ends a body as failure. Initially preserve the existing buffered refusal on timeout and size limits. In a future Once encoder, check the query deadline while pulling rows and frame under backpressure. On mid-stream timeout, if transport remains writable, emit a final frame with a nonempty trailer error, then an Err body item; never a successful completion. A reader maps a nonempty error to incomplete plus an error, allowing already delivered rows to remain provisional. A successful empty-error trailer and successful transport end are both required for a complete answer. Because FLAT may concatenate with repeated options, wait for transport end before declaring final success; an earlier error remains effective. An Err after a trailer can terminate HTTP before a client receives the trailer, so the body error remains authoritative and consumers must handle both outcomes. Test this across actual HTTP and wire adapters, including deadline cancellation and disconnect.

Unlike the RDF spike's clean frame-boundary EOF ambiguity, a missing results trailer SHOULD be reported as truncated even at a frame boundary. The spec says missing trailer alone must not reject already read rows; surface them as incomplete, never as a complete answer. A partial varint/frame is also truncation. Stage rows when callers require all-or-nothing semantics; no rollback is promised. Do not encode sensitive internal errors into the human-readable trailer.

Before allocating, cap length varints/frame bytes, total bytes, variables and their bytes, declared lookup capacities and actual table bytes, row count and checked `rows × columns`, column expansion and all sequence, bitmap, homogeneous and mixed layout indexes. Reject malformed counts and indices. The format's row maximum is 2^27−1, not a safe operational allocation; start with the RDF spike's proposed 1 MiB frame, 1 million produced nodes and 64 nested triple levels, plus host-configured row/cell/table limits, and measure them. Count every produced node, repeated values and nested triple components across frames before constructing the next one. Bound protobuf recursion before prost allocates or recurses, by preflight or a suitable decoder. Test exact limits, overflow, compressed repetition, reset, malformed lookup IDs, all layouts, empty and zero-variable results, and nested triple terms using a child process running a 2 MiB thread so stack overflow cannot kill the suite. These are proposed limits, not proven safe defaults.

## Negotiation and resource map

A caller uses `as=application/x-jelly-sparql`; an HTTP client sends `Accept: application/x-jelly-sparql`. The generic door chooses among declared outputs, with explicit `as` taking precedence; standalone `/sparql` has its own fixed Accept palette and needs an explicit addition. Test quality values and refusal there rather than assuming the generic door's behavior. Describe it only on SELECT and ASK after encoder and decoder pass applicable positive and negative conformance vectors and interoperate with a pinned independent implementation. Keep JSON first/default; do not advertise for CONSTRUCT/DESCRIBE or before both directions work. The standalone door and gonk must not declare a capability their actual target lacks.

Resource map, using singular, type-first names and keyed partitions; proposed resources are not existing endpoints:

| Kind | Resource / partition | Meaning |
| --- | --- | --- |
| Set | `urn:sparql:result:format` | Discoverable enabled result formats. |
| Atom | `urn:sparql:result:format:media:application%2Fx-jelly-sparql` | One media-type keyed format description, including supported version and features. |
| Composition | `urn:sparql:select` and `urn:sparql:ask` | Existing query resources compose evaluation with the selected result representation; no new identity for a transient row. |
| View | `as=application/x-jelly-sparql` | Binary view of either result kind, conditional on actual endpoint support. |

## Build items and deferrals

Each item is separately reviewable and bounded; none is approved by this note.

| Item | Bound and acceptance |
| --- | --- |
| Shared codec | One shared RDF term/column module and schema pin; bounded native and wasm decoding, adversarial cases and RDF vectors. |
| Results adapter | One FLAT tag-1 SELECT/ASK encoder and decoder; applicable positive and negative vectors, including trailer, reset, ASK and zero variables; differential round trips against pinned JS with term equality. |
| Buffered face | Dispatch and descriptions in ikigai-sparql and store; both forms, refusal and answer limits tested; no publication before both directions pass. |
| HTTP and gonk | One change per host to negotiation and truthful descriptions, with `as`, Accept, defaults and unavailable-target tests. |
| Streaming | One Once path with deadline, backpressure, partial transport and trailer integration tests; retain buffered behavior until callers opt in. |
| Measurement | Repeat with actual Rust codec, representative authorized queries, pinned clients, cold/warm decode, memory and compressed transport. |

| Deferred | Checkable trigger | Check by |
| --- | --- | --- |
| Production face | Named consumer and measured end-to-end benefit; codec and conformance gates pass | 2027-03-31 |
| PUNCTUATED streams | Consumer requires multiple result sets per stream and tests establish reset and error semantics | 2027-06-30 |
| Python face | A pinned Python results implementation passes interoperability and binary body tests | 2027-06-30 |
| RDF 1.2 nested terms and directional literals | Both endpoints and shared oxrdf feature preserve them, with vectors and depth tests | 2027-06-30 |
| Jelly-Patch | A sync consumer provides a concrete interoperability requirement | 2027-06-30 |

Jelly-Patch serializes RDF patch operations and may eventually carry changes relevant to ikigai's `urn:rdf:*` union and diff idiom, but its operation, ordering and transaction semantics must be compared against an actual sync consumer before assuming equivalence. Watch it and consider a separate spike when that requirement exists; this note does not design a patch protocol.
