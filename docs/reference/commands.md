# The command line

```text
static-sql-lineage graph   --dialect <name> [options] [--after <relation> | --before <relation>] <path>...
static-sql-lineage trace   --dialect <name> [options] [--depth <n>] <start> <path>...
static-sql-lineage uses    --dialect <name> [options] [--depth <n>] <start> <path>...
static-sql-lineage unused  --dialect <name> [options] <path>...
static-sql-lineage lineage --dialect <name> [options] <path>...
static-sql-lineage [-v]
static-sql-lineage - [-v]
```

| Command | What it finds |
|---|---|
| [`graph`](#graph) | the relations that each write fills and reads, in the order in which to run the writes |
| [`trace`](#trace-and-uses) | where a column, or a whole relation, comes from |
| [`uses`](#trace-and-uses) | what a column, or a whole relation, reaches, and which writes fail without it |
| [`unused`](#unused) | the relations that no other write reads, and the columns that lead to none of these |
| [`lineage`](#lineage) | all the edges, in numbers, and everything that may hide one |
| none, or `-` | the answer to [a request in JSON](protocol.md) on standard input |

```mermaid
%% Drawn by hand
flowchart LR
base["base tables"] --> middle["a view<br/>in the middle"] --> last["the last<br/>relations"]
middle -. "trace goes back" .-> base
middle -. "uses goes on" .-> last
```

These words are the project's own. The entry that each one links to defines it.

- A [**write**](../../src/write/CONCEPT.md) is a statement that fills a relation from a query, or changes its rows.
- A [**relation**](../../src/dialect/CONCEPT.md) is a table or a view.
- An [**edge**](../../src/answer/CONCEPT.md) goes from a column, its *parent*, to a column that it reaches, its
  *child*. Its kind is `copy`, `derive` or `rows`.
- A [**walk**](../../src/lineage/CONCEPT.md) is the edges followed from one column, or from all those of a relation.

**The JSON is a contract. The layout of the text and of the log may change.**

## Output and status

| Run with | Standard output |
|---|---|
| a command, its options, a start for `trace` and `uses`, then paths | what the command finds, as text, as JSON or drawn |
| a request on standard input that is not a terminal; or `-`, and a request | [the response](protocol.md#the-response), as JSON |
| `-h` or `--help`, alone or after a command; or `help <command>` | the help |
| `-V` or `--version` | `static-sql-lineage <version>` |

- **Status 0: the answer is on standard output.** Standard error is empty, but for [a log](#the-log) that is asked
  for. An answer that says that something may be missing has this status too.
- **Status 2: there is no answer.** Standard output is empty, and standard error says why:
  - **on one line, for a request refused as a whole or a command unable to run**: a default that is not one
    identifier, a path that cannot be read, a start that may be two things, or a name that no script holds, which is
    given with those like it;
  - **on several lines, for a usage error**: `error:` and the reason; as the case may be, the possible values, a tip
    and the usage; then a line that points to `--help`. Such are an unknown command or option, a missing argument, a
    dialect that the build lacks, `-v` before a command, or no argument at a terminal.

`--help` shows how to read an answer. The help of a command lists its options and the dialects of the build, and
gives two examples on the script that `--help` shows.

## Options

| Option | Of | What it does |
|---|---|---|
| `--dialect <name>` | every command; required | reads the scripts as `snowflake`, `tsql`, `duckdb`, `postgresql`, `redshift` or `databricks` |
| `--database <name>`, `--schema <name>` | every command | completes each name that has [fewer than three parts](reading-sql.md#names) |
| `--after <relation>` | `graph` | keeps the writes to run again once this relation changes |
| `--before <relation>` | `graph` | keeps the writes that this relation needs |
| `--depth <n>` | `trace`, `uses` | stops the walk after `n` edges, 1 at least, and counts what is further on |
| `--all` | every command | prints the text whole; changes neither JSON nor a drawing |
| `--json` | every command | prints JSON |
| `--mermaid` | every command | prints [a drawing](#drawings) |
| `-v` | every command, and `-` | writes [a log](#the-log) on standard error |
| `--` | every command | ends the options |

`--after` excludes `--before`, and `--json` excludes `--mermaid`.

## Paths

- **A file is read whatever its name.**
- **A directory gives its files that end in `.sql`**, in any case and at any depth, sorted by path. A link in it to
  another directory is not followed.

[How SQL is read](reading-sql.md) says what becomes of each statement.

## Where a walk starts

`trace` and `uses` take one start, whose names are read under the dialect:

| `<start>` | The walk is from |
|---|---|
| `<relation>.<column>` | the column. In T-SQL, `dbo.vfact.amount` names `[dbo].[vFact].[Amount]`; in Snowflake, `t.b` names `t."B"`, and `t."b"` another column |
| `<relation>` | each of its columns |
| the id of a write | the relation that this write fills |
| `<write>/<step>.<column>` | the column of a CTE, or of a derived table that has a name. The write is given by its id, or by its target where it alone fills it |

- **A relation is the one that its parts name, once the defaults complete them.** Else it is the only one whose name
  ends with these parts.
- **From a step, the walk takes at depth 1 the edges of the write whose paths go through that column**, then goes on
  as from a column.
- **The command is unable to run, and says why,** where:
  - several relations end with these parts, or `<start>` may be a relation as well as a column of another: it names
    them;
  - no declaration, no edge and no output of a write names the column: it says what leaves the columns of the
    relation unknown;
  - no path of the write goes through the step's column: it says what of the write may hide one, be it refused,
    without such a step, or with a gap.

## The text

**It holds 4,000 characters at most, unless `--all` is given.** Where it would hold more, each of its parts gets a
fair share, and what a line or a part leaves out is counted, as `+<n> more (--all)`. JSON and a drawing leave out
nothing.

**It shortens each name:**

- a relation is given by the fewest of its last parts with which no other relation of the scripts ends, and which
  are not those of another relation and its column;
- a name loses its quotes where the dialect reads the same name without them;
- an argument may be written in the same way.

JSON, and the nodes of a drawing, give a name as a script spells it. Two relations of one spelling, as `dbo.Stage`
after two `USE`, therefore read alike there. The text tells them apart.

## `graph`

The writes, each after those that it depends on, with its id, the relation that it fills and those that it reads.
The entry of [Write](../../src/write/CONCEPT.md) says which write comes before which. No column has to be known.

```text
load.sql:1:1 Fact <- Stage
load.sql:5:1 Loop1 <- Loop2
load.sql:6:1 Loop2 <- Loop1
views.sql:3:1 vA <- Fact
refused: load.sql:2:1 Expected Into, got Var ('dbo') near [INSERT dbo.Fact (], at 2:8
not_read: legacy.sql not UTF-8, nor UTF-16 after a byte order mark
declared_twice: tables.sql:7:1 Stage
cycle: load.sql:5:1, load.sql:6:1 of Loop1, Loop2
replaced_twice: vA by views.sql:3:1, redefine.sql:1:1
skipped: 3 (EXEC 1, SELECT 1, SET 1)
queries without a target: 1; neither they nor the names of their files say which relation they fill, ...
```

After the writes come [the lines on what is missing](#lines-on-what-may-be-missing).

- **`--after` keeps what a change to the relation reaches**: the writes that fill it, those that read what these
  fill, those that add to a relation that one of these replaces, and so on.
- **`--before` keeps what the relation needs**, in the other direction.
- **Both add a line `told apart, though <x> may be the same relation: <y>`**, after the writes, where the scripts
  also name the relation with fewer or more parts.
- **Neither changes the lines on what is missing**, which are those of all the scripts.

**Where the writes are more than a text holds, the text gives their layers instead.** A write is in the first layer
where it depends on no other, else in the one after the last of those that it depends on. In a cycle, a write counts
only those that come before it in the order.

```text
layer 1, 70 writes: stg_orders_tmp, stg_customers_tmp, +68 more (--all)
layer 2, 70 writes: stg_orders, stg_customers, +68 more (--all)
layer 3, 2 writes: orders, customers
each write with what it reads: --all, --after <relation> or --before <relation>
skipped: 0
```

With `--json`:

```json
{
  "findings": [
    {"detail": "Expected Into, ..., at 2:8", "kind": "refused", "place": "load.sql:2:1"},
    {"detail": "not UTF-8, nor UTF-16 ...", "kind": "not_read", "place": "legacy.sql"},
    {"kind": "declared_twice", "place": "tables.sql:7:1", "relation": "[dbo].[Stage]"},
    {"kind": "cycle", "relations": ["dbo.Loop1", "dbo.Loop2"], "writes": ["load.sql:5:1", "load.sql:6:1"]},
    {"kind": "replaced_twice", "relation": "[dbo].[vA]", "writes": ["views.sql:3:1", "redefine.sql:1:1"]}
  ],
  "skipped": 3,
  "skipped_by": [{"count": 1, "keyword": "EXEC"}, {"count": 1, "keyword": "SELECT"}, {"count": 1, "keyword": "SET"}],
  "writes": [{"id": "load.sql:1:1", "reads": ["dbo.Stage"], "target": "dbo.Fact"}]
}
```

- **`findings`**: first those of the reading, in reading order; then the cycles, in the order of the writes; then
  the relations replaced twice. A `place` is the path alone for a file that does not decode. A `detail` is text for
  a person, which the contract does not fix.
- **`writes`**: a relation that a write reads is spelled as the last of its replace writes spells it, else as the
  last of its declarations does, else as the write names it.
- **`told_apart`**, with `--after` or `--before`: the relations that the scripts name with fewer or more parts than
  the one given.

The keys of each object are in the order of their names.

## `trace` and `uses`

`trace` follows a column upstream, to relations that no write fills. `uses` follows it downstream, through the
writes that read it.

- **The walk is breadth first**: each column once and each edge once, at the depth at which it is first reached,
  from 1.
- **From a whole relation it stops after one edge, unless `--depth` says otherwise.** From any other start it goes
  to its end.
- **Two columns are joined by one edge**, whichever writes give it: the first kind of `copy`, `derive` and `rows`,
  with the ids of these writes.
- **Only the writes that the walk may need are answered.**
- **A cycle is a set of columns that the walk follows and that all reach each other**, or one that reaches itself.

```text
vBase.Total, filled by views.sql:3:1
1 vBase <- Fact: copy Amount as Total
2 Fact <- Stage: copy Amount
gap: unknown_relation Missing in vOther
refused: load.sql:4:1 invalid: 2 output columns for 1 columns
refused: views.sql:9:1 Unexpected token: Create, at 10:1
not_read: load.sql:6:1 dynamic SQL
replaced_twice: Fact by views.sql:12:1, redefine.sql:1:1
cycle: Loop1.Id, Loop2.Id
skipped: 1 (DROP TABLE 1)
```

The parts of the text, in their order:

| Line | What it says |
|---|---|
| `<start>, filled by <id>` | the writes that fill the relation of the start; `(contribute)` after one that adds to the relation, or changes its rows, without defining it |
| `<start>, which no write fills` | the relation is a base one; or, where a statement that was not read may fill it, that no write is found that does |
| `told apart, though <x> may be the same relation: <y>` | the scripts also name `y`, which has fewer or more parts, as `s` beside `public.s`: another relation here |
| `fail without it (<n>):`, `uses` alone | the writes that mention the column, by its name or by its place; from a whole relation, those that read it or fill it in part |
| `fail without a column that its value reaches (<n>):`, `uses` alone | the other writes that mention a column to which edges of `copy` or `derive` lead, however far, whatever the depth |
| `no write mentions it`, `uses` alone | neither of the two |
| `its value reaches no column`, or a line like it | no edge of `copy` or `derive` leads on; or none is found, where something told below may hide one |
| `<depth> <child> <- <parent>:` for `trace`, `<depth> <parent> -> <child>:` for `uses` | the edges of `copy` and `derive` between two relations, the nearest first: the columns copied, `<parent> as <child>` where the two names differ, then the columns derived |
| `rows of <relation> by <relation>: <column>, ...` | the columns that only decide which rows the first relation has; `(<column>, ...)` after it where they decide those of some columns alone |
| `behind these rows alone, <n> more edges (--all)` | what the walk reaches through an edge of `rows` alone, and the relations that this brings in |
| `further on, <n> more edges and <m> more gaps, refusals or findings (--depth)` | what lies past the depth, and the relations that this brings in |

From a whole relation, the text adds:

- for `trace`, `steps:`, with the place of each step of the write: CTE, derived table, subquery or branch; then the
  columns that come from no column, as a constant or a count;
- for `uses`, the columns that no edge leaves, those that a write mentions first.

Each is worded otherwise where something told below may hide an edge. Then come [the lines on what may be
missing](#lines-on-what-may-be-missing).

**`uses` of a whole relation does not list every write that depends on it.** A write further on may read no value of
it, as a view over a view that counts its rows. `graph --after <relation>` lists them all.

With `--json`:

```json
{
  "column": {"relation": "dbo.vBase", "column": "Total"},
  "edges": [{"parent": {"relation": "[dbo].[Fact]", "column": "[Amount]"},
             "child": {"relation": "dbo.vBase", "column": "Total"},
             "kind": "copy", "writes": ["views.sql:3:1"], "depth": 1}],
  "gaps": [{"write": "views.sql:5:1", "reason": "unknown_relation", "relation": "dbo.Missing", "column": null}],
  "refusals": [{"write": "load.sql:4:1", "reason": "invalid", "detail": "2 output columns for 1 columns"},
               {"place": "views.sql:9:1", "detail": "Unexpected token: Create, at 10:1"}],
  "not_read": [{"place": "load.sql:6:1", "detail": "dynamic SQL"}],
  "replaced_twice": [{"relation": "[dbo].[Fact]", "writes": ["views.sql:12:1", "redefine.sql:1:1"]}],
  "cycles": [[{"relation": "dbo.Loop1", "column": "Id"}, {"relation": "dbo.Loop2", "column": "Id"}]],
  "skipped": 1,
  "skipped_by": [{"keyword": "DROP TABLE", "count": 1}]
}
```

| Field | Given | What it holds |
|---|---|---|
| `column` | always | the start: a `relation` and a `column`; a `relation`; or a `write`, a `step` and a `column` |
| `edges` | always | each edge, with the ids of its `writes` and its `depth` |
| `gaps`, `refusals`, `not_read`, `replaced_twice`, `cycles`, `skipped`, `skipped_by` | always | [what may be missing](#lines-on-what-may-be-missing) |
| `told_apart` | but from a step | the relations that the scripts name with fewer or more parts than the start's |
| `mentions` | `uses` | the start's column, or each of a whole relation, and each column that its value reaches, however far, with the ids of the `writes` that mention it, where some do |
| `needed_by` | `uses`, from a whole relation | the ids of the writes that read it or contribute to it |
| `writes` | from a whole relation | the writes that fill it, each with its `id`, its `target`, its `mode` and its [`answer`](protocol.md#the-response), whose places are those of the file |
| `paths_unknown` | from a step | its write and the number of its edges whose paths are unknown, as `[{"write": "views.sql:3:1", "count": 2}]`, or nothing |
| `further` | up to a depth | what the walk leaves out: the number of its `edges`, that of the things that may be `hiding` one, and the `relations` that only these edges join |

## `unused`

What nothing in the scripts uses, among what their writes fill:

```text
no statement of these files uses what follows, but a dashboard or another query may
a column under a DISTINCT, or in a UNION without ALL, decides the rows of its own relation too
relations that no other write reads (2): orders, customers
columns that no write mentions, and that lead to none of these relations (3)
  stg_orders: source, loaded_at
  stg_customers: loaded_at
columns that a write mentions, but that lead to none of these relations (1)
  stg_orders: placed_at
skipped: 0
```

| Part | JSON | What it holds |
|---|---|---|
| `relations that no other write reads` | `relations` | the relations that no write reads but those that fill them |
| `columns that no write mentions, and that lead to none of these relations` | `unnamed` | of the other relations, the columns from which no edges lead, one after another, to a column of one of these |
| `columns that a write mentions, but that lead to none of these relations` | `named` | the same, but for a write that mentions them: its text has to change before they are dropped |
| `columns of which what is told below may hide a use`, where there are some | `untold` | the columns from which edges lead to a relation that a write with a gap or a refusal may use |

- **It knows the files alone**: not what reads a relation elsewhere, such as a dashboard, nor what a statement
  skipped or not read uses. The first line says so, in other words where something is missing.
- **The columns stand by relation**, the one that has the most of them first. In JSON each is a `relation` and a
  `column`.
- **Then come [the lines on what may be missing](#lines-on-what-may-be-missing)**, as `lineage` gives them; in JSON,
  the fields of a walk that hold them.
- **A drawing holds these lines alone**, each as a note.

## `lineage`

Every edge of the scripts, from each child to its parents, with every gap, refusal, finding and cycle. The text
gives a line for each relation: the number of edges of each kind that it has from each parent. With `--all`, it
gives the lines of `trace` instead.

```console
$ static-sql-lineage lineage --dialect tsql tests/scripts/tsql/lineage
Fact <- Stage: 2 copy; Stage2: 2 copy
vBase <- Fact: 2 copy
vTop <- vBase: 1 copy
vBoth <- vBase: 1 copy, 2 rows; vOther: 1 copy, 1 rows
gap: unknown_relation Missing in vOther
refused: tests/scripts/tsql/lineage/2-load.sql:4:1 invalid: 2 output columns for 1 columns
skipped: 0
```

**Its JSON is that of a walk**, with a `column` of `null` and each edge at depth 1. The children are in the order of
their first edge, and the writes in the order of `graph`.

## Lines on what may be missing

| Line | What it says | Given by |
|---|---|---|
| `gap: <reason> <relation> in <write> (<column>, ...)` | an edge may be missing there, for one of [these reasons](protocol.md#gaps); in parentheses, the output columns that it concerns. One line for each reason, or for each relation with `--all` | all but `graph` |
| `refused: <id> <reason>: <detail>` | [a write is not traced](protocol.md#refusals) | all but `graph` |
| `refused: <place> <detail>` | a statement that should be a write or a declaration, and that is not read | every command |
| `not_read: <place> <detail>` | dynamic SQL, what `OUTPUT ... INTO` fills, or a file that does not decode | every command |
| `paths_unknown:` | the number of edges whose paths are unknown, in the write of the step from which the walk starts | `trace`, `uses` |
| `replaced_twice: <relation> by <id>, <id>` | two writes or more define this relation, and the files do not say which holds | every command |
| `declared_twice: <place> <relation>` | a `CREATE TABLE` declares a relation again; both count | `graph` |
| `cycle: <id>, ... of <relation>, ...` | writes that depend on each other | `graph` |
| `cycle: <relation>.<column>, ...` | columns that reach each other | all but `graph` |
| `skipped: <n> (<keyword> <n>, ...)` | statements that are neither a write, nor a declaration, nor a `USE`, by [their first words](reading-sql.md#statements-that-are-not-read). Always given, 0 included | every command |
| `queries without a target: <n>; ...` | statements skipped that are queries alone, and how to say which relation each fills | every command |

A walk gives those that may hide an edge of it. A relation is *on the way* when the walk follows a column of it, the
start included.

- **`trace`** gives the refusal of each write that fills a relation on the way, and those of its gaps that are on
  the whole write or on a column that the walk follows.
- **`uses`** gives the refusal and every gap of:
  - each write that reads a relation on the way;
  - each write that reads what the tool cannot name, which may be any relation;
  - each write that fills a relation on the way without replacing it and may mention any column of it: one that is
    refused; or one whose relation nobody describes, but for an `INSERT` that lists the columns that it fills and
    reads none of that relation.
- **Both** give every relation on the way that more than one write replaces, and follow all these writes.
- **Both** give what was not read, wherever it stands: every refused statement, every `not_read` and the count of
  the statements skipped. Any of them may read or fill the column.

## Drawings

`--mermaid` draws what a command finds, as GitHub and most viewers of Markdown show it.

- **An edge of a walk is an arrow from its parent to its child**, labeled with its kind: `copy` thick, `derive`
  plain, `rows` dotted. Each end is a node labeled with its column, in a cluster of its relation.
- **A write of `graph` is an arrow from each relation that it reads to its target**, labeled with its id.
- **Every other line of the text with `--all` is a note**, as a gap, a finding, or a write that reads nothing.
- **Two ends that name the same under the dialect are one node**, labeled as first met.

The lines are not indented, and come in this order: the header; each cluster with its nodes; the nodes in no
cluster; the arrows, in the order of JSON; the notes, in that of the text. Nodes, clusters and notes are numbered
from 1 as they appear, the parent of an arrow before its child. In a label, `"`, `#`, `&`, `<`, `>`, a backtick and
a line break are written as Mermaid's codes for them, as `#34;`.

A walk of three edges, each a copy, with a write refused:

```console
$ static-sql-lineage trace --dialect tsql --mermaid dbo.vBase.Total tests/scripts/tsql/lineage
```

```mermaid
flowchart LR
subgraph c1["[dbo].[Fact]"]
n1["[Amount]"]
end
subgraph c2["dbo.vBase"]
n2["Total"]
end
subgraph c3["dbo.Stage"]
n3["Amount"]
end
subgraph c4["dbo.Stage2"]
n4["Amount"]
end
n1 ==>|"copy"| n2
n3 ==>|"copy"| n1
n4 ==>|"copy"| n1
m1>"vBase.Total, filled by tests/scripts/tsql/lineage/3-views.sql:3:1"]
m2>"refused: tests/scripts/tsql/lineage/2-load.sql:4:1 invalid: 2 output columns for 1 columns"]
m3>"skipped: 0"]
```

A view `s`, which reads nothing, a `MERGE` into `t`, and a view over `t`:

```console
$ static-sql-lineage graph --dialect databricks --mermaid tests/scripts/databricks/04-merge.sql
```

```mermaid
flowchart LR
n1["s"]
n2["t"]
n3["v_top"]
n1 -->|"tests/scripts/databricks/04-merge.sql:2:1"| n2
n2 -->|"tests/scripts/databricks/04-merge.sql:2:1"| n2
n2 -->|"tests/scripts/databricks/04-merge.sql:1:1"| n3
m1>"tests/scripts/databricks/04-merge.sql:3:1 s #60;-"]
m2>"skipped: 0"]
```

## The log

`-v` writes a log on standard error. It goes after a command or after `-`, or alone before a request on standard
input.

- **It gives, of the whole,** the dialect, the numbers of files and of writes, and the time taken.
- **It gives, of each write answered,** its id, its mode, its numbers of edges and of gaps or its refusal, and its
  time. Writes of which none depends on another are answered in parallel, and logged in any order.
- **It says nothing of the lineage that the answer lacks**, and changes neither standard output nor the status.
