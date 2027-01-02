"""Bidirectional differential Jelly round trips (ledger #5056).

ikigai-rdf's codec against pyjelly and rdfjs-jelly: each side writes, the other reads. Datasets
are compared by RDF dataset isomorphism (blank nodes matched by color refinement, never by
label) and frames by the statements each holds; bytes are never compared. Run by `run.sh`,
which pins every side; this file only orchestrates and writes `results.json` and `RESULTS.md`.

  python -I interop.py <out_dir> <versions.json> rust=<cmd> pyjelly=<cmd> rdfjs=<cmd>
"""

import hashlib
import json
import os
import shlex
import subprocess
import sys

XSD = "http://www.w3.org/2001/XMLSchema#"
RDF = "http://www.w3.org/1999/02/22-rdf-syntax-ns#"
EX = "http://example.org/"

# How each side is asked to cut frames: Rust by bytes, the others by statements.
FRAME_SETTING = {"rust": "65536", "pyjelly": "1000", "rdfjs": "1000"}


def iri(v):
    return {"t": "iri", "v": v}


def bnode(v):
    return {"t": "bnode", "v": v}


def lit(v, dt=None, lang=None, d=None):
    out = {"t": "lit", "v": v}
    if dt:
        out["dt"] = dt
    if lang:
        out["lang"] = lang
    if d:
        out["dir"] = d
    return out


def triple(s, p, o):
    return {"t": "triple", "s": s, "p": p, "o": o}


LANGS = ["en", "de", "fr-BE", "zh-Hant-TW", "en-US"]
DATATYPES = [XSD + "integer", XSD + "date", XSD + "boolean", EX + "dt/custom", XSD + "decimal"]
LEXES = {
    XSD + "integer": lambda i: str(i - 5000),
    XSD + "date": lambda i: f"20{i % 100:02d}-0{1 + i % 9}-1{i % 10}",
    XSD + "boolean": lambda i: "true" if i % 2 else "false",
    EX + "dt/custom": lambda i: f"custom value {i}",
    XSD + "decimal": lambda i: f"{i}.{i % 7}",
}
TEXTS = ["plain", 'quote " and \\ backslash', "line\nbreak\ttab", "héllo wörld ✓ 𝄞", ""]


def statement(i, graph):
    """Statement i of the main corpora: every kind of term, deterministically."""
    subj = bnode(f"b{i % 997}") if i % 5 == 0 else iri(f"{EX}s/{i % 3001}")
    pred = iri(f"{EX}p/{i % 37}")
    k = i % 9
    if k == 0:
        obj = iri(f"{EX}o/{i}")
    elif k == 1:
        obj = bnode(f"b{(i * 7) % 997}")
    elif k == 2:
        obj = lit(f"{TEXTS[i % len(TEXTS)]} {i}")
    elif k == 3:
        obj = lit(f"text {i}", lang=LANGS[i % len(LANGS)])
    elif k in (4, 5):
        dt = DATATYPES[i % len(DATATYPES)]
        obj = lit(LEXES[dt](i), dt=dt)
    elif k == 6:
        obj = lit(str(i), dt=XSD + "string")
    elif k == 7:
        obj = iri(f"{EX}long/{'x' * (i % 200)}/{i}")
    else:
        obj = lit(TEXTS[i % len(TEXTS)])
    return [subj, pred, obj, graph]


def anchors(n):
    """One statement per blank node that names it, so color refinement tells them apart."""
    return [[bnode(f"b{j}"), iri(EX + "id"), lit(str(j), dt=XSD + "integer"), None] for j in range(n)]


def corpus_triples():
    return anchors(997) + [statement(i, None) for i in range(20_000)]


def corpus_quads():
    rows = anchors(997)
    for i in range(24_000):
        g = i % 4
        graph = None if g == 0 else iri(f"{EX}g/{i % 11}") if g in (1, 2) else bnode(f"g{i % 3}")
        rows.append(statement(i, graph))
    rows += [[bnode(f"g{j}"), iri(EX + "id"), lit(f"graph {j}"), None] for j in range(3)]
    return rows


def corpus_rdf12():
    rows = anchors(50)
    for i in range(2_000):
        s = iri(f"{EX}s/{i % 101}")
        p = iri(f"{EX}p/{i % 7}")
        k = i % 5
        if k == 0:
            o = triple(iri(f"{EX}a/{i}"), iri(EX + "says"), lit(f"claim {i}", lang="en"))
        elif k == 1:
            o = triple(bnode(f"b{i % 50}"), iri(EX + "q"), triple(iri(f"{EX}x/{i}"), iri(EX + "r"), lit(str(i), dt=XSD + "integer")))
        elif k == 2:
            o = lit(f"نص {i}", lang="ar", d="rtl")
        elif k == 3:
            o = lit(f"text {i}", lang="en-GB", d="ltr")
        else:
            o = lit(f"plain {i}")
        g = None if i % 3 == 0 else iri(f"{EX}g/{i % 4}")
        rows.append([s, p, o, g])
    return rows


CORPORA = {
    "triples-20k": ("triples", corpus_triples),
    "quads-24k": ("quads", corpus_quads),
    "rdf12-quads": ("quads", corpus_rdf12),
}


# ---- comparison ----------------------------------------------------------------------------


def norm_lit(t, fold):
    lang = t.get("lang")
    if lang:
        return ("l", t["v"], None, lang.lower() if fold else lang, t.get("dir"))
    return ("l", t["v"], t.get("dt") or XSD + "string", None, None)


def key(t, colors, fold, me=None):
    kind = t["t"]
    if kind == "iri":
        return ("i", t["v"])
    if kind == "bnode":
        return ("b", "*" if t["v"] == me else colors[t["v"]])
    if kind == "lit":
        return norm_lit(t, fold)
    return ("t", key(t["s"], colors, fold, me), key(t["p"], colors, fold, me), key(t["o"], colors, fold, me))


def bnodes_of(t, out):
    if t is None:
        return
    if t["t"] == "bnode":
        out.add(t["v"])
    elif t["t"] == "triple":
        for part in ("s", "p", "o"):
            bnodes_of(t[part], out)


def skey(row, colors, fold, me=None):
    return tuple(("d",) if t is None else key(t, colors, fold, me) for t in row)


def refine(rows, fold):
    """Color refinement: each blank node's color from the statements it is in, to a fixpoint."""
    occurs = {}
    for row in rows:
        seen = set()
        for t in row:
            bnodes_of(t, seen)
        for b in seen:
            occurs.setdefault(b, []).append(row)
    colors = {b: "" for b in occurs}
    distinct = 1 if colors else 0
    while True:
        new = {}
        for b, rs in occurs.items():
            sig = sorted(repr(skey(r, colors, fold, me=b)) for r in rs)
            new[b] = hashlib.sha256((colors[b] + "|" + "\n".join(sig)).encode()).hexdigest()
        count = len(set(new.values()))
        colors = new
        if count <= distinct:
            return colors, count == len(colors)
        distinct = count


def canonical(rows, fold):
    colors, discrete = refine(rows, fold)
    return sorted(repr(skey(r, colors, fold)) for r in rows), discrete


def compare(expected, got):
    """Isomorphic, isomorphic only with language tags case-folded, or not; and why."""
    out = {"expected_statements": len(expected), "read_statements": len(got)}
    for fold in (False, True):
        a, da = canonical(expected, fold)
        b, db = canonical(got, fold)
        if not (da and db):
            out["isomorphic"] = "undecided (color refinement did not separate every blank node)"
            return out
        if a == b:
            out["isomorphic"] = "yes" if not fold else "yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character"
            return out
    sa, sb = set(a), set(b)
    out["isomorphic"] = "no"
    out["missing_example"] = sorted(sa - sb)[:3]
    out["extra_example"] = sorted(sb - sa)[:3]
    return out


def self_test():
    """Controls for the comparison itself: what must and must not be isomorphic."""
    import copy

    quads, rdf12 = corpus_quads(), corpus_rdf12()
    controls = []

    def control(name, a, b, want):
        got = compare(a, b)["isomorphic"]
        controls.append({"control": name, "expected": want, "got": got, "pass": got.startswith(want)})

    def relabel(t):
        if t is not None and t["t"] == "bnode":
            return bnode("z" + t["v"][::-1])
        return t

    control("the same dataset", quads, copy.deepcopy(quads), "yes")
    control("every blank node relabeled", quads, [[relabel(t) for t in r] for r in quads], "yes")
    moved = copy.deepcopy(quads)
    moved[5000][3] = None
    control("one statement moved to the default graph", quads, moved, "no")
    swapped = copy.deepcopy(quads)
    assert swapped[1002][0] == bnode("b5")  # statement 5 after the 997 anchors
    swapped[1002][0] = bnode("b6")
    control("one blank node swapped in one statement", quads, swapped, "no")
    for name, path, value in (
        ("a literal inside a nested triple term changed", (51, 2, "o", "o", "v"), "changed"),
        ("a base direction changed", (52, 2, "dir"), "ltr"),
        ("a blank node inside a triple term changed", (51, 2, "s"), bnode("b7")),
    ):
        changed = copy.deepcopy(rdf12)
        target = changed
        for step in path[:-1]:
            target = target[step]
        target[path[-1]] = value
        control(name, rdf12, changed, "no")
    return controls


# ---- running -------------------------------------------------------------------------------


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def run(cmd, *args, variant=""):
    full = shlex.split(cmd) + list(args)
    env = dict(os.environ, JELLY_VARIANT=variant)
    p = subprocess.run(full, capture_output=True, text=True, env=env)
    if p.returncode != 0:
        text = (p.stderr.strip() or p.stdout.strip()).splitlines() or ["(no output)"]
        last = [l for l in text if "Error" in l or "error" in l] or text
        return {"error": last[-1].strip()[:500]}
    return json.loads(p.stdout.strip().splitlines()[-1])


def read_rows(path):
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def frame_spans(data):
    spans, at = [], 0
    while at < len(data):
        length, shift, i = 0, 0, at
        while True:
            b = data[i]
            length |= (b & 0x7F) << shift
            shift += 7
            i += 1
            if not b & 0x80:
                break
        spans.append((at, i + length))
        at = i + length
    return spans


def main():
    out_dir, versions_path = sys.argv[1], sys.argv[2]
    sides = dict(a.split("=", 1) for a in sys.argv[3:])
    work = os.environ.get("JELLY_INTEROP_WORK_DIR") or os.path.join(out_dir, ".work", "run")
    os.makedirs(work, exist_ok=True)
    with open(versions_path, encoding="utf-8") as f:
        versions = json.load(f)
    results = {"versions": versions, "inputs": {}, "round_trips": [], "cuts": [],
               "comparison_controls": self_test()}
    if not all(c["pass"] for c in results["comparison_controls"]):
        print("the comparison fails its own controls; see results.json", file=sys.stderr)

    for name, (physical, make) in CORPORA.items():
        rows = make()
        src = os.path.join(work, f"{name}.jsonl")
        with open(src, "w", encoding="utf-8") as f:
            for row in rows:
                f.write(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n")
        results["inputs"][name] = {"statements": len(rows), "physical": physical, "sha256": sha256(src)}
        for writer in sides:
            stream = os.path.join(work, f"{name}.{writer}.jelly")
            wrote = run(sides[writer], "encode", src, stream, physical, FRAME_SETTING[writer])
            for reader in sides:
                if reader == writer:
                    continue
                entry = {"corpus": name, "writer": writer, "reader": reader}
                if "error" in wrote:
                    entry["writer_refused"] = wrote["error"]
                    results["round_trips"].append(entry)
                    continue
                entry["stream_sha256"] = sha256(stream)
                entry["stream_bytes"] = os.path.getsize(stream)
                dst = os.path.join(work, f"{name}.{writer}-to-{reader}.jsonl")
                if os.path.exists(dst):
                    os.remove(dst)
                got = run(sides[reader], "decode", stream, dst)
                entry["frames_written"] = wrote.get("frames")
                entry["frames_read"] = got.get("frames")
                entry["frames_match"] = wrote.get("frames") == got.get("frames")
                if "error" in got or "refused" in got:
                    entry["reader_refused"] = got.get("error") or got.get("refused")
                else:
                    entry.update(compare(rows, read_rows(dst)))
                results["round_trips"].append(entry)

            # Cuts of this writer's stream, inside its second frame and right after it.
            if name != "triples-20k" or "error" in wrote:
                continue
            with open(stream, "rb") as f:
                data = f.read()
            spans = frame_spans(data)
            if len(spans) < 3:
                continue
            start, end = spans[1]
            for where, cut_at in (("inside frame 2", (start + end) // 2), ("after frame 2", end)):
                cut = os.path.join(work, f"cut.{writer}.{where.replace(' ', '-')}.jelly")
                with open(cut, "wb") as f:
                    f.write(data[:cut_at])
                for reader in sides:
                    if reader == writer:
                        continue
                    dst = os.path.join(work, "cut.jsonl")
                    if os.path.exists(dst):
                        os.remove(dst)
                    got = run(sides[reader], "decode", cut, dst)
                    results["cuts"].append({
                        "writer": writer, "reader": reader, "cut": where, "bytes": cut_at,
                        "stream_sha256": sha256(cut),
                        "outcome": "refused" if ("refused" in got or "error" in got) else "read as a clean end",
                        "detail": got.get("refused") or got.get("error") or got.get("end"),
                        "statements_read": len(read_rows(dst)),
                        "frames_read": got.get("frames"),
                    })

    # The forms ikigai-rdf's codec refuses, written by the other two: each a limitation to list.
    results["refused_forms"] = []
    src = os.path.join(work, "quads-24k.jsonl")
    for writer in sides:
        if writer == "rust":
            continue
        for variant in ("v2", "messages"):
            stream = os.path.join(work, f"form.{writer}.{variant}.jelly")
            wrote = run(sides[writer], "encode", src, stream, "quads", FRAME_SETTING[writer],
                        variant=variant)
            entry = {"writer": writer, "form": variant}
            if "error" in wrote:
                entry["outcome"] = "writer refused"
                entry["detail"] = wrote["error"]
            else:
                got = run(sides["rust"], "decode", stream, os.path.join(work, "form.jsonl"))
                entry["outcome"] = "refused by ikigai-rdf" if "refused" in got else "read by ikigai-rdf"
                entry["detail"] = got.get("refused") or got.get("end")
            results["refused_forms"].append(entry)

    with open(os.path.join(out_dir, "results.json"), "w", encoding="utf-8") as f:
        json.dump(results, f, indent=1, ensure_ascii=False, sort_keys=True)
        f.write("\n")
    write_markdown(out_dir, results)
    failed = failures(results, len(sides))
    for line in failed:
        print(f"FAILED: {line}", file=sys.stderr)
    print(f"{len(results['round_trips'])} round trips, {len(failed)} failed checks; see RESULTS.md")
    return 1 if failed else 0


def failures(results, sides):
    """What makes this run a failed gate: a control of the comparison that does not hold, a
    round trip or a cut that did not run, one that differs, or a cut inside a frame that a
    reader takes for a whole stream."""
    pairs = sides * (sides - 1)
    out = [f"control: {c['control']}" for c in results["comparison_controls"] if not c["pass"]]
    for what, want in (("round_trips", len(CORPORA) * pairs), ("cuts", 2 * pairs)):
        if len(results[what]) != want:
            out.append(f"{what}: {len(results[what])} ran, {want} expected")
    for r in results["round_trips"]:
        if not str(r.get("isomorphic", "")).startswith("yes") or not r.get("frames_match"):
            out.append(f"{r['corpus']}, written by {r['writer']}, read by {r['reader']}")
    for c in results["cuts"]:
        if c["cut"] == "inside frame 2" and c["outcome"] != "refused":
            out.append(f"cut inside a frame, written by {c['writer']}, read by {c['reader']}")
    return out


def write_markdown(out_dir, results):
    lines = ["# Jelly round trips: results", "",
             "Written by `run.sh` (ledger #5056); do not edit by hand. `README.md` says how to read it.", "",
             "## Versions", "", "| Component | Version | Hash (SHA-256, or npm's integrity) |", "|---|---|---|"]
    for comp, v in results["versions"].items():
        lines.append(f"| {comp} | {v.get('version', '')} | {v.get('sha256', '')} |")
    lines += ["", "## Inputs", "", "| Corpus | Stream type | Statements | SHA-256 of the JSON lines |", "|---|---|---|---|"]
    for name, v in results["inputs"].items():
        lines.append(f"| {name} | {v['physical']} | {v['statements']} | `{v['sha256']}` |")
    lines += ["", "## Controls for the comparison", "", "| Control | Expected | Got | Pass |", "|---|---|---|---|"]
    for c in results["comparison_controls"]:
        lines.append(f"| {c['control']} | {c['expected']} | {esc(c['got'])} | {'yes' if c['pass'] else 'NO'} |")
    lines += ["", "## Round trips", "",
              "| Corpus | Writer | Reader | Statements read | Isomorphic | Frames match | Frames written / read |",
              "|---|---|---|---|---|---|---|"]
    for r in results["round_trips"]:
        if "writer_refused" in r:
            lines.append(f"| {r['corpus']} | {r['writer']} | {r['reader']} | none | writer refused: {esc(r['writer_refused'])} | no | |")
            continue
        iso = r.get("isomorphic") or f"reader refused: {esc(r.get('reader_refused', ''))}"
        fw, fr = r.get("frames_written") or [], r.get("frames_read") or []
        lines.append(
            f"| {r['corpus']} | {r['writer']} | {r['reader']} | {r.get('read_statements', 0)} of "
            f"{r.get('expected_statements', '?')} | {esc(iso)} | {'yes' if r['frames_match'] else 'no'} | "
            f"{len(fw)} frames {summary(fw)} / {len(fr)} frames {summary(fr)} |")
    lines += ["", "## Cut streams (triples-20k)", "",
              "| Writer | Reader | Cut | Outcome | Statements read | Detail |", "|---|---|---|---|---|---|"]
    for c in results["cuts"]:
        lines.append(f"| {c['writer']} | {c['reader']} | {c['cut']} | {c['outcome']} | {c['statements_read']} | {esc(str(c['detail']))} |")
    lines += ["", "## Forms ikigai-rdf refuses (quads-24k, written by the others)", "",
              "| Writer | Form | Outcome | Detail |", "|---|---|---|---|"]
    for r in results["refused_forms"]:
        lines.append(f"| {r['writer']} | {r['form']} | {r['outcome']} | {esc(str(r['detail']))} |")
    lines.append("")
    with open(os.path.join(out_dir, "RESULTS.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines))


def summary(frames):
    if not frames:
        return ""
    return f"({frames[0]}, …, {frames[-1]})" if len(frames) > 3 else "(" + ", ".join(map(str, frames)) + ")"


def esc(s):
    return s.replace("|", "\\|").replace("\n", " ")[:300]


if __name__ == "__main__":
    sys.exit(main())
