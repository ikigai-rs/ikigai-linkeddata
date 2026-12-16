"""Compare RDFLib graph encodings; run with PYTHONHASHSEED=0 and pyjelly 0.9.2.

Supply the RiverBench DBpedia Live flat_10K.nt.gz as the sole argument.
The first 150,000 triple lines, ignoring VERSION/MESSAGE markers, form a sample.
"""
import gc
import gzip
import hashlib
import itertools
import statistics
import sys
import time

from google.protobuf.internal.decoder import _DecodeVarint32
from rdflib import Graph, Literal, URIRef
import pyjelly.integrations.rdflib  # register parser and serializer
from pyjelly.jelly.rdf_pb2 import RdfStreamFrame

P = 'https://example.org/'
graph = Graph()
for i in range(5000):
    s = URIRef(f'{P}member/{i}')
    graph.add((s, URIRef(P + 'type'), URIRef(P + 'Observation')))
    graph.add((s, URIRef(P + 'time'), Literal(f'2026-12-{1 + i % 28:02}T12:00:00Z')))
    graph.add((s, URIRef(P + 'value'), Literal(str(i % 1000))))
with gzip.open(sys.argv[1], 'rb') as source:
    sample = b''.join(itertools.islice((line for line in source if line.startswith((b'<', b'_:'))), 150000))
print('real input sample sha256', hashlib.sha256(sample).hexdigest(), flush=True)
real = Graph().parse(data=sample, format='nt')
for label, graph in [('synthetic observations', graph), ('DBpedia Live sample', real)]:
    for fmt in ('jelly', 'nt', 'turtle'):
        data = graph.serialize(format=fmt, encoding='utf-8')
        if fmt == 'jelly':
            length, offset = _DecodeVarint32(data, 0)
            frame = RdfStreamFrame.FromString(data[offset:offset + length])
            assert frame.rows[0].options.version == 3, frame.rows[0].options
        samples = []
        for run in range(8):
            gc.collect()
            start = time.perf_counter()
            parsed = Graph().parse(data=data, format=fmt)
            elapsed = time.perf_counter() - start
            assert len(parsed) == len(graph)
            if run:
                samples.append(elapsed)
        print(label, len(graph), fmt, len(data), hashlib.sha256(data).hexdigest(),
              'seconds', ','.join(f'{t:.3f}' for t in samples),
              'median', f'{statistics.median(samples):.3f}', flush=True)
