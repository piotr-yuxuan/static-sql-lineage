# Settle what is missing

Some lines of an answer say that an edge may be missing. Give the tool what it lacks, or read the statement
yourself, until you know what each line hides.

```mermaid
%% Drawn by hand
flowchart TD
parts{"Do your files write<br/>both m and public.m?"} -->|yes| names["Add --schema and --database"]
parts -->|no| run["lineage, over all your files"]
names --> run
run --> line{"Which line<br/>does it print?"}
line -->|"gap: unknown_relation<br/>gap: wildcard"| add["Add the file that defines it,<br/>or a CREATE TABLE"]
line -->|"replaced_twice"| leave["Leave out the definition<br/>that no longer holds"]
line -->|"another gap<br/>refused, not_read, skipped"| read["Read that statement yourself"]
add --> run
leave --> run
line -->|none of them| rely(["Rely on the answer,<br/>but for the known differences"])
read --> rely
```

## List what is missing

Ask `lineage`, over all your files. Here a file is read alone, and nothing in it says which columns
`customer_revenue` has:

```console
$ static-sql-lineage lineage --dialect duckdb examples/tpch/reports.sql
region_report <- nation_revenue: 1 copy, 3 derive, 2 rows
gap: unknown_relation customer_revenue in nation_revenue, top_customers
skipped: 0
```

Do not take `graph` for this check. It works without columns, so it tells no gap, and it lists writes that the other
commands refuse.

## Do what each line asks

| Line | What it says | What to do |
|---|---|---|
| `gap: unknown_relation x in y` | `y` reads `x`, whose columns nothing gives | add the file that defines `x`, or [a `CREATE TABLE` for it](prepare-your-sql.md#give-the-columns-of-the-base-tables) |
| `gap: wildcard x in y` | `y` takes the `*` of such an `x` | the same |
| `gap: unresolved_reference in y (c)` | behind the column `c` of `y`, or in a filter of `y`, a name is that of no known column, or may be that of several | [find the name](#find-the-name-that-is-not-resolved); if several relations have it, write the relation before it; if none has, add it to the `CREATE TABLE` that should give it or, for a dbt project, [make `columns.sql` again](ask-about-a-dbt-project.md) |
| `gap: unattributed_use in y` | a filter, a join or a function in `y` is not followed | read `y` yourself |
| `gap: analysis_failed in y` | `y` holds a form that the tool does not read | read `y` yourself |
| `refused:` | a write, or a `CREATE TABLE`, is not read, and why | read it yourself |
| `not_read:` | dynamic SQL, what `OUTPUT ... INTO` puts elsewhere, or a file that is not text | read it yourself; save the file in UTF-8 |
| `skipped: 3 (EXEC 1, SET 2)` | these statements are no write, or are not read yet, by their first words | see whether one of them fills a table: an `EXEC` or a `CREATE PROCEDURE` may, a `SET` does not |
| `queries without a target: 2` | these queries do not say which relation they fill | [name what each one fills](prepare-your-sql.md#name-what-each-query-fills) |
| `replaced_twice: x by y, z` | two writes define `x` | leave out the one that no longer holds |
| `told apart, though public.s may be the same relation: s` | the files name one relation with more parts here and fewer there, and what reads or fills the other name is not in the answer. Only `trace`, `uses`, `graph --after` and `graph --before` print it, of the name that they start from | [complete the short names](prepare-your-sql.md#complete-the-short-names) |

## Find the name that is not resolved

The text names the write and the column of it that the gap bears on. The JSON of a `trace` of the write gives the
name itself, in `detail`:

```sh
static-sql-lineage trace --dialect snowflake --json stg_orders sql/ \
  | jq -r '.writes[].answer.gaps[] | "\(.reason) \(.column): \(.detail)"'
```

## Look for what no line says

Three things pass without a word:

- **A relation that your files write under two names**, unless a command starts from one of them: `m` and `public.m`
  are two relations, so that an answer about one may leave out the other. If your files write both, give `--schema`.
- **What `graph` leaves out**, as above.
- **A few forms of SQL**, such as what a computed column of a `CREATE TABLE` reads. [This
  list](../reference/differences.md#in-silence) holds those that are known. If your files use one of them, read
  these statements yourself.
