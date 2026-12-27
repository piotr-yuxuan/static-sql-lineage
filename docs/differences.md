# Differences

Where the code differs from a concept's entry, the `CONCEPT.md` of its folder, from
`docs/concepts.md` or from `docs/protocol.md`, each difference classed as a defect of the
code, a defect of the definition, an aspiration or an intended gap.

- A `*` over a pivot or an unpivot outside Snowflake, a DuckDB `PIVOT` or `UNPIVOT` statement
  inside a query among them, or in Snowflake over one whose `IN` gives a value as a number, an
  expression or a string holding a single quote, or over one whose aggregate has an alias, gives a
  `wildcard` gap, where the Answer entry traces each column that the `*` selects: the tool names the
  columns of a pivot in Snowflake alone, where its documentation states their names, which it does
  not for an aggregate's alias, whose case it leaves unstated; SQL Server's states the order of
  neither, and the rules that Databricks's and Redshift's state are not followed yet. Class: an
  aspiration.
- A pivot or an unpivot that follows a join, without parentheses around it, in Snowflake or
  Redshift, gives an `analysis_failed` gap, where the Answer entry traces the write: Redshift's
  applies to no join, Snowflake's `UNPIVOT` is refused there, and Snowflake's documentation does not
  say what its `PIVOT` reads there. Class: an intended gap.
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
- A relation named with an empty schema, as `db..s` in T-SQL and in Snowflake, or in T-SQL by a
  server too, as `server.db.dbo.s`, gives an `analysis_failed` gap, and `graph` lists nothing of it,
  where the Dialect entry reads the name of a relation. Class: an aspiration.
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
- The command line has uses that are not commands of lineage, where the term command of
  `docs/concepts.md` names `graph`, `trace`, `uses` and `lineage` only: `-`,
  which reads a request on standard input, which `Verb` holds with the four; and clap's
  own `help`. Class: an intended gap.
- A step whose own scope writes no name, as `(select 1)`, but a derived table of `VALUES`
  with an alias, placed at its `VALUES`, has no place, `null`: it is known by neither its
  name nor its place, only by its kind and its index among its answer's steps, where the
  Write entry knows a step without a name by its place. Class: an intended gap.
- A derived table in two pairs of parentheses, as `from ((select k from s)) d`, has no place, `null`,
  where the Write entry gives each step its own. Class: an aspiration.
- A branch of a set operation that is itself a set operation, as `a union b union c`
  holds `a union b`, and as parentheses around two branches write one, is no step: its
  own branches are, each placed at its `SELECT`, and the kind with which it gives its
  columns, `rows` from a branch that it filters, goes to the hop of the step that holds
  it, where the Write entry counts every branch as a step. Class: an intended gap.
- An edge's paths are `null` where its parent reaches its child by more than 1,000 ways, as through a
  chain of twelve CTEs each of whose columns reads both of the one before, where the Answer entry
  lists every path of every edge. Class: an intended gap.
- A `CREATE VIEW` whose query's first branch of a set operation is in parentheses that
  hold its own `ORDER BY`, `LIMIT`, `OFFSET`, `FETCH`, `TOP` or `WITH` is refused
  `unparsed`, where the Write entry reads it: polyglot-sql takes the parenthesized first
  branch after a view's `AS` for its whole query. Class: a defect of the code.
- A `Gathered`, which `trace` and `uses` build, holds the answers of the writes
  that the command needs, and its `Lineage` their edges, where the lineage is the edges of
  all the answers; every edge of the lineage that the command reads, or that its walk can reach,
  is among them. Class: an intended gap.
- A table function in a `FROM` or a join, but one after `LATERAL` and Snowflake's
  `TABLE(...)`, which the engine reads, gives an `unattributed_use` gap that names it as the
  write spells it, as the Answer entry says, and each output column that reads it an
  `unresolved_reference` gap: no concept holds table functions yet, and the tool reads
  neither its parameters, nor its body, nor the columns that it returns; its arguments are
  read as the query's other expressions (row `table_function_sources`). Class: an
  aspiration.
- A table function whose name the tokens of the write before the call's `(` do not give
  part by part, as `[dbo].[my.udf]`, whose quoted part holds a dot, is named by
  polyglot-sql's joined name, its parts unquoted, and a function without an alias that the
  statement writes twice is spelled as it first writes it, where `docs/protocol.md` gives a
  gap's relation as the write's SQL spells it: polyglot-sql keeps no span of a function's
  name, which the tool finds among the statement's tokens, the last run before the
  function's alias, else the first. Class: a defect of the code.
- A derived table of `VALUES` whose rows hold another, as
  `(values ((select max(n) from (values (1)) as z (n)))) as v (m)`, is placed at the inner
  one's `VALUES`, where the Write entry gives each step its own place: the tool takes the
  last `VALUES` before the alias (row `values_step_place`). Class: a defect of the code.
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
  clauses alone: `Location::opened` reads that `ON` as a join's, so that the select list ends before it. Class: a defect of the code.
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
- A clause of a step that has no place, as of a subquery whose first branch writes no name
  (`exists (select 1 union select k from u where ...)`) or of a derived table in two pairs of
  parentheses, and one that the location part does not read, as an `OFFSET`, a `FETCH`, Snowflake's
  `CONNECT BY` or Databricks's `SORT BY`, are listed by their words with no place, `null`, where the
  Write entry's location part places each clause: it finds a clause from the first one of its step.
  Class: an aspiration.
- A name spelled as a word that opens a clause, as a column `output` or `window` in
  Snowflake, and the `FROM` of T-SQL's `FOR SYSTEM_TIME FROM ... TO ...`, are taken for
  clauses, where the Write entry's location part places clauses alone: `Location::opened`
  reads the words of SQL outside parentheses and `CASE`, not their grammar, so that the
  clause before such a word ends before it, and a select list that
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
