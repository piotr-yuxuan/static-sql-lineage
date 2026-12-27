# Working in this repository

This repository holds `static-sql-lineage`, a command-line tool in Rust on
polyglot-sql. For each SQL write, it answers which columns of which relations reach
which columns of the write's target, and how. It knows SQL and nothing of dbt.
`docs/decisions.md` says what it is for and what it leaves out, and holds the owner's
rulings, R1 and on. The entry in each concept's folder defines the concept;
`docs/concepts.md` is a guide to their types, functions and scenarios.

## Workflow

Every change follows the skill `workflow:plans`; load it before the first edit. In
this repository: plans are `docs/work/plans/NNN-slug.md`, not tracked; the check is
`make check`, run in `nix develop`.

Each plan says which concepts it extends, and which operations of `docs/concepts.md` it
calls or extends. A plan that needs another meaning proposes the text of the entry
first, and waits for the owner.

- Every type has a `home` in `docs/concepts.md`: the concept check, the test
  `tests/concepts.rs` that `make check` runs, fails otherwise.
- Where the code differs from a definition goes in `docs/differences.md`, each classed
  as a defect of the code, a defect of the definition, an aspiration or an intended gap.
- Tests take their expectations from the entries, the scenarios of `docs/concepts.md`
  and the protocol, never from the implementation. A scenario's row carries its
  identifier, and a failing row names it: the macro names its test after it, `.` and `-`
  becoming `_`. A test that holds a claim of a concept's entry says so on a line
  `// Claim: <concept>.<Name>`, and the concept check fails while a claim has none.
- The engine's suite, `tests/engine.rs`, lists every fault of polyglot-sql that bears on
  the answers, filed or not (R26): one row per fault, named after its issue where it has
  one, whose expectation comes from the behavior that the issue states as expected or,
  without one, from the dialect's documented behavior that its comment states, never
  from the engine's output nor from an entry. A row is ignored while the engine of our
  build fails it, its reason saying where the fault is handled: a function of
  `src/engine/workaround.rs`, the code's general rule, as the gap that any unknown
  gives, a patch on the fork, or nowhere yet; it is active once it passes, and a version
  that passes it removes its workaround or patch, a mismatch going to the plan's notes.
- The diagrams in `docs/diagrams/` are derived from the entries and from
  `docs/decisions.md`, drawn with the skill `diagram-design:diagram-design`; a plan
  that changes what one shows redraws it.
- Tracked SQL is synthetic.
- `make size` counts the lines, `src/engine/workaround.rs` apart (R26). The budget of a
  plan, the check of every three plans and the record of a review's findings follow
  `docs/work/plan-rules.md`, not tracked.
- A new dependency is named in its plan's *Decisions*.

## Reuse before repetition

- Before writing a function or a type, look for one with the same job in the code at
  the base: `four-loops ask <word>`, then the `operations` lists of `docs/concepts.md`,
  then codegraph's index where it is available, else the signatures of the modules
  concerned. A worktree has an index of its own, made by `codegraph init` when the
  worktree is added, so the index answers from the branch, not from the primary checkout.
- A change to existing code that lets the request reuse it, rather than repeat it,
  traces to the request. It extracts what the existing use and the new one share,
  rather than adding a flag or a branch; it is a commit of its own, right before the
  commit that uses it; and the existing tests pass unchanged. Until that next commit
  the extracted code has one caller, which the rule against single-use helpers allows.
  The pre-merge summary lists each such commit with the tests that cover the code it
  moved. This rule prevails over the shared rule that every changed line traces to the
  request, and over the Karpathy guideline *Surgical changes*.
- A rule that several places must agree on lives in one type whose constructor
  applies it and whose fields are private, so that no place builds or compares one
  otherwise; the names of relations and columns are the first case, as the entry of
  Dialect says.
- Each plan's acceptance criteria include one for the review, manual since no command
  can check it: no new function or type repeats behavior that exists at the base,
  unless *Kept apart* in `docs/concepts.md` lists the two, or the plan's notes propose
  them for it, with why; a repetition only proposed blocks the merge until the owner
  rules. This rule prevails over the reviewer's default preference for duplication
  over a wrong abstraction.

## Plans built while the owner is away

A plan that the owner approves to be built in their absence, as in a chain of plans
overnight:

- waits on no open question of `docs/decisions.md`: each one that it needs is closed
  before the plan is approved;
- changes no meaning: where it needs another, it writes the text of the entry as a
  proposal, stops and leaves its branch.

When such a chain ends, an agent whose only task is to find behavior repeated across
`src/` and `tests/`, rather than in one diff, writes what it finds to
`docs/work/consolidation/`, which the owner reads with the chain's results. Each
repetition becomes a step of the next plan drafted after it or, on the owner's ruling,
a line of *Kept apart*.

## Layout

```
LICENSE              the EUPL 1.2
README.md            what the tool tells a user, and its examples, which a test runs
examples/            synthetic scripts that the README reads: tpch, of DuckDB over TPC-H's
                     tables, and legacy-estate, of SQL Server
docs/decisions.md    what the tool is for: users, rulings, promises, scope, open questions
docs/concepts.md     a guide to the concepts: the types and functions of each, scenarios with their
                     verdicts, and what is kept apart; the entry in a concept's folder alone defines it
docs/differences.md  where the code differs from a definition, each difference classed
docs/diagrams/       drawings of the concepts and of the use cases
docs/protocol.md     how a caller runs the binary, and what it answers
docs/release-pipeline.md
                     CI and CD: what each runs, and what a release writes and decides
docs/performance.md  how the binary's time and memory are measured, and the limit on them
docs/work/           plans and their notes, not tracked
src/                 a folder for each concept, which the next section lists; what ties them
                     together; and, beside main.rs, how a caller speaks to the tool
src/dialect/         the dialects: how each reads a name, and what completes one
src/catalog/         what is known of each relation's columns
src/write/           statements read as writes: reading.rs, how each kind of statement is
                     read; queries.rs and pivot.rs, the queries of its tree, their steps and
                     their columns; location.rs and place.rs, where its clauses lie; script.rs,
                     files read as scripts; graph.rs, the migration order
src/answer/          what is said of one write: uses.rs, what each of its queries reads;
                     deciding.rs, what decides their rows; ways.rs, the ways through them, with
                     the paths of its edges; edge.rs, its edges
src/lineage/         the edges of several writes joined, and the walk over them
src/syncs/           what ties the concepts together, a file for each tie: a script is read, a
                     write is answered, a column is followed
src/shared/          names, ends, texts and lists, which decide nothing that a concept decides
src/command.rs       the command line; format.rs beside it, the formats, the cut of a text and
                     the drawings; walk.rs, how a walk prints; order.rs, how `graph` does; names.rs,
                     the short names of relations
src/request.rs       protocol 1: a request read and answered
src/engine/          polyglot-sql: every text that its parser is given, whose trees the other
                     folders read too; the words of a text of SQL; and what a query of a tree
                     is made of and what a name in it means
src/engine/workaround.rs
                     every workaround of the faults of polyglot-sql's parser (R26), a function each,
                     naming its faults, their issues if any and their rows of
                     tests/engine.rs; no other module holds one
tests/concepts.rs    the concept check
tests/engine.rs      the engine's suite: one row per fault of polyglot-sql that bears on
                     the answers, filed or not, calling the engine, never the binary
tests/protocol/      the binary run as a caller runs it: help and the uses it
                     refuses, requests, scenarios, claims (of the concepts' entries),
                     answers, edges, stars, catalogue (of clauses), cases (Snowflake's),
                     agreement (with dbt's lineage),
                     statements (replace and contribute), commands (graph on scripts,
                     and the README's examples), logging (-v); rows,
                     the macro of rows, which tests/concepts.rs and tests/engine.rs load
                     too
tests/scripts/       synthetic scripts as SQL Server's tools and the other dialects write
                     them, kept byte for byte by `.gitattributes`: CRLF, UTF-16; and in
                     expected/, what commands print from them, written from the protocol
tests/agreement/     the fixture and the probes, synthetic: a request, dbt's edges, and
                     the explanations of each difference
tests/tools/         the tests of scripts/release.py and scripts/bench.py; tests/bin/fake-gh
                     stands in for gh
scripts/commands.py  what a command prints, or why it failed, for the scripts beside it
scripts/release.py   CD's release: the version commit, the release and its notes
scripts/bench.py     the benchmarks: synthetic estates, the corpora, and their figures
.github/workflows/   CI, `make check` on every push; CD, a release after each green push
                     to main; bench.yml, the benchmarks, weekly and by hand
```

<!-- four-loops:page: written by `four-loops page` from the CONCEPT.md files; edit those, not this -->
## The words of this project

Each concept of this project is one idea, with one folder. Its entry, the `CONCEPT.md` of that folder, says
in the owner's words what it means: read it before you write there.

- Use each word for what it means here, in names, comments and conversation. For a word to avoid, say what
  stands beside it.
- Before you add a type or a function, look for the concept that already holds the idea, and extend it.
- Before you name a new type or function, run `four-loops ask <word>`: it says what the word means here and
  which names hold it.
- What is done in one concept is done there and nowhere else.
- No concept's folder imports another's. A reaction between concepts lives in `src/syncs/`; a name, a path or
  another value without meaning lives in `src/shared/`.
- A value with meaning stays in the concept whose actions produce it. Others reach it through a
  synchronization, never by a copy.
- Only the owner changes an entry, or its claims, `CONCEPT.als`. To propose a change, write the whole new text
  to `CONCEPT.proposed.md`, or `CONCEPT.proposed.als`, in the same folder, and ask the owner to run
  `four-loops accept <concept>`. Where such a file is there already, go on from it: it waits for the owner too.
  When an edit is refused with "File is in a directory that is denied by your permission settings", this is why.
- Before each commit, run `four-loops check` and mend every error. What awaits the owner is no error.

The concepts, each with its folder:

- **Answer** (`src/answer/`): say of one write which columns reach which, and how, and what could not be told, so that whoever is about to rely on a column, or to change it, never takes what is unknown for nothing. Avoid: result (say answer), report (say answer), link (say edge), flow (say edge), mapping (say edge). Done only there: deciding, within one write, which column reaches which and with which kind, and what is told when an edge may be missing.
- **Catalog** (`src/catalog/`): keep what the lists and the queries given say of the columns of each relation, so that a `*` or a bare name of a column is never guessed. Avoid: metadata (say catalog). Done only there: deciding which columns a relation has, from the lists and the queries that say it.
- **Dialect** (`src/dialect/`): read SQL by the rules of the product that it was written for, so that no name and no clause is taken for what it would mean elsewhere. Avoid: flavor (say dialect), adapter (say dialect), object (say relation), dataset (say relation), field (say column), attribute (say column). Done only there: saying what sets one product's SQL apart from another's, so that one dialect more changes no other concept; and deciding whether two spellings are one name.
- **Lineage** (`src/lineage/`): follow a column back to where it comes from, or on to what it reaches, so that whoever doubts a figure, or is about to change a column, need not read every script on the way. Done only there: joining the edges of several writes, and following a column from one write to the next.
- **Write** (`src/write/`): say of each statement that fills a table from a query which table it fills, and from which others, so that whoever asks how the tables relate need not read every script. Avoid: producer (say write), transformation (say write), job (say write). Done only there: reading from a statement what it fills, whether it replaces it, and what its query reads; finding the writes of a script, and telling what was not read in it; and deciding which write comes before which.
<!-- /four-loops:page -->
