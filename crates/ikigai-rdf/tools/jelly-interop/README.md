# Jelly round trips against pyjelly and rdfjs-jelly

Ledger #5056, the design note's gate 3 (`docs/design/jelly.md`, "Build choice and acceptance
gates"). It runs round trips in both directions between this crate's Jelly-RDF 1.2 codec
(`ikigai_rdf::jelly`, features `jelly,rdf-12`) and two other implementations, pyjelly and
rdfjs-jelly. Each side writes a stream and each of the other two reads it. Datasets are compared
by **RDF dataset isomorphism**. Frames are compared by **the statements in each frame**. Bytes
are never compared.

```sh
crates/ikigai-rdf/tools/jelly-interop/run.sh
```

The script does everything:

1. It makes a Python virtual environment in `.work/` beside it. There it installs pyjelly 0.9.3
   and the three packages pyjelly requires: `pip install --require-hashes --only-binary :all:
   --no-deps -r requirements.txt`. Only wheels are installed, so no package build runs.
2. It uses Node v24.24.0, because rdfjs-jelly 0.3.0 needs Node 24 or later. If that exact
   version is on `PATH`, the script uses it. If not, it downloads the official build for this
   platform into `.work/` and checks it against the SHA-256 pinned in the script. A build with
   any other hash is not used.
3. It installs rdfjs-jelly 0.3.0 and what it brings into `.work/npm/node_modules` with
   `npm ci --ignore-scripts`. `package-lock.json` pins every package by version and integrity.
4. It builds the Rust side, `examples/jelly_interop.rs`.
5. It runs `interop.py`. That script writes [`RESULTS.md`](RESULTS.md) and `results.json`,
   which are committed.

Nothing is installed for the whole machine, and `.work/` is ignored by git.
`JELLY_INTEROP_WORK` moves `.work/` elsewhere, and `PYTHON` chooses the interpreter. The
script prints one line: the number of round trips and how many checks failed. It exits 1, and
names each on stderr, when a round trip differs or did not run, when a reader takes a stream cut
inside a frame for a whole one, or when the comparison fails one of its own controls. CI runs it
on every change (`jelly-interop` in `.github/workflows/ci.yml`).

## What is covered

| Corpus | Statements | What is in it |
|---|---|---|
| `triples-20k` | 20,997 | `TRIPLES`. IRIs, including long ones. Blank nodes as subjects and objects. Simple strings with quotes, backslashes, line breaks, tabs, non-ASCII text and characters outside the BMP. Language tags in mixed case (`fr-BE`, `zh-Hant-TW`). Literals of `xsd:integer`, `xsd:date`, `xsd:boolean`, `xsd:decimal`, explicit `xsd:string` and a custom datatype. |
| `quads-24k` | 25,000 | `QUADS`. The same terms, in the default graph, 11 IRI-named graphs and 3 graphs named by blank nodes. |
| `rdf12-quads` | 2,050 | `QUADS` with RDF 1.2 terms: triple terms as objects, triple terms nested inside triple terms, blank nodes inside triple terms, and `ltr` and `rtl` directional language strings. |

- **Several frames.** The Rust side cuts frames at 64 KiB. The other two cut them at 1,000
  statements. Each reader then reports the statements of each frame:
  - ikigai-rdf feeds its decoder one frame at a time, using the length prefixes.
  - pyjelly counts the statements it yields between the frames it takes in.
  - rdfjs-jelly parses one frame at a time and carries the decoder state from frame to frame.

  On the writing side, pyjelly reports the `row_count` of each batch it writes, and ikigai-rdf
  reports where its encoder ended each frame. rdfjs-jelly reports no frame boundaries, so its
  writer's frames are what rdfjs-jelly reads back from its own stream.
- **Cut streams.** Each writer's `triples-20k` stream is cut in the middle of its second frame,
  and again just after that frame. Each of the other two readers reads both cuts.
- **Forms ikigai-rdf refuses.** pyjelly and rdfjs-jelly write `quads-24k` as a version 2 stream
  (Jelly-RDF 1.1) and as a `MESSAGES` stream, and ikigai-rdf reads each one. A refusal here is a
  limitation to list, not a failure.

Isomorphism is tested by color refinement. Each blank node gets a color from the statements it
appears in, the nodes inside triple terms included, and the colors are refined until they stop
changing. When every blank node ends with its own color, relabeling the nodes by color gives a
canonical form, and two datasets are isomorphic exactly when their canonical forms are equal.
Each corpus names every blank node once with a statement (`ex:id`), so the colors always
separate them. A round trip where they did not would be reported as "undecided", never as
isomorphic. A literal without a language tag and without a datatype is read as `xsd:string`.

## Findings (run of 2027-01-01, commit in `RESULTS.md`)

- **All 18 round trips are isomorphic, and in every one the frames match** statement for
  statement. That covers 3 corpora, with each of the 3 sides writing and each of the other 2
  reading.
- **Language tag case is the one difference.** pyjelly writes a tag as it is given (`fr-BE`).
  ikigai-rdf writes and reads tags in lower case: oxrdf's `Literal` lowercases a tag when the
  literal is built. rdfjs-jelly also writes and reads tags in lower case. As a result, the
  datasets are isomorphic only when tags are compared in lower case. Both behaviors are
  conformant: see [the specification on this](#language-tag-case).
- **A stream cut inside a frame is refused by all three readers.** ikigai-rdf (when fed frame by
  frame) and pyjelly have already yielded the statements of the complete frames before the cut.
  rdfjs-jelly's `Parser.parse` yields nothing. ikigai-rdf's `decode_jelly` also yields nothing,
  because it answers all statements or none.
- **A stream cut at a frame boundary reads as a clean end in every reader.** This is a property
  of the format: the transport has to signal an abnormal end (design note decision 3).
- **Refused forms, which are limitations:** ikigai-rdf refuses version 2 streams (Jelly-RDF 1.1,
  the row layout) and `MESSAGES` streams from both writers. Each refusal says what to do.

### Language tag case

RDF 1.2 Concepts (Candidate Recommendation Draft, 16 November 2026) supports all three sides.
Literal term equality in §3.4 compares language tags "using ASCII case-insensitive matching".
§3.4.1 says a tag "MAY be case normalized" and that an implementation "MAY preserve the case
from the original representation, provided that it processes it in a case-insensitive manner".
Under those rules, pyjelly is right to keep the case, and oxrdf and rdfjs-jelly are right to
lowercase. The Jelly-RDF serialization specification (dev, December 2026) says nothing about the
case of tags. It takes RDF 1.2 Concepts as its basis.

RDF 1.1 Concepts §3.3 compared tags "character by character", and also said tags "MAY be
converted to lower case". Under RDF 1.1, then, a round trip from pyjelly through either of the
other two gives back different terms. Nothing here needs fixing, and this crate's CHANGELOG
already says a tag is read back in lower case. Any RDF 1.1 consumer downstream has to compare
tags without regard to case. `interop.py` checks character-by-character equality first, then
case-insensitive equality, and `RESULTS.md` says which one held.
