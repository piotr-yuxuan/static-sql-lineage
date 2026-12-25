# Working in this repository

This repository holds `static-sql-lineage`, a command-line tool in Rust on
polyglot-sql. For each SQL write, it answers which columns of which relations reach
which columns of the write's target, and how. It knows SQL and nothing of dbt.
`docs/decisions.md` says what it is for and what it leaves out; `docs/concepts.md`
leads to where each of its terms is defined.

## Workflow

Every change follows the skill `workflow:plans`; load it before the first edit. In
this repository: plans are `docs/work/plans/NNN-slug.md`, not tracked; the check is
`make check`, run in `nix develop`.

Each plan has a section *Concepts*, which the review of its draft checks against
`docs/concepts.md`, against the other open plans, and, for its line *Reuses*, against
the code at the base:

```markdown
## Concepts

Adds: <concepts or derived terms>
Changes: <and how>
Retires: <and what replaces them>
Relies on: <concepts used unchanged>
Reuses: <operations and types at the base that the steps call or extend>
```

- Every type belongs to a concept whose `home` names it. The concept check, the test
  `tests/concepts.rs` that `make check` runs, fails otherwise, and each plan's
  acceptance criteria include it, so that a type outside `docs/concepts.md` is a
  blocking finding.
- `docs/concepts.md` changes only in a plan that declares the change, and the
  pre-merge summary shows the diff of its kernel. It is never edited to make a check
  pass. Adding to an existing concept's `home` or `operations` a type or a function
  that serves it is not a change to declare. The pre-merge summary lists each, with why
  it serves that concept, and the review checks the reasons.
- Where the code differs from a definition goes in `docs/differences.md`, created at
  the first difference, each classed as a defect of the code, a defect of the
  definition, an aspiration or an intended gap.
- Tests take their expectations from `docs/concepts.md`, the protocol and the
  catalogue of clauses carried over from the proof of concept, never from the
  implementation. A scenario's row carries its identifier, and a failing row names it:
  the macro names its test after it, `.` and `-` becoming `_`. A test that holds a claim of
  a concept's entry says so on a line `// Claim: <concept>.<Name>`, and the concept check
  fails while a claim has none.
- The engine's suite, `tests/engine.rs`, lists every fault of polyglot-sql that bears on
  the answers, filed or not (R26): one row per fault, named after its issue where it has
  one, whose expectation comes from the behavior that the issue states as expected or,
  without one, from the dialect's documented behavior that its comment states, never
  from the engine's output nor from `docs/concepts.md`. A row is ignored while the
  engine of our build fails it, its reason saying where the fault is handled: a function
  of `src/engine/workaround.rs`, the code's general rule, as the gap that any unknown gives, a
  patch on the fork, or nowhere yet; it is active once it passes, and a version that
  passes it removes its workaround or patch, a mismatch going to the plan's notes.
- The diagrams in `docs/diagrams/` are derived from `docs/concepts.md` and
  `docs/decisions.md`, drawn with the skill `diagram-design:diagram-design`; a plan
  that changes what one shows redraws it.
- Tracked SQL is synthetic.
- A budget per plan: while a plan is drafted, three estimators, on the same models each
  round (Opus, Sonnet, Opus), read the plan and the documents at its base, never the
  code, and estimate the lines it adds to `src/` and `tests/`. A budget is a ceiling,
  never a target: fewer lines are better, and no line is written to reach it. It is the
  estimators' median scaled by the ratio of our code to their median whole at the last
  check, so that it is in our own density, and its ceiling is that figure plus 20% or
  plus 50 lines, whichever is more. `NNN-checks.sh` prints the count and fails above
  the ceiling; only the owner raises a budget.
- The check of every three plans: three blind estimators of the whole feature set give
  its median. The ratio of our count to that median, for `src/` and for `tests/`, rises
  by no more than 0.05 from one check to the next, the noise between rounds (0.746 and
  0.814 at plan 012; later ratios in the chain's index of their check). A ratio that
  rises more makes the next plan a consolidation that brings it back down. The ratios
  found are the next budgets' scale. A budget in Python is scaled by our Python's ratio
  to the same code at ruff's default width, 0.820 at plan 012 (972 lines against
  1,186), taken again at each check; the rule of 0.05 covers `src/` and `tests/` only.
- `make size` gives the counts, so that no count is taken by hand. It gives
  `src/engine/workaround.rs` apart, and `src/` without it, which the check of every three plans
  counts (R26).
- The review's findings (step 5 of `workflow:plans`) are recorded with
  `coordinator:instrument` in `docs/work/findings/NNN.json`, and its summary is quoted
  in the pre-merge summary.
- A new dependency is named in its plan's *Decisions*.

## Reuse before repetition

- Before writing a function or a type, look for one with the same job in the code at
  the base: in the `operations` lists of `docs/concepts.md`, then in codegraph's index
  where it is available, else in the signatures of the modules concerned. A worktree
  has an index of its own, made by `codegraph init` when the worktree is added, so
  the index answers from the branch, not from the primary checkout.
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
  otherwise; the names of relations and columns are the first case, as the Relation
  entry of `docs/concepts.md` says.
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
- only adds to `docs/concepts.md`, and only names to `home` lines and Home cells and
  items to `operations` lists, in the shapes that file gives. Its `NNN-checks.sh`
  runs `make kernel-unchanged`, which compares the file with its state where the
  branch began and fails otherwise, and the review of the plan's draft checks that it
  does. A plan that needs more, such as a type that serves no existing concept, stops
  and leaves its branch.

Beyond homes and operations, such a plan may change `docs/concepts.md` only by a text
that the owner approved for it, or by retiring names that the owner named, written as
approved; its checks then compare the file with that text instead of running
`make kernel-unchanged`.

When such a chain ends, an agent whose only task is to find behavior repeated across
`src/` and `tests/`, rather than in one diff, writes what it finds to
`docs/work/consolidation/`, which the owner reads with the chain's results. Each
repetition becomes a step of the next plan drafted after it or, on the owner's ruling,
a line of *Kept apart*.

## The kernel

```
Relation  a named set of rows with named columns that SQL names
  column  part of a relation; its name is SQL text under the dialect
Write     one statement that puts rows into one relation from a query over relations
Edge      (parent relation, column) -> (child relation, column): copy, derive or rows
Answer    what is said of one write: its edges, its gaps and its refusal
Catalog   what is known of relations' names and columns when a write is read
Dialect   the grammar and the rules for quoting and case of one request
```

Words to avoid: object, node, dataset; source, for a base relation; model and view,
for relations in general; query, for a write; field, link, result.

## Layout

```
LICENSE              the EUPL 1.2
README.md            what the tool tells a user, and its examples, which a test runs
examples/            synthetic scripts that the README reads: tpch, of DuckDB over TPC-H's
                     tables, and legacy-estate, of SQL Server
docs/decisions.md    what the tool is for: users, rulings, promises, scope, open questions
docs/concepts.md     a guide to the concepts: the types and functions of each, and scenarios with
                     their verdicts; its entry alone defines a concept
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
                     read; location.rs and place.rs, where its clauses lie; script.rs, files
                     read as scripts; graph.rs, the migration order
src/answer/          what is said of one write: edge.rs, its edges; reach.rs, how far each of
                     its clauses reaches; routes.rs, the paths of its edges
src/lineage/         the edges of several writes joined, and the walk over them
src/syncs/           what ties the concepts together, a file for each tie: a script is read, a
                     write is answered, a column is followed
src/shared/          names, ends, texts and lists, which decide nothing that a concept decides
src/command.rs       the command line; format.rs beside it, the formats and the drawings;
                     walk.rs, how a walk prints
src/request.rs       protocol 1: a request read and answered; describe.rs beside it, --describe
src/engine/          polyglot-sql: every text that it is given to read, whose trees the other
                     folders read too; the words of a text of SQL, and the columns that a query
                     names through the engine's scopes
src/engine/workaround.rs
                     every workaround of polyglot-sql's faults (R26), a function each,
                     naming its faults, their issues if any and their rows of
                     tests/engine.rs; no other module holds one
tests/concepts.rs    the concept check
tests/engine.rs      the engine's suite: one row per fault of polyglot-sql that bears on
                     the answers, filed or not, calling the engine, never the binary
tests/protocol/      the binary run as a caller runs it: --describe and the uses it
                     refuses, requests, scenarios, claims (of the concepts' entries),
                     answers, edges, stars, catalogue (of clauses), cases (Snowflake's),
                     agreement (with dbt's lineage),
                     statements (replace and contribute), commands (graph on scripts,
                     and the README's examples), logging (-v and the variables); rows,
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

- **Answer** (`src/answer/`): only proposed. Its text waits for the owner in `CONCEPT.proposed.md`.
- **Catalog** (`src/catalog/`): only proposed. Its text waits for the owner in `CONCEPT.proposed.md`.
- **Dialect** (`src/dialect/`): only proposed. Its text waits for the owner in `CONCEPT.proposed.md`.
- **Lineage** (`src/lineage/`): only proposed. Its text waits for the owner in `CONCEPT.proposed.md`.
- **Write** (`src/write/`): only proposed. Its text waits for the owner in `CONCEPT.proposed.md`.
<!-- /four-loops:page -->
