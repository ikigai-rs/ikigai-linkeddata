"""Synthetic graph-only Jelly/RDFLib comparison; see jelly.md for environment and limits."""
import gc
import hashlib
import statistics
import time
from rdflib import Graph, Literal, URIRef
import pyjelly.integrations.rdflib  # register the parser and serializer

P = 'https://example.org/'
for label, count in [('feed', 5000), ('large', 50000)]:
    graph = Graph()
    for i in range(count):
        s = URIRef(f'{P}member/{i}')
        graph.add((s, URIRef(P + 'type'), URIRef(P + 'Observation')))
        graph.add((s, URIRef(P + 'time'), Literal(f'2026-12-{1 + i % 28:02}T12:00:00Z')))
        graph.add((s, URIRef(P + 'value'), Literal(str(i % 1000))))
    for fmt in ('jelly', 'nt', 'turtle'):
        data = graph.serialize(format=fmt, encoding='utf-8')
        samples = []
        for _ in range(3):
            gc.collect()
            start = time.perf_counter()
            parsed = Graph().parse(data=data, format=fmt)
            samples.append(time.perf_counter() - start)
            assert len(parsed) == len(graph)
        print(label, len(graph), fmt, len(data), hashlib.sha256(data).hexdigest(), 'seconds', ','.join(f'{t:.3f}' for t in samples), 'median', f'{statistics.median(samples):.3f}', flush=True)
