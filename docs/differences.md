# Differences

Where the code differs from a concept's entry, the `CONCEPT.md` of its folder, from
`docs/concepts.md` or from `docs/protocol.md`, each difference classed as a defect of the
code, a defect of the definition, an aspiration or an intended gap.

- A `*` over a source whose columns a list renames, such as `with c (x) as (...)` or a
  derived table with column aliases, leaves a write's output columns unknown, a
  `wildcard` gap, where the Answer entry says that a column selected through `*` is a
  `copy`. Class: an aspiration.
- A CTE's column list over a `*`, as `with c (p, q) as (select * from s)`, gives an
  `analysis_failed` gap and is not traced, where the Write entry renames the `*`'s
  columns by position: polyglot-sql reads the list against the `*` unexpanded, the first
  column given no value and the others none. Class: a defect of the code.
- A `*` over a pivot or an unpivot outside Snowflake, a DuckDB `PIVOT` or `UNPIVOT`
  statement inside a query among them, or in Snowflake over one whose `IN` gives a value
  as a number, an expression or a string holding a single quote, over one whose
  aggregate has an alias, over one with a list of columns after its alias, over one over
  another or over a join in parentheses, or over one that follows a join, and a `*`
  qualified by a pivot's alias, give a `wildcard` gap, where the Answer entry traces
  each column that the `*` selects: the tool names the columns of a pivot or an unpivot
  in Snowflake alone, over a relation or a query, where Snowflake's documentation states
  their names, which it does not for an aggregate's alias, whose case it leaves
  unstated; SQL Server's states the order of neither, and the rules that Databricks's
  and Redshift's state are not followed yet. Class: an aspiration.
- In a write that has a step, an edge from a column that a pivot or an unpivot reads has
  `null` paths, where the path names the steps between its ends: the routes through a
  pivot or an unpivot are not followed. Class: an aspiration.
- In Snowflake, an unpivot whose `IN` names a value by an alias that a column of what it
  reads also has, as `a as k` beside `k`, gives, where a `*` reads through it, an
  `analysis_failed` gap and no edge, where the Answer entry traces the write:
  polyglot-sql takes the alias for a column that the unpivot reads, and leaves that
  column out of its output (row `unpivot_value_alias`). Class: a defect of the code.
- In T-SQL, a pivot in a write that holds a derived table's column list is refused
  `invalid`, where the Answer entry traces it: polyglot-sql's validation looks each
  identifier of the pivot's `IN` up as a column of what the pivot reads (row
  `pivot_output_validation`), and in such a write a column that what it reads lacks
  keeps refusing the write, as the entry on a derived table's column list says. Class: a
  defect of the code.
- A write that names a column of a pivot or an unpivot that follows a join with no
  alias, the unpivot in a bare query, of one over another or over a join in parentheses,
  of a pivot whose aggregate has an alias, of a pivot or an unpivot with a list of
  columns after its alias, or of a DuckDB `PIVOT` or `UNPIVOT` statement inside a query,
  gives an `analysis_failed` gap and no edge, where the Answer entry traces the write:
  polyglot-sql's analysis reads no pivot that follows a join, gives the columns of one
  over another or over a join in parentheses no relation, names an aliased aggregate's
  columns otherwise than Snowflake, reads a listed name through the list, in what the
  pivot reads, and reads a DuckDB statement inside a query as nothing (rows
  `pivot_after_a_join`, `pivots_over_a_pivot_or_a_join`, `pivot_aggregate_alias`,
  `pivot_column_list_hides_names` and `duckdb_pivot_statement_in_a_query`). `graph`
  lists no relation that such a DuckDB statement reads, its relation parsed as a column.
  Class: a defect of the code.
- A write that names, apart by case alone, the column of a pivot's value or an unpivot's
  name or value column, as `p."q1"` for the column `Q1` of `'Q1' as q1` in Snowflake,
  gives an `analysis_failed` gap and no edge, where the Answer entry gives that missing
  column's gap and traces the rest: polyglot-sql's analysis takes the name for that
  column, which its validation does not check (row `pivot_columns_apart_by_case`). Every
  column that the write reads is matched, so that one of another relation named so gives
  the gap too. Class: a defect of the code.
- In T-SQL, a pivot or an unpivot that follows a join, with the alias that its grammar
  asks for, and a chain of them over a derived table are refused `unparsed`, where the
  Write entry reads them: polyglot-sql does not parse them, in Snowflake and Databricks no
  more than in T-SQL (row `tsql_pivots_parse`). Class: a defect of the code.
- A statement, as `CREATE VIEW ... AS`, that holds an unpivot that follows a join is
  refused `unparsed`, through protocol 1 as through the commands, and `graph` lists none
  of its relations, where the Write entry reads it: polyglot-sql generates its piece with
  `NULL` before `UNPIVOT`, which does not parse again (row
  `unpivot_after_a_join_generated`). A bare query, which is not generated, gets a gap, as
  a pivot that follows a join does. Class: a defect of the code.
- In Redshift, an `UNPIVOT` of a `SUPER` value, as `unpivot o.items as v at a` after
  `s.t o` in a `FROM`, is refused `invalid`, where the Write entry reads it: polyglot-sql's
  validation does not know the alias whose value it unpivots (row
  `redshift_super_unpivot`). Class: a defect of the code.
- A `*` as a function's argument gives an `unattributed_use` gap, where the Answer entry derives
  the output column from every column the `*` reads, but for Snowflake's
  `object_construct(*)`, `object_construct_keep_null(*)` and `hash(*)`, each alone in a
  column of the outermost select list and after no `*`, or alone in a CTE's select list
  where its function's name occurs nowhere else in the write: polyglot-sql gives the
  others no upstream, such as Snowflake's `array_construct(*)` or Databricks's
  `struct(*)`, and one whose function's name the write uses elsewhere keeps its gap.
  Class: a defect of the code.
- A scalar subquery after a `*` in a select list gives an `unattributed_use` gap for the
  uses in it, where the Answer entry places them at the column that holds it: its place
  counts the `*` as one. Class: an aspiration.
- A key that an inner or a full join's `USING` or `NATURAL` merges across more than two
  sources, or whose sides the engine's lineage does not tell apart, such as a relation
  joined to itself, gives an `unattributed_use` gap for its output column, where the
  Answer entry calls `copy` a value that comes unchanged from a side of its join, and
  `derive` one made of both. An outer join's key is its kept side's column. Class: an
  aspiration.
- A key that an inner or a full join's `USING` or `NATURAL` merges in a branch of a set
  operation or in a subquery leaves the values of each output column whose lineage has a
  step of the key's name to an `unattributed_use` gap, and one merged among sources
  whose columns are unknown those of every output column, where the Answer entry tells a
  `copy` from a `derive`: the engine's lineage does not tell the key's sides there. Class:
  an aspiration.
- A subquery in a field of a `SELECT` other than its select list and the clauses that
  decide rows or order them, such as `LIMIT`, `TOP`, `DISTINCT ON` or a join's pivots,
  gives an `unattributed_use` gap for the uses in it. Class: an aspiration.
- A pivot's `FOR` column is a `derive`, where `definition.md` of the proof of concept
  calls it `rows`: a pivot aggregates a `CASE` on that column, which the Answer entry
  calls a derive. Class: a defect of the definition.
- In a chain of `USING` joins whose middle relation shares a column with the first,
  such as `select * from t join w using (k) join v using (k)`, Snowflake drops the
  middle relation's column from the `*`, where static-sql-lineage names it and refuses
  the write as `duplicate_column`, as a Snowflake view refuses duplicate names. Class:
  an intended gap.
- Snowflake's `INSERT ALL`, which writes several targets, and DuckDB's
  `INSERT ... BY NAME`, which maps its columns by name, are refused `not_a_query`, where
  the Write entry reads `INSERT ... SELECT` as a write. Class: an aspiration.
- A `MERGE` whose action is `UPDATE SET *` or `INSERT *`, which polyglot-sql parses in
  every dialect, or of another form that the tool does not read, such as Snowflake's
  `INSERT ALL BY NAME`, is answered with a refusal, `not_a_query`, where the Write entry
  maps the output columns by the clauses of a `MERGE`: here, each column of the source
  onto the target's column of that name. `graph` still orders it, after the writes of
  the relations that it reads and before those that read its target. Class: an
  aspiration.
- A `MERGE` action that is not a tuple of its keyword and its lists, such as
  PostgreSQL's `DO NOTHING`, is read as a `DELETE`: its condition and the `ON` give
  `rows` edges to every column of the target, as in
  `when matched and s.a > 1 then do nothing`, though such a clause changes no row of the
  target. An over-approximation, at the base in every dialect, which
  PostgreSQL's `DO NOTHING` now reaches. Class: a defect of the code.
- In Snowflake, PostgreSQL, Redshift and Databricks, whose `*` over `USING` or `NATURAL`
  lists the merged keys first, a piece mapped by position, a contribute write's or a
  column list's, whose query lists its columns in another order than polyglot-sql's, and
  a write in which a derived table's column list renames a `*` while a `*` of the write
  reads such a join, give an `analysis_failed` gap and are not traced, where the Write
  entry maps the `*`'s columns in its order: polyglot-sql expands such a `*` with each
  key at its first place. A CTE's column list over a set operation whose branches are a
  `*`, in such a write, gives the same gap. Class: a defect of the code.
- `select * ilike '<pattern>'` whose pattern matches no column is answered with no column,
  no edge and no gap, since no column is selected; whether Snowflake accepts such a
  write is not checked here: as for the statements below, validating SQL is out of
  scope, and the answer says what the write reads, nothing. Class: an intended gap.
- Statements that Snowflake refuses and polyglot-sql reads, such as `WITH ... INSERT`,
  `WHEN NOT MATCHED BY SOURCE` in a `MERGE`, or `SELECT ... INTO`, are traced as the
  statements of the dialects that accept them: validating SQL is out of scope. Class: an
  intended gap.
- A subquery in `VALUES`, as in `insert into t values (1, (select max(x) from s))`, reads
  a relation, so that it is a write by the Write entry, which leaves out only a statement
  that takes no rows from a query and looks at none; it is refused `not_a_query`, and
  counted as skipped in a script. Class: a defect of the code.
- Under PostgreSQL, a quoted name that differs from a CTE's only by case, as `"C"` beside
  `with c as (...)`, names another relation, but polyglot-sql's scopes, built under the
  dialect, compare a CTE's name ignoring ASCII case in every dialect but Snowflake and
  take it for the CTE (row `postgresql_quoted_name_beside_a_cte_in_a_scope`): such a
  write gives an `ambiguous_relation` gap and is not traced, and `graph` does not list
  the quoted relation among its reads, where the Write entry reads it. Class: a defect of
  the code.
- A user's default schema other than the dialect's usual one is known from `--schema`
  alone: `--database` without `--schema`, and a `USE` of a database, take `dbo`,
  `PUBLIC`, `main`, `public` or `default`, and PostgreSQL's and Redshift's `SET
  search_path` is skipped, where the Dialect entry completes a name with the defaults
  that the SQL is read under. Class: an intended gap.
- In a script in T-SQL, a statement that polyglot-sql refuses ends before the next line
  that starts with a statement's first word, so that its continuation, such as the
  `SELECT` of a refused `INSERT`, is read as a statement of its own, where the Write
  entry reads one statement as one write. A statement also ends where polyglot-sql,
  after a complete statement, stops at a statement's first word within a line, as in
  `IF ... INSERT ...`: that cut relies on polyglot-sql 0.14.6's wording of the error,
  "Invalid expression / Unexpected token", which the test
  `tsql_a_statement_after_an_if_on_its_line_is_read` pins. Class: a defect of the code.
- In T-SQL, `IF (<condition>)` with a statement after it on its line, as
  `IF (@a = 1) INSERT INTO t SELECT x FROM d`, is skipped, where the Write entry reads the
  `INSERT`: polyglot-sql reads what follows a parenthesized condition as one `Command`, a
  statement it does not parse. Class: a defect of the code.
- SQLCMD variables, such as `$(DatabaseName)` in `USE [$(DatabaseName)]`, are left
  unresolved, so that the name that holds one completes the names after it, where the
  Dialect entry completes them with the database that the variable names. Class: an
  intended gap.
- In a script in T-SQL, a statement that starts with a word missing from the reader's
  list of statements' first words does not end the statement before it, which is
  refused and reported where it is a write, though the Write entry reads it. Class: a
  defect of the code.
- In a script in Snowflake, a declaration with a projection policy on a column, an
  aggregation policy or a join policy on the table, or `ENABLE_SCHEMA_EVOLUTION`, is
  refused, and its relation left unknown, where the Catalog entry declares its relation and
  its columns: polyglot-sql parses none of them (row `snowflake_create_table_clauses`).
  Class: a defect of the code.
- In a script in PostgreSQL, a declaration by `PARTITION OF` is refused as a table with
  no column, where its columns are its parent's, which the Catalog entry would declare.
  Class: an aspiration.
- In a script in Databricks, `SET CATALOG`, a synonym of `USE CATALOG`, is skipped,
  where the Dialect entry completes a name with the defaults that the SQL is read under.
  Class: an aspiration.
- A key of `USING` that the relation joined after a comma lacks, as `b` in
  `select a.k from a, b join c using (k)` where `a` has `k`, gives no gap, where the
  Answer entry gives a missing column's: the tool checks the key against all that the
  `FROM` lists before the join, and polyglot-sql, which fixed #569 in its validation
  alone, gives the join's use no reference to the key on the side that lacks it (row
  `using_key_that_a_side_lacks`).
  Class: a defect of the code.
- The command line has uses that are not commands of lineage, where the term command of
  `docs/concepts.md` names `graph`, `trace`, `uses`, `outline` and `lineage` only:
  `completions`, which prints a shell's completion script, and `-`, which reads a
  request on standard input, both of which `Verb` holds with the five; and clap's own
  `help`. Class: an intended gap.
- A step whose own scope writes no name, as `(select 1)`, but a derived table of `VALUES`
  with an alias, placed at its `VALUES`, has no place, `null`: it is known by neither its
  name nor its place, only by its kind and its index among its answer's steps, where the
  Write entry knows a step without a name by its place. Class: an intended gap.
- A hop through a key that an inner join's `USING` or `NATURAL` merges takes the kind of
  the engine's `COALESCE`, `derive`, where the Answer entry calls `copy` a value that
  comes unchanged from a side of its join; an outer join's key is its kept side's
  column, and a full join's derives either way. Class: an aspiration.
- A route through a step whose columns a list renames, or a `*` over a source unknown to
  the catalog, is not followed: the edge's paths are `null`, where the path names that
  step's column. Class: an aspiration.
- A route through a CTE's or a derived table's query in parentheses of its own, as `with c as
  ((select k from s)) select k from c`, is not followed: the edge's paths are `null`, and such a
  derived table has no place. Class: an aspiration.
- A use of a key that `USING` or `NATURAL` names, which the prepared query holds as no
  column, has no known route: the paths of each edge that it gives are `null`, where the
  path names the steps between its ends. Class: an aspiration.
- A branch of a set operation that is itself a set operation, as `a union b union c`
  holds `a union b`, and as parentheses around two branches write one, is no step: its
  own branches are, each placed at its `SELECT`, and the kind with which it gives its
  columns, `rows` from a branch that it filters, goes to the hop of the step that holds
  it, where the Write entry counts every branch as a step. Class: an intended gap.
- An edge's paths are `null` where a search of one of its references' routes follows
  more than 1,000 reads, each from a column to what it reads, once however often, along
  each route, or where the reference gives more than 1,000 paths, as a chain of twelve
  CTEs does each of whose columns reads both of the one before, where the Answer entry
  lists every path of every edge. Class: an intended gap.
- A `CREATE VIEW` whose query's first branch of a set operation is in parentheses that
  hold its own `ORDER BY`, `LIMIT`, `OFFSET`, `FETCH`, `TOP` or `WITH` is refused
  `unparsed`, where the Write entry reads it: polyglot-sql takes the parenthesized first
  branch after a view's `AS` for its whole query. Class: a defect of the code.
- A `Gathered`, which `outline`, `trace` and `uses` build, holds the answers of the writes
  that the command needs, and its `Lineage` their edges, where the lineage is the edges of
  all the answers; every edge of the lineage that the command reads, or that its walk can reach,
  is among them. Class: an intended gap.
- A column of a relation that the write reads as declared gives an `unresolved_reference`
  gap in place of its edges, where the Answer entry keeps them, when the write also names
  it elsewhere only by folding case, as `"Amount"` beside `amount` in Snowflake, when a
  column missing from a CTE's body or a derived table names it so, when a column that the
  write names through a pivot or an unpivot does (row
  `columns_apart_by_case_through_a_pivot`), or when a `NATURAL` join of its `SELECT` has
  another column apart from it by case alone: polyglot-sql's analysis folds case where
  the dialect does not, and its edges from that column cannot be told apart. Through a
  pivot, every relation that its `SELECT` reads, in its scope or in one that it holds, is
  matched, so that a column named exactly loses its edges too where another of those
  relations has a column apart from it by case alone. Class: a defect of the code.
- A `*` over a join that merges keys, `NATURAL` or by `USING`, one of whose relations
  has a column apart by case alone from a column of the other, as `select * from a
  natural join b` with `a (id, "Amount")` and `b (id, amount)` in Snowflake or
  PostgreSQL, or `select * from a join b using (id)` with `a (id, x)` and `b ("ID", y)`
  in PostgreSQL, gives an `analysis_failed` gap and no edge, the latter also the gap of
  a key of `USING` that a side lacks, where the Answer entry gives the edges of the
  columns that the `*` selects: polyglot-sql's analysis, folding case, takes the two
  columns for one key that the join merges, and names fewer output columns than the `*`
  selects under the dialect. Class: a defect of the code.
- A column that a relation lacks, in a write that holds a derived table's column list, is
  refused `invalid`, where the Answer entry gives a missing column's gap: `d.a` in
  `select d.a from (select a, b from s) as d (p, q)`, whatever other list the write holds,
  and also `d.q` in `select d.q from (select * from s) as d (p, q)`, which the list names
  but polyglot-sql's validation does not find over the `*`. polyglot-sql resolves a column
  that a list hides through to the derived table's query, which would give it a wrong
  edge, and the tool does not look up which list a column reads. Class: a defect of the
  code.
- A table whose alias has a column list, as `s as x (b, a)`, gives an `analysis_failed`
  gap and no edge, where the Answer entry traces the write: polyglot-sql reads the
  relation's own columns through the list, and its validation does not flag a column
  that the list does not name (row `table_column_list_hides_names`). Class: a defect of
  the code.
- A table function in a `FROM` or a join, but one after `LATERAL` and Snowflake's
  `TABLE(...)`, which the engine reads, gives an `unattributed_use` gap that names it as the
  write spells it, as the Answer entry says, and each output column that reads it an
  `unresolved_reference` gap: no concept holds table functions yet, and the tool reads
  neither its parameters, nor its body, nor the columns that it returns; its arguments are
  read as the query's other expressions (row `table_function_sources`). Class: an
  aspiration.
- A column that a table function's alias qualifies in a derived table beside the function
  among the sources of its query that no `APPLY` or `LATERAL` joins after it, as `f.k` in
  `select d.k from (select f.k as k from s) as d cross apply dbo.udf(d.k) as f`, is taken
  as a column of the function, and the write is answered, where the Answer entry refuses a
  write not valid against the catalog: SQL shows the alias to the query whose `FROM` holds
  the function, to its subqueries and to what `APPLY` or `LATERAL` joins after it, and the
  tool drops the engine's error at each column that the alias qualifies in that query or
  in a query that it holds, but its CTEs (row `table_function_sources`). Class: a defect
  of the code.
- A table function whose name the tokens of the write before the call's `(` do not give
  part by part, as `[dbo].[my.udf]`, whose quoted part holds a dot, is named by
  polyglot-sql's joined name, its parts unquoted, and a function without an alias that the
  statement writes twice is spelled as it first writes it, where `docs/protocol.md` gives a
  gap's relation as the write's SQL spells it: polyglot-sql keeps no span of a function's
  name, which the tool finds among the statement's tokens, the last run before the
  function's alias, else the first. Class: a defect of the code.
- Under `CROSS APPLY`, the argument of `OPENJSON` gives no `rows` edge, where the Answer
  entry gives a lateral table function's input `rows`: polyglot-sql reports no use of it
  (row `openjson_input`). Class: a defect of the code.
- A pivot whose aggregate reads a column that what it reads lacks, over a derived table or
  a CTE, gives an `unresolved_reference` gap on each output column named as a pivoted
  column, one that its `IN` names, or one gap with no column where none is so named, where
  the Answer entry gives the gap to each output column that reads the lacking column: one
  that reads a pivoted column under another name, beside one so named, gets none of its
  own; one so named that reads another relation's column of that name gets one too many;
  and over a relation, where the engine gives the gap, one gap with no column comes beside
  it where no output column is so named. Over a derived table or a CTE, polyglot-sql drops
  the lacking column from its analysis of what the pivot reads (row
  `pivot_input_lacks_a_column`). Class: a defect of the code.
- A derived table of `VALUES` whose rows hold another, as
  `(values ((select max(n) from (values (1)) as z (n)))) as v (m)`, is placed at the inner
  one's `VALUES`, where the Write entry gives each step its own place: the tool takes the
  last `VALUES` before the alias (row `values_step_place`). Class: a defect of the code.
- A derived table of `VALUES` without an alias whose rows read a column, as
  `lateral (values (s.a))` in PostgreSQL, is placed at the `SELECT` around it, which does
  not open it, where the Write entry gives each step its own place: the tool looks for the
  `VALUES` back from the alias, and without one for a `SELECT` back from the first name
  that the rows read (row `values_step_place`). Class: a defect of the code.
- In T-SQL, the column that a string names in a select list, before `=` as `'Total' = a`
  or after its expression as `a as 'Total'` or `a 'Total'`, is spelled as the dialect
  quotes an identifier, `[Total]`, a `]` in the string doubled, where the Dialect entry
  names a column that a write defines as its query writes it, the item
  `Dialect::name_of` of `docs/concepts.md` names an identifier as the write's SQL spells
  it, and `docs/protocol.md` spells an edge's column as the write that made it known
  spells it: a string is no name, and SQL Server names the column by the string's text.
  Elsewhere a string keeps its spelling. Proposed for the owner: "`Dialect::name_of`:
  the name of an identifier parsed from a write's SQL, as it spells it, or, in T-SQL, of
  a string read as a name, as the dialect quotes an identifier." Class: an intended gap.
- A column in parentheses without an alias, as `select (k) from s`, names no output column,
  and the write is refused `unnamed_column`, where the Write entry has the query name it if
  its database does. PostgreSQL's documentation names an output column after the column that
  it is, and says nothing of parentheses; no database was run to settle it, for any dialect.
  Class: an aspiration.
- A use in a CTE of the outermost `WITH` that the outermost query does not read,
  directly or through another CTE, gives an `unattributed_use` gap, where the Answer
  entry gives no edge, since no route reaches the target, and the Answer entry's gap is
  for "a clause whose reach the analysis cannot place": the tool attributes the reach of
  a use only in a CTE that the outermost query reads (row
  `a_clause_in_an_unread_cte_is_a_gap`). One in a CTE of a subquery's own `WITH` gives the
  `rows` edges of a use in that subquery, read or not. Class: an aspiration.
- A select list with an item that starts with `*`, or has one third or last, as `t.*`,
  `* exclude (...)` or `-a * b`, gives none of its output columns where its expression
  starts and ends, where the Write entry's location part places each: a `*`'s columns
  are not told apart in the list, and `-a * b` is not told from `t.*`. Class: an
  aspiration.
- A contribute write gives none of its columns where its expression starts and ends,
  where the Write entry's location part places each output column's: the location part
  places the items of the outermost select list alone, not the values of `SET`, of a
  `MERGE`'s actions or of an `INSERT`'s query, which reach the target's columns through
  its pieces. Class: an aspiration.
- An answer that is not traced, as where its analysis fails or its pivot is misread, or
  that is refused, gives none of its output columns where its expression starts and
  ends, where the Write entry's location part places each: protocol 1 gives the
  expressions beside a traced answer's clauses. Class: an aspiration.
- A select list with `DISTINCT ON (...)`, of DuckDB or PostgreSQL, gives none of its
  output columns where its expression starts and ends, and the location part takes its
  `ON` for a clause, where the Write entry places each output column's expression and
  clauses alone: `Location::opened` reads that `ON` as a join's, as `outline` listed it
  before 038, so that the select list ends before it. Class: a defect of the code.
- A set operation whose first branch is in parentheses, as `(select a from s) union
  select a from u` or `(select a from s) union (select a from u)`, gives none of its
  output columns where its expression starts and ends, where the Write entry's location
  part places each: the location part reads the select list of the outermost query's
  first clause, which is then the set operation's word, not the first branch's `SELECT`
  inside its parentheses. Class: an aspiration.
- A query in parentheses that begins with its `FROM`, as DuckDB's `(from u select a where k >
  0)`, has none of its clauses listed, and a use in one of them is read by the clause around the
  parentheses, or by none, where the Write entry's location part places each clause:
  `Location::of` reads the clauses of the parentheses that open before a `SELECT` or a `WITH`
  alone. Class: a defect of the code.
- A use in a step that has no place, as a subquery whose first branch writes no name
  (`exists (select 1 union select k from u where ...)`) or a derived table in two pairs
  of parentheses (`from ((select a from s where ...)) d`), is read by no clause, where
  `docs/protocol.md` holds it by the clause whose text holds it: the location part finds
  that clause from the step's first clause, at its place, which such a step lacks.
  Class: a defect of the code.
- A name spelled as a word that opens a clause, as a column `output` or `window` in
  Snowflake, and the `FROM` of T-SQL's `FOR SYSTEM_TIME FROM ... TO ...`, are taken for
  clauses, where the Write entry's location part places clauses alone: `Location::opened`
  reads the words of SQL outside parentheses and `CASE`, not their grammar, so that the
  clause before such a word ends before it, `outline` lists it, and a select list that
  holds it places none of its output columns' expressions. Class: a defect of the code.
- An `OFFSET` or a `FETCH` whose count is no number, as `offset (5)`, T-SQL's `offset @n
  rows` or `fetch :n rows only`, is taken for part of the clause before it, where the
  Write entry's location part ends each clause at the place of its last character: the
  location part ends a clause before a word that ends it and opens none only where the
  word after it shows that word's grammar, a number after `OFFSET` or `FETCH`, so that a
  column named `offset` or `fetch` ends no clause (row
  `clauses_end_at_their_last_character`). Class: a defect of the code.
- A word that ends the clause before it but that the location part does not read, as
  PostgreSQL's and DuckDB's `RETURNING`, PostgreSQL's `WITH LOCAL CHECK OPTION`,
  Databricks's `CLUSTER BY`, `DISTRIBUTE BY` and `SORT BY`, and Snowflake's `START WITH`
  and `CONNECT BY`, is taken for part of that clause, with the words after it up to the
  next clause, where the Write entry's location part ends each clause at the place of its
  last character: `RETURNING` is one word, which the word after it does not show to be
  the keyword, as a column may be named `returning` in Snowflake; `WITH LOCAL` also
  begins Snowflake's type `TIMESTAMP WITH LOCAL TIME ZONE`, which ends no clause; and the
  others open clauses of their dialects that `Location::opened` does not read (row
  `clauses_end_at_their_last_character`). Class: a defect of the code.
- A query in parentheses whose own `ORDER BY` is under its own `LIMIT`, as `(select a, c
  from s) order by c limit 3`, gives no `rows` edge from the column that it orders by
  and lists no `ORDER BY` clause, where the Answer entry gives `rows` from an `ORDER BY`
  under a limit: polyglot-sql's analysis gives no use of that `ORDER BY` (row
  `order_of_a_parenthesized_query` of `tests/engine.rs`). A subquery in that limit, as in
  `(select a from s) limit (select max(b) from u)`, is no step, and gives nothing. Class: a
  defect of the code.
- A subquery in a window that a function of the select list names, as `sum(b) over w ... window w
  as (partition by (select max(x) from u))`, gives no edge from what it reads, here `u.x`, where
  the Answer entry gives a `derive` edge from each column that a value is computed from:
  polyglot-sql's analysis reads no subquery there (row `subquery_of_a_named_window` of
  `tests/engine.rs`). Where `workaround::windowed` writes the windows out, the edge is there, and
  the subquery is a step once for the `WINDOW` clause and once for each function, all at one
  place. Class: a defect of the code.
- In a write that has a step, an edge to an output column from a key of the window that its
  function names, as from `a` in `with c as (select a, b from s) select sum(b) over w as n from c
  window w as (partition by a)`, has `null` paths, where the path names the steps between its
  ends, unless `workaround::windowed` writes the windows out: a route is searched in the select
  list alone. Class: an aspiration.
- A column in the frame of a window of the select list, as `c` in `sum(a) over (order by b rows
  between c preceding and current row)`, gives no edge, where the Answer entry gives a `derive`
  edge from what the frame reads: polyglot-sql's analysis reads no frame. No row of
  `tests/engine.rs` states it: no dialect's documentation was found to say that a column may stand
  there. Class: a defect of the code.
- An `ORDER BY` without a limit in a step whose rows another query numbers or takes in that order
  by another function than `ROW_NUMBER`, as `ntile(4) over ()`, `first_value(a) over ()` or
  `array_agg(a)`, gives nothing, where the Answer entry gives a gap for a clause whose reach the
  analysis cannot place: the tool gives it where a query keeps rows by a limit or a `DISTINCT ON`,
  or numbers them by a `ROW_NUMBER` without an order (row
  `order_by_under_the_limit_of_another_step_is_a_gap`). Nor does it under a limit on two pairs of
  parentheses around the whole query. Class: a defect of the code.
- A set operation in parentheses that is the first branch of another inside an expression, and
  whose own first branch keeps its parentheses, as `k in (((select k from s limit 1) union
  select k from u) except select k from w)`, is refused `unparsed`, where the Write entry reads
  it: polyglot-sql parses no operation after those parentheses (row
  `set_operation_in_an_in_after_a_parenthesized_branch` of `tests/engine.rs`). Class: a
  defect of the code.
- A branch of a set operation in parentheses that holds its own `ORDER BY`, `LIMIT`,
  `OFFSET`, `FETCH`, `TOP` or `WITH`, as `(select distinct on (k) a from s order by k, ts)
  union all select x from u`, gives an `unresolved_reference` gap, where the Answer entry
  gives the `rows` edges of its clauses, and no clause lists what such a branch reads after
  `EXCEPT` or `INTERSECT`: polyglot-sql's analysis resolves no column that they read (row
  `order_of_a_parenthesized_branch` of `tests/engine.rs`), and without its parentheses the
  branch would mean another query. Class: a defect of the code.
- In Snowflake, a `CREATE VIEW` with an aggregation policy or a join policy, and a `*` that
  renames a column to `key`, as `select * rename (k as key) from t`, are refused
  `unparsed`, where the Write entry reads them: polyglot-sql parses neither (rows
  `snowflake_view_policies` and `snowflake_star_renames_to_key` of `tests/engine.rs`).
  Class: a defect of the code.
- In PostgreSQL, a query that locks its rows `FOR NO KEY UPDATE` is refused `unparsed`,
  where the Write entry reads it: polyglot-sql does not parse that lock strength, which
  PostgreSQL's *SELECT* gives beside `UPDATE`, `SHARE` and `KEY SHARE`, which it parses
  (row `postgresql_lock_strengths` of `tests/engine.rs`). Class: a defect of the code.
- A `WITH` that `Location::opened` does not find, after `INSERT INTO <relation>` or
  after T-SQL's leading `;`, before a query in parentheses, as `insert into t with c as
  (select ...) (select ...)` or `;with c as (select ...) (select ...)`, makes the
  location part take the CTE's query for the outermost: the outer query's clauses go
  unlisted or their reads go to the CTE's, and the CTE's select list gives the output
  columns' expressions, where `docs/protocol.md` holds a use by the clause whose text
  holds it and the Write entry's location part places each output column's expression:
  where the statement's text has no clause of the query, `Location::outermost` takes the
  first clause that no `WITH` holds. Its edges, gaps and refusals are the base's. Class:
  a defect of the code.
- A query in parentheses past the CTEs of a `WITH`, with its own `ORDER BY`, `LIMIT` or
  `OFFSET` after the parentheses, as `with c as (select a, b from s) (select a from c
  where b > 0) offset 1`, gives an `unknown_relation` gap for the CTE and no edge, where
  the Write entry reads a CTE as a relation of the write: polyglot-sql's tree of the
  statement holds no `WITH` there, and its analysis takes the CTE for a table (row
  `ctes_before_a_parenthesized_query_with_a_tail` of `tests/engine.rs`). Class: a defect
  of the code.
- A name in the select list, a window's keys among them, that is both a column of the
  `FROM` and the alias of an earlier output column is taken for the alias: `select a as
  b, b as c from s` gives `c` an edge from `a`, and `select null as b, upper(b) as c
  from s` gives it none, and no gap tells it, where the Answer entry gives `c` its edge
  from `b`: polyglot-sql's analysis reads the alias before the column, which every
  dialect reads first (row `alias_named_as_a_column` of `tests/engine.rs`). Class: a
  defect of the code.
