# Ask about a dbt project

dbt compiles each model to a query, which does not say which table it fills. The manifest of the project does. Two
commands of [jq](https://jqlang.org) make scripts of it, about which you can ask anything. You need dbt, jq and
[static-sql-lineage](../../README.md#install).

```mermaid
%% Drawn by hand
flowchart LR
project["dbt project"] -->|dbt compile| manifest["target/manifest.json<br/>the SQL of each model"]
project -->|dbt docs generate| catalog["target/catalog.json<br/>the columns of each table"]
manifest -->|jq| models["models.sql<br/>one view for each model"]
manifest -->|jq| columns
catalog -->|jq| columns["columns.sql<br/>one table for each source,<br/>seed and model"]
models --> tool["static-sql-lineage"]
columns --> tool
tool --> answer(["Your answer"])
```

1. **Let dbt write its two files.** dbt may connect to your warehouse for this. static-sql-lineage does not.

   ```sh
   dbt compile
   dbt docs generate
   ```

2. **Make the scripts**, from the root of the project:

   ```sh
   jq -r '.nodes[] | select(.resource_type == "model" and .relation_name and .compiled_code)
     | "create view \(.relation_name) as\n\(.compiled_code)\n;"' target/manifest.json > models.sql
   jq -r --slurpfile manifest target/manifest.json '($manifest[0] | .nodes + .sources) as $known
     | [.nodes + .sources | to_entries[] | select($known[.key].relation_name)
       | "create table \($known[.key].relation_name) (\([.value.columns[] | "\"\(.name)\" int"] | join(", ")));"]
     | unique[]' target/catalog.json > columns.sql
   ```

   On Databricks, write a backtick in the second command wherever it writes `"` around the name of a column.

3. **See what is missing**, in the dialect of your warehouse, which is Snowflake here:

   ```sh
   static-sql-lineage lineage --dialect snowflake models.sql columns.sql
   ```

   If it prints a gap or a refusal, see [Settle what is missing](settle-what-is-missing.md).

4. **Ask**:

   ```sh
   static-sql-lineage uses --dialect snowflake stg_orders.amount models.sql columns.sql
   ```

Every type in `columns.sql` is `int`, since only the names count.

## If you cannot run `dbt docs generate`

Leave `columns.sql` out. Each model that reads a source, a seed or itself then has a gap, `unknown_relation`, in the
place of the edges from it. The edges from one model to the next stay, wherever the first one names its columns
rather than selecting `*`.

## If a column goes through an ephemeral model

dbt copies an ephemeral model into each model that reads it, as a CTE named `__dbt__cte__<model>`. Start from that
step:

```sh
static-sql-lineage trace --dialect snowflake 'orders/__dbt__cte__payments.amount' models.sql columns.sql
```

If a source has the same name as the model, give the schema too: `public.orders/__dbt__cte__payments.amount`.

## If a figure crosses several projects

Make the two scripts in each project, then give them all. A source of one project that is a model of another has the
same relation name in both, and joins them:

```sh
static-sql-lineage uses --dialect snowflake raw.orders.amount_cents core/models.sql core/columns.sql \
  mart/models.sql mart/columns.sql
```

- **One command reads one dialect**: projects on two products cannot be joined.
- **`graph` says `declared_twice`** for a relation that both files of columns give. Where they agree, nothing is
  lost.
