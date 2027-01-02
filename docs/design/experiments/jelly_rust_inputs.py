"""Prepare the two inputs for the Rust Jelly measurement, without third-party packages.

Usage: python3 jelly_rust_inputs.py flat_10K.nt.gz OUTPUT_DIRECTORY
"""
import gzip
import hashlib
import itertools
import pathlib
import sys

source, destination = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
destination.mkdir(parents=True, exist_ok=True)
with gzip.open(source, "rb") as feed:
    real = b"".join(itertools.islice((line for line in feed if line.startswith((b"<", b"_:"))), 150_000))
(destination / "real-input.nt").write_bytes(real)
with (destination / "synthetic-input.nt").open("w", encoding="utf-8", newline="\n") as out:
    for i in range(5_000):
        subject = f"https://example.org/member/{i}"
        out.write(f'<{subject}> <https://example.org/type> <https://example.org/Observation> .\n')
        out.write(f'<{subject}> <https://example.org/time> "2026-12-{1 + i % 28:02}T12:00:00Z" .\n')
        out.write(f'<{subject}> <https://example.org/value> "{i % 1000}" .\n')
for name in ("real-input.nt", "synthetic-input.nt"):
    print(name, hashlib.sha256((destination / name).read_bytes()).hexdigest())
