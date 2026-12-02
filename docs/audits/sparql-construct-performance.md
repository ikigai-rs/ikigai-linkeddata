# A CONSTRUCT over a bookmarks graph: 0.3.1 against 0.7.0 (ledger #4673)

The ikigai-cms-web move to core 0.5.7 reported that `CONSTRUCT { ?s a cms:Bookmark }` over a
graph of 2,000 bookmarks went from 20.1 ms on ikigai-sparql 0.3.1 to 28.9 ms on 0.7.0, and it
suspected oxigraph's `rdf-12` feature, which ikigai-sparql has turned on since 0.6.0. This
page records what was measured here and what changed because of it.

## Result

- **The slowdown is real.** It came in with ikigai-sparql 0.5.0, which built no `rdf-12`.
- **`rdf-12` does not cause it.** 0.3.1 measures the same with oxigraph's `rdf-12` on or off.
- **The cause is the set union of the sources (ledger #2715, 0.5.0).** Every query over the
  per-query store copies every loaded quad, including the vocabulary's, into the default
  graph, so a triple two sources share is one triple of the union. At 2,000 bookmarks that
  copy cost about 11.5 ms of a 38 ms request. About 4 ms of it read each quad back out of the
  store and decoded it. The other 7.5 ms inserted the copies.
- **0.7.1 removes the read-back.** The copies are now made from the quads the load already
  holds, inserted by reference, so the request is about 8 to 11 percent faster. Answers are
  byte-for-byte the same (see below). The inserts remain, because they make the union a set.

## How it was measured

`crates/ikigai-sparql/examples/construct_bookmarks.rs` serves a synthetic Turtle graph of N
bookmarks (six triples each, over 1,000 books) from a fixture endpoint. Each timed run issues
`urn:sparql:construct` with `as=application/n-triples` on a fresh kernel, so the
representation cache never answers. Each size gets 5 warm-up runs and 31 timed runs, and the
median is reported. Run it with:

```text
cargo run --release -p ikigai-sparql --example construct_bookmarks -- 2000 11000
```

To compare published versions, the same file was built as a standalone package against
`ikigai-sparql = "=X"` from crates.io and the ikigai-core line that version requires. Every
build resolved oxigraph 0.5.13. The machine was an 11th Gen Intel Core i7-11800H on x86_64
Linux, with rustc and Cargo 1.100.1 and release builds. Programs ran one after another,
interleaved, three rounds each. Absolute times differ from cms-web's, which measured its own
data on its own machine, but the ratio is close: 0.7.0 takes about 1.6 times as long as 0.3.1
here and 1.4 times there.

## Measurements

Each cell is the range of a row's medians, one median of 31 warm runs per round. "rdf-12"
means oxigraph's `rdf-12` feature is on in that build. Rows measured in the same session share
a letter. Session A compared 0.3.1, 0.6.1 and 0.7.0. B turned on `rdf-12` under 0.3.1. C
bisected 0.3.1 to 0.6.1. D compared 0.3.1, 0.7.0 and this change.

| ikigai-sparql | rdf-12 | Session, rounds | 2,000 bookmarks | 11,000 bookmarks |
|---|---|---|---|---|
| 0.3.1 | off | B, 3 | 23.0 to 23.7 ms | 128.4 to 129.0 ms |
| 0.3.1 | on (added by the bench) | B, 3 | 23.7 to 24.5 ms | 128.1 to 128.8 ms |
| 0.3.2 | off | C, 2 | 23.2 to 23.6 ms | 128.0 to 128.8 ms |
| 0.3.3 | off | C, 2 | 23.3 to 23.9 ms | 129.4 to 130.7 ms |
| 0.5.0 | off | C, 2 | 36.6 to 36.6 ms | 206.9 to 207.5 ms |
| 0.6.0 | on | C, 2 | 36.5 to 37.0 ms | 209.9 to 211.4 ms |
| 0.6.1 | on | A, 3 | 36.6 to 37.0 ms | 211.6 to 211.8 ms |
| 0.3.1 | off | D, 3 | 23.1 to 23.8 ms | 128.4 to 130.3 ms |
| 0.7.0 | on | D, 3 | 37.3 to 38.4 ms | 212.9 to 213.9 ms |
| 0.7.1 (this change) | on | D, 3 | 33.3 to 34.8 ms | 194.9 to 199.4 ms |

0.7.0 cannot be built without `rdf-12`,
because `src/bindings.rs` uses RDF 1.2's directional language literals. So the `rdf-12`
question was tested from the other side, by turning it on under 0.3.1.

Stage timings for 0.7.0, from temporary instrumentation that was not committed. These are
single warm runs at 2,000 bookmarks, with 27,230 quads after the merge:

| Stage | Time |
|---|---|
| Store with the vocabulary | 2.7 ms |
| Loading the source (parse, relabel, insert) | 18.1 ms |
| `merge_into_default_graph`: reading back and decoding every quad | about 4 ms |
| `merge_into_default_graph`: inserting the default-graph copies | about 7.5 ms |
| Query and N-Triples serialization | 2.3 ms |

At 11,000 bookmarks the load took 100.7 ms, the merge 70.4 ms and the query 13.9 ms.

About 3 ms of the gap between 0.3.3 and 0.7.1 has not been traced to a cause. 0.5.0 also moved
to a newer ikigai-core line, so that part may be in the kernel rather than in this crate.

## Why the answers do not change

Oxigraph's in-memory store lists its quads newest first. A default-graph scan therefore returns
rows in the order the copies were inserted, and that order is part of every answer whose rows
are not sorted. The old merge inserted the copies in the order `Store::iter` returned the
quads: the reverse of insertion order, with each quad at the place it was first inserted. When
no quad was loaded twice, the held quads in reverse are exactly that order, so 0.7.1 inserts
them that way. When some quad was loaded twice (a document that states a triple twice, or two
TriG sources that put the same triple in the same named graph), the store holds fewer quads than
were loaded. In that case 0.7.1 reads the store back exactly as 0.7.0 did.

The evidence:

- Unit tests in `crates/ikigai-sparql/src/lib.rs`, module `default_graph_merge`, build the
  store both ways and assert that it lists the same quads in the same order. One test covers
  distinct quads, with a triple shared by two sources, a blank node and an RDF 1.2 triple term.
  The other covers a quad loaded twice. If the duplicate check is removed, the second test
  fails, which was confirmed by doing it.
- Eight requests (CONSTRUCT, SELECT and DESCRIBE, over one, two or three sources, and over
  the vocabulary alone) gave byte-identical answers from published 0.7.0 and from this change.
- The workspace's test suite passes, including `sparql_union_set.rs` and
  `sparql_determinism.rs`.

## What else could recover the rest

These are proposals and are not part of 0.7.1.

1. **Skip the copy when the query cannot read the default graph.** A query whose every
   pattern sits under `GRAPH`, or that states its own `FROM`, never reads the merged default
   graph. Checking the parsed algebra would save the whole copy for such queries. It would not
   help this CONSTRUCT.
2. **Use oxigraph's union when the sources cannot overlap.** With a single source and no
   triple shared with the vocabulary, a bag union is the same set. But oxigraph's union lists
   named-graph quads newest first, the reverse of the merged default graph's order. Unsorted
   SELECT rows would come back in a different order, which is a change to answers. Not
   recommended without a version that announces the change.
3. **Ask oxigraph for a set union** (draft below). If the union default graph could be asked
   to drop duplicates, the copy would go away entirely.

## Upstream report draft (not filed)

For the hub to decide whether to file it. Nothing has been posted.

- **Repository:** `oxigraph/oxigraph`
- **Title:** Union default graph (`set_default_graph_as_union`) counts a triple once per named graph
- **Body:**

  > With `QueryDataset::set_default_graph_as_union()`, a triple that appears in two named
  > graphs matches twice in the default graph. In oxigraph 0.5.13 (in-memory `Store`), we
  > insert `<urn:ex:s> <urn:ex:s> <urn:ex:s>` into both `<urn:g:a>` and `<urn:g:b>`, call
  > `set_default_graph_as_union()`, and run `SELECT * WHERE { ?s ?p ?o }`. It returns 2 rows.
  > RDF merge is a set union, so we expected 1.
  >
  > To get set semantics today, we copy every named-graph quad into the real default graph
  > before each query. For 13,600 quads that costs about 7.5 ms of inserts in a 34 ms
  > request. Would you accept an option for a deduplicating union default graph, either a flag
  > on `QueryDataset` or a separate method? Or, if the bag behavior is the intended reading of
  > SPARQL 1.1 §13.1, could the documentation say so?

- **Why file it:** the copy is now the largest remaining cost of a query over large `graph=`
  sources, and a set union upstream would remove it.
