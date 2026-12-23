# Changelog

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
