# Protocol

How a caller runs `static-sql-lineage`, and what it answers, in the words of the concepts' entries, to which
`docs/concepts.md` leads. JSON is the contract; a text is for a reader, and its layout may change.

## Uses

| `static-sql-lineage` and | Standard output |
|---|---|
| a request on standard input that is not a terminal; or `-`, and a request | the response, as JSON |
| `graph`, `lineage` or `unused`, options, then paths | what the command finds, as text, as JSON or drawn |
| `trace` or `uses`, options, a start, then paths | the same |
| `-h`, `--help`, `help <command>`, or `-h` or `--help` after a command | the help |
| `-V`, `--version` | `static-sql-lineage <version>` |

Each ends with status 0, and nothing on standard error but a log that is asked for. Else the status is 2, with
nothing on standard output:

- a request refused as a whole, or a command unable to run: one line on standard error that says why;
- a usage error, clap's (R18): `error: ` and the reason, then as clap chooses the possible values, a tip and a usage,
  then a line that points to `--help`. An unknown command or option, a missing argument, a dialect that the build
  lacks, `-v` before a command, or no argument at a terminal are such.

`--` ends the options. The help lists the commands, the options and the dialects of the build, and that of each
command ends with examples that run from the root of a clone of the repository.

## Logging

`-v`, after a command or `-`, or alone before a request on standard input, asks for a log on standard error: the
dialect, the numbers of files and writes and the time that the whole took; and each write answered, by its id, with
its mode, its numbers of edges and gaps or its refusal, and its time. Writes of which none depends on another are
answered in parallel, in any order. The log states nothing of lineage that the answer lacks, never changes standard
output or the status, and its layout is not promised.

## The request

One JSON object, of which every object refuses a field that it does not name:

```json
{
  "protocol": 1,
  "dialect": "snowflake",
  "defaults": {"database": "DB", "schema": "STAGING"},
  "catalog": [{"relation": "DB.RAW.ORDERS", "columns": ["ID", "AMOUNT_CENTS"]}],
  "writes": [
    {"id": "model.shop.stg_orders", "target": "STG_ORDERS",
     "sql": "select id as order_id, amount_cents / 100 as amount from raw.orders where amount_cents > 0"},
    {"id": "model.shop.orders", "target": "ORDERS",
     "sql": "select o.order_id, p.method from stg_orders o join payments p on p.order_id = o.order_id"}
  ]
}
```

- `protocol`: 1. Required.
- `dialect`: one of this build's, as `--help` spells them after a command. Required.
- `defaults`: a `database` and a `schema`, each optional and one identifier, but a database needs a schema. They
  complete each name of a relation, in the catalog, a target or a write's SQL, that has fewer than three parts.
- `catalog`: the relations known before the first write, each a `relation`, a bare name of one to three parts, and
  its `columns`, at least one, each one identifier.
- `writes`: required, in any order; each an `id`, which its answer echoes; a `target`, a bare name; and its `sql`,
  one query whose rows the target becomes, or one statement that writes the target, as the entry of Write lists them.
  Several writes may have one target.

Every name is SQL text, read and compared by the dialect's rules: in Snowflake, `orders` and `"ORDERS"` name one
relation, and `"Orders"` another; in T-SQL, `orders`, `[Orders]` and `"ORDERS"` name one.

A request is refused as a whole, in this order, for more than 512 MiB; bytes that are not UTF-8; text that is not
JSON; a `protocol` missing or not 1; a field unknown, missing or of the wrong type; a dialect that is not this
build's; a default that is not one identifier, or a database without a schema; a relation or a target that is not a
bare name, or has text around it; a column that is not one identifier; a relation with no column; two relations of
the catalog, or two columns of one, that name the same; two writes with one `id`.

## The response

One answer per write, in the request's order, under the request's `protocol`. For the request above:

```json
{
  "protocol": 1,
  "answers": [
    {
      "write": "model.shop.stg_orders",
      "columns": ["order_id", "amount"],
      "expressions": [["1:8", "1:9"], ["1:24", "1:41"]],
      "steps": [],
      "edges": [
        {"parent": {"relation": "DB.RAW.ORDERS", "column": "AMOUNT_CENTS"},
         "child": {"relation": "STG_ORDERS", "column": "order_id"}, "kind": "rows",
         "paths": []},
        {"parent": {"relation": "DB.RAW.ORDERS", "column": "ID"},
         "child": {"relation": "STG_ORDERS", "column": "order_id"}, "kind": "copy",
         "paths": []},
        {"parent": {"relation": "DB.RAW.ORDERS", "column": "AMOUNT_CENTS"},
         "child": {"relation": "STG_ORDERS", "column": "amount"}, "kind": "derive",
         "paths": []}
      ],
      "clauses": [
        {"keyword": "WHERE", "place": "1:69", "end": "1:90",
         "reads": [{"relation": "DB.RAW.ORDERS", "column": "AMOUNT_CENTS"}]}
      ],
      "mentions": [{"relation": "DB.RAW.ORDERS", "column": "AMOUNT_CENTS"},
                   {"relation": "DB.RAW.ORDERS", "column": "ID"}],
      "gaps": [],
      "refusal": null
    },
    {
      "write": "model.shop.orders",
      "columns": ["order_id", "method"],
      "expressions": [["1:8", "1:17"], ["1:20", "1:27"]],
      "steps": [],
      "edges": [
        {"parent": {"relation": "STG_ORDERS", "column": "order_id"},
         "child": {"relation": "ORDERS", "column": "order_id"}, "kind": "copy",
         "paths": []},
        {"parent": {"relation": "STG_ORDERS", "column": "order_id"},
         "child": {"relation": "ORDERS", "column": "method"}, "kind": "rows",
         "paths": []}
      ],
      "clauses": [
        {"keyword": "ON", "place": "1:63", "end": "1:88",
         "reads": [{"relation": "STG_ORDERS", "column": "order_id"}]}
      ],
      "mentions": [{"relation": "STG_ORDERS", "column": "order_id"}],
      "gaps": [
        {"reason": "unknown_relation", "relation": "payments", "column": null,
         "detail": "unknown to the catalog"}
      ],
      "refusal": null
    }
  ]
}
```

- `write`: the write's `id`.
- `columns`: the write's output columns, in order, each named as its query, or its statement's column list, names
  it, or `null` when they are not all known or the write is refused; for a contribute statement, the target's columns
  that it writes, in the target's order, or `null` when the catalog does not know the target.
- `expressions`: where the expression of each output column starts and ends in the write's `sql`, in the order of
  `columns`: `[<place>, <end>]`, each `<line>:<column>`, the end that of its last character, without its alias. `null`
  where one is not placed, and for a contribute write.
- `steps`: the steps of the write's query, in the order of their places, those without one last: each a `kind`, `cte`,
  `derived_table`, `subquery` or `branch`; a `name`, as the write spells it, or `null`; and a `place`,
  `<line>:<column>` in the write's `sql`: a CTE's name, else the word that opens the step, `SELECT`, `FROM` or the
  `VALUES` of a derived table with an alias, or `null` where its own scope writes no name, as `(select 1)`.
- `edges`: each a `parent` and a `child`, a `relation` and a `column` spelled as the catalog or the write that made
  them known spells them, the child's relation as the write's `target`; a `kind`, `copy`, `derive` or `rows`; and its
  `paths`, the routes through steps by which the parent reaches the child. A route is a list of hops from the parent's
  side: the `step`, its index in `steps`, its `column`, `null` where it has no name or where the hop reaches the step's
  rows, and the `kind` with which the column is reached. The hop to the child is the edge's own and is not listed. No
  route comes back to a column that it left. `[]` where no route crosses a step, `null` where there are more than
  1,000. One edge per pair of columns, in the order of the child columns, which `columns` gives where it is not `null`,
  then by the parent's relation and column. For
  `create view t as with a as (select id, flag from s), b as (select id from a where flag) select id from b`:

  ```json
  "steps": [{"kind": "cte", "name": "a", "place": "1:23"}, {"kind": "cte", "name": "b", "place": "1:54"}],
  "edges": [{"parent": {"relation": "s", "column": "flag"}, "child": {"relation": "t", "column": "id"}, "kind": "rows",
             "paths": [[{"step": 0, "column": "flag", "kind": "copy"}, {"step": 1, "column": "id", "kind": "rows"}]]},
            {"parent": {"relation": "s", "column": "id"}, "child": {"relation": "t", "column": "id"}, "kind": "copy",
             "paths": [[{"step": 0, "column": "id", "kind": "copy"}, {"step": 1, "column": "id", "kind": "copy"}]]}]
  ```

- `clauses`: each clause that holds a use from which an edge of `rows` comes, in the order of their places: its
  `keyword`, the words that open it; its `place` and its `end`, those of its first and last characters, `null` where
  one is not placed; and its `reads`, the parents of these edges, each once. A use belongs to the clause whose text
  holds it: a subquery's to the clause around it, `DISTINCT` to its `SELECT`, a join's condition to its `ON` or
  `USING`, a natural join's keys to the join, a pivot's grouping and a lateral table function's input to the `FROM`
  or the join that holds them, the second branch of `INTERSECT`, `EXCEPT` or `MINUS` to that word, and to it too the
  columns of both branches that it compares, as a `UNION` without `ALL` does; the key of an `ON CONFLICT` to an `ON`
  that is not placed.
- `mentions`: the columns that the write names or takes by their places, of the relations that it reads and of its
  target, each a `relation` and a `column` as an edge's `parent`, ordered by relation then column: once one is dropped,
  the write fails or takes another in its stead, whether an edge comes from it or not, as in `order by a` or
  `returning a`. The entry of Answer says what a `*` mentions: nothing alone, but each of its columns under a list of
  names, in a branch of a `union`, or in an `insert`. An `INSERT` without a column list mentions all the columns of its
  target.
- `gaps`: where an edge may be missing, each a `reason`: `wildcard`, `unknown_relation`, `unresolved_reference`,
  `unattributed_use` or `analysis_failed`; the `relation` that it concerns, or the table
  function that an `unattributed_use` names, as the write's SQL spells it, or `null`; the output `column` that it
  concerns, or a column that a contribute statement names and its target lacks, or `null`; and a `detail`, text for a
  person, which this contract does not fix. Ordered by these four fields.
- `refusal`: `null`, or a `reason` and a `detail`: `unparsed`, not one statement under the dialect; `not_a_query`,
  neither a query nor a statement that this build reads as a write; `other_target`, a statement whose own target is
  not the write's `target`; `invalid`, not valid against the catalog, such as a column list of another length than
  the query's output columns; `unnamed_column`; `duplicate_column`. The lists of a refused answer are empty.

Within protocol 1, a response may gain a field, which a caller ignores, or a reason of a gap or a refusal, which a
caller reads as one of no known reason; and a write once refused may come to be read. The request's fields and their
meanings do not change.

### What the catalog knows

The entry of Catalog decides which columns a relation has, from the lists and the writes given together, in whatever
order. A request's `catalog` lists a relation's columns once; in scripts, each `CREATE TABLE` with a column list does.

- The columns of a relation are the output columns of its replace writes. Where one of these is refused, or its
  output columns are not all known, the lists count in their place; without a list, the relation is unknown. Where
  two of those that count differ, by a name or by the order of the names, it is unknown too, and its gap's `detail`
  says so. A relation and its columns are spelled as in the last that counts.
- A contribute statement, refused or not, a statement that is no write, and one that fills another relation than its
  `target`, change nothing. Of a statement that is refused, the first words say which it is.
- Writes are answered in the order that *`graph`* gives. A replace write that reads its own target finds there the
  columns of the lists alone. In a cycle, the write given first is answered first, and what it reads of the others is
  unknown but for the lists.
- Where a `*` over one relation alone, which nobody describes, leaves the output columns of a replace write unknown,
  and the lists give its target's, each listed column that no other item of the query names comes from the column of
  the same name (R32): with `create table t (a int, b int)`, `create view t as select * from raw` has the edges
  `raw.a -> t.a` and `raw.b -> t.b`. Its `columns` are still `null`, and its gaps still say that `raw` is unknown. It
  has no such edge where the query, read so, would not give the list exactly, in its order, or where a `*` renames a
  column; nor has a contribute statement, or one with a column list, which map their columns by their places.

## The commands

```
static-sql-lineage graph   --dialect <name> [options] [--after <relation> | --before <relation>] <path>...
static-sql-lineage trace   --dialect <name> [options] [--depth <n>] <start> <path>...
static-sql-lineage uses    --dialect <name> [options] [--depth <n>] <start> <path>...
static-sql-lineage unused  --dialect <name> [options] <path>...
static-sql-lineage lineage --dialect <name> [options] <path>...
```

- `--database`, `--schema`: the defaults that complete a name, as a request's do; a database given without a schema
  takes the dialect's usual one, `dbo` in T-SQL, `PUBLIC` in Snowflake, `main` in DuckDB, `public` in PostgreSQL and
  Redshift, `default` in Databricks.
- `--json` or `--mermaid`, one at most: JSON, or a drawing, in the stead of a text. `--all`: the text whole, which
  changes neither of the two.
- a path: a file, whatever its name, or a directory, whose files ending `.sql`, in any case and at any depth, are
  read sorted by path. A link to a directory, below the one that is given, is not followed: give its path too.

A command is unable to run for a default that is not one identifier, a path that cannot be read, or a name that no
script names, which it says with those like it.

A text holds 4,000 characters at most, unless `--all` is given: where it would hold more, each of its parts gets a
fair share, and what a line or a part leaves out is counted, as `+<n> more (--all)`. JSON and a drawing leave out
nothing. A text gives a relation by the fewest of its last parts that no other relation of the scripts ends with, and
that are not those of another and a column, and a name without its quotes where the dialect reads the same name so; an
argument is read back alike. JSON, and the nodes of a drawing, give every name as a script spells it, so that two
relations of one spelling, as `dbo.Stage` after two `USE`, read alike there; the text tells them apart.

### How scripts are read

- A byte order mark chooses UTF-8, UTF-16 LE or UTF-16 BE; without one, UTF-8. A file that does not decode is a
  finding, `not_read`, and the others are read.
- A statement ends at each `;` outside parentheses and outside a dollar-quoted string. In T-SQL, a batch ends at a
  line that holds only `GO`, with an optional count, and at a SQLCMD line, whose first token is `:`. A batch that
  creates or alters a `VIEW`, `PROC`, `PROCEDURE`, `FUNCTION` or `TRIGGER` is one statement; any other is split at
  each `;`, then before each line that starts, outside parentheses, with a statement's first word. A piece that ends
  too early grows over the next such line, and one where the parser stops after a complete statement at a statement's
  first word, as in `IF ... INSERT ...`, ends there.
- A write is a statement that the entry of Write calls one, other than a bare query. Its id is its place,
  `<path>:<line>:<column>`: the path as given, or as found under a directory, with `/` between its parts on
  every system, then its first token's.
- `USE` sets the defaults for the rest of its file, by the dialect's rules; a database without a schema takes the
  usual one. PostgreSQL's and Redshift's `SET search_path` is skipped.
- Dynamic SQL, the `EXEC` of a string or of a variable in parentheses, `sp_executesql` or `EXECUTE IMMEDIATE`, is a
  finding, `not_read`. But SSMS's existence check, the `EXEC` of `sp_executesql`, in no named database, with
  `@statement` a national string that parses as one statement, is read as that statement, at its `EXEC`'s place.
- What T-SQL's `OUTPUT ... INTO` puts into another relation is a finding, `not_read`; its statement is read.
- A `CREATE TABLE` with a column list and no query is a declaration: its relation and its columns, computed ones
  included, go to the catalog. What it needs, by a key or a computed column, is not told. One with no column, or a column twice, is a finding, `refused`; one that declares its
  relation again is a finding, `declared_twice`, and both count. In T-SQL, its storage clauses, which never bear on
  lineage and which the parser refuses, such as `SPARSE` or `FILESTREAM_ON`, are left out.
- A statement that does not parse is a finding, `refused`, when its first words make it a write or a declaration, and
  has no place in the order; so is a write that parses, of a form that the tool does not read, such as an `UPDATE` that
  sets a tuple of columns, a `CREATE STREAMING TABLE ... AS`, or T-SQL's `UPDATE` of a CTE. Any other statement is skipped, and counted under its keyword: its first word past any
  `(`, in upper case; after `CREATE`, `ALTER` or `DROP`, also what is created: `CREATE PROCEDURE` for `CREATE OR
  ALTER PROCEDURE`, `CREATE INDEX` for `CREATE UNIQUE NONCLUSTERED INDEX`. It is counted under `-` where it begins
  with a quoted name.

## `graph`

The writes in the order to migrate them in, each with the relations that it reads, for which no catalog is needed.
The entry of Write says which write comes before which. Writes that depend on each other are a finding, `cycle`; a
relation with more than one replace write is one, `replaced_twice`.

`--after` keeps the writes to run again once a relation changes: those that fill it, those that read what these fill,
those that add to a relation that one of these replaces, and so on; `--before`, those that it needs. The findings and
the statements skipped are those of all the scripts.

```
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

Where the writes are more than a text holds, their layers stand in their place: a write is in the first layer where
it depends on no other, else in the one after the last of those on which it depends, in a cycle those before it alone.

```
layer 1, 70 writes: stg_orders_tmp, stg_customers_tmp, +68 more (--all)
layer 2, 70 writes: stg_orders, stg_customers, +68 more (--all)
layer 3, 2 writes: orders, customers
each write with what it reads: --all, --after <relation> or --before <relation>
skipped: 0
```

With `--json`, the keys of each object in the order of their names:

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

The findings of the reading come first, in reading order, then the cycles, in migration order, then the relations
replaced twice. With `--after` or `--before`, `told_apart` gives the relations that the scripts name with fewer or more
parts than the one given. `place` is a file's path alone where it does not decode; `detail` is text for a person, which this
contract does not fix. A relation that a write reads is spelled as the last of its replace writes spells it, else as
the last of its declarations, else as the write names it.

## `trace` and `uses`

The edges of a column, or of a whole relation, followed upstream to relations that no write fills, or downstream
through the writes that read it. `<start>` is one of these, each name read under the dialect:

- `<write>/<step>.<column>`, the column of a CTE or a derived table that has a name, the write by its id or by its
  target where it alone fills it. The walk takes at depth 1 the edges of that write whose paths have a hop at that
  column, then goes on as from a column;
- a write's id, for the relation that it fills;
- `<relation>.<column>`: in T-SQL, `dbo.vfact.amount` names `[dbo].[vFact].[Amount]`; in Snowflake, `t.b` names
  `t."B"`, and `t."b"` another column;
- `<relation>`, for all its columns.

A relation is the one that its parts name, completed by the defaults, or else the only one whose name ends with them;
where several do, or where `<start>` may be a relation as well as a column of another, the command is unable to run
and says which. So is it for a column that no declaration, edge or answer's output names, or a step's column that no
path of its write has a hop at, and it says why: what leaves the columns of the relation unknown, or what of the
write, refused, without such a step or with a gap, may hide the hop.

`--depth <n>` stops the walk after `n` edges, 1 at least, and counts what is further on. Without it, a walk from a
whole relation stops after one, and any other goes to its end.

The walk is breadth first: each column once, each edge once, at the depth of its first reaching, from 1; where
several writes give one pair of columns, one edge of the first of `copy`, `derive`, `rows` (R12), with the ids of
those writes. Only the writes that the walk may need are answered. A cycle is a set of columns that the walk follows,
each of which reaches the others, or one that reaches itself.

Where an edge may be missing, the walk says so, so that an empty one is never taken for a column that nothing uses. A
relation is on the way when the walk follows a column of it, the first one included.

- A write that fills a relation on the way, for `trace`, or reads one, for `uses`, gives its refusal and its gaps:
  every gap for `uses`, and for `trace` those on the whole write or on a column that the walk follows. For `uses`, so
  does a write that reads what the tool cannot name, which may be any relation; and one that fills a relation on the
  way without replacing it, and may mention any column of it: one that is refused, or one whose relation nobody
  describes, but for an `INSERT` that lists the columns that it fills and reads none of the relation. The write of the
  step that a walk is from also gives the number of its edges whose paths are unknown.
- A relation on the way that more than one write replaces is told with those writes, and the walk follows them all.
- What was not read, wherever it stands: every refused statement, every finding `not_read`, and the count of the
  statements skipped. Any of them may read or write the column.

The text, in this order:

- where the walk starts, with the writes that fill its relation, or `which no write fills`, or, where a statement that
  was not read may, that none is found; then, on a line, the relations that the scripts name with fewer or more parts,
  as `s` and `public.s`, which are other relations here;
- for `uses`, `fail without it (<n>):` with the writes that mention the column, by its name or its place, or that read
  or fill in part the whole relation, then `fail without a column that its value reaches (<n>):` with the others that mention one that edges of
  `copy` or `derive` lead to, however far, a depth or not; or a line that says that none does. Where the whole
  relation is dropped, a write further on may fail that reads no value of it, as over a view that counts its rows:
  `graph --after <relation>` lists every write that depends on it;
- a line that says so where no edge of `copy` or `derive` leads on from a column, or that none is found where
  something below, a statement skipped among them, may hide one;
- a line for each pair of relations that edges of `copy` or `derive` join, the nearest first: how many of these edges
  lie from the start, `<child> <- <parent>:` for `trace` or `<parent> -> <child>:` for `uses`, the columns copied,
  `<parent> as <child>` where the two differ, then the columns derived;
- `rows of <relation> by <relation>: <column>, ...`, once for each relation whose rows a column decides, and `rows of
  <relation> (<column>, ...) by` where it reaches only some of its columns;
- `behind these rows alone, <n> more edges (--all), which bring in <relation>, ...`: what the walk reaches through an
  edge of `rows` alone; and `further on, <n> more edges and <m> more gaps, refusals or findings (--depth)`, what it
  leaves out past its depth;
- from a whole relation: for `trace`, `steps:` with each step's place, then the columns that come from no column, as a
  constant or a count; for `uses`, the columns that no edge leaves, those that a write mentions first; each worded
  otherwise where something below may hide an edge;
- `gap: <reason> <relation> in <write> (<column>, ...)`, once for each reason, or with `--all` for each relation;
  `refused: <id> <reason>: <detail>`; `paths_unknown:`; the findings and the statements skipped, as `graph` prints them; and
  `cycle: <relation>.<column>, ...`.

```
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

`column` is the start: a `relation` and a `column`, a `relation`, or a `write`, a `step` and a `column`. `told_apart`
gives the relations that the scripts name with fewer or more parts than the start's, but for a step. For `uses`,
`mentions` gives the start's column, or each of a whole relation, and each that its value reaches, with the ids of the
`writes` that mention it, where some do, however far; from a whole relation, `needed_by` gives the ids of those that
read it or contribute to it. From a step, `paths_unknown` lists its write with the number of its edges
whose paths are unknown, `[{"write": "views.sql:3:1", "count": 2}]`, or nothing. From a relation, `writes` lists
those that fill it, each with its `id`, its `target`, its `mode` and its `answer`, every place of it in the file. Up
to a depth, `further` gives what the walk leaves out: the number of its `edges`, of the things that may be `hiding`
one, and the `relations` that only these edges join.

## `unused`

What nothing in the scripts uses, among what their writes fill, each with its number:

- the relations that no write reads but those that fill them;
- of the other relations, the columns from which no edges lead, one after another, to a column of one of these: first
  those that no write mentions, then those that one does and that cannot be dropped before its text changes;
- `columns of which what is told below may hide a use`, where there are some: those from which edges lead to a
  relation that a write with a gap or a refusal may use, as `uses` tells it.

It cannot know what reads them elsewhere, such as a dashboard, nor in what is skipped or not read, and its first line
says so; its second, that a column under a `DISTINCT`, or in a `UNION` without `ALL`, decides which rows its own
relation has, so that to drop it may change what others read. The columns stand by
relation, the one that has the most of them first. Then come the lines that `lineage` gives of what may hide an edge.
Its JSON gives these four lists in this order, as `relations`, `unnamed`, for the columns that no write mentions,
`named`, for those that one does, and `untold`, for those whose use may be hidden, the last three of a `relation` and a
`column`; and the fields of a walk's that tell what may hide a use. Its drawing is these lines, each a note.

```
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

## `lineage`

The walk of the whole lineage, from every child of its edges, upstream: each edge once, at depth 1, with every gap,
refusal, finding and cycle of the scripts. Its JSON is a walk's, its `column` `null`, the children in the order of
their first edge, the answers in migration order. Its text gives a line for each relation, the number of its edges of
each kind from each parent, or with `--all` the lines of `trace`.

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

## Drawings

`--mermaid` draws what a command finds, as GitHub and most viewers of Markdown show it. An edge of a walk is an arrow
from its parent to its child, labeled with its kind, `copy` thick, `derive` plain and `rows` dotted; its end a node
labeled with its column, in a cluster of its relation. A write of `graph` is an arrow from each relation that it reads
to its target, labeled with its id. Every other line of the text with `--all`, such as a gap, a finding or a write that
reads nothing, is a note. Two ends that name the same under the dialect are one node, labeled as first met.

Every line is unindented, in this order: the header; each cluster with its nodes; the nodes in no cluster; the
arrows, in the order of JSON's; the notes, in the text's. Nodes, clusters and notes are numbered from 1 as they
appear, an arrow's parent before its child. In a label, `"`, `#`, `&`, `<`, `>`, a backtick and a line break are
written as Mermaid's codes for them, as `#34;`.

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
