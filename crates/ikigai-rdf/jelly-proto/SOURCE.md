# Source of these files

- `rdf.proto` and `LICENSE` are copied unchanged from
  <https://github.com/Jelly-RDF/jelly-protobuf> at commit
  `9cf75ffba64d8e7001d0a4e962e83f38942a55eb` (`proto/rdf.proto` and `LICENSE`).
- The repository is licensed under the Apache License 2.0 (`LICENSE`, beside this file). No file
  at that commit carries a license of its own; the root license covers the schema and the test
  vectors under `test/`.
- `src/jelly/proto.rs` is generated from `rdf.proto` by `tools/jelly-gen` (prost-build with
  protox, no `protoc`). See that tool's `README.md` to regenerate it.
