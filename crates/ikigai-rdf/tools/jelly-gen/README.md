# jelly-gen

Regenerates `crates/ikigai-rdf/src/jelly/proto.rs` from the vendored schema
`crates/ikigai-rdf/jelly-proto/rdf.proto` (jelly-protobuf `9cf75ffba64d8e7001d0a4e962e83f38942a55eb`).

```sh
cd crates/ikigai-rdf
cargo run --manifest-path tools/jelly-gen/Cargo.toml
```

Tools, pinned in `Cargo.toml` and `Cargo.lock`: prost-build 0.14.1 and protox 0.9.0 (a Rust
protobuf compiler, so no `protoc`). The test `jelly::tests::generated_code_names_its_source`
checks that the committed file still names this schema and these tools. Regenerating reproduces the committed file byte for byte (checked 2027-01-01 with rustfmt 1.11.0). Building ikigai-rdf
itself needs none of this: no `protoc`, no build script, no network.
