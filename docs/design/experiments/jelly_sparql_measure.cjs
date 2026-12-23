// Run from a directory containing node_modules with rdfjs-jelly and n3 installed.
// Input: gzip RiverBench flat_10K.nt.gz; SELECT ?s ?p ?o WHERE { ?s ?p ?o } LIMIT 10000.
const fs = require("node:fs");
const zlib = require("node:zlib");
const readline = require("node:readline");
const crypto = require("node:crypto");
const { performance } = require("node:perf_hooks");
const { Parser, Store, Writer } = require("n3");
const { SparqlWriter, SparqlParser } = require("rdfjs-jelly");
const source = fs.readFileSync(process.argv[2]);
console.log(
  "source sha256",
  crypto.createHash("sha256").update(source).digest("hex"),
);
(async () => {
  const lines = [];
  const stream = fs.createReadStream(process.argv[2]).pipe(zlib.createGunzip());
  for await (const line of readline.createInterface({ input: stream })) {
    if (line.startsWith("<") || line.startsWith("_:")) lines.push(line);
    if (lines.length === 150000) {
      stream.destroy();
      break;
    }
  }
  const input = lines.join("\n") + "\n";
  console.log(
    "sample sha256",
    crypto.createHash("sha256").update(input).digest("hex"),
  );
  const store = new Store(new Parser({ format: "N-Triples" }).parse(input));
  const triples = store.getQuads(null, null, null, null).slice(0, 10000);
  const rows = triples.map((q) => ({
    s: q.subject,
    p: q.predicate,
    o: q.object,
  }));
  console.log("graph statements", store.size, "rows", rows.length);
  const names = ["s", "p", "o"];
  function jsonTerm(t) {
    const r = {
      type:
        t.termType === "NamedNode"
          ? "uri"
          : t.termType === "BlankNode"
            ? "bnode"
            : "literal",
      value: t.value,
    };
    if (t.termType === "Literal") {
      if (t.language) r["xml:lang"] = t.language;
      else if (t.datatype.value !== "http://www.w3.org/2001/XMLSchema#string")
        r.datatype = t.datatype.value;
    }
    return r;
  }
  function tsvTerm(t) {
    if (t.termType === "NamedNode") return "<" + t.value + ">";
    if (t.termType === "BlankNode") return "_:" + t.value;
    const value = JSON.stringify(t.value);
    return (
      value +
      (t.language
        ? "@" + t.language
        : t.datatype.value === "http://www.w3.org/2001/XMLSchema#string"
          ? ""
          : "^^<" + t.datatype.value + ">")
    );
  }
  const encoders = {
    jelly: () => {
      const w = new SparqlWriter();
      w.startSelect(names);
      for (const row of rows) w.addBinding(row);
      return Buffer.from(w.end());
    },
    json: () =>
      Buffer.from(
        JSON.stringify({
          head: { vars: names },
          results: {
            bindings: rows.map((r) =>
              Object.fromEntries(names.map((n) => [n, jsonTerm(r[n])])),
            ),
          },
        }),
      ),
    tsv: () =>
      Buffer.from(
        "?s\t?p\t?o\n" +
          rows
            .map((r) => names.map((n) => tsvTerm(r[n])).join("\t"))
            .join("\n") +
          "\n",
      ),
  };
  function measure(operation) {
    const times = [];
    let value;
    for (let i = 0; i < 8; i++) {
      const start = performance.now();
      value = operation();
      if (i) times.push(performance.now() - start);
    }
    return [value, times.sort((a, b) => a - b)[3].toFixed(2)];
  }

  const assert = require("node:assert/strict");
  assert.equal(rows.length, 10000);
  const directory = fs.mkdtempSync("sparql-");
  console.log("Pass this directory to the Python script", directory);
  fs.writeFileSync(
    directory + "/selected.nt",
    new Writer({ format: "N-Triples" }).quadsToString(triples),
  );
  for (const [name, encode] of Object.entries(encoders)) {
    const [output, ms] = measure(encode);
    console.log(name, "bytes", output.length, "median encode ms", ms);
    fs.writeFileSync(directory + "/" + name, output);
    if (name === "jelly") {
      const [results, decodeMs] = measure(() =>
        new SparqlParser().parse(output),
      );
      assert.equal(results.length, 1);
      const [result] = results;
      assert.ok(result.complete && !result.error);
      assert.deepEqual(result.variables, names);
      assert.equal(result.bindings.length, rows.length);
      result.bindings.forEach((binding, i) => {
        for (const n of names) assert.ok(rows[i][n].equals(binding.get(n)));
      });
      console.log("Jelly median decode ms", decodeMs);
    }
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
