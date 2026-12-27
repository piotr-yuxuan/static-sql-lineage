# Prepare your SQL files

Before you rely on an answer about your own SQL, give the tool files that say all that it needs: which relation each
query fills, and which columns the base tables have. You are done when `lineage` prints no `gap`.

```mermaid
%% Drawn by hand
flowchart TD
files["Your files of SQL"] --> alone{"Is a file a query alone,<br/>with no CREATE or INSERT?"}
alone -->|yes| wrap["Give it a name:<br/>create view ... as"]
alone -->|no| columns
wrap --> columns{"Do CREATE TABLE statements<br/>give the columns of the base tables?"}
columns -->|no| declare["Add the dump of the schema,<br/>or write them"]
columns -->|yes| run
declare --> run["static-sql-lineage lineage"]
run --> gap{"Does it print a gap?"}
gap -->|"a relation or a * unknown"| declare
gap -->|"a name with more or fewer parts"| names["Add --schema<br/>and --database"]
names --> run
gap -->|no| done(["Ask your question"])
```

If your files come from dbt, follow [Ask about a dbt project](ask-about-a-dbt-project.md) instead.

## Choose the files

Give one path or several, in any order.

- **For a whole project**, give its folder. Its files ending in `.sql` are read at any depth.
- **For some files alone**, let the shell choose: `sql/*.sql` for one level; in zsh, or in bash after
  `shopt -s globstar`, `sql/**/*.sql` for all.
- **For a file with another ending**, name it: a file that you name is read whatever its name.
- **For a folder that is a link inside the one that you give**, give its path too.

## Name what each query fills

A file that holds a `SELECT` alone does not say which relation its rows go to. The tool counts it as skipped, and
says so:

```text
skipped: 1 (SELECT 1)
queries without a target: 1; neither they nor the names of their files say which relation they fill, ...
```

If each file is named after its relation, make views of them, in one script:

```sh
for file in queries/*.sql; do
  printf 'create view %s as\n' "$(basename "$file" .sql)"
  cat "$file"
  printf '\n;\n'
done > writes.sql
```

## Give the columns of the base tables

A base table is one that none of your files fills. Without its columns, the tool cannot tell what a `*` stands for,
nor whose a bare name is, and it says `gap: unknown_relation`.

- **If you can dump the schema**, add the dump to the files, as `pg_dump --schema-only` or the scripts of SQL Server
  Management Studio give it. What is not a `CREATE TABLE` there is read as any other statement.
- **If you cannot, write one statement for each table that a gap names**:

  ```sql
  create table raw.orders (id int, amount int, status text);
  ```

  Only the names count. Every type may be `int`.

## Complete the short names

`orders` and `public.orders` are two relations, unless something says that `public` is the usual schema. If your
files write both, say it:

```sh
static-sql-lineage lineage --dialect postgresql --schema public sql/
```

- **If your scripts have a `USE`**, it does this for the rest of its file.
- **If they set a `search_path`**, in PostgreSQL or in Redshift, give `--schema`: the tool skips the `SET`.
- **If names have three parts here and two there**, add `--database`.

## Check that nothing is missing

```sh
static-sql-lineage lineage --dialect postgresql --schema public sql/
```

If a line still begins with `gap`, `refused` or `not_read`, or if statements are skipped, see [Settle what is
missing](settle-what-is-missing.md).
