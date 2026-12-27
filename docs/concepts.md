# Concepts

A guide to the concepts of `static-sql-lineage`. Each concept has a folder of `src/`,
and its entry there, `CONCEPT.md`, alone defines it: what it is for, how it works, its
words and what it is not. This page holds what an entry has no place for: the types and
the functions of each concept, the scenarios, the terms of the interface, and what is
kept apart.

- A `home` line, or a Home cell, lists the types that serve a concept or a term. Every
  type in the code, a struct, an enum, a union, a trait or a type alias outside tests,
  wherever it is defined and whatever its visibility, has one. The concept check,
  `tests/concepts.rs`, fails otherwise, on a home that names no type, and on a type's
  name defined twice.
- An `operations` list gives, one line each, the functions through which other modules
  should act on the concept, so that code elsewhere calls them and does not repeat them.
  An item opens with the function in backticks, `name` for a free function or
  `Type::name` for one that `Type` defines, visible outside its module and outside
  tests, then says in a few words what it does. The list is chosen, not complete. The
  concept check fails on an item that names no such function.
- A `home` line holds `none yet.` or names in backticks separated by commas, a Home
  cell nothing or such names, and an operations item one line. The concept check
  fails on any other shape.
- A scenario has a verdict, and the test that checks it carries its identifier.
- Where the code differs from an entry goes in `docs/differences.md`, not here.

## Scenarios

Unless a scenario says otherwise, it holds with:

- the dialect `snowflake`;
- one write, `create view t as <query>`, whose target is `t`;
- a catalog that declares each relation the query names, other than `t`, with the
  columns the query mentions, bare.

An accept scenario names every edge of the answer, and the gaps or the refusal it must
have. A reject scenario names an answer that must not be given.

## Dialect

Its entry, in [`src/dialect/`](../src/dialect/), also says what a relation and a column
are, and when two spellings are one name.

- home: `Dialect`, `Rules`, `Defaults`.
- operations:
  - `Dialect::built`: the dialects that the build includes.
  - `Dialect::name`: the dialect's name, as `--help` spells it.
  - `Dialect::named`: a dialect of the build by its name.
  - `Dialect::name_spelled`: reads one identifier, alone, as SQL text under the dialect.
  - `Dialect::name_of`: the name of an identifier parsed from a write's SQL, as it spells it, or, in T-SQL, of a string read as a name, as the dialect quotes an identifier.
  - `Dialect::name_of_pivot_value`: the name that a value of a pivot's `IN` gives the pivot's column, as Snowflake names it, or by its identifier in T-SQL.
  - `Dialect::relation_spelled`: reads a bare name of one to three parts, completed by the defaults.
  - `Dialect::relation_of`: the name of a table reference parsed from a write's SQL.
  - `Defaults::read`: reads the request's defaults into the names that complete a name.
  - `Defaults::given`: the defaults that a command gives, a database without a schema taking the dialect's usual one.
  - `Dialect::polyglot`: the dialect as polyglot-sql names it.
  - `Dialect::strategy`: the rule by which the dialect normalizes a name for comparison.
  - `Dialect::default_schema`: the schema of a database given without one.
  - `Dialect::after_use`: the defaults after a `USE`.
  - `Dialect::keys_first`: whether a `*` over `USING` or `NATURAL` lists the merged keys first.
  - `Dialect::batches`: whether a script holds batches, and statements that need no `;` between them.
  - `Dialect::pivots`: whether the columns of a pivot and of an unpivot are told.
  - `Dialect::minus`: `MINUS`, where the dialect's documentation gives it as `EXCEPT`, else none.
- accept `relation.cte-is-a-step`: query
  `with orders as (select id from raw.orders) select id from orders`: the edge
  `raw.orders.id -> t.id`, `copy`; no gap.
- reject `relation.cte-is-an-end`: for that query, an edge whose parent is the CTE
  `orders`.
- accept `column.declared-bare`: catalog `s` with the column `amount`; query
  `select AMOUNT as a from s`: the edge `s.amount -> t.a`, `copy`; no gap.
- accept `column.declared-quoted`: catalog `s` with the column `"Amount"`; query
  `select amount as a from s`: an `unresolved_reference` gap for `amount`, since it
  means `AMOUNT`; no edge.
- reject `column.folded-by-hand`: for that query, the edge `s."Amount" -> t.a`.
- accept `relation.completed-by-defaults`: defaults `db` and `s`; catalog `db.s.orders`
  with the column `id`; query `select id from orders`: the edge
  `db.s.orders.id -> t.id`, `copy`; no gap.
- reject `relation.defaults-ignored`: for that request, an `unknown_relation` gap for
  `orders`.
- accept `column.defined-quoted`: two writes in this order,
  `create view u as select a as "Total" from s` and
  `create view v as select "Total" as x from u`: the second answer is the edge
  `u."Total" -> v.x`, `copy`; no gap.
- reject `column.defined-folded`: with `create view v as select total as x from u`
  second, that edge: `total` means `TOTAL`, which `u` lacks, so the answer has an
  `unresolved_reference` gap.
- accept `column.defined-through-star`: with
  `create view u as with c as (select a as "Total" from s) select * from c` first, the
  same edge.
- accept `relation.named-by-a-string`: query `select k from identifier('raw.o')`: the edge
  `raw.o.k -> t.k`, `copy`; no gap.
- accept `relation.usual-schema`: the script `create table db.public.s (a int); use db;
  create view v as select a from s;`: the view reads `db.public.s`.
- accept `relation.search-path-names-nothing`: dialect `postgresql`; the script
  `set search_path = z; create view v as select a from s;`: the view reads `s`, and one
  statement is skipped.
- accept `dialect.not-built`: a request in `bigquery`, to a build of `snowflake`,
  `tsql` and `duckdb`: refused as a whole, with exit status 2 and no response.
- reject `dialect.generic-fallback`: a response to that request, read as generic SQL.
- accept `dialect.tsql-ignores-case`: dialect `tsql`; catalog `[dbo].[Orders]` with the
  column `[OrderId]`; query `select orderid from dbo.orders`: the edge
  `[dbo].[Orders].[OrderId] -> t.orderid`, `copy`; no gap.
- reject `dialect.tsql-delimited-as-exact`: for that request, a refusal, as if
  `[OrderId]` named only `OrderId` exactly.
- accept `dialect.postgresql-lowers-unquoted`: dialect `postgresql`; catalog `"orders"`
  with the column `"orderid"`; query `select OrderId from Orders`: the edge
  `"orders"."orderid" -> t.OrderId`, `copy`; no gap.
- reject `dialect.postgresql-unquoted-as-exact`: for that request, a refusal or an
  `unknown_relation` gap, as if `Orders` named `"Orders"` or `"ORDERS"`.
- accept `dialect.redshift-ignores-case`: dialect `redshift`; catalog `"Orders"` with
  the column `"OrderId"`; query `select orderid from orders`: the edge
  `"Orders"."OrderId" -> t.orderid`, `copy`; no gap.
- reject `dialect.redshift-quoted-as-exact`: for that request, a refusal or an
  `unknown_relation` gap, as if `"Orders"` named only `Orders` exactly.
- accept `dialect.databricks-ignores-case`: dialect `databricks`; catalog `` `Orders` ``
  with the column `` `OrderId` ``; query `select orderid from orders`: the edge
  `` `Orders`.`OrderId` -> t.orderid ``, `copy`; no gap.
- reject `dialect.databricks-quoted-as-exact`: for that request, a refusal or an
  `unknown_relation` gap, as if `` `Orders` `` named only `Orders` exactly.

## Catalog

Its entry is in [`src/catalog/`](../src/catalog/).

- home: `Catalog`, `Told`.
- operations:
  - `Catalog::declare`: one declared relation, with a column and no column twice, beside an earlier one.
  - `Catalog::define`: a relation as all its replace writes define it together, unless one cannot tell its columns.
  - `Catalog::untold`: the relations that replace writes that do not parse define, whose columns their lists alone tell.
  - `Catalog::get`: a relation as the catalog knows it, with its columns.
  - `Catalog::named`: a relation as the last statement that counts spells it, with the columns that these statements name, whether they agree or not.
  - `Catalog::alone`: the catalog that knows one relation, with the columns that it is taken to have.
- accept `catalog.unknown-relation`: query `select a from r`, with no catalog: an
  `unknown_relation` gap for `r`; no edge.
- reject `catalog.columns-guessed`: for that query, the edge `r.a -> t.a`, as if the
  columns of `r` could be taken from its readers.
- accept `catalog.refused-contribute-keeps-target`: catalog `t` with `a`, `s` with `x`;
  writes `insert into t (a) select x, x from s`, then `create view u as select a from t`:
  the first refused, the second the edge `t.a -> u.a`, `copy`.
- reject `catalog.refused-contribute-as-unknown`: an `unknown_relation` gap for `t` in
  the second answer.
- accept `catalog.broken-contribute-keeps-target`: catalog `t` with `a`; writes
  `insert into t (a) select from where`, then `create view u as select a from t`: the
  first refused, `unparsed`, the second the edge `t.a -> u.a`, `copy`; no gap.
- reject `catalog.broken-contribute-as-unknown`: an `unknown_relation` gap for `t` in the
  second answer.
- accept `catalog.list-counts`: catalog `s` and `t`, each with `a`; writes
  `create view t as select a + 1 from s`, refused, then `create view u as select a from t`:
  the second is the edge `t.a -> u.a`, `copy`; no gap.
- reject `catalog.list-forgotten`: an `unknown_relation` gap for `t` in the second answer.
- accept `catalog.two-queries-differ`: catalog `s` with `a` and `b`; writes
  `create view t as select a from s`, `create view t as select a, b from s`, then
  `create view u as select a from t`: the third an `unknown_relation` gap for `t`; no edge.
- reject `catalog.one-of-two-queries`: the edge `t.a -> u.a` in the third answer.
- accept `catalog.order-changes-nothing`: catalog `s` with `a`; writes
  `create view t as select a from s`, `insert into t select a from s` and
  `create view u as select a from t`, in each of their six orders: each write has the same
  answer.
- reject `catalog.reader-given-first`: an `unknown_relation` gap for `t` where `u` is given
  before `t`.
- accept `catalog.declared-by-create-table`: a script of `create table s (a int, "B" int);`
  then `create view t as select a, "B" from s;`: `trace t.a` gives the edge `s.a -> t.a`,
  `copy`, and `trace t."B"` the edge `s."B" -> t."B"`, `copy`; no gap.
- reject `catalog.declaration-as-a-write`: for that script, `s` traced as a write's target,
  or an `unknown_relation` gap for `s`.
- accept `catalog.computed-column-declared`: dialect `tsql`; the script
  `create table s (a int sparse, b as (a * 2)); create view t as select a, b from s;`: the
  edges `s.a -> t.a` and `s.b -> t.b`, `copy`; no gap.

## Write

Its entry, in [`src/write/`](../src/write/), also says what a script, a target, a mode,
a step and a place are, and in which order writes are told.

- home: `Write`, `Graph`, `Clause`, `Location`, `Mode`, `Unread`, `UnreadReason`, `Piece`, `Step`, `Place`, `Columns`, `Reading`, `Position`, `Scripted`, `Finding`, `Skipped`, `FileText`, `Script`, `Nesting`, `First`, `Held`, `Joining`, `Alias`, `Unpivoted`.
- operations:
  - `Write::of`: the write that a statement is, with its target, its mode, what it reads and the reach of its pieces, read without the catalog.
  - `Unread::of`: why a statement is not read, by its reason and its detail.
  - `Unread::no_query`: the same, where a query is needed and the statement is of another kind.
  - `Write::parsed`: the tree of a request's statement, its text as the engine reads it, and the other text, if any, from which the engine reads that tree.
  - `Reading::target`: the target that a statement names, or, for a query, the one that is given.
  - `Reading::of_view`: a view's statement read into its one piece, its query.
  - `Reading::of_table`: a `CREATE TABLE ... AS` read into its one piece, its query.
  - `Reading::of_insert`: an `INSERT` read into its one piece, its query.
  - `Reading::of_update`: an `UPDATE` read into its one piece, the values that it sets over its sources.
  - `Reading::of_delete`: a `DELETE` read into its one piece, which decides the rows of every column.
  - `Reading::of_merge`: a `MERGE` read into a piece for its `ON`, then one for each `WHEN` clause.
  - `Reading::of_query`: a query read into its one piece, with the table of its `INTO`.
  - `Reading::altered`: the query that an `ALTER VIEW` gives its view.
  - `Reading::set`: the columns that the assignments of a `SET` set, and their values.
  - `Reading::action`: the values and the columns of a `MERGE`'s `WHEN` clause.
  - `Columns::of_target`: the columns that a piece's statement names, spelled as the target's.
  - `Write::pieces`: the pieces, each a `SELECT`, that the write's statement is read into, and its target as the statement names it.
  - `Write::read`: a statement's target, mode and pieces, read without the catalog, before their columns are mapped.
  - `Write::mode_by_words`: the mode of a statement that does not parse, by its words outside parentheses; none where it is no write.
  - `Write::target_by_words`: the target of a replace statement that does not parse, where its name reads.
  - `Write::text`: the text of a piece of a statement, its tree generated under the dialect.
  - `Write::query`: the query that a piece's text holds, or its refusal.
  - `Piece::of`: a piece of a statement, its text generated from its tree or the statement's own.
  - `Piece::query`: the query that a piece's text holds, or its refusal.
  - `Piece::written`: the text and the tree by which a piece stands in its statement.
  - `Piece::steps`: the steps of a piece, each with its place in the statement.
  - `Piece::target_columns`: the target's columns onto which a contribute write's pieces map, or, the target unknown, those that they name.
  - `Write::relations`: the relations that a piece's query reads, as its text names them.
  - `Write::outputs`: the names of a piece's output columns, as its text names them, unknown, or its refusal.
  - `Write::taken_by_star`: the listed columns of a write's target that a `*` takes from the one relation that its query reads.
  - `Place::at`: the line and the column of an offset in a text of SQL.
  - `Step::of_scopes`: the steps of a query, from its scopes, each with its place and its columns.
  - `Nesting::queries`: the queries that a parsed query holds, each with its sources, its columns and what it is.
  - `Nesting::hold`: a query added to these before it is read.
  - `Nesting::select`: a `SELECT` read, and its output columns.
  - `Nesting::set`: a set operation read, and its output columns.
  - `Nesting::values`: the same, of a list of `VALUES`.
  - `Nesting::whole`: the same, of a table or a join in parentheses.
  - `Nesting::source`: an item of a `FROM` read as a source.
  - `Nesting::held`: a source that is a query, or a function that gives rows.
  - `Nesting::unread`: a query of a form that nothing reads, with the relations that it names.
  - `Nesting::derived`: the query that a source of a `FROM` holds, with its name and its list of columns.
  - `Nesting::walk`: the value that a source of a `FROM` walks into, with its alias.
  - `Nesting::aliased`: the call that a source is, without its alias and the names listed after it.
  - `Nesting::function`: a source that is a function which gives rows, or a walk into a value.
  - `Nesting::reads`: the name of such a function, and what it reads.
  - `Nesting::moved`: what a query's `FROM` held before a pivot, given to the pivot.
  - `Nesting::stars`: whether a `*` lists a column, by its `EXCEPT` and its `ILIKE`.
  - `Nesting::restarred`: the output column that a `*` gives, by its `REPLACE` and its `RENAME`.
  - `Nesting::pivoted`: a pivot or an unpivot read, and its output columns.
  - `Nesting::pivoting`: what a pivot reads, as a source.
  - `Nesting::spread`: the output columns of a pivot.
  - `Nesting::grouping`: the columns that a pivot groups by.
  - `Nesting::listed_values`: the values that a pivot lists, and what they are of.
  - `Nesting::combined`: one of each of a pivot's lists, in each way.
  - `Nesting::gathered`: the output columns of an unpivot.
  - `Nesting::unpivoted`: what an unpivot says: its columns, their new names, and its nulls.
  - `Unpivoted::cell`: the columns that an item of an unpivot's list holds.
  - `Joining::keys`: the keys that a join merges, each looked up on both sides.
  - `Joining::side`: what a key is on one side of a join.
  - `Joining::common`: the names that both sides of a `NATURAL` join have.
  - `Joining::merge`: the keys of a join, shown as one column each.
  - `From::starred_of`: the columns of the source that a `*` names.
  - `Step::of_queries`: the steps among a write's queries, each with its place and its columns.
  - `Step::opens`: the offset at which a query stands in its text.
  - `Clause::holds`: whether a clause's text holds an offset after its first character.
  - `Location::of`: the location part of a write: its clauses, those of each of its texts that hold a query, the whole and the inside of each pair of parentheses that opens with `SELECT`, `WITH` or another `(`.
  - `Location::bounds`: the clauses of one such text, each with the places of its first and its last character.
  - `Location::opened`: the words and the first token of each clause that one such text opens, outside its parentheses and `CASE`; `FROM` after `DISTINCT` and `EXCEPT` after `*` open none.
  - `Location::opens`: the first token of the clause whose last word is a token.
  - `Location::join`: the first word of the join whose last is a token.
  - `Location::closer`: the first word of a clause, at its depth, that ends it and opens no clause, as `OFFSET` or `FETCH` before a number, `FETCH FIRST`, T-SQL's `OPTION (`, PostgreSQL's `FOR UPDATE` or a view's `WITH CHECK OPTION`.
  - `Location::outermost`: the first clause but `INTO`, `WITH`, `ORDER BY` and `LIMIT` of the outermost query.
  - `Location::onwards`: the clauses of the text that holds a clause, from that clause on.
  - `Location::by_head`: the clause, from a clause on in its text, whose words the first part of a use's `expression_path` names, a `MERGE`'s `ON` or `WHEN` for its pieces' conditions, else a join as `Location::by_join` finds it.
  - `Location::by_join`: the join, from a clause on in its text, that a use's `expression_path` names by its index, or its `ON` or `USING`.
  - `Location::expressions`: where each output column's expression starts and ends; none where one of them is not read, or where the list has no item or not as many as the output columns.
  - `Location::expression`: where the expression of an item of the select list starts and ends, without its alias; none where the item starts with `*` or has one third or last.
  - `Location::select_list`: the tokens of a select list outside its items' parentheses, from its first item on, after `DISTINCT` or `ALL`, and `TOP` with its count, `PERCENT` and `WITH TIES`.
  - `Location::clause`: the clause of a write's location part that holds a use of the engine's analysis, by the use's scope and its `expression_path`.
  - `Location::opening`: the first clause of a scope of a write's query, among its location part's clauses.
  - `Graph::dependencies`: the writes on which each write depends.
  - `Graph::readers`: the writes that read what each write fills, itself among them where it reads its target.
  - `Graph::order`: the migration order by those dependencies, each cycle's writes together.
  - `Graph::waves`: that order cut into runs of writes of which none depends on another before it, each answered in parallel.
  - `Graph::cycles`: the cycles of that order, each with its writes and their targets.
  - `Graph::replaced_twice`: the relations with more than one replace write.
  - `Graph::layers`: the writes by how many others stand in a row before each.
  - `Graph::keep`: the graph cut to what a relation needs, or to what it reaches.
  - `Graph::around`: the writes that a walk from a relation comes from.
  - `Graph::by_id`: the write that an id names.
  - `Graph::alone`: the relations that one write alone fills, by which name such a write may be called.
  - `Graph::replacing`: the replace writes of each relation, in the order in which they are given.
  - `Position::start`: the place of a statement in its file, that of the `EXEC` for the one that `sp_executesql` runs.
  - `Position::at`: the place in the file of a character of a statement.
  - `Position::run`: the position of the statement that `sp_executesql` runs, by the offsets of its characters in the string that holds it.
  - `Position::stopped`: the message of an error on which a statement's parse stops, with its place in the file.
  - `FileText::read`: the text of a file, without its comments, with its tokens, or why it is not read.
  - `FileText::decoded`: the characters that a file's bytes encode, UTF-8 or UTF-16.
  - `FileText::opens_line`: whether a token is the first of its line.
  - `FileText::opens_statement`: whether a token is one of T-SQL's first words of statements.
  - `FileText::separates`: whether a line separates two batches of T-SQL.
  - `FileText::batches`: the batches of a text, and whether each is one statement.
  - `FileText::routine`: whether a T-SQL statement creates or alters a view or a routine.
  - `FileText::ends`: where a statement of a batch may end, and whether for good.
  - `FileText::statement`: the text of a statement, and its position.
  - `FileText::stop`: where polyglot-sql stops after a complete statement within a window of tokens.
  - `FileText::runs_out`: whether the parse of a window fails at its last token.
  - `Script::batch`: the statements of a batch read one by one.
  - `Script::execute`: the statement that dynamic SQL runs read in its turn, or reported as not read.
  - `Script::declare`: what a declaration gives kept, or its refusal reported.
  - `Script::after_use`: the defaults that a `USE` leaves in force, or none.
  - `Script::dynamic`: whether a statement runs dynamic SQL, by its words.
  - `Script::run`: the statement that `sp_executesql` runs, where a string gives it.
  - `Script::declares`: whether a `CREATE TABLE` without a query gives its relation a list of columns.
  - `Script::declared`: the relation that such a statement declares, and its columns.
  - `Skipped::add`: the statements skipped in one script counted with those of the others.
  - `Skipped::told_in`: a command's JSON with what the statements skipped give it, their number and each keyword's.
  - `Skipped::lines`: what they give a command's text, with the line on queries without a target.
- accept `write.contribute-keeps-columns`: catalog `t` with the columns `a` and `b`,
  and `s` with the column `x`; two writes in this order,
  `insert into t (a) select x from s` and `create view u as select a, b from t`: the
  first answer is the edge `s.x -> t.a`, `copy`; the second is the edges
  `t.a -> u.a` and `t.b -> u.b`, both `copy`; no gap in either.
- reject `write.contribute-as-replace`: a gap or a refusal for `b` in the second
  answer, as if the insert had made `a` the only column of `t`.
- accept `write.unnamed-output`: query `select a + 1 from s`: a refusal; no edge.
- reject `write.engine-label`: for that query, an edge to a column that the engine
  named, such as `t._col_0`.
- accept `write.duplicate-output`: query `select a, a as A from s`: a refusal.
- reject `write.quoted-as-duplicate`: a refusal for `select a, a as "a" from s`, whose
  two columns are `A` and `a`.
- accept `write.delete-decides-rows`: catalog `t` with `a` and `b`, `s` with `k`; write
  `delete from t where a in (select k from s)`: the edges `s.k -> t.a` and
  `s.k -> t.b`, `rows`; no gap.
- reject `write.delete-own-condition`: for `delete from t where b < 0`, any edge.
- accept `write.steps-of-ctes`: query
  `with a as (select id, flag from s), b as (select id from a where flag) select id from b`:
  the steps `a`, a CTE at 1:23, and `b`, a CTE at 1:54; the edges `s.id -> t.id`,
  `copy`, and `s.flag -> t.id`, `rows`; no gap.
- accept `write.output-expression-placed`: query `select a + 1 as b from s`: the edge
  `s.a -> t.b`, `derive`; the expression of `b` from 1:25 to 1:29; no gap.
- accept `write.condition-ends-placed`: catalog `o` with `id` and `cid`, `c` with `id`
  and `region`; query `select o.id from o left join c on o.cid = c.id where o.id > 0`:
  among its clauses, `ON` from 1:49 to 1:63 and `WHERE` from 1:65 to 1:78.
- accept `write.step-begins-with-from`: dialect `duckdb`; query
  `select d.k from (from s select k) as d`: the step `d`, a derived table at 1:35; the edge
  `s.k -> t.k`, `copy`; no gap.
- accept `write.run-by-sp-executesql`: dialect `tsql`; the script
  `exec dbo.sp_executesql @statement = N'create view v as select a from s'`: `v` reads `s`.
- reject `write.run-in-another-database`: the same of `other.sys.sp_executesql`, whose
  statement is told as not read.

## Answer

Its entry, in [`src/answer/`](../src/answer/), also says what an edge, its kinds, its
paths, a gap and a refusal are. The whole catalogue of clauses and their kinds, with the
reach of a clause inside a scalar subquery, is carried over from the proof of concept as
tests, which are its home (`decisions.md`, R7).

- home: `Answer`, `Kind`, `Edge`, `Paths`, `Hop`, `ClauseReads`, `ClauseAt`, `Steps`, `Query`, `Gap`, `GapReason`, `Refusal`, `Holder`, `Key`, `Reach`, `Reaching`, `Read`, `Routes`, `Uses`, `Use`, `Used`, `Missed`, `Deciding`, `Ways`, `Standing`, `Reached`, `Question`.
- operations:
  - `Reach::holders`: where each subquery of the write's query sits in the `SELECT` that holds it.
  - `Reach::keys`: the keys that the query's joins merge, `USING`'s or `NATURAL`'s, in each `SELECT`.
  - `Reach::of`: where the clauses of one write's query reach.
  - `Reach::ctes_read`: which CTEs of its outermost `WITH` a query reads, directly or through others.
  - `Reach::gated`: whether the rules take the engine's lineage of a query.
  - `Reach::references`: each reference of the engine's analysis with the output column that it reaches, and the gap of each use that cannot be placed.
  - `Reach::reads_all`: whether the rows of a scope are those of every output column.
  - `Reach::with_outputs`: the engine's lineage of each output column, through the query's steps, when the rules take it.
  - `Reach::kept`: whether a query keeps some of its rows by their order, under a limit or by a `DISTINCT ON`.
  - `Reach::numbered`: whether a query numbers the rows that it reads as they come, by a `ROW_NUMBER` without an order.
  - `Reach::scope_of`: the scope whose query is a given one, or stands in the given parentheses.
  - `Reach::by_order`: the scopes of a write's query whose `ORDER BY` decides which rows they keep.
  - `Reach::reads`: whether a scope reads the rows of another in the order in which it gives them.
  - `Reach::readers`: the scopes that read the rows of a scope in their order, directly or through others.
  - `Reach::kept_onwards`: whether another query may keep rows of a scope by the order in which it gives them, or by the numbers that it gives them in that order.
  - `Reach::rows`: the output columns whose rows a use of a column decides.
  - `Reach::subquery_rows`: the output columns whose rows a use in a subquery decides, by the subquery's holder.
  - `Reach::kind`: the kind with which a projection's reference reaches its output column, by the lineage.
  - `Routes::of`: the routes through the steps of a query, from its reach.
  - `Routes::paths`: the paths through which a reference's parent reaches its output column, hop by hop through the steps.
  - `Routes::sides`: what the routes of a reference start from, and how they go on to its output column.
  - `Routes::down`: the hops of each route from some columns down to a relation's column.
  - `Routes::read_by`: the columns that the clause of a use reads.
  - `Routes::onwards`: the routes on from the rows of a scope whose clause holds a use to an output column.
  - `Routes::search`: each route from a column down to those of a kind, a column visited once.
  - `Routes::reads`: the columns that a column of a scope reads, each with its kind.
  - `Routes::read`: what a node of a select item reads, a column or a scalar subquery.
  - `Routes::source`: the source that qualifies a column in a scope or in one that holds it.
  - `Routes::step`: the step that the scope at a path is.
  - `Routes::resolve`: the column that a column written in a scope reads, through the source that qualifies it.
  - `Read::towards`: a read in a search for one column of a relation, any other relation's being all alike.
  - `Read::column_of`: the position of a column read, where it is one of a scope.
  - `Kind::of`: the kind of a projection's upstream reference.
  - `Kind::expressed`: the kind with which a step's own expression gives its column.
  - `Kind::sides`: the kinds of a merged key's two sides, by the kind of the join that merges it.
  - `Reach::end`: the end that the engine's names of a relation and of its column resolve to.
  - `Reach::end_of`: the end that a reference of the engine reads.
  - `Edge::of_reaching`: the edge that a reference makes to an output column that it reaches, or the gap that it leaves.
  - `Edge::of_analysis`: the edges and gaps of a write's projections and uses, from the engine's analysis, with each use from which it keeps an edge.
  - `Edge::ordered`: a write's edges in protocol 1's order, one per pair of ends.
  - `Answer::of`: the answer to one query against the catalog, or why its write is refused.
  - `Answer::walked`: the answer to a write by the walk, from what its columns and its clauses read.
  - `Question::unread`: the gaps of the relations that are unknown, and of the forms that nothing reads.
  - `Question::starred`: the gap of a `*` whose columns are unknown, with those of the functions that decide the rows.
  - `Question::edges`: the edges to an output column from the ends that it reaches.
  - `Kind::of_sides`: the kinds with which the two sides of a merged key are read, by the rows that its join keeps.
  - `Uses::of`: what each column and each clause of a write's queries read.
  - `Uses::met`: the ends and the gaps that a column reaches, by its values and by its rows.
  - `Uses::values`: what each output column of a query reads by its value.
  - `Uses::branches`: what a column of a set operation reads.
  - `Uses::given`: what a column of a list of `VALUES`, of a pivot or of a function reads.
  - `Uses::read`: what an expression reads, with the kind that its place gives.
  - `Uses::computed`: the same, of an expression whose value is computed.
  - `Uses::within`: the same, of all that an expression holds.
  - `Uses::worded`: the same, of a form that holds a name which the parser keeps as a word.
  - `Uses::bound`: the same, of a form that names parameters, as a lambda.
  - `Uses::window`: the same, of the call of a function over a window.
  - `Uses::window_keys`: the partition, the order and the frame of a window and of those that it names.
  - `Uses::orders`: whether a window orders its rows.
  - `Uses::untold`: what a name reads that may be a column of a source whose columns are unknown.
  - `Uses::deciding`: what decides the rows of a query.
  - `Uses::clauses`: the clauses of a `SELECT` that decide its rows.
  - `Uses::joined`: the condition and the merged keys of a join, which decide the rows of its query.
  - `Uses::arguments`: the arguments of a function that gives rows, which decide them.
  - `Uses::filtering`: the second branch of an `INTERSECT` or of an `EXCEPT`, which decides the rows of the first.
  - `Uses::sources`: the rows of what a query reads, which are its own.
  - `Uses::grouped`: the keys by which a query groups its rows.
  - `Uses::listed`: the output columns that a `DISTINCT` or a `GROUP BY ALL` reads.
  - `Uses::aggregates`: whether an output column holds an aggregate.
  - `Uses::placed`: the output column that a key says by its number or by its name.
  - `Ways::reached`: all that some reads reach, each with its strongest kind.
  - `Ways::paths`: the paths through which an output column reaches each end.
  - `Ways::path`: the hops of one such way.
  - `Ways::clauses`: the clauses whose reads reach some places, each with what it reads.
  - `Ways::clause`: one such clause, by its place in the text or by its words alone.
  - `Answer::refused`: the answer to a write that is refused.
  - `Answer::told`: the answer to a whole write, without the edges by which its pieces' clauses were merged.
  - `Answer::analyzed`: the engine's analysis of a piece, with the projection of each output column, or the gap of one that fails.
  - `Refusal::invalid`: the refusal of a query that the engine's check finds invalid.
  - `Answer::starred`: the relation that nobody describes from which a `*` takes the output columns that an answer leaves unknown.
  - `Answer::by_list`: the edges that the list of the target's columns tells, where a `*` over one relation that nobody describes leaves the output columns unknown.
  - `Answer::through`: the edges whose paths go through a column of a step.
  - `Answer::unrouted`: the number of an answer's edges whose paths are unknown.
  - `Answer::order`: for each output column of a piece, the place of the engine's projection that names it.
  - `Answer::merged`: a contribute write's edges, clauses and gaps from the answers to its queries.
- accept `edge.alias-is-copy`: query `select id as order_id from s`: the edge
  `s.id -> t.order_id`, `copy`; no gap.
- accept `edge.coalesce-is-derive`: query `select coalesce(a, 0) as a from s`: the
  edge `s.a -> t.a`, `derive`, although dbt's own lineage calls it a copy; no gap.
- accept `edge.order-without-limit`: query `select a from s order by b`: the edge
  `s.a -> t.a`, `copy`; no gap.
- reject `edge.order-is-rows`: for that query, any edge from `s.b`.
- accept `edge.path-through-ctes`: for the query of `write.steps-of-ctes`, the edge
  `s.id -> t.id`, `copy`, whose path is `a.id` (`copy`), `b.id` (`copy`), and the edge
  `s.flag -> t.id`, `rows`, whose path is `a.flag` (`copy`), `b.id` (`rows`); no gap.
- accept `edge.path-through-derived-table`: query
  `select x from (select id as x from s) d`: the step `d`, a derived table at 1:33, and
  the edge `s.id -> t.x`, `copy`, whose path is `d.x` (`copy`); no gap.
- accept `edge.paths-of-a-union`: query `select id from s union all select id from u`:
  two steps, branches at 1:18 and 1:45, and the edges `s.id -> t.id` and `u.id -> t.id`,
  `copy`, each with one path, the `id` of its own branch (`copy`); no gap.
- accept `edge.path-through-subquery`: query
  `select id from s where id in (select k from u)`: the step, a subquery at 1:48; the
  edge `s.id -> t.id`, `copy`, with no path, and the edge `u.k -> t.id`, `rows`, whose
  path is the subquery's `k` (`copy`); no gap.
- accept `edge.path-through-exists`: query
  `select id from s where exists (select 1 from u where u.k = s.id)`: the step, a
  subquery at 1:49; the edges `s.id -> t.id`, `copy`, and `u.k -> t.id`, `rows`, each
  with one path, the subquery's column, which has no name (`rows`); no gap.
- reject `edge.path-splits-edge`: query
  `with a as (select id from s), b as (select id from s) select a.id + b.id as id from a, b`:
  two edges `s.id -> t.id`, one per path, where there is one, `derive`, with the two
  paths `a.id` (`copy`) and `b.id` (`copy`).
- accept `edge.distinct-as-group-by`: query `select distinct a, b from s`: the edges
  `s.a -> t.a` and `s.b -> t.b`, `copy`, and `s.b -> t.a` and `s.a -> t.b`, `rows`; no
  gap.
- reject `edge.distinct-without-rows`: the two `copy` edges alone.
- accept `edge.outer-join-condition`: catalog `o` with `id` and `cid`, `c` with `id` and
  `name`; query `select o.id, c.name from o left join c on o.cid = c.id and c.name = 'x'`:
  the edges `o.id -> t.id` and `c.name -> t.name`, `copy`; from `o.cid`, `c.id` and
  `c.name` to `t.id`, and from `o.cid` and `c.id` to `t.name`, `rows`; no gap, since a
  join's condition decides how many times a row of the preserved side appears.
- reject `edge.outer-join-preserves`: no edge from `c.id` or `c.name` to `t.id`.
- accept `edge.pivot-groups-and-derives`: catalog `s` with `region`, `quarter` and
  `amount`; query `select * from s pivot (sum(amount) for quarter in ('Q1', 'Q2')) as p`:
  the edge `s.region -> t.region`, `copy`; `s.amount` and `s.quarter` to `t."'Q1'"` and
  to `t."'Q2'"`, `derive`; `s.region -> t."'Q1'"` and `s.region -> t."'Q2'"`, `rows`; no
  gap.
- reject `edge.pivot-for-decides-rows`: for that query, `s.quarter -> t."'Q1'"` as
  `rows`, or any edge from `s.quarter` to `t.region`.
- accept `edge.unpivot-copies-values`: catalog `s` with `id`, `a` and `b`; query
  `select id, metric, val from s unpivot (val for metric in (a, b))`: the edges
  `s.id -> t.id`, `s.a -> t.val` and `s.b -> t.val`, `copy`; `s.a` and `s.b` to `t.id`
  and to `t.metric`, `rows`; no gap.
- reject `edge.unpivot-name-copied`: for that query, `s.a -> t.metric` as `copy`.
- accept `answer.unknown-star`: query `select * from r`, with no catalog: an
  `unknown_relation` gap for `r` and a `wildcard` gap; no edge.
- reject `answer.silent-none`: for that query, no edge and no gap.
- accept `answer.star-gives-the-list`: catalog `t` with `a` and `b`; query `select * from r`
  of `t`: the edges `r.a -> t.a` and `r.b -> t.b`, `copy`, and the same two gaps.
- reject `answer.star-guesses-its-relation`: catalog `t` with `a` and `b`; query `select *
  from r, q` of `t`: any edge, since nobody can say which of the two gives a column.
- accept `answer.refusal-spreads`: catalog `s` with the column `a`; three writes,
  `create view t as select a from s`, `create or replace view t as select a + 1 from s` and
  `create view u as select a from t`: the second answer is a refusal; the third has an
  `unknown_relation` gap for `t`, and no edge.
- reject `answer.stale-shape`: in that third answer, the edge `t.a -> u.a`, taken from the
  other write of `t`.
- accept `answer.missing-column-is-a-gap`: catalog `s` with the column `a`; two writes
  in this order, `create view t as select a, nope from s` and
  `create view u as select a, nope from t`: the first answer is the edge `s.a -> t.a`,
  `copy`, and an `unresolved_reference` gap for `nope`; the second is the edges
  `t.a -> u.a` and `t.nope -> u.nope`, both `copy`; no gap.
- reject `answer.missing-column-refuses`: a refusal of the first write, or an
  `unknown_relation` gap for `t` in the second answer.
- accept `answer.clauses-name-filters`: for the request of
  `write.condition-ends-placed`: the edges `o.id -> t.id`, `copy`, and `o.cid -> t.id`
  and `c.id -> t.id`, `rows`; the clause at 1:49 reads `o.cid` and `c.id`, the clause at
  1:65 reads `o.id`, and no other clause is listed; no gap.
- reject `answer.clauses-only-from-rows`: for that request, no clause reading `o.id`, as
  if a clause were known only through a `rows` edge.
- accept `answer.clause-holds-its-subquery`: catalog `s` with `a`, `u` with `k`; query
  `select a from s where a in (select k from u)`: the step, a subquery at 1:46; the
  edges `s.a -> t.a`, `copy`, and `u.k -> t.a`, `rows`; the clause at 1:34 reads `s.a`
  and `u.k`, and no other clause is listed; no gap.

- accept `answer.unknown-target`: catalog `s` with `x`; write `insert into t (a) select x from s`:
  the edge `s.x -> t.a`, `copy`, and an `unknown_relation` gap for `t`.
- accept `answer.star-by-place`: catalog `t` with `a` and `b`; write
  `insert into t select * from r`: an `unknown_relation` gap for `r` and a `wildcard` gap; no
  edge, since an `INSERT` maps its columns by their places.
- accept `answer.star-as-an-argument`: query `select array_construct(*) as x from r`, whose `r`
  the catalog does not know: an `unattributed_use` gap, never a `wildcard` one, and an
  `unknown_relation` gap for `r`; from `s`, which it knows, an edge `derive` from each column.
- accept `answer.function-not-followed`: dialect `postgresql`; query
  `select f.v from f(1) as f`: an `unattributed_use` gap for `f` and an
  `unresolved_reference` gap for `v`; no edge, and no `unknown_relation` gap.
- accept `answer.order-read-in-part`: each of these is the `copy` edges of what it selects and
  an `unattributed_use` gap, since the order of `x` may decide which rows are kept, or how
  they are numbered: `select k from d limit 3`, `select k from d union all select k from u
  limit 3`, `(select k from d) limit 3`, `select distinct on (k) k from d` and `select k,
  row_number() over () as n from d`, where `d` is `(select k from s order by x) d`; the two
  last in `duckdb`.
- accept `answer.order-read-whole`: for the same `d`, `select k from d`, and `select k,
  row_number() over w as n from d window w as (order by k)`: no gap, and no edge from `s.x`.
- accept `edge.own-row`: catalog `t` with `a`; write `update t set a = a + 1`: the edge
  `t.a -> t.a`, `derive`; no gap.
- accept `edge.when-reaches-its-action`: write `merge into t using s on t.k = s.k when matched
  and s.f > 0 then update set a = s.x when not matched and s.g > 0 then insert (b) values
  (s.y)`: `s.f` gives `rows` to `t.a` alone, `s.g` to `t.b` alone, `s.k` to each column of `t`.
- accept `edge.second-branch-decides-rows`: query `select a, b from s except select k, x from u`,
  and with `intersect`: `s.a -> t.a` and `s.b -> t.b`, `copy`; `u.k` and `u.x` to `t.a` and to
  `t.b`, `rows`; no gap.
- accept `edge.branch-in-parentheses`: query `select a from s union all (select x from u where
  k > 0)`: `s.a` and `u.x` to `t.a`, `copy`; `u.k -> t.a`, `rows`; no gap.
- accept `edge.no-branch-lost`: query `select a from s where a in (select k from u) union all
  select x from u`: `s.a` and `u.x` to `t.a`, `copy`; `u.k -> t.a`, `rows`; no gap.
- accept `edge.limit-on-parentheses`: query `(select a from s order by b) limit 3`, and with
  `limit 5` inside: `s.a -> t.a`, `copy`; `s.b -> t.a`, `rows`; no gap.
- accept `edge.window-by-name`: with `window w as (partition by b)`, the queries `select sum(a)
  over v as n from s`, where `v as (w order by k)`: `s.a`, `s.b` and `s.k` to `t.n`, `derive`;
  `select a from s qualify row_number() over w = 1` and `select a from s order by row_number()
  over w limit 1`: `s.b -> t.a`, `rows`; no gap.
- accept `edge.window-of-its-own-query`: query `select sum(a) over w as n from s where k in
  (select max(k) over w from u window w as (partition by x)) window w as (partition by b)`:
  `s.a` and `s.b` to `t.n`, `derive`; `s.k`, `u.k` and `u.x`, `rows`; no gap.
- accept `edge.query-in-an-array`: dialect `duckdb`; query `select array(select k from u) as x
  from s`: `u.k -> t.x`, `derive`; dialect `postgresql`; query `select a from s where a =
  any(array(select k from u))`: `s.a -> t.a`, `copy`, and `u.k -> t.a`, `rows`; no gap.

## Lineage

Its entry, in [`src/lineage/`](../src/lineage/), also says what a trace, the uses of a
column and a walk are.

- home: `Lineage`, `Filling`, `Joined`, `Hides`, `Origin`, `Walk`, `Further`, `Way`.
- operations:
  - `Lineage::join`: an edge of a write joined to the lineage, one kept for each pair of columns, of the first kind, with every write that gives it.
  - `Lineage::hide`: what may hide an edge, kept with the walks that it bears on.
  - `Lineage::joins`: whether a column is an end of an edge.
  - `Lineage::walk`: the walk from a column, or from a column of a step, with what may hide an edge of it.
  - `Lineage::begun`: the columns from which a walk goes on, and the edges that it takes first.
  - `Lineage::hiding_of`: what may hide an edge of a walk, by the way that it takes.
  - `Walk::up_to`: a walk as it stops at a depth, with what it leaves out.
  - `Lineage::whole`: the walk from every child of the lineage's edges, upstream, with all that may hide an edge.
  - `Way::of`: the columns that a walk meets, their relations, and the write of the step that it is from.
  - `Way::meets`: whether a walk meets a write.
  - `Way::hidden_by`: whether a thing may hide an edge of a walk.
  - `Joined::ends`: an edge's ends, the one that a walk comes from first.
  - `Joined::relations`: the relations of an edge's ends.

## What ties the concepts

In [`src/syncs/`](../src/syncs/), a file for each tie: a script is read, a write is
answered, a column is followed. Each calls what the concepts decide, and hands what one
gives to the next.

- home: `Given`, `Gathered`, `Hiding`, `Start`, `Answered`, `Listed`.
- operations:
  - `Answered::given`: the answers to the writes of a request, in its order, the refusal of each that is not read among them.
  - `Answered::all`: the answers to writes given together, in migration order, each against the catalog that the lists and the writes before it make.
  - `Answered::of`: the answer to one write against the catalog, with the places of its steps, its clauses and its output columns' expressions.
  - `Answered::whole`: the same from the answers to the write's pieces, before its clauses are placed, or why it is refused.
  - `Answered::merged`: a contribute write's answer from its pieces', with its steps.
  - `Answered::of_piece`: the answer to one piece of a write, merged into the write's.
  - `Answered::by_list`: a replace write's answer with the edges that the list of its target's columns tells.
  - `Answered::unread`: the answer to a write that is refused as it is read.
  - `Answered::logged`: the answer to a write as it is made, its numbers and its time told in the log.
  - `Answered::place_in`: the places of an answer's steps, clauses and expressions, in the script's file.
  - `graph_and_catalog`: the graph of scripts, and the catalog that their declarations give.
  - `Gathered::lineage`: the lineage of the answers to writes, with their gaps, their refusals and what the scripts leave out.
  - `Hiding::of_findings`: what the scripts' findings may hide.
  - `Gathered::origin`: where a walk begins, or why it does not.
  - `Gathered::knows`: whether a declaration or an answer's output names a column.
  - `Gathered::through`: the edges of a write whose paths have a hop at a step's column, from which a walk goes on.
  - `Gathered::unknown`: why a walk does not begin at a column that no script knows, with those like it.
  - `Gathered::untold`: which writes leave a relation's columns unknown.
  - `Gathered::no_hop`: why no path of a write has a hop at a step's column: the write refused, no such step, paths unknown, or none through it.
  - `Gathered::columns`: the columns of a relation that a declaration or an answer names.
  - `Gathered::filling`: the writes that fill a relation, each with its answer.
  - `Gathered::doubted`: whether a finding of the scripts may hide an edge to a column of a relation.
  - `Gathered::named_steps`: the names of a write's steps, for a message.
  - `Gathered::whole`: whether the answers to the writes that fill a column hide nothing of it.
  - `Start::read`: what an argument names: a step's column, a write's target, a relation's column or a whole relation.
  - `Start::step`: the column of a step that an argument names.
  - `Start::column`: the column of a relation that an argument names.
  - `Start::write`: the write that an argument names before its last `/`.

## Names and other shared values

In [`src/shared/`](../src/shared/): what every concept may use, and which decides nothing
that one of them decides.

- home: `Name`, `End`, `RelationName`, `Search`.
- operations:
  - `Name::of`: a name of its spelling, its text unquoted, and its form normalized by the dialect.
  - `Name::reported_as`: whether the engine's text for a name is this one's.
  - `Name::apart_by_case`: whether two names differ under the dialect although the engine, folding case, takes them for one.
  - `Name::ilike`: whether this name matches a `*`'s `ILIKE` pattern, as the engine matches it.
  - `RelationName::of`: a relation's name of its parts, as written, and those that complete them.
  - `RelationName::parts`: the parts of a relation's name, completed.
  - `RelationName::reported_as`: whether the engine's text for a relation is this one's.
  - `RelationName::apart_by_case`: whether two relations differ under the dialect although the engine, folding case, takes them for one.
  - `RelationName::quoted`: the parts of a relation's name, completed, each quoted as the engine is told it.
  - `listing`: names, or ends of names, as text separated by `, `.
  - `briefly`: the same, of the first ten, with the number of the others.
  - `grouped`: things in runs of one key, in their order.
  - `one_line`: a text, such as polyglot-sql's message in a refusal or a finding, on one line.
  - `End::of_columns`: the ends of a relation's columns, as a write's target gives them.
  - `End::key`: the spellings of an end's relation and of its column, by which ends are ordered.
  - `Search::cycles`: the components of nodes that are cycles, of writes or of columns.

## The engine

In [`src/engine/`](../src/engine/): every call of polyglot-sql, and what reads its tree.
`Grammar` is what reads SQL by one product's rules, which Dialect alone implements;
`Known` is what tells a relation's columns, which Catalog implements.

- home: `Grammar`, `Known`, `ScopeKind`, `ScopePath`, `Scoped`, `ClauseUse`, `Sql`, `Words`, `Queries`, `Queried`, `Body`, `Operation`, `Tail`, `From`, `Source`, `Origins`, `Heading`, `Condition`, `Paired`, `Unmatched`, `Shown`, `Seen`, `Output`, `Value`, `Stand`, `Named`.
- operations:
  - `Sql::name`: the name of an identifier parsed from a text, under the dialect that the text is read under.
  - `Sql::relation`: the relation that a table reference parsed from a text names, under its dialect and its defaults.
  - `Sql::one_name`: whether two identifiers parsed from a text are one name.
  - `Sql::names_cte`: whether a table reference names a CTE, a step, rather than a relation.
  - `tables_of_one_part`: the tables of one part that a query names at any level.
  - `projected_as`: whether a projection of the engine's analysis gives an output column.
  - `of_one_part`: whether a table reference is a name of one part, as a CTE's is.
  - `reported`: the text by which the engine reports a table reference.
  - `Words::read`: the tokens of a text of SQL, each with its word in upper case and its depth of parentheses.
  - `Words::word`: the word of a token, none for a quoted name, a string or a place past the last.
  - `Words::before`: the word before a token, none for the first of a text.
  - `Words::preceding`: the words before a token in the parentheses that hold it, the nearest first.
  - `Words::depth`: the depth of a token outside its own parentheses.
  - `Words::follow`: whether the words from a token on are the given ones.
  - `Words::outside`: the first token outside parentheses whose word is one of the given ones.
  - `Words::among`: the first of some tokens, at the depth of the first of them, whose word is one of the given ones.
  - `Words::kinds_outside`: the kinds of a text's tokens outside parentheses.
  - `Words::start`: the first token of the text that holds a token, past a `(` or the word of a set operation.
  - `Words::closing`: the token that closes a parenthesis.
  - `Words::inside`: the first word inside a parenthesis, past those that open right after it.
  - `Words::at`: the first token at an offset or after it.
  - `first_at`: the same, among tokens that stand without their words.
  - `covered`: the offsets of the characters that a run of tokens covers.
  - `Sql::using`: the names of the keys that a join's `USING` lists.
  - `Sql::merge`: the columns that a join gives a `*`, its merged keys once, in the dialect's order.
  - `Sql::of_table`: the columns of a table that a query names, a CTE's or a relation's.
  - `Sql::of_star`: the columns that a `*` reads, of the source that its qualifier names or of all.
  - `Sql::less_and_renamed`: the columns of a `*` less those that it excludes, as it renames them.
  - `ScopeKind::held`: the scopes of one kind that a scope of the engine's holds.
  - `ClauseUse::keyword`: the words of a use's clause.
  - `ScopePath::read`: the way to a scope, from the text in which the engine writes it.
  - `ScopePath::child`: the way to a scope that another holds.
  - `ScopePath::steps`: the scopes on the way to one, each with its kind and its index.
  - `ScopePath::subquery`: the outermost subquery on the way to a scope.
  - `ScopePath::holder`: the scope whose clause holds a subquery.
  - `ScopePath::holds`: whether a scope is another or holds it.
  - `Scoped::all`: every scope of a query, with its path and the name of the CTE or derived table that it is or is a branch of.
  - `Scoped::step_kind`: the kind of the step that a scope is, none for one that is no step.
  - `Scoped::first_name`: the offset of the first name that a scope's query writes.
  - `word`: the text of a token as a word of SQL, none for a quoted name or a string.
  - `parenthesized`: a query, then the one that it holds in parentheses, and so on.
  - `windows_named`: a window, then the one that it names in the `WINDOW` clause of its `SELECT`, and so on.
  - `alias_of`: the identifier of a derived table's alias, a step's, told from an equal twin's by their order.
  - `first_name`: the offset of the first name that a query writes in its own scope.
  - `in_scope`: the nodes of an expression in its own scope.
  - `merged_into`: the table that a `MERGE` fills, past its alias.
  - `same`: whether two queries of the engine's scopes are one, by their names' places too.
  - `Known::schema`: what the engine is told of the known relations that a write reads.
  - `Grammar::tokens`: polyglot-sql's tokens of a text under the dialect.
  - `Grammar::scope`: polyglot-sql's root scope of a query, built under the dialect.
  - `Grammar::normalized`: the form of an identifier's name by that rule.
  - `Grammar::parse`: polyglot-sql's tree of a text, one statement.
  - `Grammar::parse_tokens`: the same, of tokens that may be others than the text's.
  - `Grammar::prepared`: the scopes of a query prepared as the engine prepares it for its lineage.
  - `branches`: the two branches of a set operation.
  - `unwrapped`: a set operation without the parentheses of its branches.
  - `held`: the query that a statement is, the outermost one where it is parenthesized.
  - `Grammar::query`: the query that a text holds, the outermost one where it is parenthesized.
  - `Grammar::checked`: what the engine's check of a query against its relations' columns says of it.
  - `Grammar::analyzed`: the engine's analysis of a query against its relations' columns.
  - `Grammar::mapped`: the relations' columns in the form that the engine gives a lineage against.
  - `Grammar::parts`: the two sides of the last dot of a name.
  - `Grammar::generated`: the text that polyglot-sql writes for a tree.
  - `Grammar::polyglot_text`: the text that polyglot-sql reads for a piece's, lowered whole where the dialect ignores case.
  - `literal`: the text of a text or of a number.
  - `Dialect::alias_in_pivot`: what the names that a pivot gives take of an aggregate's alias.
  - `Dialect::text_of_pivoted`: the alias of a pivot's value, else its text.
  - `Sql::names`: whether an expression is read as a name.
  - `Sql::place`: the place by which a name says a column, where the dialect counts them.
  - `Sql::path`: the names of the parts of a column, of a path into a value, or of a word.
  - `Sql::parts`: the identifiers of the same, as the parser reads them.
  - `Sql::worded`: the name that the parser keeps as a word in an expression.
  - `Sql::called`: the name of the function that a call calls, as its text writes it.
  - `Sql::written`: a function's name as the tokens of the text write it.
  - `Queries::named`: what a name reads where it stands: a column, or what is unknown.
  - `Queries::qualified`: the same, of a name that a source's name qualifies.
  - `Queries::around`: where a name may be read, from where it is written outwards.
  - `Queries::holds`: whether a source holds a name itself.
  - `Queries::may_read_unknown`: whether a source that a name may read has unknown columns.
  - `Queries::at_place`: what a name that says a column's place means.
  - `Queries::shown`: the same, of a name that the sources of its query show.
  - `Queries::untold`: the same, of one that no source shows.
  - `Queries::tails`: the orders and the limits of a query, and of the parentheses around it.
  - `Queries::gives_rows`: whether a source is a function that gives rows.
  - `Queries::relations`: the relations that a write's queries read.
  - `Queried::with`: the `WITH` of a query.
  - `Operation::of`: a set operation, whichever of the engine's three types it has.
  - `Tail::of_select`: the order and the limits of a `SELECT`.
  - `Seen::among`: the part of a merged key that a condition sees.
  - `Unmatched::of`: what a join of a kind makes of its two sides.
  - `Heading::named`: columns that are all known only where each has a name.
  - `Output::paired`: the columns of a set operation, paired by name or by place.

## How a caller speaks to the tool

The words of the interface, on which no answer depends; `docs/protocol.md` says how each
is written.

| Term | Defined as | Home |
|---|---|---|
| request | one JSON document on standard input: a protocol number, the dialect, a default database and schema, the catalog, and the writes, in any order | `Request`, `Asked`, `Declared` |
| response | one answer per write of the request, on standard output | `Response` |
| protocol | the number of the request's and response's format; either side refuses another | `Protocol` |
| command | `graph`, `trace`, `uses` or `lineage`, as the command line names it, with its dialect, its defaults and its paths | `Command`, `Verb`, `Cli`, `Options`, `Kept`, `Argument`, `Followed`, `Met`, `Sorted`, `Ordered` |
| format | how a command prints what it finds: as text, its parts cut to 4,000 characters, as JSON, or drawn in Mermaid | `Format`, `Printed`, `Part`, `Line`, `Drawing` |
| short name | the fewest last parts of a relation's name with which no other relation of the scripts ends, each without its quotes where the dialect reads the same name so | `Names` |
| graph | the relations and the writes between them: a write links its target to each relation that its query reads | |
| base relation | a relation that no write of those given together has as its target; its columns come from the lists | |

- operations:
  - `Followed::found`: the findings of one kind that a walk's JSON gives.
  - `Sorted::of`: a walk's edges as its text tells them: those that bear a value; those that decide the rows of what these reach; and those behind such rows alone.
  - `Sorted::some`: the columns of a relation that one column reaches, where these are not all that the walk reaches.
  - `Sorted::away`: how many edges that bear a value lie between a walk's start and each column.
  - `Followed::followed`: the text of a walk's edges, from its start to what it leaves out.
  - `Followed::opening`: where a walk starts, with the writes that fill its relation.
  - `Followed::pairs`: a line for each two relations that edges bearing values join at one distance.
  - `Followed::copied`: the columns copied between two relations.
  - `Followed::derived`: the columns derived between two relations, those of the same parents together.
  - `Followed::rows`: a line for each relation whose rows edges decide.
  - `Followed::listed`: the columns of several relations as text, by relation.
  - `Followed::behind`: what a walk reaches through rows alone, counted.
  - `Followed::all_behind`: the same, whole.
  - `Followed::further`: what a walk leaves out as it stops at a depth.
  - `Followed::every`: the text of the whole lineage, edge by edge.
  - `Followed::whole`: the text of the whole lineage, in numbers of edges.
  - `Followed::ended`: what a walk says where no edge of it bears a value.
  - `Followed::described`: what a walk tells of the columns that no edge joins, and of a whole relation's steps.
  - `Followed::unsourced`: the text of the columns that a write fills and that no column gives its value.
  - `Followed::unfed`: these columns, and those of relations that no write fills.
  - `Followed::steps`: the steps of the writes that fill a relation, as text.
  - `Followed::apart`: the columns of a relation that no edge of its walk joins, as ends.
  - `Followed::hidden`: the text of what may hide an edge of a walk.
  - `Followed::gaps`: the gaps among these, once for each reason, by relation.
  - `Followed::gapping`: the same, before they are lines.
  - `Followed::called`: a write as a gap's line calls it, by its target where it alone fills it.
  - `Followed::gapped`: a write that has a gap, with the columns that it is of.
  - `Followed::unread`: what may hide an edge of a walk, as its JSON gives it.
  - `Followed::drawing`: a walk drawn, each edge an arrow between its ends' nodes, marked by its kind, what may hide one a note.
  - `Ordered::line`: a write of `graph` as its text gives it.
  - `Ordered::layers`: the relations of a large graph, by layer.
  - `Ordered::found`: the text of what the reading of scripts and their order find.
  - `Names::plain`: a name without its quotes, where the dialect reads the same one so.
  - `Names::short`: a relation's short name.
  - `Names::shortened`: the same from a relation's spelling.
  - `Names::end`: a column as `<relation>.<column>`, both short.
  - `Names::meant`: the relations like a text that names none.
  - `Names::named`: the relation that a text names, whole or by its last parts.
  - `Protocol::of`: the protocol of a request, one that this build reads, or why it is refused.
  - `Declared::catalog`: the catalog that the request declares.
  - `Asked::read`: a write as the request gives it, read before it is answered, or why it is not read, and whether it hides its target's columns.
  - `Cli::given`: the command line that the program is given, or the end of the process where it is misused.
  - `Kept::from`: the relation that `graph` is cut to, and on which side.
  - `Command::kept`: what `graph` prints, cut to what its options keep.
  - `Command::scripts`: the scripts of a command's paths, read in parallel, in their order.
  - `Command::files`: the files that a path names, a directory's sorted.
  - `Command::entries`: the paths that a directory holds, a link to a directory being none.
  - `Printed::printed`: what a command finds in a format: its text, its JSON or its drawing.
  - `Part::fitted`: the lines of a text's parts, each part cut to a fair share of the characters that the text may hold.
  - `Part::cut`: a part's first lines in a room, then how many it leaves out.
  - `Line::of_finding`: the line of a finding.
  - `Line::with`: a line, then items, each of which may be left out and counted.
  - `Line::under`: the same, under a label.
  - `Line::text`: a line cut to a width.
  - `Part::size`: the characters that the lines of a part take, whole.
  - `Line::aside`: a line that only points to what an option tells, the first to be cut.
  - `Line::cut`: a line in a text that does not hold whole.
  - `Drawing::node`: the node of a relation's column, in its relation's cluster, or of a relation, by the names' equality under the dialect, added at its first appearance.
  - `Drawing::arrow`: an arrow between two nodes, the parent's added before the child's.
  - `Drawing::note`: a note that holds one line of a command's text as it prints it.
  - `Drawing::printed`: a drawing in Mermaid, in the order and the numbering of `docs/protocol.md`.
  - `Drawing::escaped`: a label with each character that Mermaid reads written as its code, one character at a time.
  - `Command::spell`: each relation that a write reads, spelled as its last replace write spells it, else as its last declaration does, else as the write names it.
  - `Command::walked`: the walk that `trace` or `uses` prints, over the writes that it needs.

## Kept apart

Look-alike types or functions that stay apart, because they belong to different
concepts or change for independent reasons, one line each: `<one>` and `<other>`:
why. Only the owner adds a line, through a plan.

- `Lineage::join` and `Edge::ordered`: both keep one edge per pair of ends, of the first
  kind, but the lineage's rule (R12) spans writes and keeps each edge's write ids, where
  a write's edges are ordered by their child's place.
- `filters`, `workaround::filtering_kind` and `Location::clause`: each knows that the second
  branch of an `INTERSECT` or `EXCEPT` decides rows, but reads another structure: the scope
  path, the lineage's `set_branch`, and the words of the SQL.
- `HEADS` and `CLAUSES` in `src/write/location.rs`: the first pairs polyglot-sql's name of a
  clause with its words, `GROUP BY` and `ORDER BY` among them; the second lists the words that
  open a clause in the SQL, but those two, which take a word more.
- `Script::skip` and `FileText::routine`: what a `CREATE` or an `ALTER` makes, for any kind
  that a count may name, and for the four kinds whose body runs to the end of its batch.
- `Search::cycles` and `Graph::cycles`: columns that reach each other in a walk, and writes
  that depend on each other.
- `Catalog::define` and `Command::spell`: both spell a relation as its last statement does,
  but the catalog's counts only the statements that give its columns, where `graph` also
  spells a relation whose columns are unknown.
- The `refused:` lines of `Followed::hidden` and `Line::of_finding`: a met write's refusal,
  and a refused statement by its place; two facts, one word.
- The `cycle:` lines of `Followed::hidden` and `Line::of_finding`: columns that reach each
  other, and writes that depend on each other.
- `CUTS` in `src/write/script.rs`, `WRITES` in `src/write/mod.rs`, `CLAUSES` in
  `src/write/location.rs`, and `HELD` in `src/engine/workaround.rs`: where a T-SQL window may
  end, whether a refused statement was a write, where a clause starts, and whether a
  parenthesized branch of a set operation means the same without its parentheses.
- The column lists of `Write::read` and of a declaration in `Script::declared`: one field
  of the engine, two facts, a write's renamed outputs and a relation's columns.
- `tests/concepts.rs`'s `repository` and `Command::files`'s walk of a directory: a test's
  reading of `src/`, and a command's reading of scripts with its rule for links.
- `request_in` and `requests.rs`'s two refusals of a dialect: those tests write the
  field they test.
- The edges of `Followed::json` and the serialization of `Edge`: the walk names an
  edge's three fields beside its writes and depth, a line shorter than the edge
  serialized with two fields set.
- The matches of `ctes_and_left`, `with` and `Reach::limited` on a query's kinds: polyglot-sql's
  `Union`, `Intersect` and `Except` are three types, and each match reads another field
  beside the `WITH`: the left branch, the limit, the `WITH` to set.
- The patterns of a query in `Write::read` and `Write::query`: one pattern each, where a
  shared test would add a guard to each; the statement's takes a parenthesized query
  whole.
- `Name::reported_as` and `RelationName::reported_as`: one rule over each type's text as
  written, a line each, where a function that both call would add three.
- The catalogs of `case` and `merge` in `tests/protocol/cases.rs`, each built from
  `RELATIONS`: one line each, shorter than a function.
- `workaround::identifier_literals` and `workaround::table_function_calls`: both walk
  the items of a select's `FROM` and joins (`sources`) for a function under its
  alias, but the first names a relation by its one string, where the second leaves
  `IDENTIFIER` and `TABLE` out, takes `OPENJSON` and keeps the alias; the first goes
  once polyglot-sql places `IDENTIFIER`'s parts, the second once it resolves a table
  function (R26).
- `workaround::folded_keys` and `workaround::keys_a_side_lacks`: both walk the items of
  a `SELECT`'s `FROM` and joins (`sources`) with the keys of each join's `USING`, but
  the first finds the columns, apart from a key by case alone, to which polyglot-sql
  resolves it, the second a key that a side lacks; each goes with its own fault (R26).
- `assert_refused` and `assert_usage_error` of `tests/protocol/main.rs`: both assert a
  status of 2 and nothing on standard output, but the first a refusal's one line and the
  second clap's usage error of several; one function would need a flag.

## Not yet modeled

Each needs a fact that the concepts lack, and joins it, or becomes a derived term,
through the plan for routines (`decisions.md`, Q2 and Q6):

- *routine*, a stored procedure: its branches, and dynamic SQL;
- *temporary relation*, such as `#t` or `@t`: its lifetime;
- *table function*: its parameters;
- *scalar function*: what its body reads.
