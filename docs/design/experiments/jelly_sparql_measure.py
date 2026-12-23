"""Compare the same ordered solutions as jelly_sparql_measure.cjs."""
import gzip
import io
import sys
from pathlib import Path
from statistics import median
from time import perf_counter

import rdflib
from rdflib.query import Result
from pyjelly.parse.sparql import sparql_frames

rdflib.NORMALIZE_LITERALS = False
directory = Path(sys.argv[1])


def measure(operation):
    times = []
    for _ in range(8):
        start = perf_counter()
        value = operation()
        times.append((perf_counter() - start) * 1000)
    return value, round(median(times[1:]), 2)


def parse(data, fmt):
    result = Result.parse(io.BytesIO(data), format=fmt)
    rows = result.bindings
    if fmt == "jelly":
        assert not result.truncated and not result.error
    return result.vars, rows


variables, expected = parse((directory / "json").read_bytes(), "json")
assert len(expected) == 10000
graph = rdflib.Graph().parse(directory / "selected.nt", format="nt")
assert len(graph) == 10000
result = graph.query("SELECT ?s ?p ?o WHERE { ?s ?p ?o } LIMIT 10000")
# Restore the original scan order outside the timing window.
order = {tuple(row[v] for v in variables): i for i, row in enumerate(expected)}
result.bindings.sort(key=lambda row: order[tuple(row[v] for v in variables)])
assert (result.vars, result.bindings) == (variables, expected)


def check(label, data, fmt):
    decoded, ms = measure(lambda: parse(data, fmt))
    assert decoded == (variables, expected), label
    if fmt == "jelly":
        frames = list(sparql_frames(data))
        print(label, len(frames), "frames,", sum(len(f.prefixes) for f in frames), "prefix entries")
    compressed = gzip.compress(data, compresslevel=6, mtime=0)
    print(label, len(data), "gzip", len(compressed), "decode ms", ms, flush=True)


for fmt in ("jelly", "json"):
    data, ms = measure(lambda: result.serialize(format=fmt))
    print(fmt, "encode ms", ms, flush=True)
    check("Python " + fmt, data, fmt)
for fmt in ("jelly", "json", "tsv"):
    check("JS " + fmt, (directory / fmt).read_bytes(), fmt)
