"""The pyjelly side of the Jelly differential round trips (ledger #5056).

Same command line as the Rust example and the Node side:
  encode <in.jsonl> <out.jelly> <triples|quads> <frame_rows>
  decode <in.jelly> <out.jsonl>
Prints one JSON object: the statements of each frame, and how the stream ended.
Uses pyjelly's generic integration, which carries RDF 1.2 triple terms and
directional strings (its rdflib integration refuses both).
"""

import io
import json
import os
import sys

from pyjelly import jelly
from pyjelly.integrations.generic.generic_sink import (
    IRI,
    BlankNode,
    DefaultGraph,
    Literal,
    Quad,
    Triple,
)
from pyjelly.integrations.generic.parse import parse_jelly_flat
from pyjelly.integrations.generic.serialize import flat_stream_to_frames
from pyjelly.options import StreamParameters
from pyjelly.parse.ioutils import get_options_and_frames
from pyjelly.serialize.ioutils import write_delimited
from pyjelly.serialize.streams import SerializerOptions

XSD_STRING = "http://www.w3.org/2001/XMLSchema#string"


def term_from_json(v):
    t = v["t"]
    if t == "iri":
        return IRI(v["v"])
    if t == "bnode":
        return BlankNode(v["v"])
    if t == "lit":
        if v.get("lang"):
            return Literal(v["v"], langtag=v["lang"], direction=v.get("dir"))
        dt = v.get("dt")
        return Literal(v["v"], datatype=None if dt in (None, XSD_STRING) else dt)
    if t == "triple":
        return Triple(term_from_json(v["s"]), term_from_json(v["p"]), term_from_json(v["o"]))
    raise ValueError(f"unknown term type {t}")


def term_to_json(term):
    if isinstance(term, IRI):
        return {"t": "iri", "v": term.iri}
    if isinstance(term, BlankNode):
        return {"t": "bnode", "v": term.identifier}
    if isinstance(term, Literal):
        out = {"t": "lit", "v": term.lex}
        if term.datatype:
            out["dt"] = term.datatype
        if term.langtag:
            out["lang"] = term.langtag
        if term.direction:
            out["dir"] = term.direction
        return out
    if isinstance(term, Triple):
        return {"t": "triple", "s": term_to_json(term.s), "p": term_to_json(term.p), "o": term_to_json(term.o)}
    raise ValueError(f"unknown term {term!r}")


def params_for(variant):
    """The stream parameters: Jelly-RDF 1.2 FLAT by default; `v2` and `messages` write the forms
    ikigai-rdf's codec refuses, to list what it says."""
    if variant == "v2":
        return StreamParameters(version=2)
    if variant == "messages":
        return StreamParameters(
            rdf_version=jelly.RDF_VERSION_1_2, stream_type=jelly.RDF_STREAM_TYPE_MESSAGES
        )
    return StreamParameters(rdf_version=jelly.RDF_VERSION_1_2)


def encode(src, dst, physical, frame_rows):
    def statements():
        with open(src, encoding="utf-8") as f:
            for line in f:
                s, p, o, g = json.loads(line)
                if physical == "triples":
                    yield Triple(term_from_json(s), term_from_json(p), term_from_json(o))
                else:
                    yield Quad(
                        term_from_json(s),
                        term_from_json(p),
                        term_from_json(o),
                        DefaultGraph if g is None else term_from_json(g),
                    )

    logical = (
        jelly.LOGICAL_STREAM_TYPE_FLAT_TRIPLES
        if physical == "triples"
        else jelly.LOGICAL_STREAM_TYPE_FLAT_QUADS
    )
    options = SerializerOptions(
        frame_size=frame_rows,
        logical_type=logical,
        params=params_for(os.environ.get("JELLY_VARIANT", "")),
    )
    frames = []
    with open(dst, "wb") as out:
        for frame in flat_stream_to_frames(statements(), options):
            frames.append(frame.columns.row_count or len(frame.rows))
            write_delimited(frame, out)
    return {"frames": frames}


def decode(src, dst):
    with open(src, "rb") as f:
        data = f.read()
    counts = []
    try:
        options, frames = get_options_and_frames(io.BytesIO(data))

        def counted():
            for frame in frames:
                counts.append(0)
                yield frame

        with open(dst, "w", encoding="utf-8") as out:
            for st in parse_jelly_flat(io.BytesIO(data), frames=counted(), options=options):
                if isinstance(st, Quad):
                    g = None if st.g is DefaultGraph else term_to_json(st.g)
                    row = [term_to_json(st.s), term_to_json(st.p), term_to_json(st.o), g]
                elif isinstance(st, Triple):
                    row = [term_to_json(st.s), term_to_json(st.p), term_to_json(st.o), None]
                else:
                    continue  # a namespace declaration
                counts[-1] += 1
                out.write(json.dumps(row, ensure_ascii=False) + "\n")
    except Exception as e:  # noqa: BLE001 - every refusal is a result to record
        return {"frames": counts, "refused": f"{type(e).__name__}: {e}"}
    return {"frames": counts, "end": "clean"}


def main():
    cmd = sys.argv[1]
    if cmd == "encode":
        report = encode(sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5]))
    elif cmd == "decode":
        report = decode(sys.argv[2], sys.argv[3])
    else:
        raise SystemExit("usage: encode|decode")
    print(json.dumps(report))


if __name__ == "__main__":
    main()
