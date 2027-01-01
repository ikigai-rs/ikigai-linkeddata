# N3 reasoning with checkable proofs, beside ikigai-reason

A design spike (ledger #5029, from the evaluation of the KNoWS group's projects, ledger #5025).
It answers the five questions in the item, then lists resources, build items, deferrals and
decisions. Every claim about eyeron cites the source it was read from. `$E` is the eyeron 0.9.4
crate as published on crates.io (`eyeron-0.9.4.crate`, SHA-256
`c5bc024523eaaa79539f75c5ccf183f8bce5797e2547a1c328703d03540a6d29`, published 2026-12-13).
Claims about upstream activity were read through the GitHub API on 2026-12-16. Nothing was
posted upstream.

**The verdict, up front: build it as a small, separate space `urn:reason:n3:*` in
ikigai-reason, behind a feature, pinned to eyeron `=0.9.4`. Run only host-bound rule sets,
never rule text from a request, and read every graph as RDF data, never as N3. Treat eyeron's C1-C10 contract as frozen at 0.9.4, because
upstream has moved to a different proof format.**

## What was reproduced

The item claims that ikigai-reason cannot give a derived answer a proof someone else can check.
That holds. `urn:reason:closure` and `urn:reason:inferred` answer Turtle with comment lines that
"identify the merged answer, not per-triple provenance: entailments may depend on several graphs"
(`crates/ikigai-reason/README.md`; `crates/ikigai-reason/src/lib.rs:172-185`). `reasonable` is
called as `reason()` then `view_output()` (`src/lib.rs:336-376`). It returns no derivation, and
a successful answer "is not a consistency verdict" (README).

The claims about eyeron were reproduced before this note relied on them. The prototype in this
pull request (`crates/ikigai-reason/tests/n3/prototype.rs`) and its tests
(`crates/ikigai-reason/tests/n3_spike.rs`) run in the workspace's default CI test job. eyeron is
a dev-dependency, so nothing reaches the published crate. Two of the
item's claims needed correcting:

- **"The proof contract may be the durable asset"**: only as the text pinned at 0.9.4. eyemind,
  where new development goes, writes a different proof format with no C1-C10 conditions (Q4).
- **"It stops on `=> false` contradictions"**: yes, but its run budgets do not bound time.
  A 54 KB input ran for 8 to 10 s and reported `Complete` with no budget reached (Q3).

## Q1. Proof as a face

**Yes, with two qualifications. A proof is a sibling resource, not an `as=` face. And "checked"
means that a separate checking pass of the same crate accepted the proof against the sources
this kernel read. It does not mean a second implementation agreed.**

- **What eyeron gives.** A complete run can write a proof (`proof_to_n3`). The proof is N3 in
  the `pe:` vocabulary: claims, then one step per conclusion with `pe:rule N`, `pe:binding` and
  `pe:uses` premises, or `pe:fact "label"` for a source assertion ($E `SPEC.md` §9.8).
  `check_proof_document` re-performs the recorded steps against the source `Document` without
  calling the reasoner, under ten conditions ($E `SPEC.md` §9.2, §9.4). The report is N3 with
  a `pe:Check` resource carrying the verdict and every condition's counts (§9.9). The
  prototype's `derived_answer_carries_a_proof_that_checks` asserts all ten condition IDs and
  the verdict `checked`.
- **A forged proof fails.** `a_forged_claim_is_invalid` (a claim swapped for one the source does
  not support) and `scoped_negation_is_settled_and_a_forged_one_fails` (a negation claimed for a
  document the graph says is retracted: C6 and C9 are among the failed conditions) pin this.
- **Why a sibling resource and not a face.** A face is the same information in another syntax.
  A proof says more than the answer: it quotes every premise triple it used. It also costs
  more: for a 60-fact cross product, 3,600 derived triples gave a 927,545-byte proof, 257 bytes
  per derived triple (`examples/n3_bounds.rs`, "proof size" line). So `urn:reason:n3:proof` takes the same arguments as
  `urn:reason:n3:answer`, and `urn:reason:n3:check` reads a proof and the same sources.
- **Every premise through the kernel, under the caller's capability.** The sources are
  `graph=` IRIs resolved with `inv.source`, or through `urn:http:get` for HTTP(S), exactly as
  `resolve_graph` does today (`src/lib.rs:222-237`). The rule set is one more source,
  `rule=`, and the only one read as N3: a graph source is data, read as RDF (Q2). The checker gets the source text this invocation read, never text the proof
  supplies. A caller who cannot read a premise graph cannot obtain the answer, the proof or the
  check: the read is `Denied` before eyeron runs. That is required, not just tidy, because
  **a proof discloses its premises**: `pe:uses { :alice :memberOf :team . }` is the premise
  itself. The cache key stays `(request id, capability fingerprint)`.
- **Independent, honestly.** The checker is eyeron's own `proof_check_n3`, a separate pass from
  the prover ($E `src/lib.rs:15-18`; `SPEC.md` §9.2: "Generation and checking are separate
  stages"). Anyone holding the same sources can run it again: the proof is data, the contract
  is published, and the crate is MIT-licensed. It is not an independent *implementation*. No
  second checker for `pe:` proofs exists (Q4). A checked proof also establishes only that the
  claims follow from the sources under the listed obligations. It does not establish that the
  sources are true or that the answer is complete ($E `SPEC.md` §9.2, §11).

### The dependency set, and what cuts it

**The answer, the proof and the check each depend on: every `graph=` source, the `rule=`
resource, the `at=` instant, and the pinned engine. They do not depend on the subset of facts
the proof cites.**

- **The proof cannot say which graph a premise came from.** `pe:fact "label"` carries the
  label given at parse time, but the checker resolves a source fact against the *merged*
  sources and does not compare labels. eyeron documents this: the checker "does not
  authenticate the sources, their authors, or fact labels" ($E `SPEC.md` §11).
  `source_labels_are_not_evidence` confirms it: it relabels a premise as
  `urn:test:graph:name:elsewhere`, and the proof still checks. So a proof establishes "follows
  from the union of these sources". ikigai binds the union: the kernel already records each
  source read as a dependency of the invocation, and the check report names every source IRI
  (`pe:source`).
- **Negation makes the full set necessary, not just safe.** A rule using `log:notIncludes`,
  `log:collectAllIn` or `log:forAllIn` over the current graph reads all of it ($E `SPEC.md` §3,
  §9.6). *Adding* a triple to any source can remove an answer. Per-premise cutting would be
  unsound for these answers. For purely positive answers it would be sound, but the kernel cuts
  per resource read, so it could not express the finer set anyway.
- **What cuts it.** A cut of any source read or of the rule resource read recomputes
  the answer, the proof and the check together. `a_proof_stops_checking_when_a_premise_leaves_its_source`
  shows why the check must be recomputed and not reused: the old proof, checked against the
  edited graph, fails C1. An uncacheable source makes all three uncacheable, as in
  ikigai-reason. An engine upgrade is a rebind, and the host restarts.
- **The clock is an argument.** `time:localTime` reads the wall clock unless
  `ReasonerOptions::now` pins it ($E `src/reasoner.rs:952-956`). The prototype always pins it
  (`external_reads_derive_nothing_and_the_clock_is_pinned`), and the resource takes `at=`.
  Without `at=`, a rule set that uses `time:localTime` is refused rather than given the wall
  clock. Any clock read stays a trusted obligation in the check (`checked with obligations`).

## Q2. Resources

**`urn:reason:n3:*` beside `urn:reason:*`. Names are singular and type first, and every level is
keyed (the convention core's role-templates note records as "keyed partitions":
`urn:role:name:{name}:version:{n}`).**

| Resource | Verb | Arguments | Answer |
| --- | --- | --- | --- |
| `urn:reason:n3:rule:name:{name}` | Source | none | The host's N3 rule set, `text/n3`. Bound by the host (a file module, a store), never by a request. |
| `urn:reason:n3:answer` | Source, Meta | `rule=` (one `urn:reason:n3:rule:` IRI), `graph=` (IRIs, as `urn:reason:closure` takes), `at=` (optional instant), bounds that can only lower | The derived triples, `text/n3`; RDF faces through `urn:rdf:transrept` when the answer has no graph terms, refused otherwise. |
| `urn:reason:n3:proof` | Source, Meta | the same as the answer | The `pe:` proof, `text/n3`. |
| `urn:reason:n3:check` | Source, Meta | `proof=` (by default only the `urn:reason:n3:proof` IRI with the same arguments; any IRI or inline text only where the host sets `accept_caller_proofs`, Q3), `rule=`, `graph=`, `at=` | The `pe:Check` report, `text/n3`. `pe:invalid` is an answer, not an error, but only a host that accepts caller proofs can give it. |

- **Rules as resources, and compilation as transreption.** A rule set is a resource like any
  graph, so an edit cuts the reads that depend on it, and every answer, proof and check that
  read it recomputes.
  Compiling it (`parse_n3`, then `PreparedReasoner::new`, used as in $E
  `src/lib.rs:115-143`) produces an
  in-memory program, not bytes. A `Representation` cannot hold it, so the kernel cache cannot
  either. The space therefore keeps a small memo keyed by the SHA-256 of the rule text. It is
  content-addressed, so it cannot go stale. Correctness comes from the recorded read of the
  rule resource, not from the memo. The memo is process-wide, so it is bounded: at most
  `max_compiled_rules` entries (default 16, host-set), evicting the least recently used. A
  miss recompiles; it never refuses. Rule sets are host-bound, so 16 covers a host's rules. Exposing the compiled program as a resource (`urn:reason:n3:program:digest:{hex}`)
  is deferred (D3).
- **Why `rule=` names a resource and is never inline text.** See Q3: rule text is a program,
  and eyeron's budgets do not bound its time.
- **A graph source is data only.** eyeron's parser puts any `{ } => { }`, `<=`, `=> false` or
  `{ } log:query { }` it meets into the program, whatever source it came from ($E
  `src/parser.rs:703-730`), and `Document::merge` extends the merged `rules` ($E
  `src/ast.rs:498`). Parsed as N3, a graph's author would supply the program, and decision 3
  would not hold. So every `graph=` source is parsed as RDF (Turtle and the other syntaxes
  `urn:reason:closure` reads), never as N3, and handed to eyeron as N-Triples, which cannot
  carry a formula. A source that carries a rule, a backward rule, a fuse or a query is not
  RDF and is refused with `InvalidArgument` on `graph`. The prototype takes rules and graphs as
  separate arguments and pins this (`a_graph_is_data_and_never_carries_rules`, one case each,
  in `prove` and in `check`).
- **`at=`** is an `xsd:dateTime`. It is part of the request, so it is part of the cache key.
- **Blank nodes: the answer and the report are skolemized, the proof is not.** ikigai graphs
  are skolemized. eyeron's report is `[] a pe:Check` with `pe:condition [ … ]` ($E `SPEC.md`
  §9.9), and the answer can hold existential blank nodes. Both are skolemized with the
  scheme `urn:reason:closure` uses (`skolemize`, `src/lib.rs:298`). That function keys a
  scope by a SHA-256 of three parts, a source IRI, a media type and the content, and names
  each blank node `urn:ikigai:reason:blank:{digest}:{label}`. For an N3 answer or report the
  three parts are the resource's own request IRI with its arguments, `text/n3`, and the N3
  bytes eyeron wrote. One change from `skolemize`: the label is eyeron's own blank label, not
  a parser-order relabeling. eyeron writes an existential witness with the same label in the
  answer and in the proof, and the same label on every run over the same sources
  (`an_existential_witness_has_one_label_in_the_answer_and_the_proof`: `_:b_f66002a4ae0b4d20`
  in both). So a reader matches a skolem IRI in the answer to the proof's witness by its last
  segment, `b_f66002a4ae0b4d20`, within the answer and proof of the same `rule=`, `graph=` and
  `at=`. The digest scopes the name to that answer; the label ties it to the proof. The proof is
  the exception: it is served as the bytes eyeron wrote. It carries
  `pe:binding [ … ]` nodes (§9.8) and existential witnesses, and C8 requires that each
  witness is a fresh blank node, so a skolemized proof would no longer be the proof the
  checker reads. Whether a proof with skolemized `pe:binding` nodes (but blank witnesses)
  still checks was not tested; B6 tests it before anything relies on it. A consumer that
  stores the proof stores it as N3 text, not as triples in a skolemized graph.
- **Not bound:** `urn:reason:n3:contract`. The pinned version and the condition list belong in
  each resource's `describe()` summary, and the check report already lists C1-C10 by ID and name.

## Q3. Fit and bounds

**It fits inside a module: no ambient file, network or process access. Its budgets bound
operations, not time, so only host-bound rule sets run, data is bounded before the run, and
the answer is counted after it.**

### No ambient authority

| What | Finding | Source |
| --- | --- | --- |
| HTTP client | Only under the `cli` feature (`ureq`); the prototype uses `default-features = false` | $E `Cargo.toml.orig` ("Only the binaries fetch URLs; the library does no I/O") |
| Files, processes, environment | None outside `src/main.rs` and `src/w3c_rdf.rs` (binaries behind `cli`) | `grep` for `std::fs`, `std::net`, `std::process`, `std::env` over $E `src/` |
| `log:content`, `log:semantics` | Stubs: they answer only `…/HELLO` test IRIs and derive nothing else | $E `src/reasoner.rs:5075-5122`; test `external_reads_derive_nothing_and_the_clock_is_pinned` |
| Clock | `SystemTime::now()` natively and JS `Date.now()` on wasm32, unless `now` is pinned. On wasm32 the `Date.now` import is linked whether or not `now` is pinned, and `src/wasm.rs` exports its bindings whatever features are set, so the module needs a wasm-bindgen JavaScript host. **It will not run on ikigai-runtime's non-JavaScript wasm tiers**, only natively and in a browser or Node host | $E `src/reasoner.rs:12-20`, `6700-6724`, `952-956`; `src/wasm.rs` |
| Nesting | Terms nested more than 64 levels deep are a parse error, so neither a source nor a proof can outgrow the stack while parsing; derived terms are held to the same bound | $E `src/parser.rs:17` (`MAX_TERM_NESTING_DEPTH`), `src/parser.rs:1052` (the check in `parse_term`) |
| Threads | None in the library outside `#[cfg(test)]` | $E `src/reasoner.rs:26-29` |
| wasm32 | Builds for `wasm32-unknown-unknown`: a release build of a scratch crate depending on `eyeron = "=0.9.4"` with no default features, and `cargo clippy --lib --target wasm32-unknown-unknown -D warnings` over this workspace with eyeron as an optional dependency, both run by the worker on 2026-12-16 with rustc 1.100.1. CI does not repeat this yet (B7). ⚠ On wasm32 the crate always compiles its own `#[wasm_bindgen]` exports (`reason`, `version`, `EyeronSession`, …) into the final module, whatever features are set. A host's own exports of the same names were not tested. | $E `src/lib.rs:23-24`, `src/wasm.rs:12-114` |

### Bounding a run

Our rule for request input, as `ikigai-sparql` (`src/budget.rs`, "Who sets the budget") and
ikigai-reason (`src/lib.rs:30-39`, the `Limits` doc) apply it: **the host sets the ceiling, a request can only
lower it, a bound refuses and never truncates, and anything that cannot be interrupted is
bounded before it starts.**

eyeron's budgets ($E `SPEC.md` §6.4; `src/reasoner.rs:925-982`):

| Budget | Default | What it bounds |
| --- | --- | --- |
| `max_iterations` | 1,000,000 | Forward passes plus agenda steps. Not a closure-size cap (§6.4) |
| `max_match_steps` | 200,000 | Steps in *one* premise search |
| `max_backward_depth` | 32 | Backward-rule recursion depth |
| `max_backward_solutions_per_goal` | 1,024 | Retained substitutions per backward goal |
| `max_term_bytes` | 16 MiB | Term text in one derived fact |
| term nesting | 64 levels | Parse error on input, `TermDepth` on derived terms |
| proof-check search steps | 200,000 per search, fixed (`SearchBudget::for_proof`, `DEFAULT_MAX_MATCH_STEPS`) | C9's searches. Exhaustion leaves an obligation (`pe:trusted`), it does not fail the check: `checked with obligations`, never `checked` ($E `src/reasoner.rs:96-101`, `SPEC.md` §9.6.1, §9.9) |

What they do not bound, measured with `examples/n3_bounds.rs` (release build, 11th Gen Intel
Core i7-11800H, rustc 1.100.1, 2026-12-16; a test build ran on the same machine during the run):

| Shape | Input | Result |
| --- | --- | --- |
| `{ ?a :p ?b . ?c :p ?d } => { ?a :q ?d }`, 1,000 facts, `max_iterations` 10,000 | 16.8 KB | `Incomplete` (iteration limit) after deriving 1,000,000 triples, 2.9 s |
| `{ ?a :p ?b . ?c :p ?d . ?e :p ?f . ?a :never ?f } => {…}`, 1,000 facts | 16.8 KB | `Complete`, no budget reached, 0.9 s |
| the same, 2,000 facts | 35.8 KB | `Complete`, no budget reached, 3.8 s |
| the same, 3,000 facts | 54.8 KB | `Complete`, no budget reached, 8.4 s (10.2 s in an earlier scratch run) |

There is no cancellation token and no deadline, so a run cannot be stopped from outside on
wasm, where there is no second thread. A run's time is a function of the rules' shape times the
data's size. The design therefore bounds both:

1. **Rules come from the host only.** `rule=` must name a `urn:reason:n3:rule:` resource. Inline
   rule text, or a rule IRI outside that prefix, is `InvalidArgument` on `rule`. A rule set is a
   reviewed program, not request input. That is the same reason ikigai-sparql bounds the shape
   of a query's algebra (`MAX_JOIN_OPERANDS`, `MAX_ALGEBRA_NODES`), except that here the shape is
   fixed by whoever binds the rule.
   A graph source cannot widen this: it is parsed as RDF, and one that carries a rule, a fuse
   or a query is refused on `graph` (Q2).
2. **Data is bounded before the run.** `max_input_bytes` before parsing (the prototype), then
   `max_input_triples` after parsing, with a default of 1,000 as in ikigai-reason.
3. **eyeron's own budgets** are passed through, at host ceilings well below its defaults. The
   prototype uses `max_iterations` 100,000.
4. **The answer is counted after the run:** `max_derived_triples` (prototype default 10,000) and
   `max_proof_bytes`, sized from it: 512 bytes per derived triple, so 5,120,000 bytes by
   default. 512 is a tunable default, not a guarantee. It is twice the 257 bytes measured for a
   two-premise rule over short names, and most of eyeron's packaged example proofs exceed 512
   bytes per rule step, so a host whose rules are wider or whose names are longer raises it.
   `the_proof_bound_follows_the_answer_bound` shows only that this answer (900 triples, a proof
   over 64 KiB) is not refused for its proof.
   As in ikigai-reason, this limits the answer, not peak memory.
5. **Off the request path for untrusted data,** until eyeron can be stopped inside its loop:
   the same advice ikigai-reason's README gives for `reasonable`.
6. **A caller's proof is refused unless the host accepts it.** Checking does not call the reasoner,
   but it is not cheap. To settle a negation, C9's closure step matches every forward rule's
   premise against the facts the proof's certificate lists ($E `SPEC.md` §9.6.1 step 2): the
   empty-join shape, on facts the caller chose. Those searches run under
   `SearchBudget::for_proof` ($E `src/reasoner.rs:96-101`), whose step limit is
   `DEFAULT_MAX_MATCH_STEPS` (200,000), per search, not per check. Running out does not fail
   the check: a test the checker cannot decide within its budget is not settled and stays an
   obligation ($E `SPEC.md` §9.6.1, §9.9). That is the `checked with obligations` verdict
   below. **A consumer must read `pe:trusted` (and the `pe:obligation` list), not only the
   absence of failures**: a forged certificate can buy `checked with obligations`, never
   `checked`. Measured with
   `examples/n3_bounds.rs` ("forged certificate" lines): a proof written for the rules without
   an empty-join rule, with `:y pe:derived {}` and every `:p` fact appended by hand, checked
   against the host rules that include it:

   | Sources | Proof | Verdict | Time |
   | --- | --- | --- | --- |
   | 1,527 B (100 `:p` facts) | 22,143 B | `checked with obligations` (the search ran out of matches, 1 trusted) | 1.6 s |
   | 4,927 B (300 `:p` facts) | 67,743 B | the same | 4.0 s |

   (Release build on an Apple-silicon Mac, rustc 1.100.1, 2026-12-17: a different machine from
   the table above, so compare rows within a table, not across them.) A 22 KB proof is under
   any proof bound that admits an honest answer, so no byte bound alone makes a caller's check
   cheap, and the checker exposes no per-check budget to count steps or listings against.

   **What decides whether a caller's proof is accepted.** An endpoint cannot tell whether it
   is on a request path: a job and a request reach it the same way. So the decision is a
   host-set bound, `accept_caller_proofs`, which defaults to refuse and which a request cannot
   raise. With it refused, `proof=` has one legal value: the `urn:reason:n3:proof` IRI with
   the same `rule=`, `graph=` and `at=`, a proof this kernel wrote, under `max_proof_bytes`,
   whose check `prove` already ran. Any other value, inline text or another IRI, is
   `InvalidArgument` on `proof`. A consequence the reader should know: with it refused, the
   check cannot answer `pe:invalid`, because a kernel-written proof that fails its own check is
   an `Endpoint` defect and is never served (the refusal table). The check then restates a
   verdict the kernel already reached; it is useful as a citable report, not as a test of
   someone else's proof. A host that sets `accept_caller_proofs` (a job runner, an auditor's
   host) accepts any proof IRI or inline text, still under `max_proof_bytes`, and accepts the
   time cost measured above. Anyone else checks a proof with their own copy of the checker,
   which is what makes the proof portable. A per-check step and listing count is deferred
   (D10). This is decision 6.
7. **A budget refusal is not cached, so it recomputes on every read.** The kernel never caches
   `OverBudget`, `Timeout` or `GaveUp`, even when the endpoint states an expiry (ikigai-core
   0.5.17 `src/kernel.rs:4695-4727`, `cache_failure`; the `failure_expires_at` documentation in
   `src/endpoint.rs` says why): a budget is an admission input, not part of the cache key, so
   a cached refusal would be served to a run with a larger budget. An `Incomplete` run that
   took 2.9 s before it refused (the table above) costs 2.9 s on every read of the same
   request. The defense is not a cache: it is host ceilings low enough that one refusal is
   affordable, which is why item 3 sets `max_iterations` at 100,000 against eyeron's
   1,000,000, and why item 1 keeps the rule shapes host-bound. Refusals before the run (input
   bytes, input triples, a refused `rule=`, `graph=` or `proof=`) are cheap.

### What a refusal looks like

| Cause | Error | Prototype text (tests) |
| --- | --- | --- |
| Input over bound | `OverBudget` | "Send fewer or smaller sources, or ask the host for a larger bound: N3 input exceeds 65536 bytes." (`input_is_bounded_before_parsing`) |
| Proof over bound | `OverBudget`, no answer | "Narrow the graph or the rules, or ask the host for a larger bound: N3 proof exceeds 4096 bytes." from `prove`; "Check a smaller proof, …" from `check` (`the_proof_bound_follows_the_answer_bound`) |
| A caller's proof where the host does not set `accept_caller_proofs` | `InvalidArgument` on `proof` (design): "Name the `urn:reason:n3:proof` resource for these arguments, or ask the host to accept caller proofs: a caller's proof can take seconds to check." | |
| A rule, fuse or query in a graph source | `InvalidArgument` on `graph`: "Send rules as rule=, and a graph as RDF Turtle: <…> is not RDF data: …" | (`a_graph_is_data_and_never_carries_rules`) |
| A budget reached (`Incomplete`) | `OverBudget`, **no partial answer** | "Narrow the graph or the rules, or ask the host for a larger bound: N3 reasoning incomplete (limits reached: iteration limit)." (`a_runaway_rule_refuses_with_no_partial_answer`) |
| Answer over bound | `OverBudget` | "… N3 answer exceeds 1000 derived triples." (`one_firing_can_pass_the_iteration_bound_so_the_answer_is_counted_too`) |
| `=> false` fuse fired | `InvalidArgument` on `graph`, naming the rule and the matched instance, as an OWL RL contradiction refuses in `urn:reason:closure` | (`a_fuse_refuses_on_graph`) |
| N3 syntax error in a rule set | `InvalidArgument` on `rule`, naming the source | |
| RDF syntax error in a graph | `InvalidArgument` on `graph`, naming the source (the same refusal as a rule in a graph) | |
| Our own proof fails our own check | `Endpoint`: a reasoner defect, never served | |
| A proof that fails a check | **not an error**: a `pe:invalid` report naming each failed condition | (`a_forged_claim_is_invalid`) |

Wall-clock `Timeout` cannot be produced: nothing can stop the run to report it.

## Q4. Durability

**Pin `=0.9.4`, test the contract and not the internals, and treat the contract as frozen.
Upstream has moved on, and the contract did not move with it.**

- **Upstream state (GitHub API, 2026-12-16).** eyeron's last commit is `568aea1e27`
  (2026-12-13). The README has said "New development is happening in eyemind" since
  `d4f2be1d67` (2026-12-04). Releases 0.9.0 to 0.9.4 came out between 2026-11-08 and
  2026-12-13 (crates.io), and the repository is not
  archived. eyemind 1.0.7 is JavaScript (npm). Its proof format is a Logic Script document of
  `step/4`, `derived/2` and `called/2` facts with its own checking rules (eyemind `LS-SPEC.md`
  §10-11). It contains no `pe:` vocabulary and no C-numbered conditions: `grep -c` for `C10`,
  `C1–C10` and the `pe#` namespace finds 0 in `LS-SPEC.md` and `BOOK.md`. **The C1-C10 contract
  therefore lives in eyeron 0.9.4's `SPEC.md` §9 and nowhere newer.**
- **Pin.** `eyeron = { version = "=0.9.4", default-features = false }`
  (`crates/ikigai-reason/Cargo.toml`). A new version is adopted on purpose, by a pull request
  that re-runs the contract tests.
- **Test the contract, not internals.** `tests/n3_spike.rs` asserts verdicts, condition IDs,
  run outcomes (§6.5) and refusals. It does not assert proof layout or step counts.
  `source_labels_are_not_evidence` pins a *limit* of the contract on purpose: if a later
  version starts checking labels, that test fails, and Q1's dependency set can be revisited.
  The build adds tests for C2 (a cyclic proof), C7 (an irrelevant step) and C8 (a reused
  witness), each a forged proof that must fail on its named condition.
- **If the crate stops moving,** which is now the likely case: stay on 0.9.4. A frozen checker
  against a frozen contract is what a proof needs. The crate is 17,424 lines of MIT Rust with
  four runtime dependencies (`num-bigint`, `num-traits`, `regex`, `serde_json`; `wasm-bindgen`
  on wasm32). If a defect or advisory needs a fix upstream will not ship, fork it into
  `ikigai-rs` under its MIT license, with the fix and the contract tests. If eyemind publishes a
  `pe:`-compatible checker, compare it against our proofs, because a second implementation is
  what would make "independent" true. eyemind in-process is not an option: a Rust module has no
  JavaScript runtime.
- **eyepl, briefly.** eyepl (crates.io 0.3.10) is a Rust relational reasoner between Datalog and
  Prolog with a C1-C9 proof contract. It does not read RDF or N3, and it was retired on
  2026-12-04 ("Retire eyepl: development continues in eyemind", `f3d0032ffe`). It is not a
  candidate. eyeron is the only Rust reasoner in the organization that reasons over RDF and
  writes checkable proofs.

## Q5. When N3 beats OWL 2 RL here

**N3 is worth it where the answer needs scoped negation, arithmetic or time, or a named
contradiction, and someone other than the host must be able to check it.**

1. **"Is this source still current?" for ikigai-knowledge's cited answers.** A citation should
   say that the cited document is current: typed, in scope, and with no retraction or
   superseding version in the graph. That is negation over the current graph. OWL 2 RL is
   monotone and open-world, so it cannot conclude an absence. The N3 rule
   `{ ?d a :Doc . ?SCOPE log:notIncludes { ?d :retractedBy ?x } } => { ?d :status :current }`
   answers it. Its proof settles the negation with a search certificate (C9), so the reader of
   the citation can check it (`scoped_negation_is_settled_and_a_forged_one_fails`). When a
   retraction arrives, the read of that source is cut and the answer is recomputed without
   `:current`.
2. **"Does this release meet its assurance invariant, as of T?" for continuous formal
   assurance.** For example: every shipped artifact has a passing check recorded after its last
   change, and no artifact both ships and fails a check. That needs arithmetic and `xsd:dateTime`
   comparison (`math:`, `time:`), which OWL 2 RL does not have over literals. It needs closed-world
   tests over the evidence graph. And it needs a named contradiction (`=> false`) that reports
   the instance, where ikigai-reason detects only OWL RL clashes and misses `eq-diff1` and
   `cls-com` (README). The pinned `at=` makes "as of T" reproducible. The proof is the
   artifact an auditor keeps.
3. **Not worth it: "what is above this class or concept?"** Class and SKOS hierarchies are what
   ikigai-reason, a SPARQL property path or construction already answer, at measured cost
   (`examples/choosing.rs`, README "Choosing"). The answer is a path that anyone can query again
   from the same graph. A proof adds a large document and nothing that re-querying does not
   give.

**Not a capability engine.** Grants are positive and monotone. The kernel's own check is the
authority, and it needs no proof. Nothing here decides access. An N3 answer about grants (a
report, say) is data, and its resources read the grant graph under the caller's capability like
any source.

## Resource map

```text
urn:reason:closure                 OWL 2 RL closure          (exists)
urn:reason:inferred                OWL 2 RL entailments      (exists)
urn:reason:n3:rule:name:{name}     host-bound N3 rule set    (new, host binds)
urn:reason:n3:answer               derived triples           (new)   ─┐ same arguments:
urn:reason:n3:proof                pe: proof                 (new)   ─┤ rule=, graph=, at=
urn:reason:n3:check                pe:Check report           (new)   ─┘ + proof= for the check
```

Each reads `rule=` and every `graph=` through the kernel under the caller's capability. Each is
`.cacheable()` and records every one of those reads as a dependency, so a cut of any of them
recomputes it.

## Build items

When briefed (see Decisions), in this order:

1. **B1. Space.** `ikigai_reason::n3::space_with_bounds(Bounds)` behind an `n3` feature,
   binding the three request resources. The prototype's `prove` and `check` become its core.
   `space()` stays OWL-only. CI needs `n3` added to `features:` in `.github/workflows/ci.yml`,
   and to `wasm-features`. A workflow change needs a token with the `workflow` scope, which the
   worker that wrote this spike did not have, so this pull request leaves
   `.github/workflows/ci.yml` untouched. The jobs, for whoever lands B1 (D9):
   - **Feature job.** `n3` in the test matrix's `features:` list, so `cargo clippy` and
     `cargo test -p ikigai-reason --features n3` run with it on.
   - **wasm compile.** `n3` in `wasm-features`, so the existing wasm32 clippy gate builds it.
   - **wasm runtime.** B7's job.
2. **B2. Rule and graph resolution.** `rule=` accepts only `urn:reason:n3:rule:` IRIs,
   resolved with `inv.source`. Inline text and other prefixes are refused, and the
   content-addressed compile memo is added, bounded at `max_compiled_rules` entries. `graph=`
   sources are parsed as RDF, never as N3, and handed to eyeron as N-Triples; a graph that
   carries a rule, a fuse or a query is refused with `InvalidArgument` on `graph` (Q2).
3. **B3. Bounds.** Host ceilings with lower-only arguments; `max_input_triples` after parsing;
   `max_proof_bytes` (512 bytes per derived triple, tunable); `accept_caller_proofs`, default
   refuse; and the refusals in Q3. No failure expiry: the kernel does not cache a budget
   refusal (Q3 item 7).
4. **B4. `at=`.** Required when the rule set uses `time:localTime`; otherwise pinned to the epoch.
5. **B5. Faces.** `text/n3`; RDF faces through `urn:rdf:transrept`, refused when the answer holds
   graph terms. The answer and the check report are skolemized, keeping eyeron's witness
   labels as the last segment so a reader can match them to the proof; the proof is served as
   eyeron wrote it (Q2).
6. **B6. Contract tests.** The prototype's tests, plus C2 (a cyclic proof), C7 (an irrelevant
   step) and C8 (a reused witness) forgeries, each asserting that its condition is among the
   FAILED conditions (`Checked::failed`, from the report's failures), never that the report
   text names it, because every report names all ten. A test that a proof with skolemized
   `pe:binding` nodes still checks, or a decision that proofs are never skolemized (Q2). A
   deep-nesting test, in a child process on a 2 MiB thread, that must end in a refusal and not
   a stack overflow that takes the process down: for rule sets and proofs (N3), 65 levels of
   nested formulas or lists must be eyeron's parse error (`InvalidArgument` on `rule` or
   `proof`); for graph sources (RDF), deeply nested lists and blank-node property lists must be
   refused by the RDF parser or the input bounds (`graph`), since a graph never reaches
   eyeron's N3 parser except as flat N-Triples. Conformance through
   `ikigai-conformance`; and a dependency test showing that a cut of the rule resource
   recomputes the answer, proof and check.
7. **B7. wasm runtime.** A `wasm32 test` job running one prove-and-check under
   `wasm-bindgen-test`, because a compile gate cannot see the `Date.now` path. Also check
   eyeron's exported names against the host bundle's.
8. **B8. Docs.** The crate README section, an ACCESSIBILITY.md entry for the new refusals, and a
   CHANGELOG entry.

## Deferrals

| ID | Deferred | Trigger | Check by |
| --- | --- | --- | --- |
| D1 | Rule text from requests | eyeron (or a fork) gains a cancellation hook or a total-work budget that stops the empty-join shape above | 2027-03-31 |
| D2 | Per-premise cutting for positive answers | The kernel can record a dependency finer than one resource read | 2027-06-30 |
| D3 | `urn:reason:n3:program:digest:{hex}` as a resource | The kernel cache can hold non-byte values, or compile time shows up in a profile | 2027-06-30 |
| D4 | A second, independent `pe:` checker | eyemind (or anyone) publishes a checker for eyeron's `pe:` format, or an auditor asks for one | 2027-03-31 |
| D5 | Upgrading past 0.9.4 | An eyeron release that fixes a defect we hit, or a RustSec advisory on it or its four dependencies | Each quarter; next 2027-03-31 |
| D6 | Forking eyeron into ikigai-rs | D5 needed, with no upstream release in 60 days | 2027-03-31 |
| D7 | N3 as RDF Surfaces, or eyemind's Logic Script | A consumer needs a language feature eyeron 0.9.4 lacks | 2027-06-30 |
| D8 | The test-only prototype becomes the `n3` feature (B1) | A consumer brief is filed (ikigai-knowledge's current-citation check or an assurance invariant, Q5) | 2027-03-31 |
| D9 | The CI feature job and the wasm32 runtime job (B1, B7) | B1 lands, by someone holding a token with the `workflow` scope | With B1; 2027-03-31 |
| D10 | Accepting callers' proofs by default (`accept_caller_proofs` on) | eyeron (or a fork) gives the checker a per-check budget, so proof bytes plus step and listing counts bound its time | 2027-03-31 |

## Decisions for Brian

1. **Build B1-B8, or stop at this spike?** Recommendation: build them when a consumer is
   briefed, either ikigai-knowledge's "is this citation current?" or an assurance invariant
   (Q5). Until then, keep the prototype test-only, as in this pull request.
2. **Adopt a crate whose authors moved on?** Recommendation: yes, pinned at `=0.9.4`, because a
   proof needs a fixed contract more than an active one. Accept the fork in D6 as the exit.
3. **Host-bound rules only.** Recommendation: yes. A request names a rule resource, and never
   sends rule text, until D1's trigger, and a graph source is RDF data, refused if it carries a
   rule, a fuse or a query. This is the decision that makes the bounds in Q3 hold.
4. **Where it lives.** Recommendation: a feature on ikigai-reason (`urn:reason:n3:*` beside
   `urn:reason:*`, sharing graph resolution and skolemization). The alternative, a new crate
   `ikigai-n3`, would keep eyeron's wasm exports out of hosts that take only OWL. With the
   feature off they are out anyway.
5. **Word "checked" plainly.** Recommendation: the resources' descriptions and the report say
   "checked against these sources by eyeron 0.9.4's checker". They do not say "verified" or
   "independently proven" until D4.
6. **Refuse callers' proofs unless the host accepts them.** An endpoint cannot tell whether
   it is on a request path, so a host-set `accept_caller_proofs` decides, defaulting to
   refuse. With it refused, `urn:reason:n3:check` takes one `proof=` value (the kernel's own
   proof for the same arguments) and cannot answer `pe:invalid`; checking someone else's proof
   needs a host that accepts them, or the checker run elsewhere. Recommendation: yes, refuse by
   default. A forged certificate costs seconds to check within 22 KB (Q3 item 6), and the
   kernel cannot cache an over-budget refusal to absorb it. Set `accept_caller_proofs` only on
   hosts that run checks as jobs (an auditor's, a CI runner's), until D10.

## The prototype in this pull request

- `crates/ikigai-reason/tests/n3/prototype.rs`: `prove` and `check`, each taking rule sources
  (N3) and graph sources (RDF, never N3) as separate arguments. `check` returns the failed
  conditions from the report's failures. A module of the test, not of the crate; binds
  no resource; not an API.
- `crates/ikigai-reason/tests/n3_spike.rs`: thirteen contract and refusal tests, named above.
- `crates/ikigai-reason/examples/n3_bounds.rs`: the run measurements in Q3, the proof bytes in
  Q1, and the forged-certificate check times in Q3.
- `crates/ikigai-reason/Cargo.toml`: `eyeron = "=0.9.4"` as a dev-dependency with no default
  features. The default CI job builds, lints and runs all of it; no workflow change is needed.

## Sources

- eyeron 0.9.4 crate ($E): `README.md`, `SPEC.md` §6.4-6.5, §9, §11; `Cargo.toml.orig`;
  `src/lib.rs`, `src/reasoner.rs`, `src/parser.rs`, `src/proof_check.rs`,
  `src/proof_check_n3.rs`, `src/wasm.rs`.
  <https://crates.io/crates/eyeron/0.9.4>, <https://github.com/eyereasoner/eyeron>.
- eyemind: <https://github.com/eyereasoner/eyemind> (`README.md`, `LS-SPEC.md` §10-11,
  `BOOK.md`, `package.json` 1.0.7), read 2026-12-16.
- eyepl: <https://github.com/eyereasoner/eyepl> (`README.md`; commit `f3d0032ffe`), crates.io
  0.3.10.
- This repository: `crates/ikigai-reason/src/lib.rs`, `crates/ikigai-reason/README.md`,
  `crates/ikigai-sparql/src/budget.rs`, `docs/design/sparql-service.md`.
- ikigai-core `docs/design/role-templates.md` (keyed partitions); ikigai-core 0.5.17
  (tag `ikigai-core-v0.5.17`) `src/kernel.rs` (`cache_failure`, lines 4695-4727) and
  `src/endpoint.rs` (`failure_expires_at`); `docs/glossary.md`.
- W3C N3 Community Group, Notation3 Language: <https://w3c-cg.github.io/N3/spec/>.
