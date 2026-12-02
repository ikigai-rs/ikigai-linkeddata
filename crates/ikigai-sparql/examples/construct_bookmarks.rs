//! Times `CONSTRUCT { ?s a cms:Bookmark }` over a synthetic bookmarks graph (ledger #4673).
//!
//! The graph is served by a fixture endpoint as Turtle, as a host's cached source would be, and
//! each timed run issues `urn:sparql:construct` on a fresh kernel, so no answer comes from the
//! representation cache. Run it in release:
//!
//! ```text
//! cargo run --release -p ikigai-sparql --example construct_bookmarks -- 2000 11000
//! ```
//!
//! It prints one line per size: the median, the fastest and the slowest of the warm runs.

use futures::executor::block_on;
use ikigai_core::{
    ArgRef, Capability, EndpointSpace, Exact, Fallback, FnEndpoint, Iri, Kernel, ReprType,
    Representation, Request, Verb,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const GRAPH: &str = "urn:cms:graph:bookmarks";
const QUERY: &str = "PREFIX cms: <urn:cms:vocab:> \
                     CONSTRUCT { ?s a cms:Bookmark } WHERE { ?s a cms:Bookmark }";
const WARMUP: usize = 5;
const RUNS: usize = 31;

/// `n` bookmarks, each with six triples, over 1,000 books.
fn bookmarks(n: usize) -> String {
    let mut ttl = String::from(
        "@prefix cms: <urn:cms:vocab:> .\n@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n",
    );
    for i in 0..n {
        ttl.push_str(&format!(
            "<urn:cms:bookmark:{i}> a cms:Bookmark ; cms:book <urn:cms:book:{book}> ; \
             cms:page {page} ; cms:owner <urn:cms:reader:{reader}> ; \
             cms:created \"2026-11-{day:02}T10:00:00Z\"^^xsd:dateTime ; \
             cms:note \"Bookmark {i}, a note of some length\" .\n",
            book = i % 1000,
            page = i % 400 + 1,
            reader = i % 7,
            day = i % 28 + 1,
        ));
    }
    ttl
}

fn kernel(ttl: Arc<String>) -> Kernel {
    let graphs = EndpointSpace::new().bind(
        Exact::new(GRAPH),
        FnEndpoint::new("bookmarks", move |_| {
            Ok(
                Representation::new(ReprType::new("text/turtle"), ttl.as_bytes().to_vec())
                    .cacheable(),
            )
        }),
    );
    Kernel::new(Arc::new(Fallback::new(vec![
        Arc::new(graphs),
        Arc::new(ikigai_sparql::space()),
    ])))
}

fn construct(ttl: &Arc<String>) -> (Duration, usize) {
    let request = [
        ("query", QUERY),
        ("graph", GRAPH),
        ("as", "application/n-triples"),
    ]
    .iter()
    .fold(
        Request::new(Verb::Source, Iri::parse("urn:sparql:construct").unwrap()),
        |r, (k, v)| r.with_arg(*k, ArgRef::Inline(v.as_bytes().to_vec())),
    );
    let kernel = kernel(ttl.clone());
    let started = Instant::now();
    let answer = block_on(kernel.issue(request, &Capability::root())).unwrap();
    let took = started.elapsed();
    (took, answer.bytes.iter().filter(|b| **b == b'\n').count())
}

fn main() {
    let sizes: Vec<usize> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("a bookmark count"))
        .collect();
    let sizes = if sizes.is_empty() {
        vec![2000, 11000]
    } else {
        sizes
    };
    for n in sizes {
        let ttl = Arc::new(bookmarks(n));
        let mut lines = 0;
        for _ in 0..WARMUP {
            lines = construct(&ttl).1;
        }
        assert_eq!(lines, n, "the answer is one triple per bookmark");
        let mut times: Vec<Duration> = (0..RUNS).map(|_| construct(&ttl).0).collect();
        times.sort();
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        println!(
            "{n} bookmarks: median {:.2} ms, min {:.2} ms, max {:.2} ms ({RUNS} warm runs)",
            ms(times[RUNS / 2]),
            ms(times[0]),
            ms(times[RUNS - 1]),
        );
    }
}
