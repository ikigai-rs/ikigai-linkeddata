#!/usr/bin/env bash
# Jelly differential round trips between ikigai-rdf's codec, pyjelly and rdfjs-jelly (ledger
# #5056). One script does everything: it installs the pinned readers in .work/ beside it (a
# Python virtual environment and a local node_modules, install scripts off, nothing for the
# whole machine), builds the Rust side, runs every direction, and writes RESULTS.md and
# results.json here. See README.md.
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$DIR/../../../.." && pwd)"
WORK="${JELLY_INTEROP_WORK:-$DIR/.work}"
PYTHON="${PYTHON:-python3}"
NODE_VERSION="v24.24.0"
mkdir -p "$WORK"

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# --- Python: pyjelly and its three requirements, every file pinned by hash ---------------------
"$PYTHON" -m venv "$WORK/venv"
"$WORK/venv/bin/python" -I -m pip install --quiet --disable-pip-version-check \
  --require-hashes --only-binary :all: --no-deps \
  --report "$WORK/pip-report.json" -r "$DIR/requirements.txt"

# --- Node: rdfjs-jelly 0.3.0 needs Node 24 or later ---------------------------------------------
if command -v node >/dev/null && [ "$(node --version)" = "$NODE_VERSION" ]; then
  NODE="$(command -v node)"
  NODE_SHA="(the node on PATH)"
else
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) NODE_DIST="darwin-arm64"; EXT="tar.gz"; NODE_SHA="a729e07b7a04780eaf657544ab0a6d6c25a64a06f835cbc4caf50d9fe4126e14" ;;
    Darwin-x86_64) NODE_DIST="darwin-x64"; EXT="tar.gz"; NODE_SHA="584e8ea7a28ae61bd74d550c23883026b6febf7c0def35588a0ff62128875272" ;;
    Linux-x86_64) NODE_DIST="linux-x64"; EXT="tar.xz"; NODE_SHA="e18f625c59096773a08eabc889e41a9b44a265478ca3ad36441b66f8216dde17" ;;
    Linux-aarch64) NODE_DIST="linux-arm64"; EXT="tar.xz"; NODE_SHA="1d72b6c0f94bed300f455af7a57c373b1b899cf6768c51176b336a200db5de31" ;;
    *) echo "run.sh: no pinned Node $NODE_VERSION for $(uname -s)-$(uname -m); put node $NODE_VERSION on PATH" >&2; exit 2 ;;
  esac
  TARBALL="$WORK/node-$NODE_VERSION-$NODE_DIST.$EXT"
  if [ ! -f "$TARBALL" ] || [ "$(sha256 "$TARBALL")" != "$NODE_SHA" ]; then
    curl -fsSL -o "$TARBALL" "https://nodejs.org/dist/$NODE_VERSION/node-$NODE_VERSION-$NODE_DIST.$EXT"
  fi
  if [ "$(sha256 "$TARBALL")" != "$NODE_SHA" ]; then
    echo "run.sh: $TARBALL does not have the pinned SHA-256 $NODE_SHA; not using it" >&2
    exit 2
  fi
  rm -rf "$WORK/node" && mkdir -p "$WORK/node"
  tar -xf "$TARBALL" -C "$WORK/node" --strip-components 1
  NODE="$WORK/node/bin/node"
fi
NPM_CLI="$(dirname "$NODE")/../lib/node_modules/npm/bin/npm-cli.js"
mkdir -p "$WORK/npm"
cp "$DIR/package.json" "$DIR/package-lock.json" "$WORK/npm/"
(cd "$WORK/npm" && PATH="$(dirname "$NODE"):$PATH" "$NODE" "$NPM_CLI" ci --ignore-scripts --no-audit --no-fund --loglevel=error)

# --- Rust: the example over the codec -----------------------------------------------------------
(cd "$ROOT" && cargo build --quiet -p ikigai-rdf --features jelly,rdf-12 --example jelly_interop)
RUST_BIN="$ROOT/target/debug/examples/jelly_interop"

# --- What ran ----------------------------------------------------------------------------------
"$WORK/venv/bin/python" -I - "$WORK/pip-report.json" "$WORK/npm/package-lock.json" > "$WORK/versions.json" <<PY
import json, platform, subprocess, sys
report = json.load(open(sys.argv[1]))
lock = json.load(open(sys.argv[2]))
out = {
    "ikigai-rdf": {"version": "$(cd "$ROOT" && git rev-parse HEAD) (commit), features jelly,rdf-12"},
    "rustc": {"version": "$(rustc --version)"},
    "python": {"version": platform.python_version() + " " + sys.platform},
    "node": {"version": "$("$NODE" --version)", "sha256": "$NODE_SHA"},
}
for item in report["install"]:
    meta = item["metadata"]
    hashes = item["download_info"].get("archive_info", {}).get("hashes", {})
    out["pypi:" + meta["name"]] = {"version": meta["version"], "sha256": hashes.get("sha256", "")}
for path, pkg in sorted(lock["packages"].items()):
    if path:
        out["npm:" + path.removeprefix("node_modules/")] = {"version": pkg["version"], "sha256": pkg.get("integrity", "")}
json.dump(out, sys.stdout, indent=1)
PY

JELLY_INTEROP_WORK_DIR="$WORK/run" JELLY_NODE_MODULES="$WORK/npm/node_modules" "$WORK/venv/bin/python" -I "$DIR/interop.py" "$DIR" "$WORK/versions.json" \
  "rust=$RUST_BIN" \
  "pyjelly=$WORK/venv/bin/python -I $DIR/pyjelly_side.py" \
  "rdfjs=$NODE $DIR/rdfjs_side.mjs"
