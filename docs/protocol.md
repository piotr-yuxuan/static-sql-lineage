# Protocol

How a caller runs `static-sql-lineage`, and what it answers. Protocol 1 gives each
write as a query and its target, as dbt-lsp-plus gives a compiled model, or as a
statement and its target, and answers each write with its output columns, edges, gaps
or refusal, in the terms that `docs/concepts.md` leads to.

## Uses

| Use | Status | Standard output | Standard error |
|---|---|---|---|
| `static-sql-lineage`, a request on standard input, which is not a terminal | 0 | the response, as JSON | nothing |
| `static-sql-lineage -`, a request on standard input, read even from a terminal | 0 | the response, as JSON | nothing |
| either, a request refused as a whole | 2 | nothing | one line, naming the reason |
| `static-sql-lineage`, standard input a terminal | 2 | nothing | a usage error |
| `static-sql-lineage -h` or `--help`, or `static-sql-lineage help` and a command | 0 | the help | nothing |
| `static-sql-lineage -V` or `--version` | 0 | `static-sql-lineage <version>` | nothing |
| `static-sql-lineage graph`, its options and paths | 0 | the graph of the scripts' writes, as text, as JSON or drawn in Mermaid | nothing |
| `static-sql-lineage unused`, its options and paths | 0 | what nothing in the scripts uses, as text, as JSON or drawn in Mermaid | nothing |
| `static-sql-lineage trace` or `static-sql-lineage uses`, its options, a column, a relation or a step's column, and paths | 0 | its edges upstream or downstream, as text, as JSON or drawn in Mermaid | nothing |
| `static-sql-lineage lineage`, its options and paths | 0 | the lineage of every write, with every gap and refusal, as text, as JSON or drawn in Mermaid | nothing |
| any of these commands, unable to run | 2 | nothing | one line, naming the reason |
| any other argument | 2 | nothing | a usage error |

Each "nothing" on standard error holds unless a log is asked for, as *Logging* says.

A usage error is one that the command line's parser, clap, finds: an unknown command or
option; an option without its value; a missing argument or path; a value that is not
one of an option's possible values, such as a dialect that the build lacks; `-` with any
other argument but `-v` after it, and `-v` before a command or `-`. Its form is clap's
(R18): a first line `error: ` and the reason, then, as clap chooses for each kind of
error, the possible values, a tip and a usage, then a line that points to `--help`. An
argument other than a path that is not UTF-8 is one too.
`-h` and `--help` print the help, and `-V` and `--version` the version, with status 0,
before a command; after a command, `-h` and `--help` print that command's help, and `-V`
and `--version` are an unknown option.
`--` ends the options: what follows it is an argument or a path, even if it starts with
`-`. The help lists the commands, the options and the build's dialects. The help of `graph`, `trace`, `uses`, `unused` and `lineage` ends with two or three
examples, after the line `Examples, from the root of a clone of the repository:`, each a
question and, on the next line, the command that answers it, `$ static-sql-lineage ...`;
each runs from the root of a clone of the repository, on `examples/`, and succeeds.

## Logging

A log is what the binary writes on standard error, at the caller's request, about what
it does and how long each part takes. It states no fact of lineage that the answer
lacks: gaps and refusals are in the answer, which a log may repeat but never guesses
past. Standard output and the status never change with logging.

`-v` asks for a log; it has no long form. It is read after a command, as in `graph -v`,
after `-`, as in `- -v`, and alone before a request on standard input; before a command
or `-`, it is a usage error. Without it, nothing is logged, whatever the environment says.

The log says a request's dialect and number of writes, or a command's dialect and
numbers of files and writes, and the time that it took; and each write answered, by its
id: its mode unless it is refused, its numbers of edges and gaps, whether it is refused,
and its time.

A command answers only the writes that its question needs, as its section says, and
answers in parallel writes of which none depends on another, whose lines may then come
in any order.

Each line is for a person: it names its level and its module, such as
`static_sql_lineage::answer`; the rest of its layout is not promised. A part's last line
gives its time, as `time.busy` and `time.idle`.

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

- `protocol`: 1, read before any other field. Required.
- `dialect`: one of this build's, as `--help` spells them after a command. Required.
- `defaults`: optional; a `database` and a `schema`, each optional and one
  identifier, but a database needs a schema. Every name of a relation, in the catalog,
  a target or a write's SQL, that has fewer than three parts is completed with them: a
  missing schema, then a missing database.
- `catalog`: optional; the relations known before the first write, each a `relation`,
  a bare name of one to three parts, and its `columns`, at least one, each one
  identifier.
- `writes`: required, in any order; each an `id`, which its answer echoes; a
  `target`, a bare name, which may be in the catalog; and its `sql`, one query whose
  rows the target becomes, or one statement that writes the target: a replace
  statement, `CREATE VIEW`, `ALTER VIEW ... AS`, `CREATE TABLE ... AS`, a materialized
  view or a dynamic table, or `SELECT ... INTO`, whose query's rows the target becomes;
  or a contribute statement, `INSERT ... SELECT`, `UPDATE`, `DELETE` or `MERGE`, which
  adds rows to the target, changes or removes them, and leaves its columns as they are.
  Several writes may have one target. The answers come in the order of the writes, which
  otherwise decides only how a relation is spelled and which write of a cycle is answered
  first: *What the catalog knows* says which write tells another one what.

Every name is SQL text, read under the dialect and normalized by its rules for quoting
and case: in Snowflake, `orders` and `"ORDERS"` name one relation, and `"Orders"`
another; in T-SQL, which compares names as SQL Server's default collation does,
ignoring case whether they are delimited or not, `orders`, `[Orders]` and `"ORDERS"`
name one relation.

A request is refused as a whole, in this order, for more than 512 MiB; bytes that are
not UTF-8; text that is not JSON; a `protocol` missing, not an integer, or not one
that this build reads; a field unknown, missing or of the wrong type; a dialect that is
not this build's, `generic` included; a default that is not one identifier, or a
database without a schema; a name of a relation or a target that is not a bare name,
or has text around it, such as spaces or a comment; a column's name that is not one
identifier; a relation with no column; two relations of the catalog, or two columns of
one relation, that name the same; two writes with one `id`.

## The response

One answer per write, in the request's order, under the request's `protocol`. The
response to the request above:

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
- `columns`: the write's output columns, in order, each named as its query, or its
  statement's column list, names it, or `null` when they are not all known or the write
  is refused; for a contribute statement, the target's columns that it writes, in the
  target's order, or `null` when the catalog does not know the target.
- `expressions`: where each output column's expression starts and ends in the write's
  `sql`, `[<place>, <end>]`, each `<line>:<column>`, the end the place of its last
  character, in the order of `columns`, an alias at its end and the `AS` before it left
  out, as is T-SQL's `x =` before it; for a traced answer to a replace write, else `null`;
  `null` too where one is not placed, as `docs/differences.md` lists, such as a select list
  with an item that starts with `*` or has one third or last, with `DISTINCT ON`, or with a
  name spelled as a word that opens a clause, and a query whose first branch is in
  parentheses.
- `steps`: the CTEs, derived tables, subqueries and branches of set operations of the
  write's query, in the order of their places, those without one last; each a `kind`,
  `cte`, `derived_table`, `subquery` or `branch`; a `name`, a CTE's or a derived table's
  as the write spells it, else `null`; and a `place`, `<line>:<column>` in the write's
  `sql`: a CTE's name, else the `SELECT` that opens the step, or its `FROM` where it begins
  with that, as DuckDB's may, or the `VALUES` that opens a derived table of `VALUES` with an
  alias, or `null` where its own scope writes no name, as `(select 1)`. A refused answer has
  none.
- `edges`: each a `parent` and a `child`, a `relation` and a `column` spelled as the
  catalog or the write that made them known spells them, the child's relation as the
  write's `target`; a `kind`, `copy`, `derive` or `rows`; and its `paths`, the routes
  through steps by which the parent reaches the child, each a list of hops from the
  parent's side, a hop a `step`, its index in `steps`, the step's `column`, `null` where
  it has no name or where the hop reaches the step's rows, and the `kind` with which the
  column is reached; the hop to the child is the edge's own and is not listed. No route comes back to a column
  that it left, as one could through a CTE that reads itself, so that an edge may be computed on a way
  that none shows. `[]` where
  no route crosses a step, `null` where the parent reaches the child by more than 1,000 ways.
  One edge per pair of columns, ordered by the child column's place, then by the parent's relation and
  column; its paths by their hops' steps, columns and kinds. For the view
  `create view t as with a as (select id, flag from s), b as (select id from a where flag) select id from b`:

  ```json
  "steps": [{"kind": "cte", "name": "a", "place": "1:23"}, {"kind": "cte", "name": "b", "place": "1:54"}],
  "edges": [{"parent": {"relation": "s", "column": "flag"}, "child": {"relation": "t", "column": "id"}, "kind": "rows",
             "paths": [[{"step": 0, "column": "flag", "kind": "copy"}, {"step": 1, "column": "id", "kind": "rows"}]]},
            {"parent": {"relation": "s", "column": "id"}, "child": {"relation": "t", "column": "id"}, "kind": "copy",
             "paths": [[{"step": 0, "column": "id", "kind": "copy"}, {"step": 1, "column": "id", "kind": "copy"}]]}]
  ```
- `clauses`: each clause of the write that holds a use from which an edge of `rows` comes,
  whatever the kind of the edge that its pair of columns keeps, in the order of their
  places, its steps' included: its `keyword`, the words that open it; its
  `place` and its `end`, `<line>:<column>` in the write's `sql`, the end the place of its
  last character, both `null` where one is not placed, as `docs/differences.md` lists, such a clause
  coming after the others; and its `reads`, each a `relation` and a `column` spelled as an edge's
  `parent`, ordered by relation then column, each once: the parents of the answer's edges
  that its uses give. A use is held by the clause whose text holds it: a subquery's by the
  clause around it, `DISTINCT` by its `SELECT`, a join's condition by its `ON` or `USING`, a
  natural join's keys by the join, a pivot's grouping and a lateral table function's input
  by the `FROM` or the join that holds them, the second branch of `INTERSECT`, `EXCEPT` or
  `MINUS` by that word's clause. A clause whose uses give no edge, as a condition on the
  target's own row, is not listed. `[]` for a refused answer.
- `mentions`: the columns that the write's text names, of the relations that it reads and of its target, each a
  `relation` and a `column` as an edge's `parent`, ordered by relation then column: once one is dropped, the write
  fails, whether an edge comes from it or not, as in `order by a`. A `*` names none, but a name that finds its
  column through the `*` of a step names the column that this `*` takes. `[]` for a refused answer.
- `gaps`: where an edge may be missing, each a `reason`: `wildcard`,
  `unknown_relation`, `unresolved_reference`, `ambiguous_relation`,
  `unattributed_use` or `analysis_failed`; the `relation` it concerns, or the table
  function that an `unattributed_use` gap names, as the write's SQL spells it, a table
  function by the engine's name where `docs/differences.md` says so, or `null`; the
  output `column` it concerns, or a column that a contribute statement names and its
  target lacks, or `null`; and a `detail`, text for a person, which this contract does
  not fix. Ordered by these four fields.
- `refusal`: `null`, or a `reason` and a `detail`. The reasons: `unparsed`, not one
  statement under the dialect; `not_a_query`, neither a query nor a statement that this
  build reads as a write, such as `INSERT ... VALUES`; `other_target`, a statement
  whose own target is not the write's `target`; `invalid`, not valid against the
  catalog, such as a column list of another length than the query's output columns;
  `unnamed_column`, an output column that its query does not name; `duplicate_column`,
  two output columns named alike. A refused answer has no edge and no gap.

### What the catalog knows

The entry of Catalog decides which columns a relation has, from the lists and the writes
given together, in whatever order; this is what a caller sees of it. A request's
`catalog` lists the columns of a relation once; in scripts, each `CREATE TABLE` with a
column list does, so there may be several lists.

- The columns of a relation are the output columns of its replace writes, queries and
  replace statements. Where one of these is refused or does not parse, or its output
  columns are not all known, the lists count in their place; without a list, the relation
  is unknown.
- Where two of those that count differ, by a name or by the order of the names, the
  relation is unknown: its gap's `detail` says so.
- A contribute statement, refused or not, even one that does not parse, and a statement
  refused as `not_a_query` or `other_target`, change nothing. Of a statement that does not
  parse, its first words say which it is: `INSERT`, `UPDATE`, `DELETE` and `MERGE`, after a
  `WITH` or not, contribute. In scripts, the relation that one replaces is the name after its
  `VIEW` or `TABLE`, or after a query's `INTO`; where no name reads there, nothing changes.
- Writes are answered in the order that *`graph`* gives. A replace write that reads its own
  target finds there the columns of the lists alone. In a cycle, the write given first is
  answered first, and what it reads of the others is unknown but for the lists.
- A relation and its columns are spelled as in the last statement that counts, in the
  order in which they are given.
- Where a `*` over one relation alone, which nobody describes, leaves the output columns
  of a replace write unknown, and the lists give its target's, each listed column that no
  other item of the query names comes from the column of the same name: with `create table t
  (a int, b int)`, `create view t as select * from raw` has the edges `raw.a -> t.a` and
  `raw.b -> t.b`. Its `columns` are still `null`, and its gaps still say that `raw` is
  unknown. It has no such edge where the query, read so, would not give the list exactly, in
  its order, or where a `*` renames a column; nor has a contribute statement, or a statement
  with a column list, which map their columns by their places.

Within protocol 1, a response may gain a field, which a caller ignores, or a reason of
a gap or a refusal, which a caller reads as one of no known reason; and a write once
refused may come to be read. The request's fields and their meanings do not change.

## `graph`

The writes of files of SQL, as SQL Server's tools, Snowflake, DuckDB, PostgreSQL,
Redshift and Databricks write them, in the order to migrate them in. Which relations a
write reads needs no catalog.

```
static-sql-lineage graph --dialect <name> [--database <name>] [--schema <name>] [--after <relation> | --before <relation>] [--all | --json | --mermaid] <path>...
```

- `--dialect`: required; one of this build's, as `--help` spells them.
- `--database`, `--schema`: the defaults that complete a name of fewer than three parts,
  as a request's `defaults` do; a database given without a schema takes the dialect's
  usual one, `dbo` in T-SQL, `PUBLIC` in Snowflake, `main` in DuckDB, `public` in
  PostgreSQL and Redshift, `default` in Databricks.
- `--after`: only the writes to run again once this relation changes, those that fill it, those that
  read what these fill, those that add to a relation that one of these replaces, and so on;
  `--before`: only those that it needs, those that fill it, those that fill what these read, and so
  on. The two together are a usage error. Where there is none, the text says so. The findings and the
  statements skipped are those of all the scripts.
- `--json` prints JSON, for a program, and `--mermaid` a drawing, as *The commands'
  formats* says; the two together are a usage error.
- a path: a file, whatever its name, or a directory, whose files ending `.sql`, in any
  case and at any depth, are read sorted by path; at least one, read in the order given.

A usage error, as *Uses* says: an option that `graph` does not know, or one without its
value; no dialect, or one that the build lacks; no path. Unable to run, with status 2,
nothing on standard output and one line on standard error: a default that is not one
identifier; a path that cannot be read; a relation that no script names, with those like it.

Each file is a script, read in order:

- A byte order mark chooses UTF-8, UTF-16 LE or UTF-16 BE; without one, UTF-8. A file
  that does not decode is a finding, `not_read`, and the others are read.
- In the dialects other than T-SQL, a statement ends at each `;` outside parentheses and
  outside a dollar-quoted string, `$$ ... $$` or `$tag$ ... $tag$`. In T-SQL, a
  batch ends at a line that holds only `GO`, any case, with an optional count, and at a
  SQLCMD line, whose first token is `:`; a batch that starts `CREATE`, `CREATE OR ALTER`
  or `ALTER`, then `VIEW`, `PROC`, `PROCEDURE`, `FUNCTION` or `TRIGGER`, is one statement;
  any other is split at each `;` outside parentheses, then before each line that starts,
  outside parentheses, with a statement's first word; a piece whose parse fails at its
  last token has run out of text, and grows over the next such line; one where
  polyglot-sql stops after a complete statement at a statement's first word, even within
  a line, as in `IF ... INSERT ...`, ends there.
- A write is a statement that the entry of Write calls one, other than a bare query. Its
  id is its place, `<path>:<line>:<column>`: the path as given, or as found under a
  directory, then the line and the column of its first token, from 1, counted in
  characters.
- `USE` sets the defaults for the rest of its file: T-SQL's `USE <db>`, Snowflake's
  `USE [DATABASE] <db>`, `USE <db>.<schema>` and `USE SCHEMA [<db>.]<schema>`, DuckDB's
  `USE`; Databricks's `USE [SCHEMA] [<catalog>.]<schema>` and `USE DATABASE <schema>`,
  which set the schema, and `USE CATALOG <catalog>`, which sets the database and the
  schema `default`; a database without a schema takes the usual one. PostgreSQL's and
  Redshift's `SET search_path` is skipped.
- Dynamic SQL is the `EXEC` of a string or a variable in parentheses, `sp_executesql`, in
  any database and under any schema, and `EXECUTE IMMEDIATE`. SSMS's existence check, the
  `EXEC` of `sp_executesql` with `@statement` a national string that parses as one
  statement, is read as that statement, at its `EXEC`'s place, but where a database stands
  before the procedure's name, in which the string runs; any other is a finding, `not_read`.
- A `CREATE TABLE` with a column list and no query is a declaration: its relation, as its
  statement names it, and its columns, computed ones included, go to the catalog of the
  commands, in reading order, and it is not counted as skipped. One with no column, or a
  column twice, is a finding, `refused`, and gives its relation no column; one that declares its
  relation again is a finding, `declared_twice`, and both count, as *What the catalog
  knows* says. In T-SQL, its
  storage clauses, which never bear on lineage, are replaced by spaces before it is
  parsed: in its column list, `SPARSE` and `FILESTREAM` after a column's first token; after
  the list, outside parentheses, `FILESTREAM_ON` with its filegroup, `WITH` with its options
  and `ON` before a bare word that polyglot-sql takes for a keyword, as `PRIMARY` or `Date`,
  each with what follows it; `ON` before a quoted name, an identifier or a partition scheme
  is read as it is. A `CREATE TABLE` with `AS`
  outside parentheses is not touched.
- A statement that does not parse is a finding, `refused`, with polyglot-sql's message,
  when its first words make it a write or a declaration, an `ALTER VIEW` with `AS` among
  them, and has no place in the order; any other statement is skipped,
  and counted under its keyword. A statement's keyword, not always a keyword of SQL, is its first
  word past any `(`, in upper case; after `CREATE`, `ALTER` or
  `DROP`, also the first word after it that is none of `OR`, `REPLACE`, `ALTER`, `UNIQUE`,
  `CLUSTERED` and `NONCLUSTERED`: `CREATE PROCEDURE` for `CREATE OR ALTER PROCEDURE`,
  `CREATE INDEX` for `CREATE UNIQUE NONCLUSTERED INDEX`, `SELECT` for `(select a from s)
  union (select a from s)`. A quoted name or a string is no word: a statement whose first
  token past any `(` is none, as a procedure called by its bracketed name, is counted under
  `-`. A statement read from SSMS's existence check is counted under its own keyword.

The entry of Write says which write comes before which: a write depends on every write
of each relation that it reads, other than its own target, and a contribute write on the
replace writes of its target too, wherever they stand. Among the writes whose
dependencies are all ordered, the earliest in reading order comes next; writes that
depend on each other in a cycle come together, at the turn of the earliest, in reading
order, and are a finding, `cycle`, with the relations that they write. A relation with
more than one replace write is a finding, `replaced_twice`.

The text, by default, as *The commands' texts* says: one line per write, in migration order,
its id, its target, then the relations that it reads, without repeats; one line per finding,
after its kind and a colon; then the number of statements skipped, `skipped: <n>`, and, when
it is above 0, the count of each keyword, `(<keyword> <count>, ...)`, the keywords in their
byte order; when `SELECT` or `WITH` is among them, a line after it, `queries without a
target: <k>; `, `<k>` the two counts together, with what makes a write of each:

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

Where the lines of the writes are more than a text holds, those of their layers stand in their place,
unless `--all` is given, then a line that says what tells more: a write is in the first layer where it
depends on no other, else in the one after the last of those on which it depends, in a cycle those
before it alone.

```
layer 1, 70 writes: stg_orders_tmp, stg_customers_tmp, +68 more (--all)
layer 2, 70 writes: stg_orders, stg_customers, +68 more (--all)
layer 3, 2 writes: orders, customers
each write with what it reads: --all, --after <relation> or --before <relation>
skipped: 0
```

With `--json`, the same as one object, the keys of each object in it, at every depth, in the
order of their names; `skipped`, the number, and `skipped_by`, each keyword with its count,
in the keywords' order:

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

- `place`: a place, or for a file that does not decode its path alone. `detail`: text for
  a person, which this contract does not fix; for `refused`, polyglot-sql's message, then
  the line and the column in the file of the token at which it stops, or the rule of the
  catalog that a declaration breaks. `relation`, for `declared_twice`: the relation as the
  later declaration names it.
- The findings of the reading come first, in reading order; then the cycles, in
  migration order; then the relations replaced twice, by their first replace write.
- A relation that a write reads is spelled as the last of its replace writes in reading
  order spells it, whether or not that write's answer would know its columns, else as the
  last of its declarations does, else as the write names it, a replace write's own target by
  its declarations alone.

## `trace` and `uses`

The edges of a column, or of a whole relation, followed upstream through the writes that
fill its relation to relations that no write fills, or downstream through the writes that
read it.

```
static-sql-lineage trace --dialect <name> [--database <name>] [--schema <name>] [--depth <n>] [--all | --json | --mermaid] <start> <path>...
static-sql-lineage uses --dialect <name> [--database <name>] [--schema <name>] [--depth <n>] [--all | --json | --mermaid] <start> <path>...
```

- The options and the paths are `graph`'s, and the scripts are read as `graph` reads them.
- `<start>` is one of these, each name read under the dialect, as a request's names are:
  - `<write>/<step>.<column>`, the column of a CTE or a derived table of a write that has a
    name, the write by its id, as `graph` prints it, or by its target where it alone fills it.
    The walk takes at depth 1 the edges of that write whose paths have a hop at that column, of
    each step where several of the write have that name, in its answer's order, then goes on
    from their parents, for `trace`, or their children, for `uses`, as from a column;
  - a write's id, for the relation that it fills;
  - `<relation>.<column>`, its last part the column: in T-SQL, `dbo.vfact.amount` names
    `[dbo].[vFact].[Amount]`; in Snowflake, `t.b` names `t."B"`, and `t."b"` another column;
  - `<relation>`, for all its columns.
- A relation is the one that its parts name, completed by the defaults, or else the only one
  whose name ends with them. Where several do, or where `<start>` may be a relation as well as a
  column of another, the command is unable to run, and says which: `<name> may be any of
  <relation>, ...`, ten at most, then the number of the others.
- `--depth <n>` stops the walk after `n` edges, 1 at least, and counts those further on, and what
  may hide one there. Without it, a walk from a whole relation stops after one, and any
  other goes to its end.

The writes that the walk needs are answered in migration order, each as protocol 1
answers it, with its statement's text and the defaults in force there, against the
catalog as the scripts' declarations and the writes before it give it: for
`trace`, the writes that fill the relation of its start, or, from a step, its write's target,
and every write that one of them depends on, transitively; for `uses`, those writes and
those that read that relation, with every write that depends on one of them, transitively,
and every write that one of all these writes depends on, transitively. No other write's answer could change what the walk prints. The walk follows
the edges of these answers, one per pair of columns, where several writes give one pair
the first of `copy`, `derive`, `rows` (R12), with the ids of those writes. Among these
edges is every edge of the lineage that the walk can reach.

The walk goes from its start, `trace` from children to parents and `uses` from parents to
children, breadth first: each column once, each edge once, at the depth of its first
reaching, from 1. A cycle is a set of columns that the walk follows,
each of which reaches the others, or one that reaches itself.

Where an edge may be missing, the walk says so, so that a write that is refused, or whose
upstream is unknown, is not taken for a relation that no write fills, nor a walk with no
edge for a column that nothing uses. A relation is on the way when the walk follows a
column of it, the first one included.

- A write that fills a relation on the way, for `trace`, or reads one, for `uses`, gives its
  refusal and its gaps: for `uses`, every gap, since what it leaves out may read the column;
  for `trace`, the gaps on the whole write or on a column of its target that the walk
  follows. So does the write of the step that a walk is from, which also gives the number of
  its edges whose paths are unknown, where some are: each may go through the step's column,
  and the walk from it leaves it out.
- A relation on the way that more than one write replaces is told with those writes: a
  database holds one definition at a time, and the walk follows them all.
- What was not read, wherever it stands: every refused statement of the scripts, a write or
  a declaration, with its place and the detail that `graph` gives; every finding `not_read`,
  dynamic SQL or a file that does not decode, with its place and detail; and the count of the
  statements skipped, as `graph` gives it. Any of them may read or write the column, or say
  which columns a relation on the way has, and the tool cannot tell which.

A usage error, or unable to run, as `graph` is, without its start too; and unable to run, on
one line, for a start that names nothing of the scripts, with what makes a write of each query
without a target, if there are some, and with the relations like it, three at most; a column that no
declaration, edge or answer's output column names, with the ids of the writes that leave the columns
of its relation unknown, and with the columns like it; or a step's column that no path of its
write has a hop at: `no path of the write <id> has a hop at the column <column> of a step
<step>: `, then why, the first that holds of `the write is refused, <reason>`, `the write has no step
of that name; those with a name: <step>, ...`, or `; none has a name`, `the paths of <n> of its edges are unknown`, and `the
step lacks the column, or the column reaches no column of the target`, with the reasons of the
write's gaps, any of which may hide that it does.

The text, by default, as *The commands' texts* says, in this order:

- where the walk starts, with the ids of the writes that fill its relation, or `which no write
  fills`; then, where no edge of `copy` or `derive` leads on from there, a line that says so, or that
  none is found where something below may hide one; but for `trace` from a column that no write
  fills, of which nothing more is known, and from a whole relation, whose columns are told further on;
- for `uses`, from a column, `fail without it (<n>):` with the writes that mention it, or a line that says that
  none does; then, but from a whole relation, `fail without a column that its value reaches (<n>):` with the
  others that mention one that an edge of `copy` or `derive` leads to. A write is called by its target where it
  alone fills it, by its id else;
- a line for each pair of relations that edges of `copy` or `derive` join, the nearest first:
  how many of these edges lie from the start, `<child> <- <parent>:` for `trace` or `<parent> ->
  <child>:` for `uses`, the columns copied, `<parent> as <child>` where the two differ, then
  the columns derived, those of the same parents together;
- `rows of <relation> by <relation>: <column>, ...; ...`, for each relation told so far whose
  rows a column decides: the edges of `rows`, once for all the columns of the first that the
  walk reaches, those that the line of a pair joins to the same column apart. Where a column
  reaches only some of them, a line of its own names these: `rows of <relation> (<column>, ...) by`;
- `behind these rows alone, <n> more edges (--all), which bring in <relation>, ...`: those that
  the walk reaches through an edge of `rows` alone, and the relations that no other edge of it
  joins. With `--all`, their lines, as above, but for the rows already told;
- `further on, <n> more edges and <m> more gaps, refusals or findings (--depth), which bring in
  <relation>, ...`: the edges past the walk's depth, the gaps, refusals and findings that bear on
  them, and the relations that only they join; none of these where it is 0;
- for `trace`, from a whole relation, `steps:` with the steps of each write that fills it, each with
  its place; then `from no column, as a constant or a count:` with the columns that bear the value,
  or are the relation's, that a write fills and that no edge of `copy` or `derive` reaches; and `no
  column found that gives a value to:` with those of them for which a gap, a refusal or a finding may
  hide one;
- for `uses`, from a whole relation, its columns that no edge leaves: `named, but reach no column:` with those that
  a write mentions, then `reach no column, and no statement names them:` with the others; or `named, but no column
  found that they reach:` and `no use found of:` where something below may hide one;
- `gap: <reason> <relation> in <write> (<column>, ...), ...; <relation> in <write>, ...`, once for
  each reason, or, with `--all`, for each reason and relation, a write by its target where it alone
  fills it, by its id else; without `--all`, where several writes have it, `(<n> columns)` in place of
  the names of more than one;
- `refused: <id> <reason>` for each refusal of the writes met, and, from a step whose write has
  edges of unknown paths, `paths_unknown: <n> edges of <id> may go through this step too`;
- the findings, as `graph` prints them; `cycle: <relation>.<column>, ...` for each cycle; and the
  statements skipped, on the lines that `graph` gives them.

```
vBase.Total, filled by views.sql:3:1
1 vBase <- Fact: copy Amount as Total
2 Fact <- Stage: copy Amount
gap: unknown_relation Missing in vOther
refused: load.sql:4:1 invalid
refused: views.sql:9:1 Unexpected token: Create, at 10:1
not_read: load.sql:6:1 dynamic SQL
replaced_twice: Fact by views.sql:12:1, redefine.sql:1:1
cycle: Loop1.Id, Loop2.Id
skipped: 1 (DROP TABLE 1)
```

With `--json`, one object that leaves out nothing: `column`, the start, a `relation` and a
`column`, a `relation`, or a `write`, a `step` and a `column`; each edge of the walk, in its
order, each end a `relation` and a `column`, spelled as an edge of protocol 1 spells them, its
`kind`, the ids of its writes and its `depth`; a refused statement of the scripts is in
`refusals` with its `place` and its `detail`, and no `write`; a finding not read is in
`not_read`, with its `place` and its `detail`; a relation replaced twice is in
`replaced_twice`, with its `writes`; `skipped` and `skipped_by` are `graph`'s. For `uses`, `mentions` gives the start's column, or each of a whole
relation, and each that its value reaches, with the ids of the `writes` that mention it, where some do. From a step,
`paths_unknown` lists its write with their number, `[{"write": "views.sql:3:1", "count": 2}]`,
or nothing. From a relation, `writes` lists those that fill it, each with its `id`, its
`target`, its `mode`, and its `answer` as protocol 1 gives it, every place of its steps,
clauses and expressions in the file. Up to a depth, `further` gives what the walk leaves out: the number of its `edges`, of the
things that may be `hiding` one, and the `relations` that only these edges join:

```json
{
  "column": {"relation": "dbo.vBase", "column": "Total"},
  "edges": [{"parent": {"relation": "[dbo].[Fact]", "column": "[Amount]"},
             "child": {"relation": "dbo.vBase", "column": "Total"},
             "kind": "copy", "writes": ["views.sql:3:1"], "depth": 1}],
  "gaps": [{"write": "views.sql:5:1", "reason": "unknown_relation", "relation": "dbo.Missing", "column": null}],
  "refusals": [{"write": "load.sql:4:1", "reason": "invalid"},
               {"place": "views.sql:9:1", "detail": "Unexpected token: Create, at 10:1"}],
  "not_read": [{"place": "load.sql:6:1", "detail": "dynamic SQL"}],
  "replaced_twice": [{"relation": "[dbo].[Fact]", "writes": ["views.sql:12:1", "redefine.sql:1:1"]}],
  "cycles": [[{"relation": "dbo.Loop1", "column": "Id"}, {"relation": "dbo.Loop2", "column": "Id"}]],
  "skipped": 1,
  "skipped_by": [{"keyword": "DROP TABLE", "count": 1}]
}
```

## `unused`

```
static-sql-lineage unused --dialect <name> [--database <name>] [--schema <name>] [--all | --json | --mermaid] <path>...
```

What nothing in the scripts uses, among what their writes fill, each with its number:

- the relations that no write reads but those that fill them;
- of the other relations, the columns from which no edges lead, one after another, to a column of one of these: first
  those that no write mentions, then those that one does and that cannot be dropped before its text changes;
- `columns of which what is told below may hide a use`, where there are some: those from which edges lead to a
  relation that a write with a gap or a refusal reads.

It cannot know what reads them elsewhere, such as a dashboard, and its first line says so. The columns stand by
relation, the one that has the most of them first. Then come the lines that `lineage` gives of what may hide an edge.
Its JSON gives `relations`, `unnamed`, `named` and `untold`, the last three lists of a `relation` and a `column`, and
the fields of a walk's that tell what may hide a use. Its drawing is these lines, each a note.

```
no statement of these files uses what follows, but a dashboard or another query may
relations that no other statement reads (2): orders, customers
columns that no statement names, and that lead to none of these relations (3)
  stg_orders: source, loaded_at
  stg_customers: loaded_at
columns that a statement names, but that lead to none of these relations (1)
  stg_orders: placed_at
skipped: 0
```

## `lineage`

```
static-sql-lineage lineage --dialect <name> [--database <name>] [--schema <name>] [--all | --json | --mermaid] <path>...
```

Every write of the scripts is answered, in migration order, as `trace` answers a write.
`lineage` prints the walk of the whole lineage, from every child of its edges, upstream:
each edge once, at depth 1, with the ids of its writes, where several writes give one pair
of columns the first of `copy`, `derive`, `rows` (R12); every gap of every write and every
answer's refusal; every refused statement of the scripts; every finding not read; every
relation replaced twice; every cycle of columns; and the count of the statements skipped.

Its JSON is a walk's, its `column` `null`. Its edges come in this order: the children in the
order of their first edge, the answers in migration order and each answer's edges in its own
order; each child's edges in that same order. Its text gives a line for each relation that has
edges, in that order, `<child> <- <parent>: <n> <kind>, ...; ...`, the number of its edges of
each kind from each parent, or, with `--all`, the lines that `trace` gives its edges, without
their distance; then what `trace` prints after a walk's edges.

```console
$ static-sql-lineage lineage --dialect tsql tests/scripts/tsql/lineage
Fact <- Stage: 2 copy; Stage2: 2 copy
vBase <- Fact: 2 copy
vTop <- vBase: 1 copy
vBoth <- vBase: 1 copy, 2 rows; vOther: 1 copy, 1 rows
gap: unknown_relation Missing in vOther
refused: tests/scripts/tsql/lineage/2-load.sql:4:1 invalid
skipped: 0
```

## The commands' texts

A command prints text for a reader, JSON with `--json`, or a drawing with `--mermaid`. Every
line ends with LF.

A text holds 4,000 characters at most, unless `--all` is given: where it would hold more, each
of its parts gets a fair share, a line that does not fit ends with `, +<n> more (--all)`, or with
`... (--all)` where it is cut within one of its items, and a part whose lines do not all fit with
`+<n> more <lines> (--all)`. JSON and a drawing leave out nothing.

A text gives a relation by the fewest of its last parts that no other relation of the scripts
ends with, and that are not those of another and a column, and a name without its quotes where the dialect reads the same name so. An argument
is read back alike. JSON and a drawing give every name in full, as an edge of protocol 1 spells
it.

## The commands' drawings

Mermaid draws what a command finds, as GitHub and most viewers of Markdown
show it; its renderers refuse a diagram past a size by default. A drawing shows:

- each edge of a walk, as an arrow from its parent to its child, labeled with its kind and
  drawn by it, `copy` thick, `derive` plain and `rows` dotted, without its writes' ids or its
  depth, which JSON gives; each end, as a node labeled with its column as first met, in a
  cluster of its relation labeled with the relation as first met;
- each write of `graph` that reads relations, as an arrow from each relation that it reads
  to its target, labeled with its id; each relation, as a node labeled as first met, in no
  cluster;
- as a note, each line of the text with `--all` that tells a gap, a refusal, a finding, a
  cycle, the statements skipped, the queries without a target, or a write that reads nothing.

Two ends, or two relations, that name the same under the dialect are one node, however they
are spelled, as `[dbo].[Fact].[Amount]` and `dbo.Fact.[Amount]` in T-SQL; a walk's start is
not drawn apart. Every line of a drawing is unindented, in this
order: the header; each cluster with its nodes; the nodes in no cluster; the arrows, in the
order of JSON's edges or writes; the notes, in the text's order. Clusters and
nodes come in the order of their first appearance, an arrow's parent before its child; nodes,
clusters and notes are numbered from 1 in their order, as `n1`, `c1` and `m1`.

- Mermaid: the header `flowchart LR`; a cluster `subgraph c1["<label>"]`, its nodes, then
  `end`; a node `n1["<label>"]`; a note `m1>"<line>"]`; the arrows `n1 ==>|"copy"| n2`,
  `n1 -->|"derive"| n2`, `n1 -.->|"rows"| n2` and, for `graph`, `n1 -->|"<id>"| n2`. In
  a label, each of these characters is written as Mermaid's code for it: `"` as
  `#34;`, `#` as `#35;`, `&` as `#38;`, `<` as `#60;`, `>` as `#62;`, a backtick as `#96;`
  and a line break as `#10;`.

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
m1>"refused: tests/scripts/tsql/lineage/2-load.sql:4:1 invalid"]
m2>"skipped: 0"]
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
