# Differences

Where the code differs from a concept's entry, from `docs/reference/concepts.md` or from
`docs/reference/protocol.md`, under the class of each difference. None is silent, but where its line
says so.

## Defects of the code

Refused `unparsed`, since polyglot-sql does not parse them; the Write entry reads them:

- a pivot or an unpivot with the alias that T-SQL asks for, after a join or after another over a
  derived table (row `tsql_pivots_parse` of `tests/engine.rs`);
- a `CREATE VIEW` whose first branch, in parentheses, has its own `ORDER BY`, limit or `WITH`; and
  a set operation after one in parentheses inside an expression
  (`set_operation_after_one_in_parentheses`);
- in Snowflake, a view with an aggregation or a join policy (`snowflake_view_policies`), a `*` that
  renames a column to `key` (`snowflake_star_renames_to_key`), `CREATE TABLE ... COMMENT = '...' AS
  SELECT`, and a `DELETE` that uses a derived table;
- in PostgreSQL, `FOR NO KEY UPDATE` (`postgresql_lock_strengths`); in T-SQL, `INSERT INTO t WITH
  (TABLOCK)` and `SET a += b`; in Databricks, `MERGE WITH SCHEMA EVOLUTION` and `REPLACE ON`.

Read otherwise than the entries say:

- A query in parentheses after a `WITH`, with an order or a limit after them, gives an
  `unknown_relation` gap for the CTE: its tree holds no `WITH`
  (`ctes_before_a_parenthesized_query_with_a_tail`).
- An alias that the parser drops, after `LIKE ANY` or as Databricks's `posexplode(a) AS (p, e)`, leaves
  the column without a name, and the write is refused.
- What a computed column of a `CREATE TABLE` reads, as in `c as (a + b)`, gives no edge, **in silence**.
- DuckDB's `unnest(a) as e` is one column, as for a list; for a struct, whose fields DuckDB gives as columns whatever
  the alias, the ones after it are taken for others by their places, or by a name that a field has, **in silence**.
- What DuckDB's `COLUMNS` of a pattern or of a lambda takes in an `ORDER BY` that decides no rows, or in a window that
  nothing reads, is not mentioned, **in silence**.
- PostgreSQL 18's `old.a` and `new.a` in a `RETURNING` are not mentioned, **in silence**.
- What names a column of the target in another clause than its query, as `distkey(a)`, `partitioned by (a)`,
  `cluster by (a)` or the `partition (p = 1)` of an `INSERT`, is not mentioned, nor are the columns before the one that
  Snowflake's `$2` takes, or those that a `MERGE` fills by an `INSERT` without a list, **in silence**.
- `percent(a)`, which no product has, is read as a parameter: its argument is lost **in silence**.
- `GROUP BY ALL` groups by an aggregate that the parser does not know, as Databricks's `try_sum`, which gives
  `rows` edges too many, **in silence** (`aggregates_of_one_product`).
- A subquery in `VALUES`, as in `insert into t values (1, (select max(x) from s))`, is no write.
- An `ORDER BY` without a limit in a step whose rows another query numbers or takes in that order by
  another function than `ROW_NUMBER`, as `ntile(4) over ()` or `array_agg(a)`, gives no gap, **in
  silence**.
- In a script in T-SQL, a statement that polyglot-sql refuses ends before the next line that starts
  with a statement's first word, so that its continuation is read as another; one whose first word the
  reader does not list does not end the one before it; and a statement after `IF (...)` on its line is
  skipped.
- In a script in Snowflake, a declaration with a policy on it, or `ENABLE_SCHEMA_EVOLUTION`, leaves its
  relation unknown (`snowflake_create_table_clauses`).
- A table function is named in its gap by the name that the parser joins, `dbo.my.udf`, where the
  tokens do not give its parts, as `[dbo].[my.udf]`; the entry spells it as the write does.
- A list of `VALUES` that holds another is placed at the inner one (`values_step_place`).

## Aspirations

Told by a gap or a refusal; a later version may read them:

- The columns of a pivot or an unpivot, under a `*`, outside Snowflake, or whose names Snowflake's
  documentation does not state, are a `wildcard` gap.
- A table function in a `FROM` is an `unattributed_use` gap that names it, and each column of it an
  `unresolved_reference`; but those of the product that compute all their columns from their arguments, as
  Snowflake's `FLATTEN`, Databricks's `EXPLODE` or PostgreSQL's `generate_series`, whose columns are a `wildcard` gap
  under a `*` alone.
- `INSERT ALL`, `INSERT ... BY NAME`, `UPDATE SET *` and `INSERT *` of a `MERGE`, an `UPDATE` that sets
  a tuple of columns, a streaming table and other forms of `CREATE`, as `CREATE VOLATILE TABLE` or `CREATE RECURSIVE
  VIEW`, are refused `not_a_query`; in T-SQL, what writes through a CTE or a derived table, `other_target`. `graph`
  still orders a `MERGE` so refused, and counts an `INSERT ALL`, which fills several relations, as skipped.
- A CTE that changes rows, `with d as (delete ... returning k)`, and a relation with an empty part, as `db..s`, are an
  `analysis_failed` gap, which every `uses` tells. `graph` does not list what they read.
- What T-SQL's `OUTPUT ... INTO` puts into a relation is `not_read`.
- What an item that stands for several columns gives, as DuckDB's `COLUMNS('^a')` or `unnest(a)`, PostgreSQL's
  `(a).*` or Databricks's `explode(a)`, is not worked out: a column after it, in its list or under a `*` of the query
  around it, is known by its name, unless `COLUMNS` may give this name first, or one of which DuckDB would make it by
  a number, as `k_1` of `k`, though only one column has it; and by its place it is a gap, unless the items are as
  many as the columns that they fill, one each. The same goes for a column after a DuckDB `PIVOT` whose columns the
  data name. After a list that names some of such columns, as `d(k)`, no name of a later source is known.
  `COLUMNS(['a'])` is one column even where two sources joined give an `a`, **in silence**.
- In DuckDB, what orders a set operation by a name that its second branch alone gives is an `unresolved_reference` gap.
- In DuckDB, after a second branch that begins with `FROM`, a set operation of another kind than the one before it is an
  `analysis_failed` gap (`from_first_branch_takes_what_follows`).
- Databricks's `INSERT INTO t PARTITION (p = 1)` without a list is refused, since the column `p` takes no column of the
  query.
- The columns that a product adds to each relation, as `rowid`, `ctid`, `level` or `_metadata`, and a
  whole row by the name of its relation, as `row_to_json(s)`, are an `unresolved_reference` gap.
- A column in parentheses without an alias, `select (k) from s`, has no name: no documentation says it.
- A derived table in two pairs of parentheses has no place.
- In scripts, PostgreSQL's `PARTITION OF` declares no column, and Databricks's `SET CATALOG` is skipped.

## Intended gaps

- A pivot after a join, in Snowflake or Redshift, is an `analysis_failed` gap: neither documentation
  says what it reads there.
- An edge whose parent reaches its child by more than 1,000 ways has no paths, `null`.
- Validating SQL is out of scope: a statement that its product refuses and the parser reads is
  answered, as `* ILIKE` of a pattern that matches nothing, which selects no column.
- In a chain of `USING` whose middle relation shares a column with the first, the write is refused
  `duplicate_column`, where Snowflake's `*` drops the column.
- A default schema other than the product's is known by `--schema` alone, and SQLCMD's variables, as
  `$(DatabaseName)`, are not resolved.
- A step whose own scope writes no name, as `(select 1)`, has no place. A set operation that is a
  branch of another is no step: its branches are.
- In T-SQL, the column that a string names, `'Total' = a`, is spelled as an identifier, `[Total]`.
- `trace` and `uses` hold the answers of the writes that they reach, not of all. The command line also
  has `-` and `help`, which are no commands of lineage.

## Defects of a definition

- The Answer entry does not say that an answer tells the columns that a write mentions, nor the Lineage entry that
  `uses` tells the writes that mention one: both are proposed.
- The Answer entry gives a gap for two relations whose names differ only in case, `ambiguous_relation`:
  nothing gives it any more, since the names are compared by the dialect's rules alone.
- A pivot's `FOR` column is a `derive`, where `definition.md` of the proof of concept says `rows`: the
  value is computed by a `CASE` on it.

## The places of clauses and of expressions

`src/write/location.rs` finds them by words, not by the grammar. None of this changes an edge, a gap or
a refusal; each is a defect of the code.

- No place, `null`: a clause of a step that has none; an `OFFSET`, a `FETCH`, `CONNECT BY`, `SORT BY`,
  the keys of an `ON CONFLICT`, of `MERGE ... USING (k)` and of `REPLACE USING`; and the clauses of a query
  that follows `INSERT INTO t WITH ...`.
- A clause that runs too far, over a word that the reader does not know: `RETURNING`, `WITH LOCAL CHECK
  OPTION`, `CLUSTER BY`, `START WITH`, or an `OFFSET` whose count is no number.
- A clause cut short by a column named as the word of one, as `output` or `window`.
- No place for the expressions of a contribute write, of a list with a `*` or a `DISTINCT ON`, of a set
  operation whose first branch is in parentheses, or of an answer that is not traced.
