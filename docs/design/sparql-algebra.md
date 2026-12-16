# One SPARQL algebra as a resource, with rewrites as named transformations, on spargebra

A design spike (ledger #5036), not code. Its only code is one characterization test,
`crates/ikigai-sparql/tests/algebra_round_trip.rs`. The question was whether ikigai should
build a SPARQL transreptor like Traqula. Every claim about what exists today cites the source
it was read from:

- `$R` is the crates.io registry checkout of each crate at the version named.
- "store main", "script main" and so on are each repository's GitHub `main` on 2026-12-16.
- Line numbers in this repository are at commit `cb63e3c`.

**The verdict is at the end.** Do not port Traqula, and do not build an extensible grammar.
Build one exhaustive traversal of spargebra's algebra and one guarded printer, in ikigai-rdf's
`algebra` module. Then move the existing walkers onto them one at a time, each behind the tests
that pin it today. The algebra becomes a resource through its text faces, and each analysis is
a named fact or rewrite over it. One finding needs action before any of that:
**spargebra's printer changes the meaning of some queries, and ikigai-script 0.7.0 publishes
what that printer writes** (§1.3).

## Sources

| Source | What was read | Read on |
| --- | --- | --- |
| https://github.com/comunica/traqula | README, `packages/` and `engines/` trees, `packages/core/README.md`, `packages/rules-sparql-1-1-adjust/README.md`, `packages/rules-sparql-1-2/README.md`, `packages/algebra-transformations-1-1/README.md`, `engines/parser-sparql-1-1/README.md`, `engines/generator-sparql-1-1/README.md` and `test/statics.test.ts`, `engines/algebra-sparql-1-1/README.md`, `docs/sparqlAlgebraMigration.md`, LICENSE.txt, tags (latest v1.6.0) | 2026-12-16 |
| https://registry.npmjs.org/@traqula%2fcore | latest version 1.6.0, published 2026-12-15 | 2026-12-16 |
| De Smet and Taelman, ESWC 2026, doi:10.1007/978-3-032-25159-6_13 | cited by the Traqula README; the paper itself was not read | 2026-12-16 |
| https://github.com/joachimvh/SPARQLAlgebra.js | README and repository metadata: archived, deprecated in favor of Traqula | 2026-12-16 |
| https://github.com/w3c/sparql-dev/blob/main/SEP/SEP-0002/sep-0002.md (now `w3c-cg/sparql-dev`) | SEP-0002, durations, dates and times, which defines `ADJUST`, by Gregory Todd Williams | 2026-12-16 |
| https://github.com/w3c-cg/sparql-dev/issues/109 | ADJUST on `xsd:date` and `xsd:time` (closed) | 2026-12-16 |
| https://www.w3.org/TR/sparql12-query/ | Working Draft of 11 December 2026, searched for "adjust": no match | 2026-12-16 |
| https://crates.io/api/v1/crates/spargebra, `.../sparopt` | latest spargebra 0.4.9 and sparopt 0.3.10, both 2026-12-09 | 2026-12-16 |
| `$R/spargebra-0.4.9`, `$R/spargebra-0.4.7`, `$R/sparopt-0.3.10` | features, `Display`, `to_sse`, `Function::Custom`, the printer at `src/algebra.rs:1223-1300` | 2026-12-16 |
| https://github.com/oxigraph/oxigraph `lib/spargebra` at `main` (`8ee0d5f`, 2026-12-14) | `Cargo.toml` (0.5.0-dev) and `src/algebra.rs`, whose root printer has been restructured; not built or tested | 2026-12-16 |
| `$R/ikigai-store-0.7.2` (store main is 0.7.3, `eb025d5`; the two commits after the `v0.7.2` tag touch no walker) | `src/{scope,confine,service,budget,now,sparql,transfer,repeatable,limits,depth,endpoints}.rs` and `tests/` | 2026-12-16 |
| `$R/ikigai-script-0.7.0` (= script main) | `src/sparql.rs`, `tests/sparql_service_egress.rs`, `tests/sparql_time_budget.rs` | 2026-12-16 |
| `$R/ikigai-nl-0.8.0` (= nl main) | `src/check.rs`, `tests/{service_egress,time_budget,audit,drafting,sparql}.rs` | 2026-12-16 |
| `$R/ikigai-sexpr-0.6.1` (= sexpr main) | `src/lib.rs`, `src/codegraph.rs`, `src/endpoints.rs`, `src/tests.rs` | 2026-12-16 |
| `$R/ikigai-intray-0.8.0`, `$R/ikigai-markdown-0.7.0`, `$R/ikigai-shacl-0.8.1`, `$R/ikigai-layers-0.4.0` (layers 0.6 onward has no spargebra) | every spargebra use | 2026-12-16 |
| https://github.com/ikigai-rs/ikigai-gonk-starter/blob/main/docs/resource-design.md (`1516b22`) | the resource-first method and naming rules this map follows | 2026-12-16 |

## Why

ikigai parses SPARQL with spargebra in nine crates and more than twenty files, and most walk
the result its own way (§1). The walks are not idle copies. Each decides an authority or
resource question: may this text reach the network, may it read this graph, will the planner
finish, may the answer be cached. Every new algebra node therefore has to be taught to every
walker, and every walker that misses it answers the question wrongly. ikigai-sparql's own
`budget.rs:597-601` says so: "a second walker would be a second place for a new algebra node to
be missed". ikigai-store's `budget.rs:2871-2873` is a verbatim copy, kept by the rule "change
both or neither".

Traqula answers a related but different problem. It is an extensible *parser and generator*:
its grammar can be patched with new syntax, and its AST round-trips to the exact source text
(§4). ikigai's problem is not syntax. It is the same parsed algebra being analyzed ten
different ways.

## 1. Inventory

### 1.1 Every place that parses, walks or rewrites a query

"Exhaustive" means every variant is matched by name, with no `_` arm that would accept a new
variant silently. "Prints" means the code turns rewritten algebra back into text with `Display`.

| Where | Parses | Computes | Walk | Rewrites / prints |
| --- | --- | --- | --- | --- |
| ikigai-sparql `limits.rs:204` `check_sparql`, `:260` `on_sparql_stack` | text only | byte, nesting and ambiguity bounds before the parse; a stack sized to the text | text scan | no |
| ikigai-sparql `budget.rs:603-896` `Cost` | query `lib.rs:1352`, update `lib.rs:912` | widest join after the planner's normalization, operator count, first `SERVICE` | exhaustive over patterns, paths and expressions, EXISTS included. Aggregates `if let` (`:798`). Skips templates, DESCRIBE targets, dataset | no |
| ikigai-sparql `egress.rs:58-91` | (Cost's parse) | refuse `SERVICE` (from `Cost.first_service`), refuse `LOAD` | `GraphUpdateOperation` with `_ => {}` (`:88`) | no |
| ikigai-sparql `lib.rs:1345-1390` `evaluate` | query | union default graph unless the query states a dataset (ledger #840) | none | mutates the *prepared* dataset, not the algebra |
| ikigai-sparql `stored.rs:48` `may_construct_triple_term` | text only | may this update build a triple term (lexical, over-approximate) | text scan | no |
| ikigai-rdf `algebra.rs:116-290` `repeatability_reasons` | caller's | NOW, RAND, UUID, BNODE, slices, SAMPLE, GROUP_CONCAT, REDUCED, template blank nodes | iterative, bounded (`MAX_DEPTH` 128, `MAX_NODES` 16,384), exhaustive, templates included; `Function` with `_` (args always walked) | no |
| store `scope.rs:246-415` | query (`endpoints.rs:668`) | constant `GRAPH` names outside `graph=`, default-graph read | exhaustive `walk`; `reads_the_default_graph` closure `_ => !reads` (`:294`) | overwrites the prepared dataset (`:199-205`); refuses any `FROM` when scoped |
| store `confine.rs:225-1326` | update | graphs read (USING, USING NAMED, constant GRAPH), default-graph read, graphs deleted, footprint for the private copy, insert depth probes | footprint and probes exhaustive; `graphs_deleted` `_ => {}` (`:491`); `graphs_read` DeleteInsert only | sets `silent` on graph management outside scope (`:1180-1199`) |
| store `service.rs:199-409` | (door's) | refuse `SERVICE`, `LOAD` | patterns and expressions exhaustive; update ops `_ => false` (`:213`) | no |
| store `budget.rs:2718-3108` | (door's) | the same cost as ikigai-sparql, copied (ledger #970) | same as ikigai-sparql | no |
| store `now.rs:66-229` | (door's) | does it call `NOW()` | exhaustive | **replaces `NOW()` with a literal in place** (`:213-220`) |
| store `sparql.rs:531-670` | (door's) | variables in scope only inside EXISTS or MINUS (`bindings=`) | exhaustive | no |
| store `transfer.rs:28-144` | each `;` segment again | COPY/MOVE/ADD lowering shape | per-segment parse, compared to the whole | inserts `CREATE SILENT` |
| store `repeatable.rs:44-65` | (door's) | cacheability, through ikigai-rdf's walk | `is_volatile` `_ => false` (`:38`) | no |
| store `limits.rs`, `depth.rs` | text only | the same text bounds and triple-term scan as ikigai-sparql, copied | text scan | no |
| script `sparql.rs:653-1586` `analyze`, `bind`, `Scan`, `Subst` | query, else update (`:743-754`) | form, graphs read, default-graph read, `GRAPH ?v`, refusals (SERVICE, LOAD, dataset shapes), parameter checks, required capabilities | `Scan` names the core variants; **`_ => self.service = true`** (`:1267`) refuses LATERAL as if it were SERVICE | **substitutes parameters into the algebra, then prints it** (`:709`, `:711`) |
| nl `check.rs:309-948` | three more parses of the same text | predicates and classes against the grounding; the preview; per-pattern probes for an empty preview | `Named` exhaustive over expressions, `_ => {}` over VALUES and LATERAL (`:946`). `Probe::walk` skips EXISTS, the right side of OPTIONAL and MINUS (`:692`) | **`limited` caps the LIMIT and prints** (`:752-781`); `Probe::query` builds and prints a one-pattern SELECT (`:726`) |
| intray `lib.rs:1327-1430`, layers 0.4.0 `tuplespace.rs:784-830` | ASK | store's `check_query` and `refuse_service_with` | none of their own | no |
| markdown `sparql.rs:277-369`, `analyze.rs:133-359` | query | store's checks plus ikigai-rdf's repeatability; a lint over `md:` literals | `analyze.rs` skips ORDER BY, aggregates, paths and LATERAL (`_ => {}` `:237`) | no |
| shacl `core_shacl.rs:1036-1110`, `rudof_engine.rs:157-215` | SELECT/ASK | store's checks; `$PATH` substituted in the **text** | none of their own | text substitution |
| sexpr `lib.rs:557-643` `sexpr_to_sparql` | never parses | SELECT over a plain BGP, ORDER BY, LIMIT, from an s-expression | n/a | **builds SPARQL text by string formatting** |

### 1.2 Where they disagree

1. **SERVICE has three refusals with three wordings.** ikigai-sparql's `egress.rs` is built on
   `Cost`, the store's `service.rs` has its own walk, and script's `Scan` has a third (nl
   inherits it). Script refuses LATERAL as if it were SERVICE. ikigai-sparql and the store
   walk into LATERAL.
2. **The cost walk exists twice.** ikigai-sparql's and the store's copies are identical except
   for the `Service` arm, and are kept in step by hand (ledger #970).
3. **`GRAPH ?g`.** The store's scope treats it as a named-graph read, bounded by the dataset.
   Its `pattern_graphs`, `graphs_read` and `graphs_deleted` see constants only. Script records
   `any_graph`. The cost walk treats it as an erased wrapper. Each answer is right for its own
   question. The inventory shows there is no single "graphs this query reads" answer today:
   that answer is a *set of facts* (constants, a variable graph, a default-graph read,
   dataset clauses), not one list.
4. **Dataset clauses.** ikigai-sparql honors `FROM` as a narrowing (ledger #840). The store's
   scoped door refuses any `FROM`, even `FROM <G>` for a G it may read. Script clears them at
   `bind` (`:708`) and sends `graph=` instead. Store updates accept `USING <G>`.
5. **Templates.** Only ikigai-rdf's repeatability walk and script's `Scan` look at CONSTRUCT
   templates. No walker looks at DESCRIBE targets. The store's update escapes through INSERT
   templates are caught by effect (the private copy), not by syntax.
6. **Update operations.** Four walkers use `_` over `GraphUpdateOperation`. Only the store's
   `footprint` names every operation.
7. **Aggregates.** Both cost walks use `if let AggregateExpression::FunctionCall`; every other
   walker names both variants. This is harmless today, because `CountSolutions` has no
   expression.
8. **nl's two walks differ from script's, on purpose.** `Probe` skips EXISTS because it looks
   for patterns that match nothing. `Named` walks into SERVICE even though the analysis already
   refused it.
9. **Parse count.** nl parses one draft at least four times. `Probe::all` (`check.rs:640`) parses
   *printed* text outside `on_sparql_stack`.
10. **Text checks that are algebra facts.** "May build a triple term" and "may call NOW()" are
    lexical scans, in ikigai-sparql's `stored.rs` and in the store's `depth.rs` and `now.rs`.
    They are lexical on purpose: they over-approximate and also catch `\u` escapes, which are
    rewritten before tokenizing. They should stay text checks (§3).

### 1.3 The printer changes meaning (found by this spike)

`tests/algebra_round_trip.rs` checks what survives text → algebra → text → algebra on the
spargebra this workspace resolves (0.4.9). One shape does not survive:

```text
SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } ORDER BY ?s LIMIT 3 } } ORDER BY DESC(?s) LIMIT 1
  prints as
SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o . } ORDER BY ASC(?s) } } ORDER BY DESC(?s) LIMIT 3
```

Over five subjects, the first answers 1 row and the second 3. Two more shapes are pinned:
`… LIMIT 3 } } OFFSET 1` prints as `… } } LIMIT 3` (2 rows become 3), and `… OFFSET 1 } }
LIMIT 3` prints as `… } } OFFSET 1` (3 rows become 4).

The cause is `SparqlGraphRootPattern`'s `Display` (`$R/spargebra-0.4.9/src/algebra.rs:1223-1260`).
It peels `OrderBy`, `Distinct`, `Reduced` and `Slice` in a loop, and it keeps going past the
first `Project`. A modifier that belongs to the sub-SELECT therefore overwrites the outer one,
and the outer one is lost. On spargebra main (0.5.0-dev, `8ee0d5f`) the printer has been
restructured; whether it is fixed there was not tested.

**ikigai-script 0.7.0 publishes this printer's output.** `bind` substitutes parameters and
returns `query.to_string()` as the text the store runs (`$R/ikigai-script-0.7.0/src/sparql.rs:704-711`).
This was run outside the repository, in a scratch crate depending on `ikigai-script = "=0.7.0"`
(spargebra 0.4.9, rustc 1.100.1), with `bind(src, &SparqlDoor::store(), &Default::default())`:

```text
source: SELECT ?s FROM <urn:g> WHERE { { SELECT ?s WHERE { ?s ?p ?o } ORDER BY ?s LIMIT 3 } } ORDER BY DESC(?s) LIMIT 1
bound:  SELECT ?s WHERE { { SELECT ?s WHERE { ?s ?p ?o . } ORDER BY ASC(?s) } } ORDER BY DESC(?s) LIMIT 3

source: SELECT ?s FROM <urn:g> WHERE { { SELECT ?s WHERE { ?s ?p ?o } LIMIT 3 } } OFFSET 1
bound:  SELECT ?s WHERE { { SELECT ?s WHERE { ?s ?p ?o . } } } LIMIT 3
```

ikigai-nl 0.8.0's `limited` prints the same way (`check.rs:779`), so a preview can differ from
the draft a person publishes. That was found by reading the code; it was not run.

None of this widens authority. Graph names and the dataset are untouched, and the store's
door re-checks what it receives. The harm is a wrong answer, but a silent one, in text that
was reviewed and published. It is the strongest argument in this note for one shared,
guarded printer.

## 2. One algebra as a resource

**The algebra is spargebra's `Query` and `Update`, as they are today.** No ikigai algebra type
is proposed. That value is what oxigraph evaluates: ikigai-sparql parses once, checks, and
hands the same value to `for_query` (`lib.rs:1352-1369`) and `for_update` (`lib.rs:912-919`).
That gives this design its central security property: **the algebra that was walked is the
algebra that runs.** Any other representation would need its own proof of that.

A kernel representation is bytes (`$R/ikigai-core-0.5.17/src/repr.rs:296-301`). So the
algebra is a resource through its faces. In-process doors keep passing the parsed value.

### What round-trips (pinned by `tests/algebra_round_trip.rs`)

| Path | Exact? | Evidence |
| --- | --- | --- |
| text → algebra | Lossy, by design. Prefixes, comments, `a`, `*` and literal spellings (`1` → `"1"^^xsd:integer`) are not kept; `BASE` is kept and relative IRIs are resolved | `prefixes_and_comments_are_not_kept_only_what_they_mean` |
| text → algebra, twice | **Not equal** when the text has `[]`, a sequence path or an aggregate: each parse makes up random names | `the_same_text_parsed_twice_is_not_an_equal_algebra_when_it_makes_up_names` |
| algebra → text → algebra | **Equal** for SELECT shapes over BGPs, paths, OPTIONAL, MINUS, FILTER (NOT) EXISTS, BIND, VALUES, `GRAPH`, `FROM`, `SERVICE`, LATERAL, one level of ORDER BY / LIMIT / OFFSET, `BASE`, triple terms | `listed_shapes_survive_a_print_and_a_parse_exactly` |
| algebra → text → algebra | **Not equal, same answers.** ASK, CONSTRUCT, DESCRIBE, aggregates and DELETE WHERE are printed with an extra sub-SELECT, so the text is not a fixed point | `wrapped_forms_are_not_equal_algebra_but_answer_the_same` |
| algebra → text | **Wrong** for a LIMIT, OFFSET or ORDER BY on a sub-SELECT under an outer one (§1.3) | `a_nested_limit_offset_or_order_does_not_survive_the_printer` |
| algebra → SSE (`to_sse`) | One way. spargebra has no SSE reader. ikigai-sexpr can read SSE as a datum, but nothing maps that datum back to algebra | `$R/spargebra-0.4.9` (no reader); `$R/ikigai-sexpr-0.6.1` |
| s-expression → SPARQL (ikigai-sexpr) | One way: text built by formatting, a SELECT-over-BGP subset; no SPARQL → s-expression direction | `$R/ikigai-sexpr-0.6.1/src/lib.rs:557-643` |
| algebra → RDF | Does not exist | n/a |

Two consequences follow.

- **Identity.** A cache key or golden thread for "this algebra" must be the digest of the
  *source text* plus the parser configuration: base IRI, custom aggregates, and spargebra's
  features. It must never be the algebra value, because two parses of one text are unequal.
  Canonical relabeling of the made-up names is deferred (§Deferrals).
- **Printing is an operation with a guard.** Only the printer this design adds (B1) may turn
  algebra into text that anything runs. It refuses the shapes that do not survive (§1.3).

## 3. Rewrites and facts as named transformations

Two kinds of transformation are named. A **fact** maps algebra to a small value. A **rewrite**
maps algebra to algebra and returns a receipt of what it changed. Each one is a pure function
of (source text digest, parser configuration, transformation name and version, arguments), so
the kernel can cache it as any pure composition.

| Name | Kind | What it is | Today |
| --- | --- | --- | --- |
| `graph-read` | fact | the dependency set: constant `GRAPH` names, whether `GRAPH ?g` occurs, whether the default graph is read, `FROM`/`FROM NAMED`, `USING`/`USING NAMED`/`WITH`, DELETE and INSERT template targets, each as its own field | store `scope`, `confine::graphs_read`, script `Scan`, all partial |
| `cost` | fact | widest join after normalization, operator count | two identical copies |
| `egress` | fact | every `SERVICE` (name as written, constant or variable, SILENT) and every `LOAD` | three walks |
| `repeatability` | fact | ikigai-rdf's reasons | one walk (ikigai-rdf) |
| `named-term` | fact | the predicates and classes a query names | nl `Named` |
| `pin-now` | rewrite | `NOW()` → one literal | store `now.rs` |
| `bind-parameter` | rewrite | parameters → terms | script `Subst` |
| `limit-preview` | rewrite | cap the outermost LIMIT | nl `limited` |
| `probe-pattern` | rewrite | one pattern alone, in its GRAPH, limited (nl's repair evidence) | nl `Probe` |
| `service-values` | rewrite | a `SERVICE` replaced by the `VALUES` its target answered | designed in `docs/design/sparql-service.md` §4, not built |

**Scoping is not a rewrite, and stays that way.** The store confines a scoped read by
replacing the dataset, and refuses a constant graph outside the set by name
(`scope.rs:199-205`, `endpoints.rs:693-697`). Rewriting the algebra instead, for example
turning `GRAPH ?g` into `VALUES ?g { … }`, would make the authority boundary depend on the
rewrite being complete. Replacing the dataset does not depend on that. Scope keeps using the
`graph-read` fact to refuse early with a clear message. The dataset stays the boundary.

**The triple-term and NOW pre-scans stay text checks** (§1.2 item 10). They are deliberately
wider than the algebra fact, and a text check runs before the parse.

### "Visible in the debugger"

Each door already runs its facts in a fixed order. In the shared design, the door records the
chain (parsed → each fact → each rewrite → evaluated) as the views below. A person can then
see which transformation refused, rewrote or passed a query.

## Resource map

Following the resource-first method: names are singular, the type comes first, and each
level below is a partition by a named key. Every member is a function of a SPARQL text, given
by reference or inline as the `query=` or `update=` argument, as ikigai-sparql's doors already
take it.

### Sets

| Set | Name | What a member is |
| --- | --- | --- |
| algebra | `urn:sparql:algebra` | the parsed algebra of one SPARQL text |
| algebra, by form | `urn:sparql:algebra:form:query`, `urn:sparql:algebra:form:update` | that algebra for a query or an update |
| fact | `urn:sparql:fact` | every fact about every algebra |
| fact, by kind | `urn:sparql:fact:kind:{kind}` (`graph-read`, `cost`, `egress`, `repeatability`, `named-term`) | one fact about one algebra |
| rewrite | `urn:sparql:rewrite` | every named rewrite |
| rewrite, by name | `urn:sparql:rewrite:name:{name}` (`pin-now`, `bind-parameter`, `limit-preview`, `probe-pattern`, `service-values`) | one rewrite applied to one algebra with its arguments: the new algebra and a receipt |
| transformation | `urn:sparql:transformation` | the catalog: every fact kind and rewrite name, its version, and the spargebra it was pinned against |
| trace | `urn:sparql:trace:request:{id}` | one door's chain for one request: which facts and rewrites ran, in order, and which one refused |

### Atoms

**None.** Every set is a pure function of text and arguments. The only state is the kernel's
cache. `trace` is the exception if it is kept beyond the request; it is deferred, and today it
would be a debug log, not an atom.

### Compositions

- `algebra` = parse(text) under the door's bounds (`check_sparql`, `on_sparql_stack`), using
  the parser configuration named in the catalog.
- `fact:kind:{kind}` = one fold of the shared traversal (B2) over `algebra`.
- `rewrite:name:{name}` = transform(`algebra`, arguments), then the guarded printer (B1).
- **Stored text is where caching pays.** For a script, a feed mapping, a saved search or a
  draft, the text is already a resource. Its facts are cacheable, and golden-threaded to that
  text, so an edit recomputes exactly them. "Which graphs does this mapping read" becomes a
  cached read. Inline text costs microseconds to walk in-process and is not worth a kernel
  round trip; doors keep calling the functions directly.

### Views

| Set | Faces |
| --- | --- |
| `algebra` | `application/sparql-query` or `application/sparql-update` (the guarded print); `text/plain` (Jena SSE, `to_sse`) |
| `fact:kind:{kind}` | `text/turtle` (terms to be added to ikigai-vocab under `urn:ikigai:sparql#`, B6); `text/plain` (one line per item) |
| `rewrite:name:{name}` | the algebra faces of the result, plus a `text/plain` receipt ("NOW() pinned to …") |
| `transformation` | `text/turtle` |

### Spaces

All of these are module internals of ikigai-sparql's space. No new sealed name is needed. The
rule that matters is in §5: a door applies the transformations itself, from the caller's
capability. It never accepts an algebra, a fact or a rewritten text from a caller as proof
that a check was made.

## 4. Extensibility: does ikigai need Traqula's grammar?

**No. One shared algebra and traversal is enough.**

What Traqula offers (read 2026-12-16; v1.6.0 released 2026-12-15; MIT):

- Lexer and grammar builders on Chevrotain. A rule is replaced by name with `patchRule`, and
  the core README warns that this "break[s] the types".
- An AST with source locations, which regenerates "**exactly** the same query string" when
  positions are tracked. The generator's tests assert that round trip.
- A separate algebra, derived from SPARQLAlgebra.js, with `toAlgebra` and `toAst`. The algebra
  README says "we do not provide round tripping on algebra level".
- Ready-made engines for SPARQL 1.1, SPARQL 1.2, and 1.1 with SEP-0002's `ADJUST`.

What ikigai would use an extensible grammar for:

- **New functions** need no grammar. An IRI-named function is SPARQL's own extension point.
  spargebra parses it as `Function::Custom` (and `AggregateFunction::Custom` for aggregates
  registered with `with_custom_aggregate_function`).
- **`ADJUST`** is in spargebra already, as `Function::Adjust` behind the `sep-0002` feature
  (`$R/spargebra-0.4.9/src/algebra.rs:440-441`). It is not in the SPARQL 1.2 Working Draft of
  11 December 2026. SEP-0002's "evidence of consensus" is still "TODO".
- **Other query languages** (ikigai-sexpr's s-expressions, a drafter's plan) should compile
  *to the algebra* and be printed by the guarded printer. Building text by formatting, as
  `sexpr_to_sparql` does today, means the language never meets the shared checks until the
  text is parsed again.
- **Exact source round trip** is the one thing Traqula has that spargebra lacks. It matters to
  an editor that rewrites a person's query while keeping their prefixes and comments. No
  ikigai component does that today.

A second parser would also cost something. The walked algebra would no longer be the evaluated
algebra, unless the second parser lowered into spargebra, in which case its extensions would
have to be spargebra variants anyway. Two parsers that disagree about a query are an authority
hazard by themselves.

## 5. Security: the shared traversal must not widen any boundary

Scope (store reads), confinement (store updates), egress (SERVICE, LOAD), the dataset clause
(ledger #840), and the bounds (cost, size, time, nesting) are each an authority or resource
boundary. These rules hold for the shared code.

1. **One parse, and the walked value is the evaluated value.** No door evaluates text it
   printed from algebra it checked, unless it parses that text again and runs every check
   again on the new parse. Script and nl send printed text across the kernel to the store's
   door, which re-checks it. Keep that, and make it explicit.
2. **The traversal is exhaustive and has no default.** It lists every child of every variant
   of `GraphPattern`, `Expression`, `PropertyPathExpression`, `AggregateExpression`,
   `OrderExpression`, `GraphUpdateOperation`, the CONSTRUCT template, DESCRIBE, the dataset and
   `USING`. It has no `_` arm. It lives in ikigai-rdf, which turns on every shape-changing
   spargebra feature (`sep-0006`, `sparql-12`, and `sep-0002` with B2). That way a new variant
   fails to *compile* there, and no consumer accepts it silently. spargebra's enums are not
   `#[non_exhaustive]` (`$R/spargebra-0.4.9/src`), so this works.
3. **Facts that bound authority match without wildcards.** Their modules carry
   `#![deny(clippy::wildcard_enum_match_arm)]`. When a fact cannot decide a variant, its answer
   is the wide one: `Whole`, "reads any graph", or refuse. The store's `footprint` already
   works this way (`confine.rs:970`, `:1074-1076`).
4. **Only narrowing rewrites may run after the authority checks:** a constant for `NOW()`, a
   lower LIMIT. A rewrite that can add patterns or graph names (`bind-parameter`,
   `service-values`) runs *before* `graph-read` and the scope check. Script already does this:
   `shape` runs after `Subst` (`sparql.rs:703`).
5. **Scope stays a dataset replacement** (§3). The `graph-read` fact can only add an earlier,
   clearer refusal.
6. **A walker moves only with its pinning tests unchanged.** The PR that moves it runs them,
   with no edit to an expected value, against the shared code. A test that must change is a
   behavior change and needs its own item.

### The tests that pin each behavior today

In this repository:

- **Egress:**
  - `egress.rs`: `layer_one_finds_service_wherever_the_algebra_puts_it`,
    `layer_one_refuses_load_and_service_in_an_update`,
    `the_evaluator_refuses_service_without_layer_one`.
  - `tests/sparql_service_egress.rs`: `no_door_reaches_the_network_and_each_refusal_is_typed`,
    `a_query_without_service_is_untouched`, and the two `oxigraph_alone_…` controls under
    `http-client-probe`.
- **Dataset clause** (`tests/sparql_dataset_clause.rs`):
  `no_dataset_clause_keeps_the_union_default_graph`, `from_one_graph_answers_from_that_graph_only`,
  `from_two_graphs_merges_exactly_those`, `from_a_graph_that_does_not_exist_is_empty_not_the_union`,
  `from_named_alone_leaves_the_default_graph_empty`, `from_named_limits_the_graphs_graph_can_reach`,
  `every_query_form_honors_from`.
- **Shared-store authority** (`tests/shared_store_mount.rs`):
  `shared_store_queries_require_read_authority`,
  `federated_queries_do_not_require_shared_store_authority`.
- **Cost:**
  - `budget.rs` unit tests (`a_join_counts_…`, `a_graph_block_is_not_one_operand_…`,
    `a_wrapper_the_planner_can_erase_…`, `wrappers_that_survive_normalization_…`,
    `graph_blocks_split_across_…`, `an_update_counts_…` ×2, `constants_in_values_…`,
    `the_bounds_admit_at_the_bound_…`).
  - `tests/sparql_time_budget.rs`: `the_measured_planner_shapes_are_refused_before_planning`,
    `wrappers_the_planner_erases_do_not_hide_join_operands`,
    `the_ecosystems_largest_query_shape_is_inside_the_algebra_bounds`,
    `an_update_over_the_algebra_bounds_is_refused_before_it_runs`.
- **Nesting and stack:** every test in `tests/sparql_nesting.rs`, `tests/sparql_structural_depth.rs`.
- **Repeatability:** `crates/ikigai-rdf/src/algebra/tests.rs` (`graph_patterns_visit_every_child`,
  `expressions_visit_every_child`, `graph_depth_is_bounded_at_the_exact_limit`, and the rest),
  and `crates/ikigai-sparql/tests/repeatability.rs`.
- **Printing:** `tests/algebra_round_trip.rs` (this spike).

In ikigai-store 0.7.2:

- **Scope:**
  - `src/scope.rs` units: `a_graph_block_naming_another_tenant_matches_nothing`,
    `a_variable_graph_enumerates_only_the_permitted_set`, `a_from_clause_cannot_widen_the_confinement`,
    `a_dataset_clause_is_detected_exactly`, `nested_reads_of_another_graph_are_confined`,
    `a_property_path_cannot_walk_out_of_the_scope`, `nothing_reaches_a_graph_outside_the_set`.
  - `tests/read_scope.rs`: `a_scoped_read_cannot_reach_another_graph_by_any_shape`,
    `a_query_naming_its_own_dataset_is_refused`.
  - `tests/graph_outside_set.rs`: `a_constant_graph_outside_the_set_is_refused_wherever_it_appears`,
    `all_four_scoped_forms_refuse_it`.
  - `tests/multi_graph_read.rs`: `a_set_reaches_nothing_outside_itself`,
    `a_from_clause_is_still_refused_over_a_set`.
- **Confinement:**
  - `src/confine.rs`: `the_footprint_computes_what_the_whole_graph_computes`,
    `an_update_over_its_footprint_computes_what_it_computes_over_the_graph`.
  - `tests/graph_scope.rs`: `an_update_that_reaches_outside_the_graph_is_refused_in_full`,
    `a_scoped_update_cannot_read_another_graph`.
  - `tests/update_outside_graph.rs`: all eleven, including
    `a_constant_graph_outside_the_scope_is_refused_wherever_the_update_reads_it` and
    `a_pattern_that_reads_the_default_graph_is_refused`.
  - `tests/update_read_grant.rs`: `the_read_grant_rule_classifies_every_operation`.
- **Egress:** `src/service.rs`: `the_walk_finds_service_in_every_position`; `tests/service_egress.rs`.
- **Cost:** `tests/join_graph_blocks.rs`, `tests/join_normalized_wrappers.rs`.

Elsewhere:

- script `tests/sparql_service_egress.rs`: `a_fetching_script_is_refused_at_publish_and_reaches_no_network`.
- script `binding_substitutes_terms_into_the_algebra`, `a_graph_parameter_becomes_a_fixed_graph`.
- nl `tests/service_egress.rs`: `the_analysis_refuses_everything_the_stores_door_checks_refuse`.
- nl `tests/audit.rs`: `named_terms_in_expressions_and_negated_paths_are_checked`.
- markdown `tests/service_egress.rs`; intray `tests/match_service.rs`; shacl `tests/service_egress.rs`.

**Gaps to close before anything moves** (B5):

- The store's `graph_outside_set` case list has no `ORDER BY` EXISTS, no EXISTS inside an
  aggregate argument, and no `HAVING`.
- No test anywhere pins how a nested sub-SELECT modifier survives script's `bind` or nl's
  `limited`.

## Build items

Each item is one pull request with a bound. None starts before the decisions below.

| # | Item | Where | Bound | Done when |
| --- | --- | --- | --- | --- |
| B1 | **Guarded printer.** `algebra::print_query` / `print_update` refuse (typed `InvalidArgument`) any algebra where a `Slice`, `OrderBy`, `Distinct` or `Reduced` sits under the first `Project` of a modifier chain, the shape §1.3 mishandles. Otherwise they print with `Display` | ikigai-rdf `algebra` | one module, ≤ 200 lines plus tests; one day | `algebra_round_trip.rs` passes through the guard: every `EXACT` shape prints, every §1.3 shape is refused |
| B1a | Adopt B1 in `bind` and `limited`, and add the missing nested-modifier tests | ikigai-script, ikigai-nl | one PR each, ≤ 50 lines each | a script with a nested LIMIT is refused at publish with a message, or prints correctly once upstream is fixed |
| B2 | **Shared traversal.** `algebra::Node` (every node kind, including templates, DESCRIBE, dataset, `USING`, update operations) and one bounded iterative child enumerator, with `MAX_DEPTH` and `MAX_NODES` taken from the repeatability walk. Rebuild `repeatability_reasons` on it; enable `sep-0002` | ikigai-rdf | ≤ 400 lines; existing ikigai-rdf tests unchanged | `graph_patterns_visit_every_child` and `expressions_visit_every_child` pass unchanged; a new test lists every variant |
| B3 | **One cost walk.** Move `Cost` into ikigai-rdf (it is a join-shaped recursion, not a plain fold, so it keeps its own shape but ends the copy). ikigai-sparql's `budget` and `egress` call it | ikigai-rdf, ikigai-sparql | a move, ≤ 100 lines of change | every cost and egress test above passes unchanged |
| B3a | The store calls B3, and its `budget.rs` copy is deleted | ikigai-store | one PR | store cost and egress tests unchanged |
| B4 | **`graph-read` and `egress` facts** on B2, with authority-fact modules under `deny(clippy::wildcard_enum_match_arm)` | ikigai-rdf | ≤ 400 lines; a corpus test comparing them with the store's `scope`/`confine` answers and script's `Scan` on the union of their test cases | the corpus agrees, or each disagreement is listed in the PR as a decision |
| B4a | Move the store's `scope::pattern_graphs`, `reads_the_default_graph`, `confine::graphs_read` and `service.rs` walk onto B4, one PR each | ikigai-store | one walker per PR | that walker's pinning tests unchanged |
| B4b | Move script's `Scan` refusals and nl's `Named` onto B4. Unify the SERVICE refusal sentence, keeping each door's remedy | ikigai-script, ikigai-nl | one PR each | their egress tests unchanged except the wording, which is a stated change |
| B5 | Close the test gaps listed in §5 | ikigai-store, ikigai-script, ikigai-nl | tests only | the new tests pass against today's code |
| B6 | **Resources.** `urn:sparql:algebra:form:{form}`, `urn:sparql:fact:kind:{kind}`, `urn:sparql:rewrite:name:{name}` and `urn:sparql:transformation` with the faces in the resource map; vocabulary in ikigai-vocab | ikigai-sparql, ikigai-vocab | ≤ 500 lines; conformance recipe over every new endpoint | a stored feed mapping's `graph-read` is a cached read, cut when the mapping changes |
| B7 | ikigai-sexpr compiles to spargebra algebra and prints through B1 | ikigai-sexpr | ≤ 300 lines | its existing tests pass; the same s-expression yields the same text |

## Deferrals

| Deferred | Trigger to start | Check by |
| --- | --- | --- |
| Report the printer bug to Oxigraph | Needs an explicit decision (D3): this spike posts nothing outside ikigai-rs | 2027-01-31 |
| Drop B1's refusal | `a_nested_limit_offset_or_order_does_not_survive_the_printer` fails because the answers agree (a fixed spargebra; main's restructured printer is the candidate) | 2027-03-31, or the first spargebra 0.5 upgrade |
| Canonical algebra identity (relabel made-up blank nodes and variables) | A cache or dedupe keyed by meaning rather than text; or `the_same_text_parsed_twice_…` fails | 2027-06-30 |
| SSE reader (SSE → algebra) | An algebra must be stored or sent and read back as algebra (for example, the governed SERVICE design choosing to send SSE instead of text) | 2027-06-30 |
| The full algebra in RDF (beyond the facts) | A consumer needs to query query structure that the facts do not cover | 2027-09-30 |
| `trace` kept as an atom | Debugging needs traces after the request; a host debugger asks for them | 2027-06-30 |
| An extensible grammar, or Traqula-style exact source round trip | A syntax ikigai needs that spargebra cannot parse, or an editor that must rewrite a person's query and keep their text | 2027-06-30: re-read Traqula and spargebra 0.5 |
| `ADJUST` in queries | It enters the SPARQL 1.2 draft, or a consumer asks for it. B2 already turns `sep-0002` on so walkers compile with it; a door would still have to accept it | 2027-03-31 |
| Move the lexical triple-term and NOW pre-scans into the algebra | Never, unless spargebra stops rewriting escapes before tokenizing | 2027-12-31 |

## Decisions for Brian

1. **No Traqula port and no extensible grammar.** Build one exhaustive traversal and one
   guarded printer over spargebra, then facts and rewrites on them (§4). *Recommended.*
2. **Where the shared code lives.** Recommended: ikigai-rdf's `algebra` module, behind
   `sparql-algebra`.
   - ikigai-store does not depend on ikigai-sparql, and script and nl depend on neither.
     All of them can take `ikigai-rdf` with `default-features = false,
     features = ["sparql-algebra"]`, which adds only core, oxrdf, oxttl and spargebra
     (`crates/ikigai-rdf/Cargo.toml`).
   - The repeatability walk is already there, and the store and markdown already use it.
   - The alternatives are ikigai-sparql (pulls oxigraph into script and nl) or a new crate
     (one more thing to publish in lockstep).
3. **The printer bug.**
   - (a) Guard it locally now (B1, B1a). *Recommended.*
   - (b) Whether to report it to Oxigraph. That would post outside ikigai-rs, which this spike
     was told not to do, so it is your call.
4. **ikigai-script 0.7.0 and ikigai-nl 0.8.0 are affected** (§1.3). This worker cannot file
   ledger items. Recommended: one item each, tied to B1a.
5. **Scope stays a dataset replacement plus refusal, never an algebra rewrite** (§3, §5 rule
   5). *Recommended.*
6. **Facts become kernel resources for stored text only** (§Resource map, Compositions).
   Inline text stays an in-process call. *Recommended.*
7. **One SERVICE refusal sentence across all doors**, each door adding its own remedy (B4b).
   Changes three wordings people see today. *Recommended*, as a stated change in each PR.
8. **What "graphs read" means in one answer** (§1.2 item 3). Recommended: the `graph-read`
   fact reports each part separately (constants, variable graph, default graph, dataset
   clauses, template targets). Each door decides what to refuse from those parts. There is no
   single merged list.
