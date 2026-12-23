# Jelly-SPARQL results face: design spike

Updated 2026-12-22. Design only. Build the library now and defer exposing the production face. The measured savings alone do not justify a new client and server contract.

## Decisions for Brian

1. Should the first deployment experiment compare HTTP compression on existing JSON and TSV with compressed Jelly? I recommend trying door compression first. Existing clients that negotiate gzip can benefit without a new parser. Require a named consumer and a measured end-to-end advantage over compressed text before enabling Jelly.
2. Should the results adapter initially accept only FLAT tag 1? I recommend that scope for single-query callers, with explicit refusals for PUNCTUATED and other versions.

## Settled scope

The 2026-12-16 decisions on [the RDF spike](jelly.md) apply here. Jelly is opt-in, never the default. Keep JSON as the default and advertise Jelly only after both directions work. One bounded prost codec over oxrdf serves RDF, SPARQL results and Patch through one shared term and column module. Stream frame by frame from the start, using Replay for repeatable store exports and Once for live answers. A buffered prototype would hide backpressure and late failure, two things the results trailer makes testable. Repeat the measurements with Rust before any production decision.

Build ledger #5055 and the library portion of #5058 without waiting for a consumer. This note adds to #5058 the produced-byte and empty-row limits, trailer and transport tests, cross-reader comparisons, and the inventory of independent descriptions to gate together. The results-specific changes to #5027 are a separate version space, projection and unbound cells, and detectable truncation even between frames.

## Evidence and sources

Sources read on 2026-12-16 include the [Jelly-SPARQL draft](https://w3id.org/jelly/dev/specification/sparql), dated 2026-10-25, CC BY 4.0, [conformance cases](https://jelly-rdf.github.io/dev/conformance/sparql-test-cases/), [RDF serialization](https://w3id.org/jelly/dev/specification/serialization), [Patch specification](https://jelly-rdf.github.io/dev/specification/patch/), [rdfjs-jelly](https://github.com/KNowledgeOnWebScale/rdfjs-jelly/tree/016d04952de96fe4d4b2d95e3da4bbcbd8a4e4be), [resource design](https://github.com/ikigai-rs/ikigai-gonk-starter/blob/main/docs/resource-design.md), [SPARQL algebra spike PR 108](https://github.com/ikigai-rs/ikigai-linkeddata/pull/108), head `3f7439c256edea26245ee155be8b13832d2aee75`, and [Jelly RDF spike PR 107](https://github.com/ikigai-rs/ikigai-linkeddata/pull/107), merged head `c2e724446d81b98075764b3d6e2b162f59d25cfc`, also [here](jelly.md). The algebra spike recommends a guarded printer and shared traversal, not another query grammar. Results encoding operates on evaluated terms, and must not depend on printing or rewriting the query.

The draft specifies independent results version tag 1, delimited `application/x-jelly-sparql` / `.jellys`, a column per projected variable and a trailer. It supports solution sequences and ASK. This is a separate format from Jelly-RDF. RDF tag 3 and results tag 1 are not interchangeable. The JavaScript implementation at the pinned commit reads and writes results. This does not establish a Rust implementation or conformance.

## Where answers leave today

Source inspection confirms that these result faces have no Jelly branch. Links pin external repositories to the inspected commits. Line numbers are in those files. Streaming below concerns result serialization, not whether an HTTP transport can chunk an already buffered body.

| Place | Current result output and behavior |
| --- | --- |
| ikigai-sparql | JSON (default), XML, CSV, TSV for SELECT/ASK ([lib.rs:402](../../crates/ikigai-sparql/src/lib.rs#L402)). Sparesults writes SELECT to a capped `Vec`, ASK to a `Vec`, returning after completion ([lib.rs:1422](../../crates/ikigai-sparql/src/lib.rs#L1422)). No result streaming. |
| ikigai-store | Same four and JSON default ([endpoints.rs:350](https://github.com/ikigai-rs/ikigai-store/blob/eb025d531894d3efccf925380bf9ad1d04ccc999/src/endpoints.rs#L350)). Capped `Vec` and deadline checked per row ([endpoints.rs:2715](https://github.com/ikigai-rs/ikigai-store/blob/eb025d531894d3efccf925380bf9ad1d04ccc999/src/endpoints.rs#L2715)). Its [sparql.rs:295](https://github.com/ikigai-rs/ikigai-store/blob/eb025d531894d3efccf925380bf9ad1d04ccc999/src/sparql.rs#L295) also serializes one directional literal as JSON internally for bindings, not a result face. |
| standalone ikigai-web `/sparql` | Forwards to the query endpoint. Accepts JSON, XML, CSV, TSV for results, and its HTML editor requests TSV for SELECT and CSV for ASK ([sparql.rs:149](https://github.com/ikigai-rs/ikigai-web/blob/79f7027753a60d501e5fb6e4cbfdfae2e7c632bb/src/sparql.rs#L149), [sparql.rs:398](https://github.com/ikigai-rs/ikigai-web/blob/79f7027753a60d501e5fb6e4cbfdfae2e7c632bb/src/sparql.rs#L398)). The face returns buffered bytes. This is not an incremental result serializer. |
| gonk | Its four SPARQL names forward to scoped store names, do not serialize themselves, and declare those same four result formats ([sparql.rs:1](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/sparql.rs#L1), [sparql.rs:102](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/sparql.rs#L102)). The store result is buffered. Other internal consumers explicitly request and parse JSON, e.g. [backup.rs:1289](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/backup.rs#L1289). |
| gonk HTTP | Its own `/sparql` door has JSON, XML, CSV and TSV alongside graph formats in [web.rs:4941](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/web.rs#L4941). It checks `PROTOCOL_FACES` at [5017](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/web.rs#L5017) and forwards to the buffered path. |
| gonk agent queries | JSON, XML, CSV and TSV in [agents.rs:478](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/agents.rs#L478). Three descriptions use `RESULT_FACES` at [605](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/agents.rs#L605), [651](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/agents.rs#L651) and [721](https://github.com/ikigai-rs/ikigai-gonk/blob/1f4e9f1d60e78ab56096eca9183990d61df5d8f4/src/agents.rs#L721). These forward buffered SELECT answers. |
| ikigai-script | JSON, XML, CSV and TSV in [sparql.rs:153](https://github.com/ikigai-rs/ikigai-script/blob/9f2722aee53f5dbb3926f7038e1403f1fa62fbea/src/sparql.rs#L153), selected at [273](https://github.com/ikigai-rs/ikigai-script/blob/9f2722aee53f5dbb3926f7038e1403f1fa62fbea/src/sparql.rs#L273). [Store subrequests](https://github.com/ikigai-rs/ikigai-script/blob/9f2722aee53f5dbb3926f7038e1403f1fa62fbea/src/sparql.rs#L60) inherit buffered serialization. |

Every independent list needs an edit when enabling the face. The generic CLI HTTP door can negotiate declared faces and stream binary bodies. That does not make these producers streaming ([lib.rs:1930](https://github.com/ikigai-rs/ikigai-cli/blob/88c7bc21cbdf3cd243e3ecd4691982172a213e18/crates/ikigai-web/src/lib.rs#L1930)).

## Fit and measurement

TypeScript can use the pinned rdfjs-jelly result reader after its binding can carry binary bytes and completion and errors. Python already has a reader and writer. The specification’s implementation list names Jelly-JVM and rdfjs-jelly and omits pyjelly. [0.9.0](https://github.com/Jelly-RDF/pyjelly/releases/tag/v0.9.0) added results support and conformance testing on 2026-10-27. [0.9.2](https://github.com/Jelly-RDF/pyjelly/releases/tag/v0.9.2), released 2026-12-09, is current at this review. Its [RDFLib integration](https://github.com/Jelly-RDF/pyjelly/blob/v0.9.2/docs/sparql.md) supports lazy reading and incomplete results. RDF 1.2 terms need its generic API. Verify both bindings preserve binary chunks and late errors.

ikigai-nl explicitly requests JSON ([check.rs:73](https://github.com/ikigai-rs/ikigai-nl/blob/8f48c59cd89ac2057db336278ca5f5fd026e59dc/src/check.rs#L73)). Change only with a measured preview workload. ikigai-knowledge currently uses CONSTRUCT in its graph path ([graph.rs:229](https://github.com/ikigai-rs/ikigai-knowledge/blob/0e5709ef1f8e4cc7aa7d39e481099bf359e33ec3/src/graph.rs#L229)), so a SELECT/ASK face does not directly help that path. A SPARQL 1.2 Protocol client that implements this media type could request it via Accept. Ordinary clients need JSON. These are potential consumers, not confirmed demand.

### Reproduction

The [JavaScript script](experiments/jelly_sparql_measure.cjs) takes the first 150,000 triple lines of [RiverBench DBpedia Live flat 10K](https://w3id.org/riverbench/datasets/dbpedia-live/dev/files/flat_10K.nt.gz), January 2014 DBpedia additions ([CC BY-SA 3.0 and attribution](https://github.com/RiverBench/dataset-dbpedia-live)). Gzip SHA-256 `91cc940941fb78831d0b7be49e867e5924feb1afb73f37a9412890c59a5f61d5`. Selected text SHA-256 `2148039ed6e8ff83efe8e9756e860190d5d763422fb1d5499d2289212fe1dc5b`. N3 deduplicates to 141,891 statements. Its first 10,000 form a bounded triple export. The [Python script](experiments/jelly_sparql_measure.py) executes `SELECT ?s ?p ?o WHERE { ?s ?p ?o } LIMIT 10000` on that 10,000-triple N-Triples slice and restores N3 order. This models a page of a graph scan. It says little about joins, sparse projections or ASK.

Run from the repository root in a clean environment with Node 24.11.1, npm 11.6.2 and CPython 3.12.12. The source archive needs a build. Use the fresh directory printed by Node as the Python argument (the glob assumes one run).

```sh
npm install --prefix . n3@1.26.0 https://codeload.github.com/KNowledgeOnWebScale/rdfjs-jelly/tar.gz/016d04952de96fe4d4b2d95e3da4bbcbd8a4e4be
(cd node_modules/rdfjs-jelly && npm ci --no-audit && npm run build)
python3.12 -m venv venv
venv/bin/python -m pip install pyjelly==0.9.2 rdflib==7.1.4 protobuf==7.37.0 pyparsing==3.3.4 mypy-extensions==1.2.0 typing-extensions==4.16.0
curl -fsSL https://w3id.org/riverbench/datasets/dbpedia-live/dev/files/flat_10K.nt.gz -o data.gz
node docs/design/experiments/jelly_sparql_measure.cjs data.gz
venv/bin/python docs/design/experiments/jelly_sparql_measure.py sparql-*/
```

Darwin 27.3.0 arm64, 2026-12-22. One warm-up then seven in-memory runs per operation. Median milliseconds include materialization on decode. Input parsing, query, ordering, equality checks, gzip (Python level 6, one member), disk and network are outside timing. JavaScript JSON and TSV are fixture encoders. Python reads every output with RDFLib and the pyjelly plugin for Jelly, comparing ordered variables and all 30,000 terms with literal normalization disabled. Both Jelly readers check completion. The JavaScript reader additionally checked its own output with RDF/JS term equality in 1.82 ms median decode time (comparison excluded).

| Writer and format | Bytes | Gzip bytes | Encode ms | Python decode ms |
| --- | ---: | ---: | ---: | ---: |
| rdfjs-jelly | 505,402 | 117,289 | 5.98 | 8.55 |
| JavaScript JSON | 2,505,933 | 136,627 | 7.46 | 42.57 |
| JavaScript TSV | 1,581,862 | 128,720 | 4.31 | 833.70 |
| pyjelly | 310,244 | 99,520 | 13.05 | 8.27 |
| RDFLib JSON | 2,668,909 | 139,077 | 24.55 | 42.04 |

At the pinned commit [SparqlWriter](https://github.com/KNowledgeOnWebScale/rdfjs-jelly/blob/016d04952de96fe4d4b2d95e3da4bbcbd8a4e4be/src/sparql/SparqlWriter.ts#L31) defaults to 250 rows and clears tables after each frame (line 150). It inherits [splitIris=false](https://github.com/KNowledgeOnWebScale/rdfjs-jelly/blob/016d04952de96fe4d4b2d95e3da4bbcbd8a4e4be/src/codec/ColumnTermEncoder.ts#L44). Whole IRIs enter the name table. We counted 40 frames, zero prefix entries and 50.54 bytes/row. pyjelly defaults to 4,096 values per frame and used eight frames and seven prefix entries. Multiple choices differ, so the size difference cannot be attributed to splitting alone.

### What compression changes

The [Jelly project's Jena benchmarks](https://w3id.org/jelly/dev/performance/sparql) report raw and zstd bytes per cell of 6.48 and 1.09 for Jelly, 66.31 and 2.57 for TSV, and 116.94 and 2.75 for JSON. Compressed JSON beats raw Jelly. Compressed text takes about 2.4–2.5 times the compressed Jelly space there. Here gzip JSON also beats raw Jelly, and gzip pyjelly saves only 28% over gzip RDFLib JSON. Python decode looks promising, but parser and runtime differences preclude a Rust speed claim. We did not measure peak memory, compression CPU or request latency.

A case-insensitive search for `content[-_]encoding|compressionlayer` in the pinned Rust sources above found no matches in the CLI web library (14 files), standalone web (8) or gonk (100). This checks application code only. Negotiating `Content-Encoding` at the HTTP door could cover all existing formats at lower integration cost. Compare CPU, latency and wire bytes with the same clients, including proxies and streaming flushes, before adding a public face.

Additional sources and pinned code links in this revision were checked 2026-12-22 (local date).

## Codec, streams and bounds

Following [the RDF spike](jelly.md), one module owns bindings generated from `rdf.proto`, dictionaries, term and column encode/decode and bounds. RDF frames and `sparql.proto` frames are adapters calling it. sparesults remains the implementation of JSON/XML/CSV/TSV. Dispatch Jelly beside its format enum, converting to/from its solution variables and oxrdf terms. Do not fork sparesults or maintain a second private term codec. Pin schema and vectors together, confirm licenses and API compatibility. Do not claim upstream sparesults integration without agreement. Preserve variable and row order, unbound cells, duplicates, blank node scope and supported RDF 1.2 terms. Reject unsupported features rather than rewriting. ASK has one frame and its trailer. FLAT zero-variable SELECT can have rows but no columns.

Oxigraph's [Jelly request #1244](https://github.com/oxigraph/oxigraph/issues/1244) is open and [attempt #1587](https://github.com/oxigraph/oxigraph/pull/1587) closed unmerged. RDF I/O support alone would still leave the results adapter to evaluate. Put the new prost and prost-derive dependencies behind an off-by-default `jelly` feature. This module also targets wasm. Gate acceptance on reporting before/after release artifact sizes for identical native and wasm builds, verifying feature-off dependency exclusion and reviewing the increase against host budgets.

[ikigai-sparql enables oxigraph rdf-12](../../crates/ikigai-sparql/Cargo.toml#L23). SELECT can already return triple terms and directional literals as JSON. Use #5055's `rdf-12` support for both, with exact results round trips before offering them. If unavailable, name the unsupported term and suggest requesting `application/sparql-results+json`. Refuse before output or report a late failure as below. Never substitute JSON silently.

Preflight frame `metadata` before map allocation (propose 32 entries and 16 KiB total keys and values per frame, also charged to the stream budget). Ignore unknown opaque bytes. Preserve valid UTF-8 `link` values as LF-separated IRIs for the entire result set, including late arrivals, under a cumulative 64 KiB link cap. Ignore malformed links, never fetch them, and emit known links in the first frame. Bound trailer text too.

### Completion and failure

The [core body contract](https://github.com/ikigai-rs/ikigai-core/blob/main/crates/ikigai-core/src/body.rs) has Bytes for a buffered answer, Replay only for a genuinely repeatable stable source, and Once for a live single-use stream. An Err item ends a body as failure. Existing text formats retain their buffered refusals. For Jelly (#1327), keep the deadline and cancellation token alive through the last frame. Check while pulling rows, waiting for capacity and before committing success. Before output, refuse timeout or size overruns directly. On mid-stream timeout, if transport remains writable, emit a final frame with a nonempty trailer error, then an Err body item. Never signal success on timeout. A reader maps a nonempty error to incomplete plus an error, allowing already delivered rows to remain provisional. A successful empty-error trailer and successful transport end are both required for a complete answer. On repeated FLAT SELECT options, reset dictionaries, require the identical ordered header and keep blank node scope. A later segment supersedes earlier success. Always wait for transport end before declaring final success. An earlier error remains effective. An Err after a trailer can terminate HTTP before a client receives the trailer, so the body error remains authoritative and consumers must handle both outcomes. Test this across actual HTTP and wire adapters, including deadline cancellation and disconnect.

Unlike the RDF spike's clean frame-boundary EOF ambiguity, a missing results trailer SHOULD be reported as truncated even at a frame boundary. The spec says missing trailer alone must not reject already read rows. Surface them as incomplete, never as a complete answer. A partial varint/frame is also truncation. Stage rows when callers require all-or-nothing semantics. No rollback is promised. Do not encode sensitive internal errors into the human-readable trailer.

### Bounds before allocation

Proposed starting limits for #5058 follow. Test and tune them with #5055. Keep counters across frames, resets and concatenations. Reject arithmetic overflow and limit violations before reserving memory, recursing or expanding a run. Name the failed limit and remedy.

- Check the length varint and 1 MiB frame cap before reading the payload. Enforce host input, output and time budgets independently. Preflight protobuf field counts, lengths and nesting before prost can allocate or recurse. Limit triple terms to 64 levels, with a separate wire-depth bound accounting for wrapper messages.
- Cap declared name, prefix and datatype tables at 65,536 entries each and live table strings at 8 MiB combined. Validate replacements, references and reconstructed IRI lengths. Limit projections to 1,024 variables and 64 KiB of names. Check sequence lengths, bitmap sizes and population counts, homogeneous and mixed indexes, repeats and decoded column lengths against declared rows.
- Allow at most 16,384 rows/frame and one million rows, one million cells and one million produced nodes per request, each independently. Charge rows even with zero variables and checked `rows × variables` even for entirely unbound columns. Count every repeated and nested component before construction.
- Cap cumulative produced term bytes at 64 MiB. Before each owned oxrdf clone or concatenation, charge reconstructed UTF-8 bytes for IRIs, blank IDs, lexical forms, language tags, direction and datatypes, including nested components. Precharge checked run length times expanded cost. Cap serialized output separately before writes, including escaping. A nearly 1 MiB literal repeated a million times could otherwise approach 1 TB despite passing frame and node checks.
- [pyjelly's reader](https://github.com/Jelly-RDF/pyjelly/blob/v0.9.2/pyjelly/parse/sparql.py) allows ten values per input byte after 2^20 values. Skip that heuristic here. Our absolute cell ceiling comes first, and a ratio cannot protect zero-column rows or account for owned string lengths.

Test exact boundaries and one over, overflow, malformed IDs, all layouts, table resets and empty results. Require early refusal of a repeat of a near-frame-sized literal before the byte cap is crossed (also isolate this test with relaxed row limits), all-unbound expansion, and a tiny zero-variable frame declaring the wire maximum of 2^27−1 rows. Run nested decode, clone, serialization and drop at depth 64 and refusal at 65 in a child process on a 2 MiB thread so stack overflow cannot kill the suite.

## Negotiation and resource map

A caller uses `as=application/x-jelly-sparql`. An HTTP client sends `Accept: application/x-jelly-sparql`. The generic door chooses among declared outputs, with explicit `as` taking precedence. Standalone `/sparql` has its own fixed Accept palette and needs an explicit addition. Test quality values and refusal there rather than assuming the generic door's behavior. Describe it only on SELECT and ASK after encoder and decoder pass applicable positive and negative conformance vectors and interoperate with a pinned independent implementation. Keep JSON first/default. Do not advertise for CONSTRUCT/DESCRIBE or before both directions work. The standalone door and gonk must not declare a capability their actual target lacks.

The specification recommends the unregistered `x-` type ([IANA application registry](https://www.iana.org/assignments/media-types/application.csv)). If a registered name replaces it for identical bytes, prefer the new name for new writes and descriptions, keep the old name as a read and negotiation alias for stored data and existing clients, and honor explicit requests. Check version compatibility before aliasing. A wire change needs distinct dispatch and migration.

The map uses singular, type-first names and keyed partitions. The format set and atom are proposals.

| Kind | Resource / partition | Meaning |
| --- | --- | --- |
| Set | `urn:sparql:result:format` | Discoverable enabled result formats. |
| Atom | `urn:sparql:result:format:media:application%2Fx-jelly-sparql` | One media-type keyed format description, including supported version and features. |
| Composition | `urn:sparql:select` and `urn:sparql:ask` | Existing query resources compose evaluation with the selected result representation. No new identity for a transient row. |
| View | `as=application/x-jelly-sparql` | Binary view of either result kind, conditional on actual endpoint support. |

## Build items and deferrals

These are acceptance slices of existing work. Library completion and production rollout have separate gates.

| Item | Bound and acceptance |
| --- | --- |
| #5055 shared codec | One schema pin and term/column module. Test RDF vectors, adversarial bounds, `rdf-12`, feature combinations and native/wasm size deltas. |
| #5058 results library | FLAT tag-1 SELECT/ASK reader and writer. Run applicable positive and negative vectors in both directions, resets, metadata, zero variables, repeated bytes and depth cases. Compare terms and completion against pinned JS and Python readers and writers. |
| #5058 streaming | One frame-at-a-time Once path, Replay only for stable exports. Test timeout before and after first byte, backpressure, transport cuts, trailer and cancellation across HTTP and wire. |
| #5058 measurement | Repeat with Rust and authorized representative queries, pinned clients, cold/warm encode and decode, peak memory, compression and end-to-end latency. |
| #5058 conditional rollout | One dispatch and description change per producer (ikigai-sparql and store). Test both forms, limits and refusals before enabling. |
| #5058 HTTP, gonk and scripts | Test generic CLI negotiation and update five independent palettes in three hosts. Cover standalone web, gonk forwarding, gonk protocol, gonk agents (all three descriptions) and ikigai-script. Test explicit `as`, Accept weights, defaults and absent target support per path. |
| #5059 Patch | Reuse #5055. Check shared codec use independently of results rollout. |

| Deferred | Checkable trigger | Check by |
| --- | --- | --- |
| Production face | Named consumer, Rust advantage over compressed text and all library and transport gates pass | 2027-03-31 |
| PUNCTUATED streams | Consumer requires multiple result sets per stream and tests establish reset and error semantics | 2027-06-30 |
| Python binding rollout | ikigai Python binding passes binary chunk, late-error and cancellation tests against pinned pyjelly and Rust | 2027-06-30 |
| Upstream integration | Oxigraph ships Jelly. Check sparesults coverage, bounds, wasm and fidelity before replacing any adapter | 2027-06-30 |

Jelly-Patch (#5059) shares the codec and may carry operations relevant to `urn:rdf:*` union and diff. Watch the sync mapping separately. Compare operation ordering and transaction semantics with a real sync consumer before assuming that a graph difference describes the same change.
