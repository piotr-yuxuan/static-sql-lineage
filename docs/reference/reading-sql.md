# How SQL is read

The rules on [dialects](#dialects), [names](#names), [writes](#statements-that-are-writes) and [the
catalog](#what-the-catalog-knows) hold for a script and for [a request](protocol.md) alike. Those on
[scripts](#scripts) hold for the files that a command is given.

## Dialects

| `--dialect` | Product | Letter case in a name | Usual schema |
|---|---|---|---|
| `snowflake` | Snowflake | raised to capitals, but for a quoted name, which is exact | `PUBLIC` |
| `tsql` | SQL Server | ignored, whether the name is bare, bracketed or quoted | `dbo` |
| `duckdb` | DuckDB | ignored, quoted or not | `main` |
| `postgresql` | PostgreSQL | lowered, but for a quoted name, which is exact | `public` |
| `redshift` | Redshift | ignored, quoted or not | `public` |
| `databricks` | Databricks | ignored, quoted or not | `default` |

These settings are not modeled: a SQL Server database whose collation is not the default one, Redshift's
`enable_case_sensitive_identifier` when it is on, and Snowflake's `QUOTED_IDENTIFIERS_IGNORE_CASE` when it is on.

SQL is never read as generic SQL: a dialect that the build lacks is refused.

## Names

The entry of [Dialect](../../src/dialect/CONCEPT.md) decides when two spellings are one name.

- **A name is SQL text, compared by the rules of the dialect.** In Snowflake, `orders` and `"ORDERS"` are one
  relation, and `"Orders"` another. In T-SQL, `orders`, `[Orders]` and `"ORDERS"` are one.
- **A relation has a name of one to three parts**: a database, a schema and its own.
- **The defaults complete a name that has fewer.** They come from a request's `defaults`, from `--database` and
  `--schema`, or from a `USE` in the script. For a command, a database without a schema takes the usual schema of
  the dialect.
- **Without a default, `orders` and `public.orders` are two relations.**

## Statements that are writes

A write puts the rows of a query into one relation, its *target*, or changes or removes rows of it. The entry of
[Write](../../src/write/CONCEPT.md) defines it.

| Mode | Statements | What becomes of the target |
|---|---|---|
| replace | `CREATE VIEW`, `ALTER VIEW ... AS`, `CREATE TABLE ... AS SELECT`, `CREATE MATERIALIZED VIEW`, a dynamic table, `SELECT ... INTO`; in a request, a query alone | it has exactly the rows and the columns of the query |
| contribute | `INSERT ... SELECT`, `UPDATE`, `DELETE`, `MERGE` | it keeps its columns, and may have other writes |

These are no writes: `INSERT ... VALUES`, `TRUNCATE`, a `CREATE TABLE` with a column list and no query,
`ALTER TABLE`, `DROP`, and a stored procedure or a function.

## Scripts

### Files

A byte order mark chooses UTF-8, UTF-16 LE or UTF-16 BE; without one, a file is read as UTF-8. A file that does not
decode is told as `not_read`, and the others are read.

### Where a statement ends

- **In every dialect**, at a `;` outside parentheses and outside a dollar-quoted string.
- **In T-SQL**, a batch also ends at a line that holds only `GO`, with or without a count, and at a SQLCMD line,
  whose first sign is `:`.
  - **A batch that creates or alters a `VIEW`, a `PROC`, a `PROCEDURE`, a `FUNCTION` or a `TRIGGER`** is one
    statement.
  - **Any other batch** is cut at each `;`, then before each line that starts, outside parentheses, with the first
    word of a statement.
  - **A piece that ends too early** grows over the next such line.
  - **A piece in which the parser stops after a whole statement, at the first word of another**, as in
    `IF ... INSERT ...`, ends there.

### What becomes of a statement

```mermaid
%% Drawn by hand
flowchart TD
statement["A statement"] --> what{"What do its<br/>first words say?"}
what -->|"it fills a relation<br/>from a query"| parses{"Can it<br/>be read?"}
what -->|"CREATE TABLE<br/>with columns"| declared["<b>a declaration</b><br/>its columns go to the catalog"]
what -->|USE| defaults["<b>the defaults</b><br/>of the rest of the file"]
what -->|"SQL made<br/>as it runs"| dynamic["<b>not_read</b>"]
what -->|"anything else"| skipped["<b>skipped</b>, and counted"]
parses -->|yes| write["<b>a write</b><br/>its edges are traced"]
parses -->|no| refused["<b>refused</b>"]
```

| Statement | What it is read as |
|---|---|
| [a write](#statements-that-are-writes), but for a query alone | a write, whose id is its place, `<path>:<line>:<column>`: the path as it is given, or as it is found under a directory, with `/` between its parts on every system, then the place of its first word |
| `CREATE TABLE` with a column list and no query | a declaration: its relation and its columns, computed ones included, go to the catalog |
| `USE` | the defaults of the rest of its file |
| `EXEC` of a string or of a variable in parentheses, `sp_executesql`, `EXECUTE IMMEDIATE` | dynamic SQL, told as `not_read` |
| SSMS's existence check: `EXEC` of `sp_executesql`, in no named database, whose `@statement` is a national string that parses as one statement | that statement, at the place of the `EXEC` |
| `OUTPUT ... INTO` of T-SQL | what it puts into the other relation is told as `not_read`; its statement is read |
| any other | [skipped, and counted](#statements-that-are-not-read) |

Of a declaration:

- **What a key or a computed column needs is not told.**
- **One without a column, or with a column twice, is `refused`.**
- **One that declares its relation again is told as `declared_twice`**, and both count.
- **T-SQL's storage clauses are left out**, as `SPARSE` or `FILESTREAM_ON`: they never bear on lineage, and the
  parser refuses them.

PostgreSQL's and Redshift's `SET search_path` is skipped. `--schema` says what it would.

### Statements that are not read

- **`refused`: its first words make it a write or a declaration, and it cannot be read.** It has no place in the
  order of the writes. Such is one that does not parse, or one of a form that the tool does not read, as an `UPDATE`
  that sets a tuple of columns, a `CREATE STREAMING TABLE ... AS`, or T-SQL's `UPDATE` of a CTE.
- **`skipped`: any other.** It is counted under its first word, in capitals and past any `(`. After `CREATE`,
  `ALTER` or `DROP` comes what is created: `CREATE PROCEDURE` for `CREATE OR ALTER PROCEDURE`, `CREATE INDEX` for
  `CREATE UNIQUE NONCLUSTERED INDEX`. A statement that begins with a quoted name is counted under `-`.

[Where the tool differs from its definitions](differences.md) lists the forms of each dialect that are refused, or
read otherwise than they should be.

## What the catalog knows

The catalog says which columns a relation has, from the lists and the writes given together, in whatever order. The
entry of [Catalog](../../src/catalog/CONCEPT.md) defines it. A *list* is a relation of a request's `catalog`, or a
`CREATE TABLE` with a column list in a script.

```mermaid
%% Drawn by hand
flowchart TD
start{"Do writes define<br/>the relation?"} -->|"no"| lists{"Does a list<br/>give its columns?"}
start -->|"yes, and the columns<br/>of each are known"| agree{"Do all that count<br/>give the same columns?"}
start -->|"yes, but one cannot<br/>tell its columns"| lists
lists -->|yes| agree
lists -->|no| unknown(["unknown: a gap"])
agree -->|yes| known(["known"])
agree -->|no| unknown
```

- **A relation has the output columns of its replace writes.**
  - **Where one of these is refused, or its output columns are not all known**, the lists count in their place.
    Without a list, the relation is unknown.
  - **Where two of those that count differ**, by a name or by the order of the names, the relation is unknown too,
    and the `detail` of its gap says so.
- **A relation and its columns are spelled as in the last of those that count.**
- **These change nothing**: a write that contributes to its target, refused or not; a statement that is no write;
  one that fills another relation than its `target`. The first words of a refused statement say which it is.
- **Writes are answered in the order that [`graph`](commands.md#graph) gives.**
  - **A replace write that reads its own target** finds there the columns of the lists alone.
  - **In a cycle**, the write given first is answered first, and what it reads of the others is unknown, but for the
    lists.

### A star over a relation that nobody describes

`select * from raw` tells no column where nothing describes `raw`. Where a list gives the columns of the target,
each listed column that no other item of the query names comes from the column of the same name. With
`create table t (a int, b int)`, `create view t as select * from raw` has the edges `raw.a -> t.a` and
`raw.b -> t.b`.

- **The gap stays, and `columns` is still `null`.** They say that `raw` is unknown.
- **There is no such edge** where:
  - the `*` is over two relations or more;
  - the query, read so, would not give the list exactly, in its order;
  - the `*` renames a column;
  - the statement contributes to its target, or has a column list, since it maps its columns by their places.
