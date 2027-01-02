// The rdfjs-jelly side of the Jelly differential round trips (ledger #5056).
// Same command line as the Rust example and the pyjelly side:
//   encode <in.jsonl> <out.jelly> <triples|quads> <message_size>
//   decode <in.jelly> <out.jsonl>
// Prints one JSON object: the statements of each frame, and how the stream ended.
// JELLY_NODE_MODULES names the node_modules that holds the pinned rdfjs-jelly.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const lib = await import(
  pathToFileURL(join(process.env.JELLY_NODE_MODULES, 'rdfjs-jelly/dist/index.mjs')).href
);
const { DataFactory: df, Parser, Writer, PhysicalStreamType, LogicalStreamType, RdfVersion } = lib;
const XSD_STRING = 'http://www.w3.org/2001/XMLSchema#string';

function termFromJson(v) {
  switch (v.t) {
    case 'iri': return df.namedNode(v.v);
    case 'bnode': return df.blankNode(v.v);
    case 'lit':
      if (v.lang) return df.literal(v.v, v.dir ? { language: v.lang, direction: v.dir } : v.lang);
      return df.literal(v.v, df.namedNode(v.dt ?? XSD_STRING));
    case 'triple':
      return df.quad(termFromJson(v.s), termFromJson(v.p), termFromJson(v.o), df.defaultGraph());
    default: throw new Error(`unknown term type ${v.t}`);
  }
}

function termToJson(t) {
  switch (t.termType) {
    case 'NamedNode': return { t: 'iri', v: t.value };
    case 'BlankNode': return { t: 'bnode', v: t.value };
    case 'Literal': {
      const out = { t: 'lit', v: t.value, dt: t.datatype?.value };
      if (t.language) out.lang = t.language;
      if (t.direction) out.dir = t.direction;
      return out;
    }
    case 'Quad': return { t: 'triple', s: termToJson(t.subject), p: termToJson(t.predicate), o: termToJson(t.object) };
    default: throw new Error(`unknown term ${t.termType}`);
  }
}

// Where the frame starting at `at` ends, from its varint length prefix; -1 if the prefix is cut.
function frameEnd(bytes, at) {
  let len = 0;
  for (let i = 0; i < 10 && at + i < bytes.length; i++) {
    const b = bytes[at + i];
    len += (b & 0x7f) * 2 ** (7 * i);
    if ((b & 0x80) === 0) return at + i + 1 + len;
  }
  return -1;
}

// Parse a stream one frame at a time, carrying the decoder state from frame to frame, so each
// frame's statements are counted at the boundary the writer put there.
function framesOf(bytes) {
  const frames = [];
  let state;
  let at = 0;
  while (at < bytes.length) {
    const end = frameEnd(bytes, at);
    if (end < 0 || end > bytes.length) break;
    const parser = new Parser({ delimited: true, ...(state ? { state } : {}) });
    frames.push(parser.parse(bytes.subarray(at, end)).length);
    state = parser.getState() ?? state;
    at = end;
  }
  return frames;
}

function encode(src, dst, physical, messageSize) {
  const quads = readFileSync(src, 'utf8').split('\n').filter(Boolean).map((line) => {
    const [s, p, o, g] = JSON.parse(line);
    return df.quad(termFromJson(s), termFromJson(p), termFromJson(o), g === null ? df.defaultGraph() : termFromJson(g));
  });
  // Jelly-RDF 1.2 FLAT by default; JELLY_VARIANT `v2` and `messages` write the forms
  // ikigai-rdf's codec refuses, to list what it says.
  const variant = process.env.JELLY_VARIANT ?? '';
  const physicalType = physical === 'triples' ? PhysicalStreamType.TRIPLES : PhysicalStreamType.QUADS;
  const writer = new Writer(variant === 'v2'
    ? { physicalType, logicalType: physical === 'triples' ? LogicalStreamType.FLAT_TRIPLES : LogicalStreamType.FLAT_QUADS, messageSize, version: 2 }
    : {
      physicalType,
      streamType: variant === 'messages' ? lib.RdfStreamType.MESSAGES : lib.RdfStreamType.FLAT,
      messageSize,
      rdfVersion: RdfVersion.RDF_1_2,
    });
  // A MESSAGES stream needs a message counter on each statement: one message per frame's worth.
  writer.addQuads(variant === 'messages'
    ? quads.map((quad, i) => ({ quad, messageCounter: Math.floor(i / messageSize) }))
    : quads);
  let output;
  writer.end((err, out) => { if (err) throw err; output = out; });
  writeFileSync(dst, output);
  // The writer does not report where it cut: these are the frames as rdfjs-jelly reads back
  // its own stream, frame by frame.
  return { bytes: output.length, frames: framesOf(output) };
}

function decode(src, dst) {
  const bytes = new Uint8Array(readFileSync(src));
  let quads;
  try {
    quads = new Parser({ delimited: true }).parse(bytes);
  } catch (e) {
    let frames = [];
    try { frames = framesOf(bytes); } catch { /* the refusal above is the result */ }
    return { frames, refused: `${e.name}: ${e.message}` };
  }
  const lines = quads.map((q) => JSON.stringify([
    termToJson(q.subject), termToJson(q.predicate), termToJson(q.object),
    q.graph.termType === 'DefaultGraph' ? null : termToJson(q.graph),
  ]));
  writeFileSync(dst, lines.length ? `${lines.join('\n')}\n` : '');
  return { frames: framesOf(bytes), end: 'clean' };
}

const [cmd, a, b, c, d] = process.argv.slice(2);
let report;
if (cmd === 'encode') report = encode(a, b, c, Number(d));
else if (cmd === 'decode') report = decode(a, b);
else { console.error('usage: encode|decode'); process.exit(2); }
console.log(JSON.stringify(report));
