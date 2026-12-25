# Concepts

The kernel of `static-sql-lineage`: the few concepts from which every other term, type
and command is defined. Each entry says what the concept means, what it is not, the
words it rejects, its home in the code, its operations, and scenarios with a verdict. A
scenario's identifier is carried by the test that checks it.

- A kernel concept holds a fact that no other concept holds. A derived term holds none:
  it is defined from the kernel, and overlap between derived terms is harmless.
- Every type in the code, a struct, an enum, a union, a trait or a type alias outside
  tests, wherever it is defined and whatever its visibility, belongs to one concept,
  whose `home` line or Home cell names it in backticks. The concept check,
  `tests/concepts.rs`, fails otherwise, on a home that names no type, and on a type's
  name defined twice.
- An entry's `operations` lists, one line each, the functions through which other
  modules should act on the concept, so that code elsewhere calls them and does not
  repeat them. An item opens with the function in backticks, `name` for a free
  function or `Type::name` for one that `Type` defines, visible outside its module and
  outside tests, then says in a few words what it does. The list is chosen, not
  complete. The concept check fails on an item that names no such function.
- A `home` line holds `none yet.` or names in backticks separated by commas, a Home
  cell nothing or such names, and an operations item one line. The concept check
  fails on any other shape.
- This file changes only through a plan whose section *Concepts* declares the change,
  approved by the owner. It is never edited to make a check pass. `AGENTS.md`, under
  Workflow, says which fillings of a home or an operations list need no declaration.
- Definitions are timeless. Where the code differs from one goes in
  `docs/differences.md`, not here.

Tiers: *kernel*; *part of* a kernel concept; *derived*; *context*, words of the SQL read
or of the interface, on which no answer depends.

## Scenarios

Unless a scenario says otherwise, it holds with:

- the dialect `snowflake`;
- one write, `create view t as <query>`, whose target is `t`;
- a catalog that declares each relation the query names, other than `t`, with the
  columns the query mentions, bare.

An accept scenario names every edge of the answer, and the gaps or the refusal it must
have. A reject scenario names an answer that must not be given.

## Relation

- tier: kernel
- means: a named set of rows with named columns that SQL names, because a query reads
  it or a write puts rows into it. Tables, views, materialized views, temporary tables
  and table variables are relations.
- identity: its name, as SQL text read under the request's dialect, completed by the
  request's default database and schema where it names fewer parts, then normalized by
  that dialect's rules for quoting and case. Two spellings that normalize alike name
  one relation, and an edge spells a relation, and each of its columns, as the catalog
  or the write that made it known does.
- part, column: a named column of a relation. Its name is SQL text, read and
  normalized as a part of a relation's name is. A column that a write defines is named
  as the write's query writes it, quoted where it was quoted.
- not: a CTE, a derived table or a subquery, which exist inside one write and are
  steps between the ends of an edge, never an end. Not a dbt node: which node a
  relation is stays the caller's question, since two nodes can name one relation. A
  column is not the label that an unaliased expression gets from the engine, and two
  names are never matched by folding case or stripping quotes outside the dialect's
  rules.
- avoid: object, dataset, node, model, source; view, for relations in general; field
  and attribute, for a column.
- home: `Name`, `RelationName`.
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
  - `Sql::name`: the name of an identifier parsed from a text, under the dialect that the text is read under.
  - `Sql::relation`: the relation that a table reference parsed from a text names, under its dialect and its defaults.
  - `Sql::one_name`: whether two identifiers parsed from a text are one name.
  - `Sql::names_cte`: whether a table reference names a CTE, a step, rather than a relation.
  - `of_one_part`: whether a table reference is a name of one part, as a CTE's is.
  - `reported`: the text by which the engine reports a table reference.
  - `listing`: names, or ends of names, as text separated by `, `.
  - `one_line`: a text, such as polyglot-sql's message in a refusal or a finding, on one line.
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

## Write

- tier: kernel
- means: one statement that puts rows into one relation, its *target*, from a query
  over relations, or changes or removes them: `CREATE VIEW` and `ALTER VIEW ... AS`,
  `CREATE TABLE ... AS SELECT`, `CREATE MATERIALIZED VIEW`, a dynamic table,
  `SELECT ... INTO`, `INSERT ... SELECT`, `UPDATE`, `DELETE`, `MERGE`, or a bare query
  given with the target it builds, as dbt-lsp-plus gives a compiled model.
- part, mode: a *replace* write makes its target exactly the query's rows, and the
  query's output columns become the target's columns. Each output column of a replace
  write is named by its query, and no two alike under the dialect, or the write is
  refused. A *contribute* write adds rows to a target that may have other writes, or
  changes values in it, and leaves its columns as they are; its output columns are
  mapped onto the target's by an `INSERT` column list, by position, by `SET`, or by
  `MERGE`'s clauses. A `DELETE` is a contribute write that removes rows.
- part, identity: the id that the caller gives it, unique in the request, which its
  answer echoes. A write read from a script is named by its place,
  `<path>:<line>:<column>`.
- part, location: where the write and each of its clauses start, its steps' clauses
  included; where each clause that the Answer entry's part clauses lists ends; and where
  each output column's expression starts and ends; an end being the place of its last
  character. Each is a place: a line and a column, both from 1, counted in characters,
  in the SQL text that holds them; the text between a start and its end is the write's
  own.
- part, step: a CTE, a derived table, a subquery or a branch of a set operation inside
  the write's query, with its kind, its name where it has one, as the write spells it,
  and its place. A step belongs to its write alone and is never a relation.
- not: the relation, which may have several writes or none. Not a statement that reads
  no relation: `INSERT ... VALUES`, `TRUNCATE`, or `CREATE TABLE` with a column list.
- avoid: query, which a write contains; statement, since most statements are not
  writes; model, view, producer, definition, transformation, job.
- home: `Write`, `Mode`, `Unread`, `UnreadReason`, `Holder`, `Key`, `Reach`, `Reaching`, `Routes`, `Read`, `ClauseUse`, `Piece`, `Columns`, `Reading`, `Words`, `Place`, `Location`, `Clause`, `Step`, `ScopeKind`, `ScopePath`, `Scoped`, `Sql`.
- operations:
  - `Write::of`: the write that a statement is, with its target, its mode, what it reads and the reach of its pieces, read without the catalog.
  - `Unread::of`: why a statement is not read, by its reason and its detail.
  - `Write::parsed`: the tree of a request's statement and its text as the engine reads it.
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
  - `Words::read`: the tokens of a text of SQL, each with its word in upper case and its depth of parentheses.
  - `Words::word`: the word of a token, none for a quoted name, a string or a place past the last.
  - `Words::before`: the word before a token, none for the first of a text.
  - `Words::depth`: the depth of a token outside its own parentheses.
  - `Words::follow`: whether the words from a token on are the given ones.
  - `Words::outside`: the first token outside parentheses whose word is one of the given ones.
  - `Words::kinds_outside`: the kinds of a text's tokens outside parentheses.
  - `Words::closing`: the token that closes a parenthesis.
  - `Words::span`: the offsets of the characters of some tokens.
  - `Words::at`: the first token at an offset or after it.
  - `first_at`: the same, among tokens that stand without their words.
  - `Write::text`: the text of a piece of a statement, its own or its tree generated under the dialect.
  - `Write::query`: the query that a piece's text holds, or its refusal.
  - `Piece::written`: the text and the tree by which a piece stands in its statement.
  - `Piece::steps`: the steps of a piece, each with its place in the statement.
  - `Piece::target_columns`: the target's columns onto which a contribute write's pieces map, or, the target unknown, those that they name.
  - `Write::relations`: the relations that a piece's query reads, as its text names them.
  - `Write::outputs`: the names of a piece's output columns, as its text names them, unknown, or its refusal.
  - `Reach::holders`: where each subquery of the write's query sits in the `SELECT` that holds it.
  - `Reach::keys`: the keys that the query's joins merge, `USING`'s or `NATURAL`'s, in each `SELECT`.
  - `Write::taken_by_star`: the listed columns of a write's target that a `*` takes from the one relation that its query reads.
  - `Sql::using`: the names of the keys that a join's `USING` lists.
  - `Sql::merge`: the columns that a join gives a `*`, its merged keys once, in the dialect's order.
  - `Sql::of_table`: the columns of a table that a query names, a CTE's or a relation's.
  - `Sql::of_star`: the columns that a `*` reads, of the source that its qualifier names or of all.
  - `Sql::less_and_renamed`: the columns of a `*` less those that it excludes, as it renames them.
  - `ScopeKind::held`: the scopes of one kind that a scope of the engine's holds.
  - `ScopePath::read`: the way to a scope, from the text in which the engine writes it.
  - `ScopePath::child`: the way to a scope that another holds.
  - `ScopePath::steps`: the scopes on the way to one, each with its kind and its index.
  - `ScopePath::subquery`: the outermost subquery on the way to a scope.
  - `ScopePath::holder`: the scope whose clause holds a subquery.
  - `ScopePath::holds`: whether a scope is another or holds it.
  - `Scoped::all`: every scope of a query, with its path and the name of the CTE or derived table that it is or is a branch of.
  - `Scoped::step_kind`: the kind of the step that a scope is, none for one that is no step.
  - `Scoped::first_name`: the offset of the first name that a scope's query writes.
  - `Reach::of`: where the clauses of one write's query reach.
  - `Reach::limited`: whether a query keeps some of its rows alone, by a limit, an offset, `FETCH` or `TOP`.
  - `Reach::ctes_read`: which CTEs of its outermost `WITH` a query reads, directly or through others.
  - `Reach::gated`: whether the rules take the engine's lineage of a query.
  - `Reach::references`: each reference of the engine's analysis with the output column that it reaches, and the gap of each use that cannot be placed.
  - `Reach::reads_all`: whether the rows of a scope are those of every output column.
  - `Reach::with_outputs`: the engine's lineage of each output column, through the query's steps, when the rules take it.
  - `Reach::by_order`: the scopes of a write's query whose `ORDER BY` decides which rows they keep.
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
  - `word`: the text of a token as a word of SQL, none for a quoted name or a string.
  - `Place::at`: the line and the column of an offset in a text of SQL.
  - `alias_of`: the identifier of a derived table's alias, a step's, told from an equal twin's by their order.
  - `first_name`: the offset of the first name that a query writes in its own scope.
  - `in_scope`: the nodes of an expression in its own scope.
  - `merged_into`: the table that a `MERGE` fills, past its alias.
  - `same`: whether two queries of the engine's scopes are one, by their names' places too.
  - `Step::of_scopes`: the steps of a query, from its scopes, each with its place and its columns.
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

## Edge

- tier: kernel
- means: `(parent relation, parent column) -> (child relation, child column)`, with a
  kind. The child is a write's target and one of its columns; the parent is a relation
  that the write reads, and one of its columns. A write gives at most one edge per pair
  of columns; when several kinds apply, the first of `copy`, `derive`, `rows` is kept. A
  contribute write's clauses reach the columns that it writes, but `DELETE`'s condition
  and `MERGE`'s `ON` reach every column of the target; a condition on the target's own
  row in `UPDATE`, `DELETE` or `MERGE` gives no edge (`decisions.md`, R13).
- part, kind, with examples:
  - `copy`: on every row, the child's value is the parent's, unchanged, perhaps
    renamed: a column selected or aliased, through `*`, CTEs and subqueries, in each
    branch of a `UNION`.
  - `derive`: the child's value is computed from the parent's: an operator, a cast,
    any function, `coalesce` and `CASE` included, an aggregate, a window function with
    its partition, order and frame, a path into a semi-structured value.
  - `rows`: the parent column decides which rows the child has, or how they group, and
    its value does not reach the child: `WHERE`, a join's condition, `GROUP BY` and
    `DISTINCT` towards the other columns, `HAVING`, `QUALIFY`, an `ORDER BY` that decides
    which rows are kept, under a limit or a `DISTINCT ON`, `IN` and `EXISTS`, a lateral
    table function's input.
- The whole catalogue of clauses and their kinds, with the reach of a clause inside a
  scalar subquery, is carried over from the proof of concept as tests, which are its
  home (`decisions.md`, R7).
- not: the dependency of one relation on another as a whole, which belongs to the
  graph and holds whether or not a column flows. A step is never an end; an edge's
  paths name the steps between its ends. No edge comes from a column read only by an
  `ORDER BY` that keeps every row, nor from a literal, `count(*)` or `current_date`, which
  have no parent column.
- avoid: link, flow, dependency, mapping.
- home: `Edge`, `End`, `Kind`, `Paths`.
- operations:
  - `Kind::of`: the kind of a projection's upstream reference.
  - `Kind::expressed`: the kind with which a step's own expression gives its column.
  - `Kind::sides`: the kinds of a merged key's two sides, by the kind of the join that merges it.
  - `Reach::end`: the end that the engine's names of a relation and of its column resolve to.
  - `End::of_columns`: the ends of a relation's columns, as a write's target gives them.
  - `Reach::end_of`: the end that a reference of the engine reads.
  - `Edge::of_reaching`: the edge that a reference makes to an output column that it reaches, or the gap that it leaves.
  - `Edge::of_analysis`: the edges and gaps of a write's projections and uses, from the engine's analysis.
  - `Edge::ordered`: a write's edges in protocol 1's order, one per pair of ends.
  - `End::key`: the spellings of an end's relation and of its column, by which ends are ordered.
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

## Answer

- tier: kernel
- means: what the tool says of one write: its edges, its gaps and its refusal.
- relates: every write has exactly one answer, which depends on the write, on the
  catalog when the write is read, and on the dialect. The same write read against
  another catalog has another answer (`answer.stale-shape`), so an answer is not a
  part of its write. The answer, in turn, changes the catalog for the writes after it.
- part, gap: a place where an edge may be missing, with its reason: a `*` whose
  columns are unknown (`wildcard`); a relation that the catalog does not know
  (`unknown_relation`); a reference that resolves to nothing known
  (`unresolved_reference`); two relations whose names differ only in case, which the
  engine cannot tell apart, so that the write is not traced (`ambiguous_relation`); a
  clause whose reach the analysis cannot place, or a function that gives rows and that
  the analysis does not follow (`unattributed_use`); an analysis that failed
  (`analysis_failed`). A gap names an unknown relation only where a list or a write could
  tell its columns.
- part, columns: the write's output columns, when all are known, so that "no
  upstream" is said of named columns; for a contribute write, the target's columns that
  the write reaches.
- part, clauses: for each clause of the write, as its location part places it, that
  holds a use from which the Edge entry gives `rows`, whatever kind its pair of columns
  keeps, the columns of relations that the clause reads, spelled as an edge's parents are.
  A use is held by the clause whose text holds it: an `IN`, `EXISTS`, `ANY` or `ALL` by
  the clause around it, its subquery's columns among those that this clause reads;
  `DISTINCT` by its `SELECT`; a join's condition by its `ON` or `USING`, a natural
  join's keys by the join; a pivot's grouping and a lateral table function's input by
  the `FROM` or the join that holds them; the second branch of `INTERSECT` or `EXCEPT`
  by that word's clause. A clause whose uses give no edge, as a condition on the
  target's own row (`decisions.md`, R13), is not listed. Edge and its kinds do not
  change.
- part, refusal: the write is not one query or statement that the tool reads, is a
  statement whose target is not the write's, has an output column that its query does
  not name, or two named alike, or is not valid against the catalog, such as a
  contribute write with more or fewer output columns than the target's columns it
  names. Nothing of it is traced.
- not: a claim that a column has no upstream, unless the answer has no gap and no
  refusal. Unknown is not none.
- avoid: result, report, output; response, which carries all the answers to one
  request.
- home: `Answer`, `Answered`, `Query`, `Steps`, `Gap`, `GapReason`, `Refusal`, `ClauseReads`, `Listed`.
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
  - `Answer::of`: the answer to one query against the catalog, or why its write is refused.
  - `Answer::refused`: the answer to a write that is refused.
  - `Answer::told`: the answer to a whole write, without the edges by which its pieces' clauses were merged.
  - `Answer::analyzed`: the engine's analysis of a piece, with the projection of each output column, or the gap of one that fails.
  - `Refusal::invalid`: the refusal of a query that the engine's check finds invalid.
  - `Answer::starred`: the relation that nobody describes from which a `*` takes the output columns that an answer leaves unknown.
  - `Answer::by_list`: the edges that the list of the target's columns tells, where a `*` over one relation that nobody describes leaves the output columns unknown.
  - `Answer::through`: the edges whose paths go through a column of a step.
  - `Answer::order`: for each output column of a piece, the place of the engine's projection that names it.
  - `Answer::merged`: a contribute write's edges, clauses and gaps from the answers to its queries.
  - `Answered::fmt`: the answer as `outline` prints it: a line of its columns, `-` for none, then a line for each step, each edge and each of its paths, each gap, and its refusal.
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

## Catalog

- tier: kernel
- means: what is known of relations' names and columns. There is one for all that is
  given together, a request or a command's scripts, and the order in which it is given
  changes nothing. A list gives a relation its columns: the request's declared relation, or,
  in a script, each `CREATE TABLE` with a column list, under the same rule (`decisions.md`,
  R15). A replace write defines its target by its output columns, in the place of the lists;
  one that is refused, that does not parse, or whose `*` leaves its output columns unknown,
  cannot tell them, and the lists count, or, without one, the target is unknown. Where two of
  those that count differ, the relation is unknown. A contribute write, refused or not,
  leaves its target as it was (`decisions.md`, R12), even one that does not parse, and so does
  a statement that is not a write.
- not: the warehouse: the tool never connects to one and never fetches a shape. Not the
  columns that a query happens to read, which say nothing of the columns a relation
  has.
- avoid: schema, which is also a part of a name; metadata, information schema, sources.
- home: `Catalog`, `Told`, `Known`.
- operations:
  - `Catalog::declare`: one declared relation, with a column and no column twice, beside an earlier one.
  - `Catalog::define`: a relation as all its replace writes define it together, unless one cannot tell its columns.
  - `Catalog::untold`: the relations that replace writes that do not parse define, whose columns their lists alone tell.
  - `Catalog::get`: a relation as the catalog knows it, with its columns.
  - `Catalog::named`: a relation as the last statement that counts spells it, with the columns that these statements name, whether they agree or not.
  - `Known::schema`: what the engine is told of the known relations that a write reads.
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

## Dialect

- tier: kernel
- means: the grammar, and the rules for quoting and case, under which every name and
  every write of one request is read. One per request, and one of the build's. T-SQL's
  rule for case is that of SQL Server's default collation: a name ignores case, whether
  it is delimited or not; a database with another collation is not modeled. Redshift's,
  with `enable_case_sensitive_identifier` off as by default, and Databricks's are as
  T-SQL's; a Redshift database with that setting on is not modeled. PostgreSQL's
  lowers a name unless it is quoted, and a quoted name is exact.
- not: the engine that parses it, polyglot-sql, which can be replaced behind the
  protocol. Not the warehouse product.
- avoid: flavour, engine, adapter, database.
- home: `Dialect`, `Rules`, `Defaults`, `Grammar`.
- operations:
  - `Dialect::built`: the dialects that the build includes.
  - `Dialect::name`: the dialect's name, as `--describe` spells it.
  - `Dialect::named`: a dialect of the build by its name.
  - `Dialect::name_spelled`: reads one identifier, alone, as SQL text under the dialect.
  - `Dialect::name_of`: the name of an identifier parsed from a write's SQL, as it spells it.
  - `Dialect::name_of_pivot_value`: the name that a value of a pivot's `IN` gives the pivot's column, as Snowflake names it.
  - `Dialect::relation_spelled`: reads a bare name of one to three parts, completed by the defaults.
  - `Dialect::relation_of`: the name of a table reference parsed from a write's SQL.
  - `Defaults::read`: reads the request's defaults into the names that complete a name.
  - `Defaults::given`: the defaults that a command gives, a database without a schema taking the dialect's usual one.
  - `Dialect::polyglot`: the dialect as polyglot-sql names it.
  - `Grammar::tokens`: polyglot-sql's tokens of a text under the dialect.
  - `Grammar::scope`: polyglot-sql's root scope of a query, built under the dialect.
  - `Dialect::strategy`: the rule by which the dialect normalizes a name for comparison.
  - `Grammar::normalized`: the form of an identifier's name by that rule.
  - `Grammar::parse`: polyglot-sql's tree of a text, one statement.
  - `Grammar::prepared`: the scopes of a query prepared as the engine prepares it for its lineage.
  - `unwrapped`: a set operation without the parentheses of its branches.
  - `Grammar::query`: the query that a text holds, the outermost one where it is parenthesized.
  - `Grammar::checked`: what the engine's check of a query against its relations' columns says of it.
  - `Grammar::analyzed`: the engine's analysis of a query against its relations' columns.
  - `Grammar::mapped`: the relations' columns in the form that the engine gives a lineage against.
  - `Grammar::parts`: the two sides of the last dot of a name.
  - `Grammar::generated`: the text that polyglot-sql writes for a tree.
  - `Grammar::polyglot_text`: the text that polyglot-sql reads for a piece's, lowered whole where the dialect ignores case.
  - `Dialect::default_schema`: the schema of a database given without one.
  - `Dialect::after_use`: the defaults after a `USE`.
  - `Dialect::keys_first`: whether a `*` over `USING` or `NATURAL` lists the merged keys first.
  - `Dialect::batches`: whether a script holds batches, and statements that need no `;` between them.
  - `Dialect::pivots`: whether the columns of a pivot and of an unpivot are told.
  - `Dialect::minus`: `MINUS`, where the dialect's documentation gives it as `EXCEPT`, else none.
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

## Derived terms

| Term | Defined as | Home |
|---|---|---|
| base relation | a relation that no write of the request has as its target; its columns come from the catalog. Avoid: source | |
| lineage | the edges of all the answers to one request; where several writes give one pair of columns, the first of `copy`, `derive`, `rows` (`decisions.md`, R12) | `Lineage`, `Filling`, `Joined`, `Hides`, `Origin`, `Walk`, `Way`, `Gathered`, `Hiding`, `Start`, `Followed` |
| path | the columns of steps through which an edge's parent reaches its child, in order, each with the kind of that hop; an edge may have several | `Hop` |
| graph | the relations and the writes between them: a write links its target to each relation its query reads | `Graph`, `Search` |
| trace | a column's edges upstream, followed through earlier writes to base relations | |
| uses | a column's edges downstream | |
| migration order | an order of the writes in which each comes after every write of each relation that it reads, other than its own target, and a contribute write after the replace writes of its target; among the strongly connected components of these dependencies whose dependencies are all ordered, the one with the earliest write in reading order comes next, its writes in reading order; a component of more than one write is a cycle, reported with its writes and the relations that they write, and a relation with more than one replace write is reported with those writes | |
| outline | a short form of one write's answer, with its locations, text or JSON | |

The derived term *migration order*:

- operations:
  - `graph_and_catalog`: the graph of scripts, and the catalog that their declarations give.
  - `Graph::dependencies`: the writes on which each write depends.
  - `Graph::readers`: the writes that read what each write fills, itself among them where it reads its target.
  - `Graph::order`: the migration order by those dependencies, each cycle's writes together.
  - `Graph::waves`: that order cut into runs of writes of which none depends on another before it, each answered in parallel.
  - `Graph::cycles`: the cycles of that order, each with its writes and their targets.
  - `Graph::replaced_twice`: the relations with more than one replace write.
  - `Search::cycles`: the components of nodes that are cycles, of writes or of columns.
  - `Graph::replacing`: the replace writes of each relation, in the order in which they are given.
  - `Graph::drawing`: `graph`'s text drawn, each write that reads relations an arrow from each to its target, labeled with its id, each other line a note.

The derived term *lineage*:

- operations:
  - `Lineage::join`: an edge of a write joined to the lineage, one kept for each pair of columns, of the first kind, with every write that gives it.
  - `Lineage::hide`: what may hide an edge, kept with the walks that it bears on.
  - `Lineage::joins`: whether a column is an end of an edge.
  - `Lineage::walk`: the walk from a column, or from a column of a step, with what may hide an edge of it.
  - `Lineage::whole`: the walk from every child of the lineage's edges, upstream, with all that may hide an edge.
  - `Way::of`: the columns that a walk meets, their relations, and the write of the step that it is from.
  - `Way::meets`: whether a walk meets a write.
  - `Way::hidden_by`: whether a thing may hide an edge of a walk.
  - `Joined::ends`: an edge's ends, the one that a walk comes from first.
  - `Gathered::lineage`: the lineage of the answers to writes, with their gaps, their refusals and what the scripts leave out.
  - `Hiding::of_findings`: what the scripts' findings may hide.
  - `Gathered::origin`: where a walk begins, or why it does not.
  - `Gathered::knows`: whether a declaration or an answer's output names a column.
  - `Gathered::through`: the edges of a write whose paths have a hop at a step's column, from which a walk goes on.
  - `Gathered::no_hop`: why no path of a write has a hop at a step's column: the write refused, no such step, paths unknown, or none through it.
  - `Start::write`: the write that an argument names before its last `/`.
  - `Followed::refused`: whether a walk lists a refusal, a write's or a script's.
  - `Followed::found`: the findings of one kind that a walk's JSON gives.
  - `Followed::drawing`: a walk's text drawn, each edge an arrow between its ends' nodes, marked by its kind, each other line a note.

## Context

| Term | Defined as | Home |
|---|---|---|
| view, materialized view, dynamic table, table made by `CREATE TABLE ... AS` | a relation with one replace write; the kind of object is a label from its statement | |
| request | one JSON document on standard input: a protocol number, the dialect, a default database and schema, the catalog, and the writes, in any order | `Request`, `Asked`, `Declared`, `Given` |
| response | one answer per write of the request, on standard output | `Response` |
| protocol | the number of the request's and response's format; either side refuses another | `Protocol` |
| describe | what the build is: its version, protocols, engine and dialects | `Description`, `Engine` |
| script | a file of SQL statements read in order, as a person or a tool wrote it; what a reader finds in it: writes, statements skipped, statements refused, each with its place | `Script`, `Scripted`, `FileText`, `Position`, `Finding`, `Skipped` |
| command | `graph`, `trace`, `uses`, `outline` or `lineage`, as the command line names it, with its dialect, its defaults and its paths | `Command`, `Verb`, `Cli`, `Options`, `Argument`, `Format`, `Printed`, `Drawing`, `Marks` |

The context term *request*:

- operations:
  - `Protocol::of`: the protocol of a request, one that this build reads, or why it is refused.
  - `Declared::catalog`: the catalog that the request declares.
  - `Asked::read`: a write as the request gives it, read before it is answered, or why it is not read, and whether it hides its target's columns.

The context term *script*:

- operations:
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
  - `Script::dynamic`: whether an `EXEC` runs dynamic SQL.
  - `Script::run`: the statement that `sp_executesql` runs, where a string gives it.
  - `Script::declares`: whether a `CREATE TABLE` without a query gives its relation a list of columns.
  - `Script::declared`: the relation that such a statement declares, and its columns.
  - `Skipped::add`: the statements skipped in one script counted with those of the others.
  - `Skipped::told_in`: a command's JSON with what the statements skipped give it, their number and each keyword's.
  - `Skipped::lines`: what they give a command's text, with the line on queries without a target.

The context term *command*:

- operations:
  - `Cli::given`: the command line that the program is given, or the end of the process where it is misused.
  - `Cli::log`: the log asked for, by `-v` or by a variable.
  - `Command::scripts`: the scripts of a command's paths, read in parallel, in their order.
  - `Command::files`: the files that a path names, a directory's sorted.
  - `Command::entries`: the paths that a directory holds, a link to a directory being none.
  - `Format::comma_separated`: the items of a command's JSON as CSV, a line of headings, then a record per item.
  - `Format::marks`: the syntax of a format that draws, none for one that does not: the one place that says which formats draw.
  - `Printed::printed`: what a command finds in a format: its drawing, its lines, or its JSON as the format renders it.
  - `Drawing::node`: the node of a relation's column, in its relation's cluster, or of a relation, by the names' equality under the dialect, added at its first appearance.
  - `Drawing::arrow`: an arrow between two nodes, the parent's added before the child's.
  - `Drawing::note`: a note that holds one line of a command's text as it prints it.
  - `Drawing::printed`: a drawing spelled with a format's marks, in the order and the numbering of `docs/protocol.md`.
  - `Marks::escaped`: a label with each character that its format reads written as the format's code for it, one character at a time.
  - `Command::graph`: what `graph` prints, each write's reads spelled as their last replace writes spell them, else as their last declarations do, else as the write names them.
  - `Command::no_write`: why no write has an id that `outline` is given: the statement at that place refused, as `graph` prints its finding, else no script has that write.
  - `Command::in_file`: a write's answer and its location part's clauses, with each place in the script's file, the steps', the clauses' and the expressions'.

## Kept apart

Look-alike types or functions that stay apart, because they belong to different
concepts or change for independent reasons, one line each: `<one>` and `<other>`:
why. Only the owner adds a line, through a plan.

- `Lineage::join` and `Edge::ordered`: both keep one edge per pair of ends, of the first
  kind, but the lineage's rule (R12) spans writes and keeps each edge's write ids, where
  a write's edges are ordered by their child's place.
- `filters` and `workaround::filtering_kind`: both know that the second branch of an
  `INTERSECT` or `EXCEPT` decides rows, but read two structures of the engine, the scope
  path and the lineage's `set_branch`.
- `Followed::json` and the serialization of `Gap` and `Finding`: a walk lists a gap with
  its write and without its detail, and a refusal or a finding not read by its place and
  detail, as `docs/protocol.md` gives.
- The `refused:` lines of `Followed::lines`, `Answered::fmt` and `Finding::fmt`: a met
  write's refusal, one write's refusal with its detail, and a refused statement by its
  place; three facts, one word.
- The `cycle:` lines of `Followed::lines` and `Finding::fmt`: columns that reach each
  other, and writes that depend on each other.
- `CUTS` in `src/write/script.rs`, `WRITES` in `src/write/mod.rs`, `CLAUSES` in
  `src/write/location.rs`, and `HELD` in `src/engine/workaround.rs`: where a T-SQL window may
  end, whether a refused statement was a write, where a clause starts, and whether a
  parenthesized branch of a set operation means the same without its parentheses.
- The column lists of `Write::read` and of a declaration in `Script::declared`: one field
  of the engine, two facts, a write's renamed outputs and a relation's columns.
- `Script::dynamic`'s `dbo` and `Dialect::default_schema`'s: the schema under which SSMS
  calls `sp_executesql`, and the schema of a database given without one.
- `tests/protocol/main.rs`'s `outline`, the `Display` of `Edge` and `Gap`, and
  `Answered::fmt`: the tests take their expectations from the protocol, and cannot link
  the binary.
- `tests/concepts.rs`'s `repository` and `Command::files`'s walk of a directory: a test's
  reading of `src/`, and a command's reading of scripts with its rule for links.
- `Gap`'s column and `Way::hidden_by`'s reading of it: the gap keeps the spelling, by
  which protocol 1 orders and deduplicates gaps; the walk reads it back as a name.
- The two `Catalog::get(...).map(...)` of `src/write/mod.rs` and
  `src/syncs/write_is_answered.rs`: one call
  each, shorter than a function.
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
- `Lineage::whole` and `Lineage::walk`: both pair each gap and refusal with its
  write's id, by two rules of selection: `whole` takes every answer's, `walk` those
  of the writes that a walk meets, on the columns that it follows.
- `tests/protocol/commands.rs`'s `items` and `Format::rendered`: the tests take a
  command's items from the protocol, and cannot link the binary.
- `tests/protocol/main.rs`'s `describe_names_the_build` and `Description::of_build`: the
  test reads the engine's entry of `Cargo.lock` itself, as the protocol asks of
  `--describe`, and cannot link the binary.
- `workaround::folded_keys` and `workaround::keys_a_side_lacks`: both walk the items of
  a `SELECT`'s `FROM` and joins (`sources`) with the keys of each join's `USING`, but
  the first finds the columns, apart from a key by case alone, to which polyglot-sql
  resolves it, the second a key that a side lacks; each goes with its own fault (R26).
- `assert_refused` and `assert_usage_error` of `tests/protocol/main.rs`: both assert a
  status of 2 and nothing on standard output, but the first a refusal's one line and the
  second clap's usage error of several; one function would need a flag.

## Not yet modeled

Each needs a fact that the kernel lacks, and joins it, or becomes a derived term,
through the plan for routines (`decisions.md`, Q2 and Q6):

- *routine*, a stored procedure: its branches, and dynamic SQL;
- *temporary relation*, such as `#t` or `@t`: its lifetime;
- *table function*: its parameters;
- *scalar function*: what its body reads.
