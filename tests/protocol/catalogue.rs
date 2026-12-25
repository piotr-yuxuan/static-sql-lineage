// SPDX-License-Identifier: EUPL-1.2
//! The clauses of the proof of concept's catalogue that its Snowflake cases leave out, as
//! the Answer entry gives them: uses in subqueries, filtering branches, keys that a join
//! merges, an aggregate's order; and the gaps or refusals of the clauses that polyglot does
//! not trace. The catalogue is not tracked here (`docs/decisions.md`, *Provenance*).

use serde_json::json;

use super::{answered, lacks, outline, request_in, respond, trace, trace_in, traces, traces_in};

/// The relations that the joins of these tests merge on `k`.
const KEYED: &[(&str, &[&str])] = &[("s", &["k", "a"]), ("u", &["k", "c"])];

/// The answer to `select k, a, c from s <join> join u using (k)`.
fn using(join: &str) -> Vec<String> {
    trace(KEYED, &format!("select k, a, c from s {join} join u using (k)"))
}

/// The edges of `using`'s `a` and `c`, which the join's keys decide the rows of.
const USING_ROWS: [&str; 6] =
    ["s.a -> t.a copy", "s.k -> t.a rows", "u.k -> t.a rows", "s.k -> t.c rows", "u.c -> t.c copy", "u.k -> t.c rows"];

cases! {
    a_where_subquery_decides_rows_of_every_column: traces(&[("s", &["a", "b"]), ("u", &["x", "c"])],
        "select a, b from s where a > (select max(x) from u where c > 0)", &[
        "s.a -> t.a copy",
        "u.c -> t.a rows",
        "u.x -> t.a rows",
        "s.a -> t.b rows",
        "s.b -> t.b copy",
        "u.c -> t.b rows",
        "u.x -> t.b rows",
    ]);
    a_scalar_subquery_reaches_only_its_column: traces(&[("s", &["a"]), ("u", &["x", "c"])],
        "select a, (select max(x) from u where c > 0) as m from s",
        &["s.a -> t.a copy", "u.c -> t.m rows", "u.x -> t.m derive"]);
    a_scalar_subquery_after_a_star_is_a_gap: traces(&[("s", &["a"]), ("u", &["x", "c"])],
        "select *, (select max(x) from u where c > 0) as m from s",
        &["s.a -> t.a copy", "u.x -> t.m derive", "gap unattributed_use - -"]);
    a_scalar_subquery_in_a_cte_reaches_the_columns_that_read_it: traces(&[("s", &["k", "a"]), ("u", &["k", "x"])],
        "with c as (select a, (select max(x) from u where u.k = s.k) as m from s) select m as top, a from c",
        &["s.k -> t.top rows", "u.k -> t.top rows", "u.x -> t.top derive", "s.a -> t.a copy"]);
    a_nested_subquery_reaches_what_its_holder_reaches: traces(
        &[("s", &["a", "b"]), ("u", &["k", "x"]), ("v", &["k", "z"])],
        "select (select max(x) from u where u.k in (select k from v where v.z = s.a)) as m, b from s", &[
        "s.a -> t.m rows",
        "u.k -> t.m rows",
        "u.x -> t.m derive",
        "v.k -> t.m rows",
        "v.z -> t.m rows",
        "s.b -> t.b copy",
    ]);
    in_decides_rows: for in_ in ["in", "not in"] {
        let sql = format!("select a from s where k {in_} (select k from u where c > 0)");
        traces(&[("s", &["a", "k"]), ("u", &["k", "c"])], &sql,
            &["s.a -> t.a copy", "s.k -> t.a rows", "u.c -> t.a rows", "u.k -> t.a rows"]);
    };
    exists_decides_rows: for exists in ["exists", "not exists"] {
        let sql = format!("select a from s where {exists} (select 1 from u where u.k = s.k)");
        traces(&[("s", &["a", "k"]), ("u", &["k"])], &sql, &["s.a -> t.a copy", "s.k -> t.a rows", "u.k -> t.a rows"]);
    };
    any_and_all_decide_rows: for compared in ["b = any", "b > all"] {
        let sql = format!("select a from s where {compared} (select x from u where c > 0)");
        traces(&[("s", &["a", "b"]), ("u", &["x", "c"])], &sql,
            &["s.a -> t.a copy", "s.b -> t.a rows", "u.c -> t.a rows", "u.x -> t.a rows"]);
    };
    a_correlated_column_decides_rows: traces(&[("s", &["k"]), ("u", &["k", "x"])],
        "select k, (select max(x) from u where u.k = s.k) as m from s",
        &["s.k -> t.k copy", "s.k -> t.m rows", "u.k -> t.m rows", "u.x -> t.m derive"]);
    an_outer_column_in_a_scalar_select_list_derives: traces(&[("s", &["a", "b", "k"]), ("u", &["k", "x"])],
        "select a, (select s.b + max(x) from u where u.k = s.k) as m from s",
        &["s.a -> t.a copy", "s.b -> t.m derive", "s.k -> t.m rows", "u.k -> t.m rows", "u.x -> t.m derive"],
    );
    a_tuple_in_decides_rows: traces(&[("s", &["k", "a", "b"]), ("u", &["x", "c"])],
        "select k from s where (a, b) in (select x, c from u)", &[
        "s.a -> t.k rows",
        "s.b -> t.k rows",
        "s.k -> t.k copy",
        "u.c -> t.k rows",
        "u.x -> t.k rows",
    ]);
    the_filter_branch_of_intersect_decides_rows: traces(&[("s", &["a"]), ("u", &["x"])],
        "select a from s intersect select x from u", &["s.a -> t.a copy", "u.x -> t.a rows"]);
    the_filter_branch_of_except_decides_rows: traces(&[("s", &["a", "b"]), ("u", &["x", "c"])],
        "select a, b from s except select x, c from u", &[
        "s.a -> t.a copy",
        "u.c -> t.a rows",
        "u.x -> t.a rows",
        "s.b -> t.b copy",
        "u.c -> t.b rows",
        "u.x -> t.b rows",
    ]);
    minus_is_except: traces(&[("s", &["a"]), ("u", &["x"])], "select a from s minus select x from u",
        &["s.a -> t.a copy", "u.x -> t.a rows"]);
    a_filter_branch_in_a_cte_decides_rows: traces(&[("s", &["k"]), ("u", &["k"])],
        "with c as (select k from s intersect select k from u) select k from c",
        &["s.k -> t.k copy", "u.k -> t.k rows"]);
    a_filter_branch_in_a_chain_decides_rows: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a"]), ("u", &["x"]), ("v", &["z"])];
        traces(catalog, "select a from s union select x from u except select z from v",
            &["s.a -> t.a copy", "u.x -> t.a copy", "v.z -> t.a rows"]);
        traces(catalog, "select a from s except select x from u union all select z from v",
            &["s.a -> t.a copy", "u.x -> t.a rows", "v.z -> t.a copy"]);
    };
    a_subquery_in_a_filter_branch_decides_rows_of_every_column: traces(
        &[("s", &["a", "b"]), ("u", &["x"]), ("v", &["z", "c"])],
        "select a, b from s except select x, (select max(z) from v where c > 0) from u", &[
        "s.a -> t.a copy",
        "u.x -> t.a rows",
        "v.c -> t.a rows",
        "v.z -> t.a rows",
        "s.b -> t.b copy",
        "u.x -> t.b rows",
        "v.c -> t.b rows",
        "v.z -> t.b rows",
    ]);
    an_inner_using_key_copies_both:
        assert_eq!(using("inner"), [&["s.k -> t.k copy", "u.k -> t.k copy"][..], &USING_ROWS].concat());
    a_left_using_key_copies_the_left_and_the_right_decides_rows:
        assert_eq!(using("left"), [&["s.k -> t.k copy", "u.k -> t.k rows"][..], &USING_ROWS].concat());
    a_right_using_key_mirrors_the_left:
        assert_eq!(using("right"), [&["s.k -> t.k rows", "u.k -> t.k copy"][..], &USING_ROWS].concat());
    a_full_using_key_derives_from_both:
        assert_eq!(using("full"), [&["s.k -> t.k derive", "u.k -> t.k derive"][..], &USING_ROWS].concat());
    a_using_key_over_ctes_finds_its_sides: traces(&[("s", &["k", "a"]), ("u", &["k", "x"])],
        "with o as (select k as key, a from s), c as (select k as key, x from u) \
         select key, a, x from o left join c using (key)", &[
        "s.k -> t.key copy",
        "u.k -> t.key rows",
        "s.a -> t.a copy",
        "s.k -> t.a rows",
        "u.k -> t.a rows",
        "s.k -> t.x rows",
        "u.k -> t.x rows",
        "u.x -> t.x copy",
    ]);
    a_natural_left_key_copies_the_left: traces(&[("s", &["k", "a", "b"]), ("w", &["k", "a", "y"])],
        "select k, a from s natural left join w", &[
        "s.a -> t.k rows",
        "s.k -> t.k copy",
        "w.a -> t.k rows",
        "w.k -> t.k rows",
        "s.a -> t.a copy",
        "s.k -> t.a rows",
        "w.a -> t.a rows",
        "w.k -> t.a rows",
    ]);
    a_key_merged_in_a_cte_follows_its_join: for sql in [
        "with o as (select k, a from s), c as (select k, x from u), \
         f as (select * from o left join c using (k)) select * from f",
        "select * from (select * from s left join u using (k)) d",
    ] {
        traces(&[("s", &["k", "a"]), ("u", &["k", "x"])], sql, &[
            "s.k -> t.k copy",
            "u.k -> t.k rows",
            "s.a -> t.a copy",
            "s.k -> t.a rows",
            "u.k -> t.a rows",
            "s.k -> t.x rows",
            "u.k -> t.x rows",
            "u.x -> t.x copy",
        ]);
    };
    a_key_merged_in_a_branch_is_a_gap_for_its_column_alone: traces(KEYED,
        "select k, a from s join u using (k) union all select k, c from u", &[
        "s.k -> t.k rows",
        "u.k -> t.k rows",
        "s.a -> t.a copy",
        "s.k -> t.a rows",
        "u.c -> t.a copy",
        "u.k -> t.a rows",
        "gap unattributed_use - k",
    ]);
    a_key_merged_across_three_sources_is_a_gap: traces(&[("s", &["k"]), ("u", &["k"]), ("v", &["k"])],
        "select k from s join u using (k) join v using (k)",
        &["s.k -> t.k rows", "u.k -> t.k rows", "v.k -> t.k rows", "gap unattributed_use - k"]);
    an_aggregate_order_derives: traces_in("duckdb", &[("s", &["k", "a", "b"])],
        "select k, string_agg(a, ',' order by b) as l from s group by k",
        &["s.k -> t.k copy", "s.a -> t.l derive", "s.b -> t.l derive", "s.k -> t.l rows"]);
    within_group_derives: traces(&[("s", &["k", "a", "b"])],
        "select k, listagg(a, ',') within group (order by b) as l from s group by k",
        &["s.k -> t.k copy", "s.a -> t.l derive", "s.b -> t.l derive", "s.k -> t.l rows"]);
    a_pivots_grouping_column_copies: answered(&[("sales", &["region", "quarter", "amount"])],
        "select p.region as region from sales pivot (sum(amount) for quarter in ('Q1', 'Q2')) as p",
        json!(["region"]), &["sales.region -> t.region copy"]);
    // Snowflake's PIVOT names a value's column by the value's alias.
    a_value_alias_names_a_pivots_column: answered(&[("s", &["k", "q", "x"])],
        "select * from s pivot (sum(x) for q in ('Q1' as q1)) as p", json!(["k", "q1"]),
        &["s.k -> t.k copy", "s.k -> t.q1 rows", "s.q -> t.q1 derive", "s.x -> t.q1 derive"]);
    // SQL Server names a pivot's columns by the identifiers of its `IN`.
    tsql_a_pivots_columns_are_named_by_its_in: traces_in("tsql", &[("s.t", &["k", "y", "a"])],
        "select p.[2020], [2021] as y21 from s.t pivot (sum(a) for y in ([2020], [2021])) as p", &[
        "s.t.a -> t.[2020] derive", "s.t.k -> t.[2020] rows", "s.t.y -> t.[2020] derive",
        "s.t.a -> t.y21 derive", "s.t.k -> t.y21 rows", "s.t.y -> t.y21 derive",
    ]);
    // `ANY` gives a pivot the columns of the values that the data holds: one named in the
    // select list may not exist, and the column that the pivot groups by is traced.
    a_pivoted_column_of_a_dynamic_pivot_is_a_gap: traces(&[("sales", &["region", "quarter", "amount"])],
        "select region, \"'Q1'\" as q from sales pivot (sum(amount) for quarter in (any order by quarter)) as p",
        &["sales.region -> t.region copy", "sales.region -> t.q rows", "gap unresolved_reference - q"]);
    a_pivot_is_a_side_of_using: traces(&[("s", &["k", "q", "x"]), ("r", &["k", "name"])],
        "select p.k, r.name from s pivot (sum(x) for q in ('Q1', 'Q2')) as p join r using (k)",
        &["r.k -> t.k rows", "s.k -> t.k copy", "r.k -> t.name rows", "r.name -> t.name copy", "s.k -> t.name rows"]);
    // A pivot over a join in parentheses, a chain, an aggregate's alias, a list after an alias, a
    // pivot that follows a join, whose key both sides have, and a name apart by case alone from a
    // value's column or an unpivot's, which Snowflake names `Q1` and `V`, reading an unquoted name
    // in upper case: the write keeps the columns that its list names, as the Answer entry keeps
    // them beside a gap.
    a_pivot_that_the_engine_misreads_is_a_gap: for (sql, column) in [
        ("select k from (a join b on a.k = b.j) pivot (sum(x) for q in ('Q1')) as p", "k"),
        ("select k from s pivot (sum(x) for q in ('Q1')) as p unpivot (v for n in (\"'Q1'\")) as u", "k"),
        ("select \"'Q1_TOTAL'\" as y from s pivot (sum(x) as total for q in ('Q1')) as p", "y"),
        ("select r from s pivot (sum(x) for q in ('Q1', 'Q2')) as p (r, a, b)", "r"),
        ("select m from a join s using (k) pivot (sum(x) for q in ('Q1'))", "m"),
        ("select p.\"q1\" as y from s pivot (sum(x) for q in ('Q1' as q1)) as p", "y"),
        ("select \"v\" as y from s unpivot (v for n in (k, x))", "y"),
    ] {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "q", "x"]), ("a", &["k", "m"]), ("b", &["j", "x", "q"])];
        answered(catalog, sql, json!([column]), &["gap analysis_failed - -"]);
    };
    // A pivot reads its input alone (SQL Server's PIVOT): a column of its aggregate that a derived
    // table, a CTE, through a renamed or a computed `FOR` column, or a relation lacks resolves to
    // nothing known, a gap on the pivoted column (the Answer entry), its other edges kept.
    a_pivot_whose_input_lacks_its_aggregates_column_is_a_gap: {
        let lacked = ["s.k -> t.k copy", "s.k -> t.[1] rows", "s.y -> t.[1] derive", "gap unresolved_reference - [1]"];
        for sql in [
            "select k, [1] from (select k, y from s) as d pivot (sum(a) for y in ([1])) as p",
            "with d as (select k, y from s) select k, [1] from d pivot (sum(a) for y in ([1])) as p",
            "select k, [1] from (select k, y as w from s) as d pivot (sum(a) for w in ([1])) as p",
            "with d as (select k, y + 0 as w from s) select k, [1] from d pivot (sum(a) for w in ([1])) as p",
            "select k, [1] from s pivot (sum(a) for y in ([1])) as p",
        ] {
            traces_in("tsql", &[("s", &["k", "y"])], sql, &lacked);
        }
        let lacked = lacked.map(|line| line.replace("[1]", "\"'x'\""));
        for sql in [
            "select k, \"'x'\" from (select k, y from s) d pivot (sum(a) for y in ('x')) p",
            "with d as (select k, y from s) select k, \"'x'\" from d pivot (sum(a) for y in ('x')) p",
        ] {
            traces(&[("s", &["k", "y"])], sql, &lacked.each_ref().map(String::as_str));
        }
    };
    // Where the pivoted column is renamed in the output, no output column bears its name: one gap
    // with no column (`docs/differences.md`).
    a_pivoted_column_renamed_in_the_output_is_a_gap_without_a_column: traces_in("tsql", &[("s", &["k", "y"])],
        "select k, [1] as one from (select k, y from s) as d pivot (sum(a) for y in ([1])) as p",
        &["s.k -> t.k copy", "s.k -> t.one rows", "s.y -> t.one derive", "gap unresolved_reference - -"]);
    // Over a CTE, a pivot reads the CTE alone, as it reads a relation (`edge.pivot-groups-and-derives`):
    // the column that it groups by is copied, and decides the rows of the pivoted column, though a
    // `WHERE`, an `ORDER BY` under `TOP` or a `HAVING` reads it too; a `GROUP BY` decides the rows of
    // each output column; and a clause of a CTE read nowhere is a clause whose reach the analysis
    // cannot place.
    a_pivot_over_a_cte_copies_what_it_groups_by: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "y", "a"]), ("g", &["k", "z"])];
        let (cte, pivot) = ("with c as (select k, y, a from s)", "from c pivot (sum(a) for y in ([1])) as p");
        let copied = ["s.k -> t.k copy", "s.a -> t.[1] derive", "s.k -> t.[1] rows", "s.y -> t.[1] derive"];
        traces_in("tsql", catalog, &format!("{cte} select k, [1] {pivot} where k > 0"), &copied);
        traces_in("tsql", catalog, &format!("{cte} select top 3 k, [1] {pivot} order by k"), &copied);
        traces_in("tsql", catalog, &format!("{cte} select k, [1] {pivot} group by k, [1] having k > 0"), &[
            "s.a -> t.k rows", "s.k -> t.k copy", "s.y -> t.k rows",
            "s.a -> t.[1] derive", "s.k -> t.[1] rows", "s.y -> t.[1] derive",
        ]);
        let beside = "with c as (select k, y, a from s), e as (select z from c join g on c.k = g.k)";
        let unread = [&copied[..], &["gap unattributed_use - -"][..]].concat();
        traces_in("tsql", catalog, &format!("{beside} select k, [1] {pivot}"), &unread);
    };
    // Over a CTE, an unpivot reads the CTE alone, as it reads a relation (`edge.unpivot-copies-values`):
    // the column that it keeps is copied, and a `WHERE` on it decides the rows of each output column.
    an_unpivot_over_a_cte_copies_what_it_keeps: traces_in("tsql", &[("s", &["k", "y", "a"])],
        "with c as (select k, a, y from s) select k, n, v from c unpivot (v for n in (a, y)) as u where k > 0", &[
        "s.a -> t.k rows", "s.k -> t.k copy", "s.y -> t.k rows",
        "s.a -> t.n rows", "s.k -> t.n rows", "s.y -> t.n rows",
        "s.a -> t.v copy", "s.k -> t.v rows", "s.y -> t.v copy",
    ]);
    // A table function in a `FROM` or a join (SQL Server's `user_defined_function [ [ AS ] table_alias ]`,
    // its OPENJSON, DuckDB's and PostgreSQL's functions) is a gap, `unattributed_use`, since no list and no
    // write could tell its columns (the Answer entry), which names it as the write spells it
    // (`docs/protocol.md`), each column that reads it unresolved, the other columns' edges kept; under
    // `CROSS APPLY` its argument decides the rows, as the Answer entry gives a lateral table
    // function's input, but OPENJSON's (`docs/differences.md`).
    a_table_function_is_a_gap: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "x"])];
        traces_in("tsql", catalog, "select s.k, f.k as v from s join [dbo].[udf](1) as f on f.k = s.k", &[
            "s.k -> t.k copy", "s.k -> t.v rows", "gap unattributed_use [dbo].[udf] -",
            "gap unresolved_reference - k", "gap unresolved_reference - v",
        ]);
        traces_in("tsql", catalog, "select s.k, f.v from s cross apply dbo.udf(s.x) as f", &[
            "s.k -> t.k copy", "s.x -> t.k rows", "s.x -> t.v rows", "gap unattributed_use dbo.udf -",
            "gap unresolved_reference - v",
        ]);
        traces_in("tsql", catalog, "select s.k from s cross apply [dbo].[udf](s.x)",
            &["s.k -> t.k copy", "s.x -> t.k rows", "gap unattributed_use [dbo].[udf] -"]);
        let openjson = "select s.k, l.id from s cross apply openjson(s.x) with (id int '$.id') as l";
        let found = trace_in("tsql", catalog, openjson);
        assert!(found.contains(&"gap unattributed_use openjson -".into()), "{found:?}");
        lacks(&found, |line| line.starts_with("refused "));
        for (dialect, sql, function, column) in [
            ("duckdb", "select s.k, r.range from s join range(3) r on r.range = s.k", "range", "range"),
            ("duckdb", "select s.k, r.range from s join range (3) r on r.range = s.k", "range", "range"),
            ("postgresql", "select s.k, g.n from s join generate_series(1, 3) as g (n) on g.n = s.k",
                "generate_series", "n"),
        ] {
            assert_eq!(trace_in(dialect, catalog, sql), [
                "s.k -> t.k copy".to_string(), format!("s.k -> t.{column} rows"),
                format!("gap unattributed_use {function} -"), "gap unresolved_reference - k".to_string(),
                format!("gap unresolved_reference - {column}"),
            ], "{sql}");
        }
        traces_in("tsql", catalog,
            "select s.k from s cross apply dbo.udf(s.x) as a cross apply [dbo].[udf](a.k) as b", &[
            "s.k -> t.k copy", "s.x -> t.k rows", "gap unattributed_use [dbo].[udf] -",
            "gap unattributed_use dbo.udf -", "gap unresolved_reference - k",
        ]);
        traces_in("postgresql", catalog,
            "select GENERATE_SERIES(1, 2) as m, g.n from s join generate_series(1, 3) as g (n) on g.n = s.k", &[
            "s.k -> t.m rows", "s.k -> t.n rows", "gap unattributed_use generate_series -",
            "gap unresolved_reference - m", "gap unresolved_reference - n",
        ]);
        // SQL shows a function's alias to the query whose `FROM` holds the function, to its subqueries
        // and to what `APPLY` or `LATERAL` joins after it: a column that the alias qualifies elsewhere,
        // as in a query around it or in a CTE of its statement, is not valid against the catalog, the
        // Answer entry's refusal `invalid`.
        for (dialect, sql) in [
            ("tsql", "select f.k from (select s.k from s cross apply dbo.udf(s.x) as f) as d"),
            ("tsql", "with c as (select s.k from s cross apply dbo.udf(s.x) as f) select f.k from c"),
            ("postgresql", "select g.n from (select s.k from s join generate_series(1, 3) as g (n) on true) as d"),
            ("tsql", "with c as (select f.k as k from s) select c.k from c cross apply dbo.udf(c.k) as f"),
            ("tsql", "with c as (select f.k as k from s) select s.k from s cross apply dbo.udf(s.x) as f"),
            ("postgresql", "with c as (select g.n as n from s) select c.n from c join generate_series(1, 3) as g (n) on true"),
            ("postgresql", "with c as (select g.n from s) select s.k from s join generate_series(1, 3) as g (n) on true"),
        ] {
            traces_in(dialect, catalog, sql, &["refused invalid"]);
        }
    };
    // SQL's derived column list renames a table's columns under its alias, so that `x.b` is `s.a`,
    // which the engine reads as `s.b`: a gap in place of a wrong edge, the columns kept beside it,
    // as the Answer entry keeps them.
    a_table_alias_with_a_column_list_is_a_gap: for dialect in ["snowflake", "postgresql"] {
        let request = request_in(dialect, &[("s", &["a", "b"])], &[("t", "select x.b from s as x (b, a)")]);
        let answer = &respond(&request)[0];
        assert_eq!(answer["columns"], json!(["b"]), "{dialect}");
        assert_eq!(outline(answer), ["gap analysis_failed - -"], "{dialect}");
    };
    // DuckDB's PIVOT statement in a query.
    a_pivot_statement_in_a_query_is_a_gap: traces_in("duckdb", &[("cities", &["country", "year", "population"])],
        "with p as (pivot cities on year in (2000) using sum(population) group by country) select country from p",
        &["gap analysis_failed - -"]);
    // Snowflake reads `amount` as `AMOUNT`, which a pivot of `s`, whose column is `"Amount"`, lacks,
    // or a pivot of a query of it.
    a_column_through_a_pivot_matched_by_folding_case_is_a_gap: for sql in [
        "select p.amount from s pivot (sum(x) for quarter in ('Q1')) as p",
        "select p.amount from (select \"Amount\", quarter, x from s) pivot (sum(x) for quarter in ('Q1')) as p",
    ] {
        traces(&[("s", &["\"Amount\"", "quarter", "x"])], sql, &["gap unresolved_reference - amount"]);
    };
    // A CTE over that pivot lacks it too; `"Amount"`, which the pivot groups by, decides its rows.
    a_column_folded_through_a_cte_over_a_pivot_is_a_gap: traces(&[("s", &["\"Amount\"", "quarter", "x"])],
        "with c as (select * from s pivot (sum(x) for quarter in ('Q1')) as p) select amount from c",
        &["s.\"Amount\" -> t.amount rows", "gap unresolved_reference - amount"]);
    // With `INCLUDE NULLS`, every row gives a row for each column that the unpivot lists. Snowflake's
    // UNPIVOT gives the columns that it does not list, then its name column, then its value column;
    // an alias in its `IN` names a value of its name column, not a column; a quoted alias of its name
    // column reads nothing apart by case.
    an_unpivot_that_includes_nulls_decides_no_rows: answered(&[("wide", &["id", "a", "b"])],
        "select *, n as \"n\" from wide unpivot include nulls (v for n in (a as x, b))",
        json!(["id", "n", "v", "\"n\""]), &["wide.id -> t.id copy", "wide.a -> t.v copy", "wide.b -> t.v copy"]);
    a_star_as_an_argument_derives_from_every_column: traces(USERS, "select id, hash(*) as obj from users",
        &["users.id -> t.id copy", "users.id -> t.obj derive", "users.name -> t.obj derive"]);
    a_star_as_an_argument_in_a_cte_derives_from_every_column:
        for function in ["hash(*)", "object_construct(*)"] {
        traces(USERS, &format!("with c as (select id, {function} as h from users) select id, h from c"),
            &["users.id -> t.id copy", "users.id -> t.h derive", "users.name -> t.h derive"]);
    };
    // Where the write calls the function again, the engine's path may name the other call:
    // the gap stays.
    a_star_as_an_argument_in_a_cte_whose_function_is_called_again_is_a_gap: {
        let array = "with c as (select id, array_construct(*) as a from users) \
            select a, array_construct(id) as b from c";
        let fed = ["users.id -> t.a derive", "users.name -> t.a derive"];
        traces_a_gap_among("snowflake", USERS, array, &["users.id -> t.b derive"], &fed);
        let hash = "with c as (select id, hash(*) as h from users) select h, hash(id) as g from c";
        let fed = ["users.id -> t.h derive", "users.name -> t.h derive"];
        traces_a_gap_among("snowflake", USERS, hash, &["users.id -> t.g derive"], &fed);
    };
    a_star_as_an_argument_elsewhere_is_a_gap: {
        let all = ["users.id -> t.id copy", "users.name -> t.name copy"];
        let fed = ["users.id -> t.f derive", "users.name -> t.f derive"];
        for (dialect, function) in [
            ("snowflake", "array_construct(*)"),
            ("snowflake", "array_construct(*, name)"),
            ("snowflake", "hash(*) + id"),
            ("databricks", "struct(*)"),
            ("databricks", "hash(*)"),
            ("databricks", "concat(name, to_json(struct(*)))"),
            ("databricks", "to_json(named_struct('i', id, 'all', struct(*)))"),
        ] {
            traces_a_gap_among(dialect, USERS, &format!("select id, {function} as f from users"), &all[..1], &fed);
        }
        traces_a_gap_among("snowflake", USERS, "select *, array_construct(*) as f from users", &all, &fed);
        traces_a_gap_among("databricks", USERS, "select users.*, struct(*) as f from users", &all, &fed);
        traces_a_gap_among("duckdb", USERS, "select id from users where hash(*) > 0",
            &["users.id -> t.id copy"], &["users.name -> t.id rows"]);
    };
    a_star_as_an_argument_derives_beside_a_column_with_no_parent: for sql in [
        "select current_timestamp() as loaded_at, object_construct(*) as o from users",
        "select object_construct(*) as o, 1 as one from users",
    ] {
        traces(USERS, sql, &["users.id -> t.o derive", "users.name -> t.o derive"]);
    };
    star_ilike_matches_its_pattern_ignoring_case: {
        traces(USERS, "select * ilike 'N_ME' from users", &["users.name -> t.name copy"]);
        traces(USERS, "select * ilike 'I%' from users", &["users.id -> t.id copy"]);
    };
    star_ilike_matching_no_column_is_an_empty_answer:
        answered(USERS, "create view t as select * ilike 'N_E' from users", json!([]), &[]);
    an_outer_key_of_a_relation_joined_to_itself_copies: for (join, expected) in [
        ("left", &["s.k -> t.k copy"][..]),
        ("right", &["s.k -> t.k copy"]),
        ("inner", &["s.k -> t.k rows", "gap unattributed_use - k"]),
        ("full", &["s.k -> t.k rows", "gap unattributed_use - k"]),
    ] {
        traces(&[("s", &["k", "a"])], &format!("select k from s x {join} join s y using (k)"), expected);
    };
    a_left_chain_of_three_copies_the_first_key: traces(&[("s", &["k"]), ("u", &["k"]), ("w", &["k"])],
        "select k from s left join u using (k) left join w using (k)",
        &["s.k -> t.k copy", "u.k -> t.k rows", "w.k -> t.k rows"]);
    a_left_join_of_derived_tables_copies_the_kept_key: traces(&[("s", &["k"]), ("u", &["k"])],
        "select k from (select k from s) x left join (select k from u) y using (k)",
        &["s.k -> t.k copy", "u.k -> t.k rows"]);
    a_left_join_in_an_intersect_copies_the_kept_key: traces(&[("s", &["k"]), ("u", &["k"]), ("v", &["k"])],
        "select k from s left join u using (k) intersect select k from v",
        &["s.k -> t.k copy", "u.k -> t.k rows", "v.k -> t.k rows"]);
    a_left_join_of_a_union_copies_its_branches: traces(&[("s", &["k"]), ("u", &["k"]), ("v", &["k"])],
        "select k from (select k from s union all select k from v) d left join u using (k)",
        &["s.k -> t.k copy", "u.k -> t.k rows", "v.k -> t.k copy"]);
}

/// The relation of the rows of a `*` as a function's argument.
const USERS: &[(&str, &[&str])] = &[("users", &["id", "name"])];

/// Asserts that the answer to `sql` against `catalog` in `dialect`, its target `t`, gives
/// the edges `required`, in their order, and an `unattributed_use` gap, and no other line but edges
/// among `fed`, those that the Answer entry gives from the `*`.
#[track_caller]
fn traces_a_gap_among(dialect: &str, catalog: &[(&str, &[&str])], sql: &str, required: &[&str], fed: &[&str]) {
    let found = super::trace_in(dialect, catalog, sql);
    let rest: Vec<&str> = found.iter().map(String::as_str).filter(|line| !fed.contains(line)).collect();
    assert_eq!(rest, [required, &["gap unattributed_use - -"]].concat(), "{sql}: {found:?}");
}

/// For each join that merges `s` and `u` on `k`, the edges of `s.k` and `u.k` to the column
/// `column` of `t`, a transformed key.
fn joins(column: &str) -> [(&'static str, [String; 2]); 4] {
    let edges = |s: &str, u: &str| [format!("s.k -> t.{column} {s}"), format!("u.k -> t.{column} {u}")];
    [
        ("inner", edges("derive", "derive")),
        ("left", edges("derive", "rows")),
        ("right", edges("rows", "derive")),
        ("full", edges("derive", "derive")),
    ]
}

#[test]
fn a_transformed_key_through_a_cte_derives() {
    for (join, expected) in joins("x") {
        let merged = format!("select k from s {join} join u using (k)");
        for sql in [
            format!("with c as ({merged}) select upper(k) as x from c"),
            format!("select upper(k) as x from ({merged}) d"),
        ] {
            assert_eq!(trace(KEYED, &sql), expected, "{sql}");
        }
    }
}

/// Parentheses around a key compute nothing: each side reaches the column as the key's does.
#[test]
fn a_key_in_parentheses_is_the_key() {
    for join in ["inner", "left", "right", "full"] {
        for key in ["(k)", "((k))"] {
            let query = |key: &str| format!("select {key} as j from s {join} join u using (k)");
            assert_eq!(trace(KEYED, &query(key)), trace(KEYED, &query("k")), "{join} {key}");
        }
    }
    assert_eq!(trace(KEYED, "select (k) as j from s join u using (k)"), ["s.k -> t.j copy", "u.k -> t.j copy"]);
}

#[test]
fn a_key_transformed_where_it_is_merged_keeps_its_sides() {
    for (join, expected) in joins("j") {
        for computed in ["upper(k) j", "cast(k as varchar) as j"] {
            let outermost = format!("select {computed} from s {join} join u using (k)");
            let cte = format!("with f as ({outermost}) select j from f");
            for sql in [outermost, cte] {
                assert_eq!(trace(KEYED, &sql), expected, "{sql}");
            }
        }
    }
    // The key's sides alone: a column of the right side that the expression reads derives.
    let sql = "select concat(k, c) as j from s left join u using (k)";
    let expected = ["s.k -> t.j derive", "u.c -> t.j derive", "u.k -> t.j rows"];
    assert_eq!(trace(KEYED, sql), expected);
}
