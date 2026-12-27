# Where the tool differs from its definitions

The definitions are the entries of the concepts, [the scenarios](concepts.md) and the other pages of this reference.
Each difference stands under its class. One line of an answer tells most of them: a gap, a refusal, `not_read` or a
statement skipped.

**No line of an answer tells those under [*In silence*](#in-silence)**, nor what DuckDB's `COLUMNS(['a'])` [gives
over a join](#columns-that-an-item-stands-for).

A name in brackets, as `tsql_pivots_parse`, is that of a row of [`tests/engine.rs`](../../tests/engine.rs), which
shows the fault of the parser.

## Defects of the code

### In silence

- **What a column reads is lost:**
  - what a computed column of a `CREATE TABLE` reads, as in `c as (a + b)`;
  - the argument of `percent(a)`, a function that no product has, which is read as a parameter.
- **A column is taken for another**, or for one where there are several: DuckDB's `unnest(a) as e` is read as one
  column, as for a list. A struct gives its fields as columns, whatever the alias. The columns after it are then
  taken for others by their places, or by a name that a field has.
- **An order that numbers rows is not told**: an `ORDER BY` without a limit, in a step whose rows another query
  numbers or takes in that order by a function other than `ROW_NUMBER`, as `ntile(4) over ()` or `array_agg(a)`.
- **There are too many edges of `rows`**: `GROUP BY ALL` groups by an aggregate that the parser does not know, as
  Databricks's `try_sum` (`aggregates_of_one_product`).
- **A column is not mentioned**, so that `uses` does not say that the write fails without it:
  - what DuckDB's `COLUMNS` of a pattern or of a lambda takes in an `ORDER BY` that decides no rows, or in a window
    that nothing reads;
  - `old.a` and `new.a` in a `RETURNING` of PostgreSQL 18;
  - a column of the target that a clause other than the query names, as `distkey(a)`, `partitioned by (a)`,
    `cluster by (a)`, or the `partition (p = 1)` of an `INSERT`;
  - the columns before the one that Snowflake's `$2` takes;
  - the columns that a `MERGE` fills by an `INSERT` without a list.

### Refused as `unparsed`

The parser, polyglot-sql, does not read these forms. The entry of Write does.

- **Snowflake**:
  - a view with an aggregation policy or a join policy (`snowflake_view_policies`);
  - a `*` that renames a column to `key` (`snowflake_star_renames_to_key`);
  - `CREATE TABLE ... COMMENT = '...' AS SELECT`;
  - a `DELETE` that uses a derived table.
- **T-SQL**:
  - a pivot or an unpivot with the alias that T-SQL asks for, after a join, or after another one over a derived
    table (`tsql_pivots_parse`);
  - `INSERT INTO t WITH (TABLOCK)`;
  - `SET a += b`.
- **PostgreSQL**: `FOR NO KEY UPDATE` (`postgresql_lock_strengths`).
- **Databricks**: `MERGE WITH SCHEMA EVOLUTION` and `REPLACE ON`.
- **Any dialect**:
  - a `CREATE VIEW` whose first branch, in parentheses, has an `ORDER BY`, a limit or a `WITH` of its own;
  - a set operation after one in parentheses, inside an expression (`set_operation_after_one_in_parentheses`).

### Read otherwise than the entries say

- **A CTE is unknown to a query in parentheses that has an order or a limit after them**: its tree holds no `WITH`,
  and the CTE gives an `unknown_relation` gap (`ctes_before_a_parenthesized_query_with_a_tail`).
- **A column loses its name where the parser drops its alias**, after `LIKE ANY`, or as Databricks's
  `posexplode(a) AS (p, e)`. The write is refused.
- **A subquery in `VALUES` makes no write**, as in `insert into t values (1, (select max(x) from s))`.
- **In a script in T-SQL:**
  - a statement that the parser refuses ends before the next line that starts with the first word of a statement, so
    that its continuation is read as another;
  - a statement whose first word the reader does not list does not end the one before it;
  - a statement after `IF (...)`, on the same line, is skipped.
- **In a script in Snowflake**, a declaration with a policy on it, or with `ENABLE_SCHEMA_EVOLUTION`, leaves its
  relation unknown (`snowflake_create_table_clauses`).
- **A gap names a table function as the parser joins its name**, `dbo.my.udf`, where the tokens do not give its
  parts, as for `[dbo].[my.udf]`. The entry spells it as the write does.
- **A list of `VALUES` that holds another is placed at the inner one** (`values_step_place`).

### The places of clauses and of expressions

`src/write/location.rs` finds them by words, not by the grammar. None of this changes an edge, a gap or a refusal.

- **These have no place, `null`:**
  - a clause of a step that has no place;
  - an `OFFSET`, a `FETCH`, `CONNECT BY` and `SORT BY`;
  - the keys of an `ON CONFLICT`, of a `MERGE ... USING (k)` and of a `REPLACE USING`;
  - the clauses of a query that follows `INSERT INTO t WITH ...`;
  - the expressions of a contribute write, of a list with a `*` or a `DISTINCT ON`, of a set operation whose first
    branch is in parentheses, and of an answer that is not traced.
- **A clause runs too far**, over a word that the reader does not know: `RETURNING`, `WITH LOCAL CHECK OPTION`,
  `CLUSTER BY`, `START WITH`, or an `OFFSET` whose count is no number.
- **A clause is cut short** by a column named as the word of one, as `output` or `window`.

## Aspirations

A gap or a refusal tells each of these. A later version may read them.

### Statements

- **Refused as `not_a_query`:**
  - `INSERT ALL`, `INSERT ... BY NAME`, `UPDATE SET *` and `INSERT *` of a `MERGE`;
  - an `UPDATE` that sets a tuple of columns;
  - a streaming table, and other forms of `CREATE`, as `CREATE VOLATILE TABLE` or `CREATE RECURSIVE VIEW`.
- **Refused as `other_target`**: in T-SQL, what writes through a CTE or a derived table.
- **Refused for a column without a value**: Databricks's `INSERT INTO t PARTITION (p = 1)` without a list, since no
  column of the query goes to `p`.
- **`graph` still orders a `MERGE` so refused.** It counts an `INSERT ALL`, which fills several relations, as
  skipped.
- **Told as an `analysis_failed` gap, which every `uses` gives:** a CTE that changes rows, as
  `with d as (delete ... returning k)`, and a relation with an empty part, as `db..s`. `graph` does not list what
  they read.
- **Told as `not_read`**: what T-SQL's `OUTPUT ... INTO` puts into a relation.
- **In scripts**, PostgreSQL's `PARTITION OF` declares no column, and Databricks's `SET CATALOG` is skipped.

### Columns that an item stands for

- **The columns of a pivot or of an unpivot are a `wildcard` gap** under a `*`, outside Snowflake, or where
  Snowflake's documentation does not state their names.
- **A table function in a `FROM` is an `unattributed_use` gap that names it**, and each column of it an
  `unresolved_reference` gap. Those of the product that compute all their columns from their arguments are a
  `wildcard` gap under a `*` alone, as Snowflake's `FLATTEN`, Databricks's `EXPLODE` or PostgreSQL's
  `generate_series`.
- **What an item that stands for several columns gives is not worked out**, as DuckDB's `COLUMNS('^a')` or
  `unnest(a)`, PostgreSQL's `(a).*` or Databricks's `explode(a)`, or a DuckDB `PIVOT` whose columns the data name.
  Of a column after it, in its list or under a `*` of the query around it:
  - **by its name, it is known**, unless `COLUMNS` may give this name first, or a name of which DuckDB would make it
    by a number, as `k_1` of `k`, though only one column has it;
  - **by its place, it is a gap**, unless the items are as many as the columns that they fill, one each;
  - **after a list that names some of such columns, as `d(k)`**, no name of a later source is known.
- **`COLUMNS(['a'])` is one column, even where two sources joined give an `a`**, and no line of the answer says so.
- **The columns that a product adds to each relation**, as `rowid`, `ctid`, `level` or `_metadata`, and a whole row
  by the name of its relation, as `row_to_json(s)`, are an `unresolved_reference` gap.
- **A column in parentheses without an alias has no name**, as `select (k) from s`: no documentation says it.

### Queries

- **In DuckDB:**
  - what orders a set operation by a name that its second branch alone gives is an `unresolved_reference` gap;
  - after a second branch that begins with `FROM`, a set operation of another kind than the one before it is an
    `analysis_failed` gap (`from_first_branch_takes_what_follows`).
- **A derived table in two pairs of parentheses has no place.**

## Intended gaps

- **A pivot after a join is an `analysis_failed` gap in Snowflake and in Redshift**: neither documentation says what
  it reads there.
- **An edge whose parent reaches its child by more than 1,000 ways has no paths**, `null`.
- **SQL is not validated for its own sake.** A statement that its product refuses and the parser reads is answered,
  as `* ILIKE` of a pattern that matches nothing, which selects no column.
- **In a chain of `USING` whose middle relation shares a column with the first**, the write is refused as
  `duplicate_column`, where Snowflake's `*` drops the column.
- **A default schema other than the product's is known by `--schema` alone.**
- **SQLCMD's variables are not resolved**, as `$(DatabaseName)`.
- **A step whose own scope writes no name has no place**, as `(select 1)`. A set operation that is a branch of
  another is no step: its branches are.
- **In T-SQL, the column that a string names is spelled as an identifier**: `[Total]` for `'Total' = a`.
- **`trace` and `uses` hold the answers of the writes that they reach**, not of all.
- **The command line also has `-` and `help`**, which are no commands of lineage.

## Defects of a definition

- **The entry of Answer does not say that an answer tells the columns that a write mentions**, nor the entry of
  Lineage that `uses` tells the writes that mention one. Both are proposed.
- **The entry of Answer gives a gap for two relations whose names differ only in case**, `ambiguous_relation`.
  Nothing gives it any more: the names are compared by the rules of the dialect alone.
- **A pivot's `FOR` column is a `derive`**, where `definition.md` of the proof of concept says `rows`: the value is
  computed by a `CASE` on it.
