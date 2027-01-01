# Source of these vectors

Copied unchanged from <https://github.com/Jelly-RDF/jelly-protobuf> at commit
`9cf75ffba64d8e7001d0a4e962e83f38942a55eb`:

- `v1_2/from_jelly/` from `test/rdf/v1_2/from_jelly/` (the Jelly-RDF 1.2 parse tests, with
  their `manifest.ttl`);
- `v1_1/triples_rdf_1_1/` from `test/rdf/v1_1/from_jelly/triples_rdf_1_1/` (Jelly-RDF 1.1
  streams, version tags 1 and 2, which this codec refuses).

The repository is licensed under the Apache License 2.0 (`LICENSE`, beside this file); no file
at that commit carries a license of its own. `src/jelly/tests.rs` runs them.
