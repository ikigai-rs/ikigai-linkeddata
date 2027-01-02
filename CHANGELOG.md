# Changelog

## Unreleased

### Added

- ikigai-rdf: opt-in Jelly byte-body adapters convert Turtle-family input to Jelly and Jelly to Turtle, TriG or N-Quads without collecting the entire input. They preserve replayable and one-shot body shapes, carry stream errors, and refuse named graphs for Turtle. The decoder yields text after 64 KiB at a statement boundary. The encoder bounds input without a completed statement and the estimated memory for distinct blank node labels to 64 MiB each by default. Hosts can set `JellyLimits::blank_node_bytes`. Jelly decoder totals still apply across the stream; raise `JellyLimits` when appropriate. Hosts opt in to the Jelly face with `space_with_jelly` (or choose limits with `space_with_jelly_limits`); the default space does not advertise it. Jelly in `content` requires `from=application/x-jelly-rdf`, while `src` supplies the media type. Rust codec measurements and their limitations are recorded in `docs/design/jelly.md`.

- ikigai-rdf: `JellyMessageDecoder` reads Jelly `MESSAGES` and emits statement and end events, including a final nonempty message at clean EOF. It uses the existing term codec; the Turtle/N-Quads face refuses message streams rather than discarding boundaries. Vendored message vectors test the boundaries and malformed cases.
- ikigai-rdf: an opt-in `jelly` feature, off by default, with a bounded codec for Jelly-RDF 1.2 (version tag 3) in `ikigai_rdf::jelly`. It reads and writes delimited `FLAT` streams of triples (`TRIPLES`) and quads (`QUADS`): `decode_jelly` and `JellyDecoder` (frame by frame), `encode_jelly` and `JellyEncoder`. Triple terms and directional language strings are kept with the `rdf-12` feature and refused without it. Version tags 1 and 2, `GRAPHS`, `MESSAGES` streams in the flat decoder, and the 1.0/1.1 options are refused by name. Every bound is named, and each refusal names the setting to raise or what to do: frame bytes, length prefixes, protobuf nesting and triple terms (`MAX_TURTLE_NESTING`, checked without recursion before prost runs), dictionary entries and bytes, IRI and literal lengths, row counts, the RDF terms produced across frames, namespace declarations, and what the statements hold (`ParsedBytes`). Each copy that a dictionary reference makes of a name, datatype, language tag or label, a huge row count, more run values than rows, a batch of many short values, and the tables that stream options declare are counted before memory is reserved for them, as tests measure with a counting allocator. `JellyLimits` has setters; a host may raise the literal limit (`literal_bytes`, default 1 MiB), and the frame limit follows. The default writer stops near 512 KiB of literal, because a statement may fill at most half a frame: raise `literal_bytes` or `frame_bytes` on both ends to write more. With the defaults a stream holds between 200,000 and 300,000 triples of short names (both tested), fewer with longer names. For each statement and each frame, what the encoder accepts a reader with the same limits reads back: an IRI past `MAX_IRI_BYTES`, a literal past the limit, a language string with no tag and a statement too large for the tables are refused, and it states the stream options again before its tables pass `MAX_DICTIONARY_BYTES`. This does not hold for the totals: the encoder does not count `nodes` or `parsed_bytes`, so 300,000 small triples are written and then refused at the defaults. It also needs valid terms: oxrdf's `new_unchecked` constructors can build terms the reader refuses, and a language tag is read back in lower case. A refused decoder's position is `Refused`. The decoder says whether it stopped between frames or inside one; only the transport can say whether a stream that stopped between frames was complete. The term, dictionary and column codec is one private module, for Jelly-SPARQL and Jelly-Patch to reuse; the prost types are private too. The schema and the test vectors are from jelly-protobuf `9cf75ff`, under the Apache License 2.0 (see `NOTICE`).
- ikigai-rdf: differential Jelly round trips against pinned pyjelly 0.9.3 and rdfjs-jelly 0.3.0 (ledger #5056). One script, `crates/ikigai-rdf/tools/jelly-interop/run.sh`, installs both in a folder of its own, pinned by hash, and runs each direction over 20,997 triples, 25,000 quads and RDF 1.2 triple terms and directional strings. It compares datasets by isomorphism and compares frames statement by statement. Its results are committed in `RESULTS.md`: every round trip is isomorphic under RDF 1.2 term equality, and the frames match. The one difference is that pyjelly keeps the case of language tags, while oxrdf and rdfjs-jelly lowercase them. A stream cut inside a frame is refused by every reader, and one cut between frames reads as a clean end. This needs no change to the library; the Rust side is the example `jelly_interop` (features `jelly,rdf-12`).

### Changed

- SPARQL answers past the row, triple or byte bound now return `Error::OverBudget` with the bound in its detail. The refusal sentences are unchanged; the display prefix changes from ``invalid argument `query`:`` to `over budget:`. The HTTP status changes from 400 to 422. Per-query datasets still cache these refusals for up to five minutes or until a source changes. Syntax errors, denials, invalid bounds, timeouts and other refusals retain their existing types.

## ikigai-sparql 0.7.4

- Per-query SPARQL endpoints accept `dataset=listed` to query only the sources in `graph=`, without the bundled vocabulary. Omitting it preserves the existing vocabulary-inclusive default.

## ikigai-rdf 0.7.3

### Added

- `ParsedBytes` counts what RDF holds once it is parsed and refuses past a maximum the caller chooses. Feed it each quad or triple as the parser yields it: it counts every name in full, those inside triple terms too, and `TRIPLE_COST` (256) bytes per triple. `ParsedBytes::for_turtle` first checks what a Turtle or TriG document's prefixes, base and open brackets hold together, without parsing it, and starts the count there. A prefix declared again replaces itself, so many documents one after another hold their prefixes once.
- `check_json_ld_expansion` bounds what a JSON-LD document holds once it is expanded, from its text and before the parse. It applies `check_json_nesting` first. The count is an estimate that errs high: a scoped `@context` counts again for each value it applies to, about 2 to 3 KiB for each of its terms.
- `DEFAULT_MAX_PARSED_BYTES` (64 MiB) is the maximum to give either when nothing else suggests one.
- All of these work with `default-features = false`, and each refusal is an `Error::OverBudget` that names the limit and says what to change.

### Changed

- `urn:rdf:transrept`, `urn:rdf:union` and `urn:rdf:diff` apply these bounds. A conversion that holds its whole document may count 64 MiB, or 512 bytes for each byte of the document when that is more (1,024 for JSON-LD). The prefixes, base and open brackets of Turtle may count 64 MiB in any conversion. A streamed conversion to N-Triples or N-Quads holds no graph, so its triples are not counted together and a graph of any size still streams.
- `urn:rdf:transrept` refuses RDF/XML whose DOCTYPE entities, every reference to one written out, come to more than that maximum.
- A streamed conversion answers in pieces of about 1 MiB, however large the chunks of its input are. The bytes are the same.

### Upgrade from older versions

Nothing is stored, so there is nothing to migrate. A document past these bounds is now refused as over budget: shorten the IRIs its prefixes, terms, `@vocab` or `@base` stand for, split it, or convert it to N-Triples or N-Quads as a stream.

## ikigai-rdf 0.7.2, ikigai-html 0.7.1, ikigai-reason 0.7.1 and ikigai-sparql 0.7.3

### Changed

- A JSON-LD context whose terms lead to one another more than 64 deep is refused before the parse, as ikigai-jsonld already does. `ikigai_rdf::check_json_nesting` makes the check, so `urn:rdf:transrept`, `urn:transrept:auto`, `urn:iki:html:graph`, `urn:reason:*` and `urn:sparql:*` all refuse such a body as an invalid `content` or `graph` argument. A term leads to another through its mapping, `@id`, `@type`, `@reverse`, `@index`, the prefix before a colon, or a scoped context; the new constant `MAX_JSON_LD_CONTEXT_DEPTH` is 64. Every repeated `@context` and repeated term counts, and keys are read with their escapes decoded. A context of any number of terms that do not lead to one another still passes.
- `check_json_nesting` now also refuses JSON-LD that is not well-formed JSON (text after the document, a missing comma, an unclosed string), naming the byte where it stops. These bodies were refused by the parser before; now the refusal comes first, as an invalid argument. A large number such as `1e999` is still read, not refused.
- The check adds no dependency: it is the same one pass with no recursion, also without the `transrept` feature.
- ikigai-html, ikigai-reason and ikigai-sparql require ikigai-rdf 0.7.2.
- The `/ns/html` vocabulary names version 0.7.1. Its terms do not change.

### Upgrade from older versions

Nothing is stored, so there is nothing to migrate. Bodies now refused: JSON-LD whose context terms lead to one another more than 64 deep, and JSON-LD that is not well-formed JSON. Map such terms to full IRIs to shorten the chain, and correct the JSON.

## ikigai-rdf 0.7.1 and ikigai-sparql 0.7.2

- JSON-LD output from RDF conversion and SPARQL CONSTRUCT and DESCRIBE now uses `@type` for resource-valued `rdf:type`. Consumers matching the full IRI `http://www.w3.org/1999/02/22-rdf-syntax-ns#type` should read `@type` for resources and keep using the full IRI for literals.
- Deeply nested lists that previously serialized as JSON-LD are now refused when the resulting JSON exceeds 64 nested objects and arrays (`MAX_JSON_NESTING`). Flatten the list or choose another RDF format.
- Writing JSON-LD takes about twice as long, because the whole graph is now converted at once: 90,000 triples take about 0.38 s instead of 0.19 s in a release build. A query's time budget cannot stop that step once it starts. The output is about the same size as before.
- These are patch releases because the JSON-LD representation changes while the Rust APIs and persisted data stay the same. No migration is needed.

## ikigai-sparql 0.7.1

- A query over `graph=` sources copies the loaded quads into the default graph straight from the quads it just loaded, instead of reading every quad back out of the store and decoding it (ledger #4673). A CONSTRUCT over 2,000 bookmarks takes about 34 ms instead of 38 ms, and over 11,000 about 196 ms instead of 213 ms. Answers are byte-for-byte the same. The slowdown from 0.3.x came from the set union of the sources in 0.5.0 (ledger #2715), not from oxigraph's `rdf-12` feature; see `docs/audits/sparql-construct-performance.md`.

## 0.7.0

- All six crates move to ikigai-core 0.5.1 and ikigai-vocab 0.5.0. This is a minor release because public APIs carry core types; hosts must upgrade their core dependencies together. Conformance tests use 0.16 and feed tests use ikigai-fs 0.7.
- Feed parsing remains on feed-rs 3.0.0 because 3.1 changes its date model.
- Core 0.5 measures `Invocation::time_left` on operational time. This workspace has no `time_left` callers. No persisted state changes, so no migration is needed.

## 0.6.1

- Refuse invalid optional arguments that previously selected a default silently. Callers sending an unreadable value must provide a valid inline value or omit the argument.
