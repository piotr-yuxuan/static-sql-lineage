# The concepts, for whoever changes the code

Each concept has a folder of `src/`, and the entry in that folder, `CONCEPT.md`, alone defines it. This page holds what
an entry has no place for. [How the concepts fit together](../explanation/how-the-concepts-fit.md) says why there are
five of them.

| Line | What it lists |
|---|---|
| `home`, or a Home cell | the types that serve a concept or a term. Every type outside tests has one home, and one name |
| `operations` | the functions through which other modules act on the concept, so that code elsewhere calls them and does not repeat them, and the methods with one caller that R28 of [the decisions](../decisions.md) allows. The comment of each, in the code, says what it does |
| `accept`, `reject` | a scenario with its verdict. The test that checks it carries its identifier; nothing checks that each has one |

The concept check, `tests/concepts.rs`, holds the homes and the operations to the code.
[Where the tool differs from its definitions](differences.md) lists where the code differs from an entry.

## Scenarios

Unless a scenario says otherwise, it holds with:

- the dialect `snowflake`;
- one write, `create view t as <query>`, whose target is `t`;
- a catalog that declares each relation the query names, other than `t`, with the
  columns the query mentions, bare.

An accept scenario names every edge of the answer, and the gaps or the refusal it must
have. A reject scenario names an answer that must not be given.

## Dialect

Its entry, in [`src/dialect/`](../../src/dialect/), also says what a relation and a column
are, and when two spellings are one name.

- home: `Dialect`, `Rules`, `Case`, `Defaults`.
- operations: `Dialect::built`, `Dialect::name`, `Dialect::named`, `Dialect::name_spelled`, `Dialect::name_of`, `Dialect::name_of_pivot_value`, `Dialect::relation_spelled`, `Dialect::relation_of`, `Defaults::read`, `Defaults::given`, `Dialect::polyglot`, `Dialect::normalized`, `Dialect::default_schema`, `Dialect::after_use`, `Dialect::keys_first`, `Dialect::batches`, `Dialect::tells_pivot_order`, `Dialect::gives_several`, `Dialect::returned_aliases`, `Dialect::writes_through_queries`, `Dialect::minus`.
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

Its entry is in [`src/catalog/`](../../src/catalog/).

- home: `Catalog`, `Told`.
- operations: `Catalog::declare`, `Catalog::define`, `Catalog::record_refused`, `Catalog::get`, `Catalog::named_by_any`, `Catalog::alone`.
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

Its entry, in [`src/write/`](../../src/write/), also says what a script, a target, a mode,
a step and a place are, and in which order writes are told.

- home: `Write`, `Graph`, `Clause`, `Location`, `Mode`, `Unread`, `UnreadReason`, `Piece`, `Step`, `Place`, `Columns`, `Reading`, `Position`, `Scripted`, `Finding`, `Skipped`, `FileText`, `Script`, `Nesting`, `First`, `Held`, `Joining`, `Alias`, `Unpivoted`.
- operations: `Write::of`, `Unread::of`, `Write::parsed`, `Write::may_read`, `Reading::called`, `Reading::compared`, `Reading::conflict`, `Reading::finding`, `Reading::fills`, `Reading::returned`, `Reading::through`, `Reading::derived`, `Reading::returning`, `Finding::put_out`, `Reading::target`, `Reading::of_view`, `Reading::of_table`, `Reading::of_insert`, `Reading::of_update`, `Reading::of_delete`, `Reading::of_merge`, `Reading::of_query`, `Reading::deciding`, `Reading::altered`, `Reading::set`, `Reading::action`, `Columns::of_target`, `Graph::met`, `Write::pieces`, `Write::read`, `Write::takes_by_position`, `Write::each_named`, `Write::mode_by_words`, `Write::target_by_words`, `Write::replaces_by_words`, `Piece::target_columns`, `Piece::names_all`, `Write::taken_by_star`, `Place::at`, `Nesting::queries`, `Nesting::hold`, `Nesting::numbered_from`, `Nesting::doubt`, `Nesting::apart`, `Nesting::starring`, `Nesting::unsaid`, `Nesting::select`, `Nesting::set`, `Nesting::values`, `Nesting::whole`, `Nesting::source`, `Nesting::source_of_query`, `Nesting::unread`, `Nesting::derived`, `Nesting::aliased`, `Nesting::function`, `Nesting::reads`, `Nesting::moved`, `Nesting::inner`, `Nesting::pivoted`, `Nesting::pivoting`, `Nesting::spread`, `Nesting::grouping`, `Nesting::listed_values`, `Nesting::combined`, `Nesting::gathered`, `Nesting::unpivoted`, `Nesting::given`, `Nesting::chosen_names`, `Unpivoted::cell`, `Joining::keys`, `Joining::side`, `Joining::common`, `Joining::merge`, `From::starred_of`, `Step::of_queries`, `Step::is`, `Step::opens`, `Clause::holds`, `Location::of`, `Location::bounds`, `Location::opened`, `Location::opens`, `Location::join`, `Location::closer`, `Location::outermost`, `Location::onwards`, `Location::by_head`, `Location::by_join`, `Location::expressions`, `Location::expression`, `Location::select_list`, `Location::clause`, `Location::opening`, `Graph::dependencies`, `Graph::readers`, `Graph::order`, `Graph::waves`, `Graph::cycles`, `Graph::replaced_twice`, `Graph::layers`, `Graph::keep`, `Graph::around`, `Graph::by_id`, `Graph::alone`, `Graph::replacing`, `Position::start`, `Position::at`, `Position::run`, `Position::stopped`, `FileText::read`, `FileText::decoded`, `FileText::opens_line`, `FileText::opens_statement`, `FileText::separates`, `FileText::batches`, `FileText::routine`, `FileText::ends`, `FileText::statement`, `FileText::stop`, `FileText::runs_out`, `Script::batch`, `Script::execute`, `Script::beside`, `Script::declare`, `Script::after_use`, `Script::dynamic`, `Script::run`, `Script::declares`, `Script::declared`, `Skipped::add`, `Skipped::total`, `Skipped::counts`, `Skipped::queries`.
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

Its entry, in [`src/answer/`](../../src/answer/), also says what an edge, its kinds, its
paths, a gap and a refusal are. The whole catalogue of clauses and their kinds, with the
reach of a clause inside a scalar subquery, is carried over from the proof of concept as
tests, which are its home (`decisions.md`, R7).

- home: `Answer`, `Kind`, `Edge`, `Paths`, `Hop`, `ClauseReads`, `ClauseAt`, `Gap`, `GapReason`, `Refusal`, `Uses`, `Use`, `Used`, `Missed`, `Deciding`, `Ways`, `Standing`, `Stop`, `Leading`, `Standings`, `Reached`, `Question`.
- operations: `Uses::every`, `Uses::listed_by_place`, `Uses::origin`, `Uses::paired_by_place`, `Uses::read_edgeless`, `Uses::whole`, `Uses::keys_apart`, `Uses::stars`, `Uses::read_star_changes`, `Uses::mentions`, `Uses::parts`, `Edge::ordered`, `Answer::of`, `Question::unread`, `Question::starred`, `Question::nameless`, `Question::edges`, `Question::clauses`, `Question::own`, `Kind::of_sides`, `Kind::bears_value`, `Uses::of`, `Uses::met`, `Uses::values`, `Uses::branches`, `Uses::given`, `Uses::read`, `Uses::computed`, `Uses::within`, `Uses::worded`, `Uses::bound`, `Uses::window`, `Uses::window_keys`, `Uses::keys_of`, `Uses::ordering`, `Uses::orders`, `Uses::coming`, `Uses::heed`, `Uses::tail`, `Uses::decided`, `Use::after`, `Uses::untold`, `Uses::deciding`, `Uses::clauses`, `Uses::joined`, `Uses::arguments`, `Uses::compared`, `Uses::sources`, `Uses::grouped`, `Uses::listed`, `Uses::aggregates`, `Uses::placed`, `Uses::unplaced`, `Missed::starred`, `Ways::reached`, `Ways::by_rows`, `Ways::paths`, `Ways::standings`, `Standings::stop`, `Standings::leading`, `Standings::ahead`, `Standings::list`, `Ways::path`, `Ways::clauses`, `Ways::clause`, `Answer::refused`, `Answer::starred`, `Answer::by_list`, `Answer::through`, `Answer::unrouted`, `Answer::merged`.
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
  `s.x -> t.k`, `rows`, since the order of `x` may decide which rows are kept: `select k from d
  limit 3`, `select k from d union all select k from u limit 3`, `(select k from d) limit 3` and,
  in `duckdb`, `select distinct on (k) k from d`, where `d` is `(select k from s order by x) d`;
  and `select k, row_number() over () as n from d`, in `duckdb`, has `s.x -> t.n`, `derive`, since
  that order numbers the rows. No gap.
- accept `answer.order-read-whole`: for the same `d`, `select k from d`, and `select k,
  row_number() over w as n from d window w as (order by k)`: no gap, and no edge from `s.x`.
- accept `edge.own-row`: catalog `t` with `a`; write `update t set a = a + 1`: the edge
  `t.a -> t.a`, `derive`; no gap.
- accept `edge.when-reaches-its-action`: write `merge into t using s on t.k = s.k when matched
  and s.f > 0 then update set a = s.x when not matched and s.g > 0 then insert (b) values
  (s.y)`: `s.f` gives `rows` to `t.a` alone, `s.g` to `t.b` alone, `s.k` to each column of `t`.
- accept `edge.key-decides-rows`: dialect `postgresql`; write `insert into t (k, a) select k, a from s
  on conflict (k) do nothing`: `s.k -> t.k` and `s.a -> t.a`, `copy`; `s.k -> t.a`, `rows`, since a
  row whose key is there already does not come in; with `do update set b = excluded.a`, also
  `s.a -> t.b`, `copy`, and `s.k -> t.b`, `rows`. No gap.
- accept `answer.key-not-named`: dialect `duckdb`; write `insert or replace into t (k, a) select k, a
  from s`: `s.k -> t.k` and `s.a -> t.a`, `copy`, and an `analysis_failed` gap, since the statement
  does not say by which columns it finds the rows that it replaces.
- accept `edge.second-branch-decides-rows`: query `select a, b from s except select k, x from u`,
  and with `intersect`: `s.a -> t.a` and `s.b -> t.b`, `copy`; `u.k` and `u.x` to `t.a` and to
  `t.b`, and `s.a -> t.b` and `s.b -> t.a`, `rows`, since whole rows are compared; no gap.
- accept `edge.union-compares-rows`: query `select a, b from s union select k, x from u`: `s.a` and
  `u.k` to `t.a`, `s.b` and `u.x` to `t.b`, `copy`; each of the four to the other column, `rows`, as
  under a `distinct`; and `select count(*) as n from (select a from s union select k from u) d`:
  `s.a` and `u.k` to `t.n`, `rows`. No gap.
- reject `edge.union-all-compares-rows`: for these with `union all`, any edge of `rows`.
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

Its entry, in [`src/lineage/`](../../src/lineage/), also says what a trace, the uses of a
column and a walk are.

- home: `Lineage`, `Filling`, `Joined`, `Hides`, `Origin`, `Walk`, `Further`, `Unused`, `Way`.
- operations: `Lineage::mention`, `Lineage::mentioned`, `Lineage::needing`, `Lineage::read`, `Lineage::unused`, `Lineage::away`, `Lineage::leading`, `Lineage::join`, `Lineage::hide`, `Lineage::joins`, `Lineage::walk`, `Lineage::begun`, `Lineage::hiding_of`, `Walk::up_to`, `Lineage::whole`, `Way::of`, `Way::meets`, `Way::hidden_by`, `Joined::ends`, `Joined::relations`.

## What ties the concepts

In [`src/syncs/`](../../src/syncs/), a file for each tie: a script is read, a write is
answered, a column is followed. Each calls what the concepts decide, and hands what one
gives to the next.

- home: `Given`, `Gathered`, `Hiding`, `Start`, `Answered`, `Listed`, `Fields`.
- operations: `Gathered::fillings`, `Answered::given`, `Answered::all`, `Answered::of`, `Answered::whole`, `Answered::merged`, `Answered::of_piece`, `Answered::by_list`, `Answered::unread`, `Answered::logged`, `Answered::place_in`, `graph_and_catalog`, `Gathered::lineage`, `Hiding::of_findings`, `Gathered::origin`, `Gathered::knows`, `Gathered::through`, `Gathered::unknown`, `Gathered::untold`, `Gathered::no_hop`, `Gathered::columns`, `Gathered::filling`, `Gathered::doubted`, `Gathered::named_steps`, `Gathered::sure`, `Start::read`, `Start::relation`, `Start::step`, `Start::column`, `Start::write`.

## Names and other shared values

In [`src/shared/`](../../src/shared/): what every concept may use, and which decides nothing
that one of them decides.

- home: `Name`, `End`, `RelationName`, `Search`.
- operations: `Name::of`, `Name::ilike`, `RelationName::of`, `RelationName::parts`, `listing`, `briefly`, `grouped`, `one_line`, `End::of_columns`, `End::key`, `Search::cycles`.

## The engine

In [`src/engine/`](../../src/engine/): every text that polyglot-sql's parser is given, the words of a text of SQL, and
what a query of its tree is made of. Write and Answer read that tree too, each for what it decides.
`Grammar` is what reads SQL by one product's rules, which Dialect alone implements;
`Known` is what tells a relation's columns, which Catalog implements.

- home: `Grammar`, `Known`, `StepKind`, `Ancestry`, `ClauseHead`, `QueryClause`, `Sql`, `Words`, `Queries`, `Queried`, `Body`, `Operation`, `Tail`, `From`, `Source`, `Origins`, `Heading`, `Condition`, `Paired`, `Unmatched`, `Shown`, `Seen`, `Output`, `Value`, `Stand`, `Named`, `Chosen`, `Worded`.
- operations: `Sql::name`, `Sql::relation`, `Words::read`, `Words::word`, `Words::before`, `Words::preceding`, `Words::depth`, `Words::follow`, `Words::outside`, `Words::among`, `Words::kinds_outside`, `Words::start`, `Words::closing`, `Words::inside`, `Words::at`, `first_at`, `covered`, `word`, `Grammar::tokens`, `Grammar::parse`, `Grammar::parse_tokens`, `Grammar::parts`, `Grammar::name_kept`, `Grammar::name_said`, `parts_of`, `Grammar::generated`, `literal`, `Dialect::alias_in_pivot`, `Dialect::text_of_pivoted`, `Sql::names`, `Sql::reserved`, `Sql::word`, `Sql::parts_spelled`, `Sql::name_alone`, `Sql::identifies`, `Sql::chosen`, `Sql::arguments`, `Sql::giving_rows`, `Sql::repeats_rows`, `Sql::spreads`, `Sql::repeated`, `Sql::place`, `Sql::path`, `Sql::parts`, `Sql::called`, `Queries::seen_at`, `Queries::qualifying`, `Queries::starred`, `Queries::stars`, `Queries::excepts`, `Output::restarred`, `Queries::named`, `Queries::qualified`, `Queries::around`, `Queries::holds`, `Queries::may_read_unknown`, `Queries::at_place`, `Queries::shown`, `Queries::untold`, `Queries::outside`, `Queries::is`, `Queries::pivoted`, `Queries::columns_named`, `Queries::standing`, `Queries::collects`, `Stand::first`, `Stand::of`, `Stand::in_item`, `Condition::stand`, `Source::of`, `Source::shown`, `Output::called`, `Output::renamed`, `Queries::tails`, `Queries::gives_rows`, `Queries::accounted_for`, `Queries::relations`, `Queries::with`, `Operation::of`, `Tail::of_select`, `Seen::among`, `Seen::place`, `Shown::sides`, `Unmatched::of`, `Heading::named`, `Heading::kept`, `Heading::moved`, `Heading::all_placed`, `Heading::in_place`, `Output::beside`, `Output::paired`.

## How a caller speaks to the tool

The words of the interface, on which no answer depends; [the command line](commands.md) and
[the protocol](protocol.md) say how each is written.

| Term | Defined as | Home |
|---|---|---|
| request | one JSON document on standard input: a protocol number, the dialect, a default database and schema, the catalog, and the writes, in any order | `Request`, `Asked`, `Declared` |
| response | one answer per write of the request, on standard output | `Response` |
| protocol | the number of the request's and response's format; either side refuses another | `Protocol` |
| command | `graph`, `trace`, `uses`, `unused` or `lineage`, as the command line names it, with its dialect, its defaults and its paths | `Command`, `Verb`, `Cli`, `Options`, `Kept`, `Argument`, `Followed`, `Met`, `Sorted`, `Ordered`, `Idle` |
| format | how a command prints what it finds: as text, its parts cut to 4,000 characters, as JSON, or drawn in Mermaid | `Format`, `Printed`, `Part`, `Line`, `Drawing` |
| short name | the fewest last parts of a relation's name with which no other relation of the scripts ends, each without its quotes where the dialect reads the same name so | `Names` |
| graph | the relations and the writes between them: a write links its target to each relation that its query reads | |
| base relation | a relation that no write of those given together has as its target; its columns come from the lists | |

- operations: `Followed::found`, `Sorted::of`, `Sorted::some`, `Sorted::bears`, `Followed::followed`, `Followed::opened`, `Followed::opening`, `Followed::failing`, `Followed::sure`, `Followed::unneeded`, `Followed::breaking`, `Followed::needed_in`, `Followed::edgeless`, `Idle::listed`, `Followed::pairs`, `Followed::copied`, `Followed::derived`, `Followed::rows`, `Followed::listed`, `Followed::behind`, `Followed::all_behind`, `Followed::further`, `Followed::every`, `Followed::whole`, `Followed::ended`, `Followed::described`, `Followed::unsourced`, `Followed::unfed`, `Followed::steps`, `Followed::apart`, `Followed::hidden`, `Followed::gaps`, `Followed::gapping`, `Followed::called`, `Followed::gapped`, `Followed::hiding_json`, `Followed::drawing`, `Ordered::line`, `Ordered::layers`, `Ordered::emptied`, `Ordered::beside`, `Ordered::found`, `Names::plain`, `Names::short`, `Names::shortened`, `Names::end`, `Names::alike`, `Names::told_apart`, `Names::unread`, `Names::meant`, `Names::named`, `Protocol::of`, `Declared::catalog`, `Asked::read`, `Cli::given`, `Kept::from`, `Command::kept`, `Command::scripts`, `Command::files`, `Command::entries`, `Printed::printed`, `Part::fitted`, `Part::cut`, `Part::of_skipped`, `with_skipped`, `advice`, `Line::of_finding`, `Line::with`, `Line::under`, `Line::text`, `Part::size`, `Line::aside`, `Line::cut`, `Drawing::node`, `Drawing::arrow`, `Drawing::note`, `Drawing::notes`, `Drawing::printed`, `Drawing::escaped`, `Command::spell`, `Command::walked`.

## Kept apart

Look-alike types or functions that stay apart, because they belong to different
concepts or change for independent reasons, one line each: `<one>` and `<other>`:
why. Only the owner adds a line, through a plan.

- `Lineage::join` and `Edge::ordered`: both keep one edge per pair of ends, of the first
  kind, but the lineage's rule (R12) spans writes and keeps each edge's write ids, where
  a write's edges are ordered by their child's place.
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
- The patterns of a query in `Write::read` and `Write::query`: one pattern each, where a
  shared test would add a guard to each; the statement's takes a parenthesized query
  whole.
- The catalogs of `case` and `merge` in `tests/protocol/cases.rs`, each built from
  `RELATIONS`: one line each, shorter than a function.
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
