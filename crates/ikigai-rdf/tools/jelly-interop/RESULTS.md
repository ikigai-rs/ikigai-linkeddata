# Jelly round trips: results

Written by `run.sh` (ledger #5056); do not edit by hand. `README.md` says how to read it.

## Versions

| Component | Version | Hash (SHA-256, or npm's integrity) |
|---|---|---|
| ikigai-rdf | 8aeb2fc9b7b6046d5d0da376633be155e4d78411 (commit), features jelly,rdf-12 |  |
| rustc | rustc 1.100.1 (20ddd0171 2026-11-25) |  |
| python | 3.15.2 darwin |  |
| node | v24.24.0 | a729e07b7a04780eaf657544ab0a6d6c25a64a06f835cbc4caf50d9fe4126e14 |
| npm:@rdfjs/types | 2.0.1 | sha512-uyAzpugX7KekAXAHq26m3JlUIZJOC0uSBhpnefGV5i15bevDyyejoB7I+9MKeUrzXD8OOUI3+4FeV1wwQr5ihA== |
| npm:@types/node | 26.6.12 | sha512-h66s0eBOU3ft10iH445vz5xkINr7pxStqYUwrKDsTPlSFX8cpr95NvPL7//EXRZSWHAS5lhQMp+sRWO5a3teXg== |
| npm:abort-controller | 3.0.0 | sha512-h8lQ8tacZYnR3vNQTgibj+tODHI5/+l06Au2Pcriv/Gmet0eaj4TwWH41sO9wnHDiQsEj19q0drzdWdeAHtweg== |
| npm:base64-js | 1.5.1 | sha512-AKpaYlHn8t4SVbOHCy+b5+KKgvR4vrsD8vbvrbiQJps7fKDTkjkDry6ji0rUJjC0kzbNePLwzxq8iypo41qeWA== |
| npm:buffer | 6.0.3 | sha512-FTiCpNxtwiZZHEZbcbTIcZjERVICn9yq/pDFkTl95/AxzD1naBctN7YO68riM/gLSDY7sdrMby8hofADYuuqOA== |
| npm:event-target-shim | 5.0.1 | sha512-i/2XbnSz/uxRCU6+NdVJgKWDTM427+MqYbkQzD321DuCQJUqOuJKIA0IM2+W2xtYHdKOmZ4dR6fExsd4SXL+WQ== |
| npm:events | 3.3.0 | sha512-mQw+2fkQbALzQ7V0MY0IqdnXNOeTtP4r0lN9z7AAawCXgqea7bDii20AYrIBrFd/Hx0M2Ocz6S111CaFkUcb0Q== |
| npm:ieee754 | 1.2.1 | sha512-dcyqhDvX1C46lXZcVqCpK+FtMRQVdIMN6/Df5js2zouUsqG7I6sFxitIC+7KYK29KdXOLHdu9zL4sFnoVQnqaA== |
| npm:long | 5.3.2 | sha512-mNAgZ1GmyNhD7AuqnTG3/VQ26o760+ZYBPKjPvugO8+nLbYfX6TVpJPseBvopbdY+qpZ/lKUnmEc1LeZYS3QAA== |
| npm:process | 0.11.10 | sha512-cdGef/drWFoydD1JsMzuFf8100nZl+GT+yacc2bEced5f9Rjk4z+WtFUTBu9PhOi9j/jfmBPu0mMEY4wIdAF8A== |
| npm:protobufjs | 8.8.1 | sha512-d9e9179bjXSJdpJ3+R9fP8hzXsnKLyxTjHLG1dUzje8a27pPyXCe6PrcRtgx2rjoM3IZzHd2vAs+6J/BsO1k7Q== |
| npm:rdf-data-factory | 2.1.0 | sha512-q81ZuJvrNLHD4x6qPnNKRKYn1VqYkxZ9zFI8I4JwIfAxlfduNNstmO8i0dRIZemORQDbuVEDoKCo4aOwINmUqQ== |
| npm:rdf-parser-ts | 0.4.0 | sha512-dIsUoxa6ibgaM8aUcjUCDT8tu3Hp++URD47b27D5B1b7ZK2Qb7g0oWUhSSiAsfE8NS+acfKVh34JSaH62so6HQ== |
| npm:rdfjs-jelly | 0.3.0 | sha512-Cw5m9AylQ5o7T4a5knnI0mPUAmLrnmtudsmWuG/YjU5DM/edvG7x+YOae77Ajjps2FBkWzdR3ojZiEjDpHAG9A== |
| npm:readable-stream | 4.8.0 | sha512-2jhTTU3Eilp/2DMT71gbcoqC35eQHasMJH0RHkYxwlxIv3+FR6Y5xAFZIwEGLxKkjZYEFlsiMNIdwUqjK2lLHQ== |
| npm:safe-buffer | 5.2.1 | sha512-rp3So07KcdmmKbGvgaNxQSJr7bGVSVk5S9Eq1F+ppbRo70+YeaDxkw5Dd8NPN+GD6bjnYm2VuPuCXmpuYvmCXQ== |
| npm:string_decoder | 1.4.0 | sha512-r8azg21Y67ckRmeG0hHol5CeDXMs4ZFkFT6eXMO39hX7khvJcopBcYTCeWZ0rQXkMoPh8lVdbjmsOMGL8krxRQ== |
| npm:undici-types | 8.9.0 | sha512-KTDyRTYX8sWmKXAikPHHSyc63CRPETMctyjKFupcC6OBLXT3xsN0e9aF7m+mIXutFWpUXuedtowG7iLOzp0kQg== |

## Inputs

| Corpus | Stream type | Statements | SHA-256 of the JSON lines |
|---|---|---|---|
| triples-20k | triples | 20997 | `666360d87b0c0d144369cfead07bf5b05581f1940b25777d73d1cb55fd7b776f` |
| quads-24k | quads | 25000 | `98c2c8c803c26a5934ea3ba9bdf266e923d84f0ce7e48704d092a35afef9b5f1` |
| rdf12-quads | quads | 2050 | `0e6f90e9bec066a74b75edd9214ae16c9f7bd0b33bbea93cd0f4af3e5f7b02cf` |

## Controls for the comparison

| Control | Expected | Got | Pass |
|---|---|---|---|
| the same dataset | yes | yes | yes |
| every blank node relabeled | yes | yes | yes |
| one statement moved to the default graph | no | no | yes |
| one blank node swapped in one statement | no | no | yes |
| a literal inside a nested triple term changed | no | no | yes |
| a base direction changed | no | no | yes |
| a blank node inside a triple term changed | no | no | yes |

## Round trips

| Corpus | Writer | Reader | Statements read | Isomorphic | Frames match | Frames written / read |
|---|---|---|---|---|---|---|
| triples-20k | rust | pyjelly | 20997 of 20997 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 118 frames (201, …, 33) / 118 frames (201, …, 33) |
| triples-20k | rust | rdfjs | 20997 of 20997 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 118 frames (201, …, 33) / 118 frames (201, …, 33) |
| triples-20k | pyjelly | rust | 20997 of 20997 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 21 frames (1000, …, 997) / 21 frames (1000, …, 997) |
| triples-20k | pyjelly | rdfjs | 20997 of 20997 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 21 frames (1000, …, 997) / 21 frames (1000, …, 997) |
| triples-20k | rdfjs | rust | 20997 of 20997 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 21 frames (1000, …, 997) / 21 frames (1000, …, 997) |
| triples-20k | rdfjs | pyjelly | 20997 of 20997 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 21 frames (1000, …, 997) / 21 frames (1000, …, 997) |
| quads-24k | rust | pyjelly | 25000 of 25000 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 162 frames (201, …, 83) / 162 frames (201, …, 83) |
| quads-24k | rust | rdfjs | 25000 of 25000 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 162 frames (201, …, 83) / 162 frames (201, …, 83) |
| quads-24k | pyjelly | rust | 25000 of 25000 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 25 frames (1000, …, 1000) / 25 frames (1000, …, 1000) |
| quads-24k | pyjelly | rdfjs | 25000 of 25000 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 25 frames (1000, …, 1000) / 25 frames (1000, …, 1000) |
| quads-24k | rdfjs | rust | 25000 of 25000 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 25 frames (1000, …, 1000) / 25 frames (1000, …, 1000) |
| quads-24k | rdfjs | pyjelly | 25000 of 25000 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 25 frames (1000, …, 1000) / 25 frames (1000, …, 1000) |
| rdf12-quads | rust | pyjelly | 2050 of 2050 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 19 frames (133, …, 45) / 19 frames (133, …, 45) |
| rdf12-quads | rust | rdfjs | 2050 of 2050 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 19 frames (133, …, 45) / 19 frames (133, …, 45) |
| rdf12-quads | pyjelly | rust | 2050 of 2050 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 3 frames (1000, 1000, 50) / 3 frames (1000, 1000, 50) |
| rdf12-quads | pyjelly | rdfjs | 2050 of 2050 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 3 frames (1000, 1000, 50) / 3 frames (1000, 1000, 50) |
| rdf12-quads | rdfjs | rust | 2050 of 2050 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 3 frames (1000, 1000, 50) / 3 frames (1000, 1000, 50) |
| rdf12-quads | rdfjs | pyjelly | 2050 of 2050 | yes, with language tags compared case-insensitively (RDF 1.2 Concepts §3.4); not character by character | yes | 3 frames (1000, 1000, 50) / 3 frames (1000, 1000, 50) |

## Cut streams (triples-20k)

| Writer | Reader | Cut | Outcome | Statements read | Detail |
|---|---|---|---|---|---|
| rust | pyjelly | inside frame 2 | refused | 201 | JellyConformanceError: the stream is not valid Jelly-RDF (the input ends 1305 bytes before the message does). Is it cut short? |
| rust | rdfjs | inside frame 2 | refused | 0 | JellyConformanceError: Truncated delimited Jelly message |
| rust | pyjelly | after frame 2 | read as a clean end | 400 | clean |
| rust | rdfjs | after frame 2 | read as a clean end | 400 | clean |
| pyjelly | rust | inside frame 2 | refused | 1000 | invalid argument `jelly`: this is not a valid Jelly-RDF 1.2 stream: it ends inside a frame, 15823 bytes short: it was cut off |
| pyjelly | rdfjs | inside frame 2 | refused | 0 | JellyConformanceError: Truncated delimited Jelly message |
| pyjelly | rust | after frame 2 | read as a clean end | 2000 | AtFrameBoundary |
| pyjelly | rdfjs | after frame 2 | read as a clean end | 2000 | clean |
| rdfjs | rust | inside frame 2 | refused | 1000 | invalid argument `jelly`: this is not a valid Jelly-RDF 1.2 stream: it ends inside a frame, 15826 bytes short: it was cut off |
| rdfjs | pyjelly | inside frame 2 | refused | 1000 | JellyConformanceError: the stream is not valid Jelly-RDF (the input ends 15826 bytes before the message does). Is it cut short? |
| rdfjs | rust | after frame 2 | read as a clean end | 2000 | AtFrameBoundary |
| rdfjs | pyjelly | after frame 2 | read as a clean end | 2000 | clean |

## Forms ikigai-rdf refuses (quads-24k, written by the others)

| Writer | Form | Outcome | Detail |
|---|---|---|---|
| pyjelly | v2 | refused by ikigai-rdf | unsupported: this Jelly stream uses the row layout of Jelly-RDF 1.0 and 1.1 (version tags 1 and 2). Only version tag 3 (Jelly-RDF 1.2, the column layout) is supported: convert the stream with a Jelly 1.2 writer |
| pyjelly | messages | refused by ikigai-rdf | unsupported: this Jelly stream is a MESSAGES stream. Only FLAT streams are supported yet: RDF message boundaries need a message-aware reader, which is not built |
| rdfjs | v2 | refused by ikigai-rdf | unsupported: this Jelly stream uses the row layout of Jelly-RDF 1.0 and 1.1 (version tags 1 and 2). Only version tag 3 (Jelly-RDF 1.2, the column layout) is supported: convert the stream with a Jelly 1.2 writer |
| rdfjs | messages | refused by ikigai-rdf | unsupported: this Jelly stream is a MESSAGES stream. Only FLAT streams are supported yet: RDF message boundaries need a message-aware reader, which is not built |
