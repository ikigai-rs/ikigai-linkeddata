# One SPARQL algebra as a resource, with rewrites as named transformations, on spargebra

A design spike (ledger #5036), not code. Its only code is one characterization test,
`crates/ikigai-sparql/tests/algebra_round_trip.rs`. The question was whether ikigai should
build a SPARQL transreptor like Traqula. Every claim about what exists today cites the source
it was read from:

- `$R` is the crates.io registry checkout of each crate at the version named.
- "store main", "script main" and so on are each repository's GitHub `main` on 2026-12-16.
- Line numbers in this repository are at commit `cb63e3c`.
- Revised 2026-12-23 after the first review of PR #108: the second printer defect, B1
  respecified, ikigai-script's run path, the upgrade section, depth and capability rules, and
  ikigai-gonk added to the inventory.
- Revised again 2026-12-23 after the second review of PR #108 (at `55aeb86`): the expression
  and update printer defects, the right-nested `Join`, a modifier below a select expression,
  B1 respecified as repair plus net starting from ikigai-script PR 52, option A's incomplete
  condition, B2's node bound as the caller's argument, and trace authority for the operator
  only. The test's prototype repair is removed: PR 52 is the prototype.

**The verdict is at the end.** Do not port Traqula, and do not build an extensible grammar.
Build one exhaustive traversal of spargebra's algebra and one repairing printer, in ikigai-rdf's
`algebra` module. Then move the existing walkers onto them one at a time, each behind the tests
that pin it today. The algebra becomes a resource through its text faces, and each analysis is
a named fact or rewrite over it. One finding needs action before any of that:
**spargebra 0.4.9's printer changes the meaning of some queries and updates in several ways
(four families, below), and ikigai-script
0.7.0 runs what that printer writes, on every run of a SPARQL script** (§1.3). The live
defect is now separate ledger work for ikigai-script and ikigai-nl. The shared printer (B1)
replaces their local repairs later.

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
| `$R/spargebra-0.4.9/src/algebra.rs:671-792` (`Display for GraphPattern`), `src/parser.rs:544-572` (`new_join`), `:1460-1525` (group filters), `:715-740` (modifier order), `src/update.rs:278-282` | the second printer defect, and why the wrap repair reparses exactly | 2026-12-23 |
| https://github.com/oxigraph/oxigraph `lib/spargebra/src/algebra.rs` at `8ee0d5f` | each `Display for GraphPattern` arm compared with 0.4.9's (§1.3); `Display for Expression` (`:224-310`, every arithmetic, unary and comparison operand parenthesized), read 2026-12-23 | 2026-12-23 |
| https://github.com/oxigraph/oxigraph `lib/spargebra/src/update.rs:388-430` at `8ee0d5f` (`Display for DeleteInsertOperation`: a bare `WITH <g>` printed as `WITH`, and `INSERT {}` written when both templates are empty) | §1.3 Defect 4 | 2026-12-23 |
| https://github.com/ikigai-rs/ikigai-script/pull/52 at `f2ff8af58bae0ae5cb8b5c736217ad93031141a2`: `src/faithful.rs` (repair, `normalize`, the net), `tests/faithful.rs`, `tests/faithful_differential.rs` | the local repair and net B1 starts from (§B1) | 2026-12-23 |
| `$R/ikigai-script-0.7.0/src/endpoints.rs:819` (publish, `analyze`) and `:1467` (`plan_sparql`, `bind`) | where script prints | 2026-12-23 |
| `$R/oxigraph-0.5.11/Cargo.toml:121,129` and `$R/oxigraph-0.5.14/Cargo.toml:129,137` | both enable `spargebra/sep-0002` | 2026-12-23 |
| https://github.com/ikigai-rs/ikigai-gonk `src/web.rs:4696-4705` (`query_form`) and `src/sparql.rs:370-470` (`MAX_NESTING` 64, `MAX_QUERY_BYTES` 32 KiB) at `a22d71f` | gonk's own parse and bounds | 2026-12-23 |

## Why

ikigai parses SPARQL with spargebra in ten crates and 27 files, and most walk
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
| gonk `src/web.rs:4696` `query_form` (gonk main `a22d71f`) | query | the form (select, ask, construct, describe), to route the protocol face | none | no. Its own text bounds in `src/sparql.rs` (`MAX_NESTING` 64, `MAX_QUERY_BYTES` 32 KiB, a third copy of the nesting scan) run first |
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
9. **Text bounds exist three times.** ikigai-sparql's and the store's `limits.rs` share
   `MAX_SPARQL_NESTING` 64 and a 1 MiB byte bound. ikigai-gonk's `sparql.rs` has its own scan,
   also at 64 deep, with a 32 KiB query bound.
10. **Parse count.** nl parses one draft at least four times. `Probe::all` (`check.rs:640`) parses
   *printed* text outside `on_sparql_stack`.
11. **Text checks that are algebra facts.** "May build a triple term" and "may call NOW()" are
    lexical scans, in ikigai-sparql's `stored.rs` and in the store's `depth.rs` and `now.rs`.
    They are lexical on purpose: they over-approximate and also catch `\u` escapes, which are
    rewritten before tokenizing. They should stay text checks (§3).

### 1.3 The printer changes meaning (found by this spike)

`tests/algebra_round_trip.rs` checks what survives text → algebra → text → algebra on the
spargebra this workspace resolves (0.4.9). Four families of shapes do not survive: a
sub-SELECT's modifiers (Defect 1), a nested group's FILTER or a right-nested join (Defect 2),
arithmetic and unary operands (Defect 3), and two update forms (Defect 4). Each causes a wrong
answer, wrong writes, or text that does not parse. Each is pinned in the test twice: the answer
(or writes) of the source, and of the printed text.

**Defect 1: a sub-SELECT's modifiers move to the outer query.** `SparqlGraphRootPattern`'s
`Display` (`$R/spargebra-0.4.9/src/algebra.rs:1223-1260`) peels `OrderBy`, `Distinct`,
`Reduced` and `Slice` in a loop, and keeps going past the first `Project`. A modifier that
belongs to the sub-SELECT overwrites the outer one, and the outer one is lost:

```text
SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } ORDER BY ?s LIMIT 3 } } ORDER BY DESC(?s) LIMIT 1
  prints as
SELECT ?s WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o . } ORDER BY ASC(?s) } } ORDER BY DESC(?s) LIMIT 3
```

| Source shape | Rows before → after printing | Test |
| --- | --- | --- |
| `… LIMIT 3 } } OFFSET 1` | 2 → 3 | `a_nested_limit_offset_or_order_does_not_survive_the_printer` |
| `… OFFSET 1 } } LIMIT 3` | 3 → 4 | same |
| `… ORDER BY ?s LIMIT 3 } } ORDER BY DESC(?s) LIMIT 1` | 1 → 3 | same |
| `SELECT ?p WHERE { { SELECT DISTINCT ?s ?p WHERE { ?s ?p ?o } } }` (the inner DISTINCT becomes the outer's) | 5 → 3 | `a_nested_groups_filter_or_distinct_does_not_survive_the_printer` |
| `SELECT ?s (1 AS ?one) WHERE { { SELECT ?s WHERE { ?s <urn:p> ?o } LIMIT 2 } } OFFSET 1`: the printer folds the `Extend` into the projection and keeps peeling, so the inner `LIMIT 2` replaces the outer `OFFSET 1`. A repair that stops its root chain at the first `Extend` (the first prototype's `fix_root`) misses it; PR 52's `phase` treats a foldable `Extend` as a fifth modifier | 1 → 2 | same |

**Defect 2: a nested group's FILTER escapes.** `Display for GraphPattern`
(`algebra.rs:685-728`) prints the left side of `Join`, `LeftJoin`, `Minus` and `Lateral`, and
the inner side of `Extend` and `Filter`, without braces. When that side is a `Filter`, the
reparse makes it a filter of the *outer* group, where more variables are bound. The parser
keeps a nested group's filter inside that group (`parser.rs:1467-1468`), so the source and the
printed text mean different things. A `Filter` that is the whole right side of `LeftJoin` is
printed inside the OPTIONAL's braces, and is reparsed as the OPTIONAL's join condition, which
sees the left side's variables.

| Source shape | Answer before → after printing | Test |
| --- | --- | --- |
| `SELECT ?s ?x WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } VALUES ?x { 2 } }` (Join) | 1 row → 0 | `a_nested_groups_filter_or_distinct_does_not_survive_the_printer` |
| `SELECT ?s WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } BIND(2 AS ?x) }` (Extend; with `?x` projected the root printer moves the BIND into the projection and the answer happens to survive) | 1 → 0 | same |
| `SELECT * WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } LATERAL { VALUES ?x { 2 } } }` | 1 → 0 | same |
| `SELECT * WHERE { { VALUES ?s { 1 } FILTER(!BOUND(?x)) } MINUS { VALUES ?s { 7 } } VALUES ?x { 2 } }` (Minus, with a pattern after it) | 1 → 0 | same |
| `SELECT * WHERE { VALUES ?x { 1 } { VALUES ?y { 5 } OPTIONAL { VALUES ?x { 2 } } VALUES ?z { 3 } } }` (a `Join` on the right of a `Join`, printed without braces: the OPTIONAL now joins `?x = 1`'s row and is dropped) | 0 → 1 | same |
| `SELECT * WHERE { { ?s <urn:type> ?c FILTER NOT EXISTS { ?s <urn:label> ?o } } ?s ?p ?o }`, where one subject has a label and one has none | 2 → 4 | same |
| `SELECT * WHERE { VALUES ?a { 1 } OPTIONAL { { VALUES ?b { 2 } FILTER(BOUND(?a)) } } }` | `?b` unbound → `?b = 2` | `an_optionals_nested_filter_becomes_its_join_condition` |
| `DELETE { ?s ?p ?o } WHERE { { ?s <urn:type> ?c FILTER NOT EXISTS { ?s <urn:label> ?o } } ?s ?p ?o }` (printed through `update.rs:278-282`) | deletes `<urn:s2>`'s 2 quads → also deletes 2 of `<urn:s1>`'s 3 | `a_delete_where_with_a_nested_filter_deletes_more_once_printed` |

**Arm by arm against Oxigraph main** (`8ee0d5f`, read 2026-12-23, not built). Main braces a
`Filter` on the left of `Join`, `LeftJoin`, `Lateral` and `Minus`, as the inner of `Filter`
and `Extend`, and as the right of `LeftJoin`. Its comments say why ("to avoid the filter to be
pushed at the root", "to be considered as the left join filter"). It also braces every right
side of `Join` that is not a plain block, a `Join` included, and it replaces the root printer.
Further cases found by that comparison:

- `Minus { left: Filter }` prints without braces. The answer survives only when nothing follows
  the MINUS in that group: a pattern after it binds more variables before the escaped filter
  runs (the MINUS row above, 1 → 0). The first revision of this note said "the answer
  survives"; that was wrong.
- `Filter { inner: Filter }` prints as two filters in one group, which reparse as one `&&`
  filter. Same answers, unequal algebra.
- `Join { right: Join }` prints without braces and reparses left-associated. The first revision
  said "same answers"; that is false when the right `Join` holds an OPTIONAL, MINUS, BIND or
  FILTER (the right-nested row above, 0 → 1). Wrapping it as `Join { empty, Join }` does not
  help either: 0.4.9 prints a `Join` on the right without braces whatever it holds. The repair
  makes joins left-deep instead, as PR 52 does. (The first revision's case,
  `{ ?o ?q ?r . ?r ?t ?u }`, parses to one BGP and tested nothing:
  `a_join_written_as_one_group_parses_to_one_bgp`.)
- A `Filter` inside `EXISTS` is printed by the same arms, so every case above also occurs
  inside a FILTER EXISTS pattern.

**Defect 3: arithmetic and unary operands lose their parentheses.** `Display for Expression`
in 0.4.9 writes `Add`, `Subtract`, `Multiply` and `Divide` as `{a} op {b}`, and `UnaryPlus`,
`UnaryMinus` and `Not` as `+{e}`, `-{e}`, `!{e}`, with no parentheses around an operand that
binds more loosely. Main (`8ee0d5f`, `algebra.rs:268-300`) writes `({a} - {b})` and `-({e})`.

| Source | Printed | Answer before → after | Test |
| --- | --- | --- | --- |
| `BIND(10 - (?v - 1) AS ?x)`, `?v = 5` | `10 - ?v - 1` | 6 → 4 | `arithmetic_loses_its_parentheses_once_printed` |
| `BIND((?v + 1) * 2 AS ?x)` | `?v + 1 * 2` | 12 → 7 | same |
| `BIND(-(?v - 4) AS ?x)` | `-?v - 4` | -1 → -9 | same |
| `DELETE { ?s <urn:v> ?v } WHERE { ?s <urn:v> ?v FILTER(10 - (?v - 1) > 5) }`, values 5 and 1 | `10 - ?v - 1 > 5` | deletes both → keeps `<urn:a>`'s 5 | `a_delete_whose_filter_uses_arithmetic_deletes_less_once_printed` |
| `FILTER(!(!(?v > 1)))` | `!!(?v > 1)` | not SPARQL 1.1 (`UnaryExpression` takes a `PrimaryExpression`); spargebra 0.4.9 accepts it and reads it back equal, another engine (a SERVICE endpoint) may refuse it | `nested_unary_operators_print_without_parentheses` |
| `BIND(-(-(1)) AS ?x)` | `--1` | does not parse | same |

**Defect 4: two update forms.** `Display for GraphUpdateOperation` in 0.4.9:

- prints `WITH <g>` (parsed as `using: Some { default: [g], named: None }`, every named graph
  readable) as `USING <g>`, which reads back as *no* named graph. A `GRAPH <g>` block in the
  WHERE then matches nothing. `WITH <urn:g> DELETE { ?s <urn:v> ?v } WHERE { ?s <urn:v> ?v
  FILTER NOT EXISTS { GRAPH <urn:g> { ?s <urn:k> ?k } } }` keeps `<urn:a>`'s protected value as
  written and deletes it once printed
  (`with_prints_as_using_so_a_graph_block_in_the_where_matches_nothing`). Main prints a bare
  `WITH` (`update.rs:393-401`).
- prints an operation whose DELETE and INSERT templates are both empty (`DELETE { } WHERE …`,
  `INSERT { } WHERE …`) as `WHERE { … } ;`, which does not parse
  (`an_update_with_both_templates_empty_prints_text_that_does_not_parse`). Main writes
  `INSERT { }` in that case (`update.rs:409`).

**Measured at scale (by the second review of PR #108, not rerun here).** Over 60,000 generated
cases, the first prototype repair changed 1,486 answers, and ikigai-script PR 52's repair
changed none and refused 2. That is why B1 starts from PR 52's code (§B1).

**What ikigai-script 0.7.0 does with this.** Publish calls `analyze`
(`$R/ikigai-script-0.7.0/src/endpoints.rs:819`), which checks the source and does not print.
Every *run* calls `plan_sparql`, which calls `bind` (`:1467`). `bind` substitutes parameters,
clears the dataset clauses, and returns `query.to_string()` as the text the store runs
(`src/sparql.rs:704-711`). So a published script is printed again on every run, and the store
answers the printed text, not the reviewed source. This was run outside the repository, in a
scratch crate depending on `ikigai-script = "=0.7.0"` (spargebra 0.4.9, rustc 1.100.1), with
`bind(src, &SparqlDoor::store(), &Default::default())`:

```text
source: SELECT ?s FROM <urn:g> WHERE { { SELECT ?s WHERE { ?s ?p ?o } ORDER BY ?s LIMIT 3 } } ORDER BY DESC(?s) LIMIT 1
bound:  SELECT ?s WHERE { { SELECT ?s WHERE { ?s ?p ?o . } ORDER BY ASC(?s) } } ORDER BY DESC(?s) LIMIT 3
```

Defect 2 reaches an UPDATE script by the same path. The hub has confirmed that a DELETE sent
through 0.7.0's `bind` deletes a row its author protected with a nested filter.
ikigai-nl 0.8.0's `limited` prints the same way (`check.rs:779`), so a preview can differ from
the draft a person publishes. That was found by reading the code; it was not run.

No defect adds a graph name. Defect 4's `WITH` case changes the dataset, but only narrows it
(no named graph instead of every one), and the store's door checks again what it receives, so
none widens *graph* authority. Within the graphs the caller may write, though, Defects 2, 3 and
4 change which quads an update deletes or inserts. That is an
integrity harm, not only a wrong answer. It is the strongest argument in this note for one
shared printer that prints correctly. The live fix is separate ledger work for ikigai-script and
ikigai-nl (§Upgrade).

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
| algebra → text → algebra | **Equal for the listed shapes only**: the `EXACT` list (SELECT over BGPs, paths, OPTIONAL, MINUS, FILTER (NOT) EXISTS, BIND, VALUES, `GRAPH`, `FROM`, `SERVICE`, LATERAL, one level of ORDER BY / LIMIT / OFFSET, `BASE`, triple terms), where no `Filter` is the unbraced side of another operator. It is **not** equal for the same operators in the §1.3 arrangements | `listed_shapes_survive_a_print_and_a_parse_exactly` |
| algebra → text → algebra | **Not equal, same answers.** ASK, CONSTRUCT, DESCRIBE, aggregates and DELETE WHERE are printed with an extra sub-SELECT, so the text is not a fixed point | `wrapped_forms_are_not_equal_algebra_but_answer_the_same` |
| algebra → text | **Wrong**, in queries and in update WHERE clauses (§1.3): a LIMIT, OFFSET, ORDER BY or DISTINCT on a sub-SELECT under an outer SELECT, also below a select expression (Defect 1); a nested group's FILTER on the unbraced side of Join, LeftJoin, Lateral, Minus or Extend, or as the whole right side of OPTIONAL, and a Join on the right of a Join (Defect 2); an arithmetic or unary operand that binds more loosely (Defect 3); `WITH <g>` printed as `USING <g>` (Defect 4) | `a_nested_limit_offset_or_order_does_not_survive_the_printer`, `a_nested_groups_filter_or_distinct_does_not_survive_the_printer`, `an_optionals_nested_filter_becomes_its_join_condition`, `a_delete_where_with_a_nested_filter_deletes_more_once_printed`, `arithmetic_loses_its_parentheses_once_printed`, `a_delete_whose_filter_uses_arithmetic_deletes_less_once_printed`, `with_prints_as_using_so_a_graph_block_in_the_where_matches_nothing` |
| algebra → text → parse | **Does not parse** for `-(-(e))` and for an update whose templates are both empty; **not SPARQL 1.1** (spargebra accepts it) for `!(!e)` (Defects 3, 4) | `nested_unary_operators_print_without_parentheses`, `an_update_with_both_templates_empty_prints_text_that_does_not_parse` |
| algebra → text (size) | **Deeper than written.** Each `Or` and `And` is printed in its own parentheses, so a 300-term `\|\|` FILTER, 2 brackets deep as written, prints about 300 deep: over the doors' nesting bound of 64 | `a_wide_or_is_admitted_flat_and_printed_deep` |
| algebra → repair → text → parse, compared in normal form (B1) | Not in this repository. ikigai-script PR 52 is the prototype; its `tests/faithful.rs` and `tests/faithful_differential.rs` are B1's bar (§B1) | PR 52 at `f2ff8af` |
| algebra → SSE (`to_sse`) | One way. spargebra has no SSE reader. ikigai-sexpr can read SSE as a datum, but nothing maps that datum back to algebra | `$R/spargebra-0.4.9` (no reader); `$R/ikigai-sexpr-0.6.1` |
| s-expression → SPARQL (ikigai-sexpr) | One way: text built by formatting, a SELECT-over-BGP subset; no SPARQL → s-expression direction | `$R/ikigai-sexpr-0.6.1/src/lib.rs:557-643` |
| algebra → RDF | Does not exist | n/a |

Two consequences follow.

- **Identity.** A cache key or golden thread for "this algebra" must be the digest of the
  *source text* plus the parser configuration: base IRI, custom aggregates, and spargebra's
  features. It must never be the algebra value, because two parses of one text are unequal.
  Canonical relabeling of the made-up names is deferred (§Deferrals).
- **Printing goes through one printer.** Only the printer this design adds (B1) may turn
  algebra into text that anything runs. It repairs the shapes 0.4.9 misprints (§1.3, B1), and
  its net refuses, with a message that says so, the rare text it still cannot print
  faithfully or that prints over the bounds.

### Declared transreptors and the SSE face

| Transreption | Declared? | Lossy? |
| --- | --- | --- |
| `application/sparql-query` / `application/sparql-update` text → algebra | Yes. It is the parse every door already does, under `check_sparql` and `on_sparql_stack`. B6 declares it as the reader of the `algebra` set | Yes. Prefixes, comments, abbreviations and literal spellings are lost, and two parses make up different names |
| algebra → `application/sparql-query` / `application/sparql-update` (B1's printer) | Yes, as the `algebra` set's text face | Not lossy in meaning once B1 lands: the reparse is an equal algebra for every shape tested. The text is not the source text |
| algebra → SSE | Yes, as a `text/plain` face, documented as Jena SSE written by `to_sse` | One way: there is no SSE → algebra reader (deferred) |

**SSE and ikigai-sexpr's `text/x-sexpr`.** They are different languages that both use
parentheses. SSE is Jena's notation for the algebra itself: `(project (?s) (bgp …))`.
ikigai-sexpr's `text/x-sexpr` is a small query language that `sexpr_to_sparql` compiles to
SPARQL text. ikigai-sexpr can read SSE as a datum, but it does not interpret it. So the
algebra's SSE face is **not** labeled `text/x-sexpr`. Doing so would invite feeding algebra to
a language that means something else. The SSE face stays `text/plain` until an SSE reader
exists (deferred). B7 compiles `text/x-sexpr` *to* the algebra.

## 3. Rewrites and facts as named transformations

Two kinds of transformation are named. A **fact** maps algebra to a small value. A **rewrite**
maps algebra to algebra and returns a receipt of what it changed. Each one is a pure function
of (source text digest, parser configuration, transformation name and version, arguments), so
the kernel can cache it as any pure composition.

| Name | Kind | What it is | Today |
| --- | --- | --- | --- |
| `graph-read` | fact | the dependency set (see "Dependencies of an answer" below): constant `GRAPH` names, whether `GRAPH ?g` occurs, whether the default graph is read, `FROM`/`FROM NAMED`, `USING`/`USING NAMED`/`WITH`, DELETE and INSERT template targets, each as its own field | store `scope`, `confine::graphs_read`, script `Scan`, all partial |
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

**The triple-term and NOW pre-scans stay text checks** (§1.2 item 11). They are deliberately
wider than the algebra fact, and a text check runs before the parse.

### Dependencies of an answer

A door that caches an answer golden-threads it to what the answer read. With `graph-read`, the
door does not guess that list. It takes it from the fact and the dataset it built:

- every constant `GRAPH <g>` name, and every `FROM` / `FROM NAMED` graph, is a dependency;
- a default-graph read makes every graph in the door's default graph a dependency (for
  ikigai-sparql, every `graph=` source; for the store, the union or the scoped set);
- **`GRAPH ?g`** can read any named graph in the dataset, so the dependencies are every named
  graph of the dataset the door built: the `graph=` list, the scoped set, or `FROM NAMED`.
  Never "every graph in the store": the dataset is what bounds `?g`, as it is for scope (§3).
  When that dataset is "all named graphs of a live store", the answer is uncacheable, as
  ikigai-sparql's live doors already are.

So the dependency set is a function of (`graph-read`, the door's dataset), computed by the door.
The fact alone never widens what is cached against.

### "Visible in the debugger"

Each door already runs its facts in a fixed order. In the shared design, the door records the
chain (parsed → each fact → each rewrite → evaluated) for one request as a `trace`, with the
view below, and B8 builds it. A person can then see which transformation refused, rewrote or
passed a query. Keeping traces after the request stays deferred.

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
| trace | `urn:sparql:trace:request:{id}` | one door's chain for one request: which facts and rewrites ran, in order, and which one refused (B8) |

#### Endpoints, verbs and capabilities

| Endpoint | Verb | Arguments | `requires` |
| --- | --- | --- | --- |
| `urn:sparql:algebra:form:{form}` | source (read) | `query=` or `update=` (inline or by reference), optional `base=` | `urn:cap:sparql:query`, as the query doors (`lib.rs:316`). Parsing an update does not run it, so `urn:cap:sparql:update` is not required |
| `urn:sparql:fact:kind:{kind}` | source (read) | the same, plus nothing else | `urn:cap:sparql:query` |
| `urn:sparql:rewrite:name:{name}` | source (read) | the same, plus the rewrite's own (`bind-parameter`: the parameter values; `limit-preview`: `limit=`) | `urn:cap:sparql:query` |
| `urn:sparql:transformation` | source (read) | none | none: it is the catalog, a constant of the build |
| `urn:sparql:trace:request:{id}` | source (read) | none | `urn:cap:sparql:trace` (new), held by the host operator only. See below |

**A stored text is read under the caller's own authority.** When `query=` is a reference, the
endpoint resolves it with the caller's capability, through the kernel, as `graph=` sources are
resolved today. These endpoints never read a text the caller could not read directly, and a
fact about a stored text is cached per text, not per caller. Holding the fact gives nothing the
text did not.

**Who may read a trace.** A trace shows another request's query text, its arguments and which
check refused it. That can disclose another caller's graph names and parameters. So it is not
under `urn:cap:sparql:query`. It requires a separate `urn:cap:sparql:trace`, which the host
grants to its operator. **Operator only.** The kernel refuses a caller without an endpoint's
declared `requires` before the endpoint runs, so "a caller may also read its own trace" could
not work beside `requires urn:cap:sparql:trace`. A per-caller trace would be a separate name
with its own declaration; it is not proposed (§Deferrals).

### Atoms

**None.** Every set is a pure function of text and arguments. The only state is the kernel's
cache. `trace` is the exception if it is kept beyond the request; it is deferred, and today it
would be a debug log, not an atom.

### Compositions

- `algebra` = parse(text) under the door's bounds (`check_sparql`, `on_sparql_stack`), using
  the parser configuration named in the catalog.
- `fact:kind:{kind}` = one fold of the shared traversal (B2) over `algebra`.
- `rewrite:name:{name}` = transform(`algebra`, arguments), then the repairing printer (B1).
- **Stored text is where caching pays.** For a script, a feed mapping, a saved search or a
  draft, the text is already a resource. Its facts are cacheable, and golden-threaded to that
  text, so an edit recomputes exactly them. "Which graphs does this mapping read" becomes a
  cached read. Inline text costs microseconds to walk in-process and is not worth a kernel
  round trip; doors keep calling the functions directly.

### Views

| Set | Faces |
| --- | --- |
| `algebra` | `application/sparql-query` or `application/sparql-update` (the repairing print, B1); `text/plain` (Jena SSE, `to_sse`) |
| `fact:kind:{kind}` | `text/turtle` (terms added to ikigai-vocab under its namespace `https://ikigai-rs.dev/ns#`, B6); `text/plain` (one line per item) |
| `rewrite:name:{name}` | the algebra faces of the result, plus a `text/plain` receipt ("NOW() pinned to …") |
| `transformation` | `text/turtle` |
| `trace:request:{id}` | `text/plain` (one line per step: name, version, outcome, the refusal message if any); `text/turtle` |

**Naming nodes in the Turtle faces.** No blank nodes, and never spargebra's made-up names. The
subject of a fact is the fact's own endpoint IRI, with the digests of the text and of the base
IRI in the identifier, because `base=` changes what relative IRIs mean and so changes the fact:
for example `urn:sparql:fact:kind:graph-read:text:{sha256}:base:{sha256}`, with `base:none`
when no base is given. Each item under it is named by its
content: a graph read is the graph's own IRI under `ik:readsGraph`. A variable graph is the
literal flag `ik:readsVariableGraph true`, not the variable's name, because `?g` may be a made-up
name. A SERVICE is `ik:callsService` with its IRI or `ik:callsVariableService true`. The
identifiers are deterministic, so two parses of one text give the same Turtle even though their
algebras are unequal.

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
  *to the algebra*, so the shared facts check them (B7 keeps its own formatter for its text). Building text by formatting, as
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
- No test anywhere pins how a nested sub-SELECT modifier or a nested group's FILTER survives script's `bind` or nl's
  `limited`.

## Upgrade from older versions

ikigai-script stores the *source* text at publish and binds and prints it at every run
(§1.3). So a script published under an older release is never re-published by these items;
it meets the new code at its next run.

| Item lands | A script published under ikigai-script ≤ 0.7.0 | What its owner is told |
| --- | --- | --- |
| B1a (script and nl print through B1's repairing printer) | **Still runs, with a corrected answer** when its source has a §1.3 shape. Its answer becomes what its source means. An UPDATE script stops deleting or inserting what its nested filter excluded. Every other script means what it meant before (the net compares meanings), so its answer does not change. One whose printed text is over the bounds is refused with the message in §B1 | The release notes of the script and nl versions name the four defect families and the shapes. Owners whose stored scripts have a §1.3 shape are told directly: B1a includes a one-off scan of stored scripts on each host that upgrades, which lists them. The scan reads the sources with the operator's authority and prints nothing |
| B1a, for a script published under a release that already has the local repair (ikigai-script with PR 52) | **Its answers must not change.** The local repair already gave it its source's answer; B1 must give the same. This is why B1a's done-when is every test in `tests/faithful.rs` and `tests/faithful_differential.rs` passing unchanged. A script the local net refused stays refused or now runs with its source's answer, never another answer | Nothing, unless a refusal goes away; then the release notes say which shapes now run |
| B2 (shared traversal in ikigai-rdf) | No change: it is internal to ikigai-rdf, and its depth rule (below) admits everything the doors admit | Nothing |
| B4a (store walkers onto `graph-read` and `egress`) | No change: each move keeps its pinning tests unchanged (§5 rule 6). A query the store refused before is still refused, and one it ran still runs | Nothing. A disagreement found by B4's corpus is its own stated decision, with release notes |
| B4b (script `Scan` and nl `Named` onto B4) | Still runs. Publish checks a script once, so a published script was never LATERAL (refused at publish as if SERVICE) and never SERVICE. B4b admits LATERAL at publish for *new* scripts. A refusal at run time (`plan_sparql` re-checks) can only differ in wording | The SERVICE refusal sentence changes (Decision 7). The release notes quote the old and new sentences |

If the refusal design (B1, option A) were chosen instead, a stored script with a §1.3 shape
would be **refused at its next run**, and its owner told to restructure the query. That would
break scripts that were working. It is one reason this note recommends the repair (B1).

## Build items

Each item is one pull request with a bound. None starts before the decisions below.

### B1: a refusal or a printer that prints correctly

**Option A, a refusal with an exact condition.** The first version of this note had B1 refuse
"a `Slice`, `OrderBy`, `Distinct` or `Reduced` under the first `Project`". That is wrong twice.
The parser puts `OrderBy` *under* `Project` (`$R/spargebra-0.4.9/src/parser.rs:721-735`), so the
rule refuses every plain ORDER BY query. It also misses Defect 2. An exact condition has to
follow the parser's order: a root chain is `Slice`? `Distinct`|`Reduced`? `Project`? `OrderBy`?,
each at most once, in that order. Refuse when:

- in any root chain (the query or update root, and every pattern the printer reaches through
  its `p =>` arm), a modifier appears out of that order or a second time; or
- a `Filter` is the left side of `Join`, `LeftJoin` or `Lateral`, or the inner side of
  `Extend`, or the whole right side of `LeftJoin`, anywhere, `EXISTS` patterns included.

**That condition is incomplete**, and finding the complete one is a reason against option A.
It misses a `Filter` on the left of `Minus` (the answer changes when a pattern follows the
MINUS, §1.3), a `Join` on the right of a `Join`, a modifier below a foldable select
expression, every arithmetic and unary operand (Defect 3), and `WITH` and empty templates
(Defect 4). Each review of this note has found more shapes; a refusal that misses one runs the
wrong query silently, where a repair with a net (option B) refuses it. Option A also refuses
queries people write, and the §1.3 scripts already stored would be refused at their next run
(§Upgrade).

**Option B, repair plus net (recommended).** B1 starts from ikigai-script PR 52's
`src/faithful.rs` (`f2ff8af`), which is the prototype; this repository's test no longer carries
one. It has two parts.

1. **Repair.** Before printing with 0.4.9's `Display`, rewrite the algebra so the printer
   brackets what it would leave bare: joins made left-deep (join is associative, so no `Join`
   is the right of one); a child the printer leaves unbraced replaced by `Join { left: empty
   Bgp, right: child }` (the empty group is join's identity, and the printer braces it); a
   modifier out of the parser's order in a root chain, counting a foldable `Extend` as a fifth
   modifier, braced as a sub-SELECT; an arithmetic or unary operand that binds more loosely
   wrapped as `COALESCE(e)`, which means `e`. It recurses through `EXISTS`, `GRAPH`, `UNION`,
   `MINUS`, `OPTIONAL`, `SERVICE` and sub-SELECTs.
2. **Net**, after printing, every time:
   - check the printed text against the door's length and nesting bounds (64 levels today)
     *before* parsing it. Printing can deepen: a 300-term `||` FILTER is admitted as written
     but prints about 300 brackets deep (`a_wide_or_is_admitted_flat_and_printed_deep`);
   - parse the printed text again;
   - compare the normal form of the reparse with the normal form of the algebra it was printed
     from, and refuse on any difference.

   **Why not plain equality.** The two are rarely equal even when they mean the same thing: the
   parser makes up fresh names for aggregates, `[]` and sequence paths on every parse (§2); the
   printer wraps ASK, CONSTRUCT, DESCRIBE, a `Group` and an update's WHERE in a sub-SELECT; the
   repair adds empty groups and re-associates joins. PR 52's `normalize` erases exactly these
   (join nesting and the empty group, the `SELECT *` around a non-SELECT WHERE, a group written
   as its own sub-SELECT, a duplicate projection, a BGP split in two, independent `BIND`s'
   order) and nothing else: a FILTER, OPTIONAL, MINUS, BIND or modifier in another place is a
   difference.

   **What a caller is told.** The net refuses the request before anything runs, and says that
   it did so because of printing, not because the query is wrong. Over the bound: "this query
   prints {n} levels deep, over the bound of 64 (`MAX_SPARQL_NESTING`); nothing was run. Write
   long `||` or `&&` chains as `IN (…)` or split the query." A difference: "this query could not
   be printed for the store without changing its meaning, so nothing was run. Simplify the
   nested groups or report the query." A run names the script (as PR 52's
   `a_printed_text_deeper_than_the_bound_is_refused_not_parsed` pins). The wording follows
   ACCESSIBILITY.md and is checked in B1's PR.

So B1 refuses something, and that is a change from the first revision ("It refuses nothing",
removed): text that prints over the bounds, and the rare shape the repair misses (2 in 60,000
generated cases, by the second review's measurement). Each refusal is loud, where 0.4.9's
printer is silent.

**What must change in PR 52's code for shared use.**

- **LATERAL.** `faithful.rs`'s `pattern` has no `Lateral` arm (it falls to `_ => {}`), so a
  `Filter` on LATERAL's left is printed bare and the net refuses it. Script refuses LATERAL at
  publish, so this is harmless there; the shared printer admits LATERAL and needs the arm: brace
  a `Filter` on the left, recurse into both sides (the first prototype's arm, in this branch's history at `55aeb86`).
- **`WITH`.** `pin_with` sets `WITH <g>`'s named graphs to `[<g>]`. That is right in script only
  because its scoped door makes one graph the whole dataset. Shared, with `GRAPH <urn:h>` in the
  WHERE, it deletes too much, and the net passes it, because it compares against the pinned
  algebra. The shared printer instead prints `WITH <g>` itself for `using: Some { default: [g],
  named: None }`, as main does (`update.rs:393-401`), and writes `INSERT { }` when both
  templates are empty (`:409`). That needs B1 to print the update operation's head itself and
  call `Display` only for templates and the pattern.
- **The bound.** The nesting and length bounds are the caller's arguments, not script's
  constants, and the stack is the caller's (`limits::on_sparql_stack` in script).
- **Unknown kinds.** The `_ => {}` arms (a feature-added variant) stay, because the net refuses
  what they misprint; B2's exhaustive enumerator lets B1 drop them for authority use.

**Recommendation: B.** It keeps stored scripts running with the answer their source means,
refuses loudly what it cannot print, and when spargebra 0.5 ships main's printer the repair
becomes a no-op that can be deleted, leaving the net.

| # | Item | Where | Bound | Done when |
| --- | --- | --- | --- | --- |
| B1 | **Repair plus net** (option B above). `algebra::print_query` / `print_update` (repair, print, then the net), starting from PR 52's `faithful.rs` with the four changes listed | ikigai-rdf `algebra` | one module, ≤ 1,000 lines with its unit tests (PR 52's `faithful.rs` is 944); two days | every §1.3 shape in `algebra_round_trip.rs` prints and runs as its source, including inside `EXISTS`; a LATERAL with a filtered left side runs; `WITH <g>` with `GRAPH <h>` deletes what its source deletes; the 300-term `\|\|` is refused by the bound with the message above; the `Display` tests stay as the record of 0.4.9 |
| B1a | `bind` (script) and `limited` and `Probe::query` (nl) print through B1. This replaces the local repairs the separate script and nl ledger items make | ikigai-script, ikigai-nl | one PR each, ≤ 50 lines each | **B1 replaces script's local repair only when every test in ikigai-script's `tests/faithful.rs` and `tests/faithful_differential.rs` passes unchanged** against it (and the same for nl's); a stored script with each §1.3 shape runs at `plan_sparql` with the answer its source means |
| B2 | **Shared traversal.** `algebra::Node` (every node kind, including templates, DESCRIBE, dataset, `USING`, update operations) and one iterative child enumerator on a heap stack. **Bounds:** the node bound is **the caller's argument**, not a constant of the traversal: the repeatability fold passes its `MAX_NODES` (16,384); authority facts (B4) pass a bound derived from the door's text bound. A FILTER with a 20,000-item `IN` list is admitted at the doors today (found by the second review), so a fixed 16,384 would refuse it. The traversal bounds no depth. It does not recurse, so depth costs no stack. A caller may add a depth bound as its own policy. The repeatability fold keeps its `MAX_DEPTH` of 128, because there a limit only makes an answer uncacheable. Authority facts (B4) take none (see below). Rebuild `repeatability_reasons` on it; enable `sep-0002` | ikigai-rdf | ≤ 400 lines; existing ikigai-rdf tests unchanged | `graph_patterns_visit_every_child` and `expressions_visit_every_child` pass unchanged; a new test lists every variant |
| B3 | **One cost walk.** Move `Cost` into ikigai-rdf (it is a join-shaped recursion, not a plain fold, so it keeps its own shape but ends the copy). ikigai-sparql's `budget` and `egress` call it | ikigai-rdf, ikigai-sparql | a move, ≤ 100 lines of change | every cost and egress test above passes unchanged |
| B3a | The store calls B3, and its `budget.rs` copy is deleted | ikigai-store | one PR | store cost and egress tests unchanged |
| B4 | **`graph-read` and `egress` facts** on B2, with authority-fact modules under `deny(clippy::wildcard_enum_match_arm)`. **No depth bound**, and a node bound no lower than what the doors admit. Today the doors bound pattern operators at 1,024 (`MAX_ALGEBRA_NODES`, `budget.rs:144`) and text at 1 MiB and 64 nesting levels, not expression depth. A FILTER of 300 `\|\|` terms or a UNION of 300 branches is admitted at `urn:sparql:select` and is deeper than 128. Such a fact that hits a bound must answer wide, which here means *refuse*. So the bound must not be reachable by an admitted query: B4 passes B2 a node bound derived from the 1 MiB text bound (a node costs at least one byte of text), not the repeatability walk's 16,384 | ikigai-rdf | ≤ 400 lines; a corpus test comparing them with the store's `scope`/`confine` answers and script's `Scan` on the union of their test cases | the corpus agrees, or each disagreement is listed in the PR as a decision |
| B4a | Move the store's `scope::pattern_graphs`, `reads_the_default_graph`, `confine::graphs_read` and `service.rs` walk onto B4, one PR each | ikigai-store | one walker per PR | that walker's pinning tests unchanged |
| B4b | Move script's `Scan` refusals and nl's `Named` onto B4. Unify the SERVICE refusal sentence, keeping each door's remedy | ikigai-script, ikigai-nl | one PR each | their egress tests unchanged except the wording, which is a stated change |
| B5 | Close the test gaps listed in §5, and pin the depth rule: `a_deep_filter_and_a_wide_union_admitted_today_are_not_refused_by_a_fact`. That test sends a 300-term `\|\|` FILTER, a 300-branch UNION and a FILTER with a 20,000-item `IN` list to `urn:sparql:select` and to the store's scoped door, and asserts each is answered | ikigai-sparql, ikigai-store, ikigai-script, ikigai-nl | tests only | the new tests pass against today's code, and again unchanged after B4 and B4a |
| B6 | **Resources.** `urn:sparql:algebra:form:{form}`, `urn:sparql:fact:kind:{kind}`, `urn:sparql:rewrite:name:{name}` and `urn:sparql:transformation`, with the verbs, `requires` and faces in the resource map; vocabulary in ikigai-vocab under `https://ikigai-rs.dev/ns#`; Turtle subjects named by digest, never blank | ikigai-sparql, ikigai-vocab | ≤ 500 lines; conformance recipe over every new endpoint | a stored feed mapping's `graph-read` is a cached read, cut when the mapping changes |
| B7 | ikigai-sexpr compiles to spargebra algebra, which is checked by B2's facts, and **keeps its own formatter** for the text it emits. Its tests assert the exact text, `PREFIX` lines and layout included (`$R/ikigai-sexpr-0.6.1/src/tests.rs:127-142`), and `Display` keeps neither. So B7 does not print through B1 | ikigai-sexpr | ≤ 300 lines | its existing tests pass unchanged; a new test parses each emitted text and asserts the algebra equals the one B7 built |
| B8 | **`trace`.** Each door records its chain for one request (fact and rewrite names, versions, outcome) in memory. `urn:sparql:trace:request:{id}` serves it for the request's life, under `urn:cap:sparql:trace` only (operator) | ikigai-sparql, then ikigai-store | ≤ 200 lines | a refused query's trace names the fact that refused it; a caller without the capability is refused |

## Deferrals

| Deferred | Trigger to start | Check by |
| --- | --- | --- |
| Report the printer defects to Oxigraph | Needs an explicit decision (D3): this spike posts nothing outside ikigai-rs. Main (`8ee0d5f`) already fixes Defects 2, 3 and 4 in its printer, so a report would be about a 0.4.x release | 2027-01-31 |
| Drop B1's repair (keep the net) | **Every** `Display` defect test in `algebra_round_trip.rs` fails because the answers agree (a fixed spargebra; main's printer is the candidate). One fixed defect is not enough: the repair stays for the others | 2027-03-31, or the first spargebra 0.5 upgrade |
| Canonical algebra identity (relabel made-up blank nodes and variables) | A cache or dedupe keyed by meaning rather than text; or `the_same_text_parsed_twice_…` fails | 2027-06-30 |
| SSE reader (SSE → algebra) | An algebra must be stored or sent and read back as algebra (for example, the governed SERVICE design choosing to send SSE instead of text) | 2027-06-30 |
| The full algebra in RDF (beyond the facts) | A consumer needs to query query structure that the facts do not cover | 2027-09-30 |
| A caller reading its own trace (a separate endpoint name with its own `requires`) | Callers need to debug their own refused queries without the operator | 2027-06-30 |
| `trace` kept as an atom beyond the request (B8 keeps it for the request only) | Debugging needs traces after the request; a host debugger asks for them | 2027-06-30 |
| An extensible grammar, or Traqula-style exact source round trip | A syntax ikigai needs that spargebra cannot parse, or an editor that must rewrite a person's query and keep their text | 2027-06-30: re-read Traqula and spargebra 0.5 |
| Whether doors keep accepting `ADJUST` | oxigraph 0.5.11 to 0.5.14 enable `spargebra/sep-0002` themselves, so `ADJUST` already parses and evaluates at `urn:sparql:select` today. What is left: B2 turns `sep-0002` on in ikigai-rdf, so the shared traversal names `Function::Adjust`, and repeatability must classify it (it is deterministic). Whether to refuse a non-standard function at the doors is the open question. It is deferred until SEP-0002 enters the SPARQL 1.2 draft, or is dropped from oxigraph | 2027-03-31 |
| Move the lexical triple-term and NOW pre-scans into the algebra | Never, unless spargebra stops rewriting escapes before tokenizing | 2027-12-31 |

## Decisions for Brian

1. **No Traqula port and no extensible grammar.** Build one exhaustive traversal and one
   repairing printer over spargebra, then facts and rewrites on them (§4). *Recommended.*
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
   - (a) Repair the four defect families in one shared printer with a net (B1 option B, B1a),
     starting from ikigai-script PR 52, not a refusal (option A, whose condition is
     incomplete). *Recommended*: a stored script answers what its source means, and what the
     repair cannot print, or what prints over the bounds, is refused with a message saying so.
   - (b) Whether to report them to Oxigraph. That would post outside ikigai-rs, which this spike
     was told not to do, so it is your call.
4. **ikigai-script 0.7.0 and ikigai-nl 0.8.0 are affected** (§1.3). The live defect has its
   own ledger items, one for each crate, as separate work (script's is PR 52). Recommended:
   those items repair locally now, and B1a replaces their repairs with the shared printer only
   when it passes every test in script's `tests/faithful.rs` and
   `tests/faithful_differential.rs`, so a script published under the local repair keeps its
   answers. Owners of stored
   scripts with a §1.3 shape are told as in §Upgrade.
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
9. **Depth and size.** Authority facts take no depth bound, and B2's node bound is the
   caller's argument: authority facts pass one derived from the text bound, so that no query
   the doors admit today (a 20,000-item `IN` list included) is refused by a fact (B2, B4, B5).
   *Recommended.* The alternative is a stated narrowing of what the doors accept.
10. **Trace authority.** A new `urn:cap:sparql:trace`, for the host operator only (Resource
    map, B8). A caller reading its own trace would need a separate name with its own
    `requires`, because the kernel refuses before the endpoint can compare capabilities; that
    is deferred. *Recommended.*
