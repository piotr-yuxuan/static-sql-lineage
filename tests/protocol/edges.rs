// SPDX-License-Identifier: EUPL-1.2
//! The kinds of edges and their reach, as the Answer entry and the proof of concept's
//! catalogue of clauses give them.

use std::io::Write;
use std::process::Stdio;
use std::thread::sleep;
use std::time::Duration;

use serde_json::json;

use super::scenarios::stepped;
use super::{
    all_of, answer_in, answered, binary, outline, outlines, request, request_in, respond, trace, trace_in, traces,
    traces_in,
};

/// Two derived tables written alike.
const TWINS: &str = "select x.id + y.id as id from (select id from s) x, (select id from s) y";

cases! {
    a_derived_table_is_a_step: traces(&[("s", &["a"])], "select x from (select a as x from s) d", &["s.a -> t.x copy"]);
    each_branch_of_a_union_copies: traces(&[("s", &["a"]), ("u", &["a"])], "select a from s union all select a from u",
        &["s.a -> t.a copy", "u.a -> t.a copy"]);
    // The Answer entry's `copy`: a column that one branch copies and another computes is a
    // `derive`, whichever comes first; one that a branch copies, and that decides the rows of
    // another, a `copy`.
    a_column_copied_and_computed_by_a_union_derives: for (query, kinds) in [
        ("select a as x from s union all select a + 1 from s", ["derive"].as_slice()),
        ("select a + 1 as x from s union all select a from s", &["derive"]),
        ("with c as (select a as x from s union all select a + 1 from s) select x from c", &["derive"]),
        ("select a as x from s union all select b from s union all select a + b from s", &["derive", "derive"]),
        ("select a as x from s union all select b from s where a > 0", &["copy", "copy"]),
        ("select a + 1 as x from s union all select b from s where a > 0", &["derive", "copy"]),
    ] {
        let edges: Vec<String> = ["a", "b"].iter().zip(kinds).map(|(from, kind)| format!("s.{from} -> t.x {kind}")).collect();
        traces(&[("s", &["a", "b"])], query, &edges.iter().map(String::as_str).collect::<Vec<_>>());
    };
    an_operator_derives:
        traces(&[("s", &["a", "b"])], "select a + b as x from s", &["s.a -> t.x derive", "s.b -> t.x derive"]);
    a_cast_derives: traces(&[("s", &["a"])], "select a::int as x from s", &["s.a -> t.x derive"]);
    case_derives: traces(&[("s", &["a", "b"])], "select case when a > 0 then b else 0 end as x from s",
        &["s.a -> t.x derive", "s.b -> t.x derive"]);
    an_aggregate_derives: traces(&[("s", &["a"])], "select sum(a) as x from s", &["s.a -> t.x derive"]);
    a_window_derives_from_its_partition_order_and_frame: traces(&[("s", &["a", "b", "c"])],
        "select sum(a) over (partition by b order by c rows between 1 preceding and current row) as x from s",
        &["s.a -> t.x derive", "s.b -> t.x derive", "s.c -> t.x derive"]);
    // A window takes what it does not say from the one that it names (PostgreSQL's *SELECT*, *WINDOW
    // Clause*); in T-SQL, from a later one too, and a partition as well as an order (SQL Server's
    // *WINDOW*).
    a_window_derives_from_the_windows_that_it_names: {
        let all = ["snowflake", "tsql", "duckdb", "postgresql", "redshift", "databricks"].as_slice();
        for (dialects, over, windows) in [
            (all, "w", "v as (partition by b order by c), w as (v)"),
            (all, "w", "v as (partition by b), w as (v order by c)"),
            (all, "w", "v as (partition by b), x as (v order by c), w as (x rows 1 preceding)"),
            (all, "(w order by c)", "v as (partition by b), w as (v)"),
            (all, "W", "V as (partition by b order by c), w as (v)"),
            (&["tsql"], "w", "w as (v order by c), v as (partition by b)"),
            (&["tsql"], "w", "v as (order by c), w as (v partition by b)"),
        ] {
            let query = format!("select sum(a) over {over} as x from s window {windows}");
            for dialect in dialects {
                for sql in [query.clone(), format!("create view t as {query}"), format!("with d as ({query}) select x from d")] {
                    traces_in(dialect, &[("s", &["a", "b", "c"])], &sql, &["s.a -> t.x derive", "s.b -> t.x derive", "s.c -> t.x derive"]);
                }
            }
        }
    };
    // Each query has the windows of its own `WINDOW` clause, and two that name each other end.
    a_window_is_one_of_its_own_query: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b", "c"])];
        traces(catalog, "select sum(x) over w as x from (select sum(a) over w as x, c from s window v as (partition by b), w as (v)) as d \
             window v as (partition by c), w as (v)",
            &["s.a -> t.x derive", "s.b -> t.x derive", "s.c -> t.x derive"]);
        traces(catalog, "select sum(a) over w as x, c from s window v as (w order by b), w as (v)",
            &["s.a -> t.x derive", "s.b -> t.x derive", "s.c -> t.c copy"]);
    };
    a_path_into_a_semi_structured_value_derives:
        traces(&[("s", &["payload"])], "select payload:a.b::string as x from s", &["s.payload -> t.x derive"]);
    a_where_decides_rows:
        traces(&[("s", &["a", "b"])], "select a from s where b > 0", &["s.a -> t.a copy", "s.b -> t.a rows"]);
    // The functions of a `QUALIFY` and of an `ORDER BY` name the windows of a `WINDOW` clause as
    // those of the select list do (DuckDB's *Window Functions*).
    a_window_named_by_a_clause_decides_rows: for windows in
        ["w as (partition by b order by c)", "v as (partition by b), w as (v order by c)"]
    {
        let expected = ["s.a -> t.a copy", "s.b -> t.a rows", "s.c -> t.a rows"];
        for sql in [
            format!("select a from s window {windows} qualify row_number() over w = 1"),
            format!("select a from s qualify row_number() over w = 1 window {windows}"),
            format!("select a from s window {windows} order by row_number() over w limit 3"),
            format!("select distinct on (row_number() over w) a from s window {windows}"),
            format!("create view t as select a from s window {windows} qualify row_number() over w = 1"),
        ] {
            traces_in("duckdb", &[("s", &["a", "b", "c"])], &sql, &expected);
        }
    };
    a_join_condition_decides_rows: traces(&[("s", &["k", "a"]), ("u", &["k", "c"])],
        "select s.a, u.c from s join u on s.k = u.k", &[
        "s.a -> t.a copy",
        "s.k -> t.a rows",
        "u.k -> t.a rows",
        "s.k -> t.c rows",
        "u.c -> t.c copy",
        "u.k -> t.c rows",
    ]);
    group_by_decides_rows_of_the_other_columns: traces(&[("s", &["k", "a"])],
        "select k, sum(a) as total from s group by k",
        &["s.k -> t.k copy", "s.a -> t.total derive", "s.k -> t.total rows"]);
    having_decides_rows: traces(&[("s", &["k", "a"])], "select k from s group by k having sum(a) > 0",
        &["s.a -> t.k rows", "s.k -> t.k copy"]);
    qualify_decides_rows: traces(&[("s", &["a", "b", "c"])],
        "select a from s qualify row_number() over (partition by b order by c) = 1",
        &["s.a -> t.a copy", "s.b -> t.a rows", "s.c -> t.a rows"]);
    order_by_under_a_limit_decides_rows: for limit in ["limit 1", "limit 1 offset 2", "fetch first 1 rows only"] {
        let sql = format!("select a from s order by b {limit}");
        traces(&[("s", &["a", "b"])], &sql, &["s.a -> t.a copy", "s.b -> t.a rows"]);
    };
    order_by_under_a_limit_of_a_set_operation_decides_rows: for operation in ["union", "intersect", "except"] {
        for limit in ["limit 3", "offset 3"] {
            let sql = format!("select a, b from s {operation} select a, b from u order by b {limit}");
            let found = trace(&[("s", &["a", "b"]), ("u", &["a", "b"])], &sql);
            assert!(found.contains(&"s.b -> t.a rows".to_string()), "{sql}: {found:?}");
        }
    };
    // In a step as in the outermost query: a CTE, a derived table, a set operation in one, or a
    // subquery, where it decides what the subquery's holder reads.
    order_by_under_a_limit_in_a_step_decides_rows: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"]), ("u", &["x", "b"])];
        let limited = "select a from s order by b limit 3";
        for sql in [
            format!("with c as ({limited}) select a from c"),
            format!("with c as (({limited})) select a from c"),
            format!("select d.a from ({limited}) as d"),
        ] {
            traces(catalog, &sql, &["s.a -> t.a copy", "s.b -> t.a rows"]);
        }
        let set = "with c as (select a, b from s union all select x, b from u order by b limit 3) select a from c";
        traces(catalog, set, &["s.a -> t.a copy", "s.b -> t.a rows", "u.b -> t.a rows", "u.x -> t.a copy"]);
        traces(catalog, "select a from s where a in (select x from u order by b limit 3)",
            &["s.a -> t.a copy", "u.b -> t.a rows", "u.x -> t.a rows"]);
    };
    // The limit of another query that reads its rows keeps the first of them in that order.
    order_by_under_the_limit_of_another_step_decides_rows: for sql in [
        "with c as (select a from s order by b), d as (select a from c limit 3) select a from d",
        "with c as (select a from s order by b), d as (select a from c) select a from d limit 3",
        "select d.a from (select a from s order by b) as d limit 3",
        "select d.a from ((select a from s order by b) union all select a from s) as d limit 3",
        "with c as (select a from s order by b) select d.a from ((select a from c)) as d limit 3",
        "with c as (select a from s order by b) select a from s union all (select a from c limit 3)",
        "with c as (select a from s order by b) select a from s where a in (values ((select a from c limit 1)))",
        // A set operation or parentheses under a limit, or a `DISTINCT ON`.
        "with c as (select a from s order by b) select a from c union all select a from s limit 3",
        "with c as (select a from s order by b) select d.a from (select a from c union all select a from s limit 3) as d",
        "select d.a from ((select a from s order by b) union select a from s limit 3) as d",
        "with c as (select a from s order by b) select distinct on (a) a from c",
        "with c as (select a from s order by b) select d.a from ((select a from c) limit 3) as d",
        "select d.a from ((select a from s order by b) order by a limit 3) as d",
        "(select d.a from (select a from s order by b) as d) limit 3",
        "(select d.a from (select a from s order by b) as d) order by a offset 3",
        "((select a from s order by b) union all (select a from s)) limit 3",
        // The numbers of rows without an order of their own are those of the order in which they come.
        "with c as (select a from s order by b) select a from c qualify row_number() over () = 1",
        "with c as (select a from s order by b) select a from c qualify row_number() over (partition by a) = 1",
        "with c as (select a from s order by b) select a from c qualify row_number() over v = 1 window v as (partition by a)",
        "with c as (select a from s order by b) select a from c qualify row_number() over w = 1 window v as (partition by a), w as (v)",
        "with c as (select a from s order by b) select a from c qualify row_number() over w = 1 window v as (w), w as (v)",
        "with c as (select a from s order by b), d as (select a, row_number() over (order by (select null)) as n from c) select a from d where n = 1",
    ] {
        traces(&[("s", &["a", "b"])], sql, &["s.a -> t.a copy", "s.b -> t.a rows"]);
    };
    // A subquery reads its own rows: as an order, it leaves these as they come.
    order_by_under_an_order_by_a_subquery_decides_rows: traces(&[("s", &["a", "b"]), ("u", &["x"])],
        "with c as (select a from s order by b) select a from c qualify row_number() over (order by (select max(x) from u)) = 1",
        &["s.a -> t.a copy", "s.b -> t.a rows", "u.x -> t.a rows"]);
    // A limit on the parentheses of a query is its own.
    order_by_under_the_limit_of_its_parentheses_decides_rows: for tail in ["limit 3", "offset 3", "limit 3 offset 1"] {
        let limited = format!("(select a from s order by b) {tail}");
        for sql in [
            limited.clone(),
            format!("select d.a from ({limited}) as d"),
            format!("with c as ({limited}) select a from c"),
        ] {
            traces(&[("s", &["a", "b"])], &sql, &["s.a -> t.a copy", "s.b -> t.a rows"]);
        }
    };
    // It leaves the limit of the query in them, whose subquery is a step and may read what is unknown.
    a_limit_on_parentheses_leaves_that_of_the_query_in_them: for tail in ["limit 3", "offset 3"] {
        let limited = |from| format!("(select a from s limit (select max(b) from {from})) {tail}");
        let catalog: &[(&str, &[&str])] = &[("s", &["a"]), ("u", &["b"])];
        let steps = &answer_in("snowflake", catalog, &limited("u"))["steps"];
        assert_eq!(steps, &json!([{"kind": "subquery", "name": null, "place": "1:25"}]), "{tail}");
        traces(catalog, &limited("w"), &["s.a -> t.a copy", "gap unknown_relation w -"]);
    };
    order_by_under_a_limit_in_a_parenthesized_branch_decides_rows: for limit in ["limit 3", "offset 3", "fetch first 3 rows only"] {
        let limited = format!("(select a from s order by b {limit})");
        for sql in [format!("{limited} union all select a from s"), format!("select a from s union all {limited}")] {
            traces(&[("s", &["a", "b"])], &sql, &["s.a -> t.a copy", "s.b -> t.a rows"]);
        }
    };
    // One that no limited query reads decides no more than the order, wherever else a limit is, and
    // a subquery's clause reads no order.
    order_by_beside_the_limit_of_another_step_decides_nothing: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"]), ("u", &["x", "b"])];
        for sql in [
            "with c as (select a, b from s limit 3) select a from c order by b",
            "with c as (select a, b from s limit 3), d as (select a from c order by b) select a from d",
            "select d.a from (select a, b from s limit 3) as d order by d.b",
            "with c as (select a, b from s order by b) select a from c qualify row_number() over (order by a) = 1",
            "with c as (select a, b from s order by b) select a from c qualify row_number() over w = 1 window v as (order by a), w as (v)",
            "select d.a from ((select a, b from s) limit 3) as d order by d.b",
        ] {
            traces(catalog, sql, &["s.a -> t.a copy"]);
        }
        let joined = "with c as (select a from s order by b), d as (select x from u limit 3) select c.a from c join d on c.a = d.x";
        for sql in [
            "select a from s where a in (select x from u limit 3) order by b",
            "select a from s where a in (select x from u order by b) limit 3",
            joined,
        ] {
            traces(catalog, sql, &["s.a -> t.a copy", "u.x -> t.a rows"]);
        }
        traces(catalog, "(select a from s order by b) union all (select x from u limit 3)",
            &["s.a -> t.a copy", "u.x -> t.a copy"]);
    };
    a_lateral_table_functions_input_decides_rows: traces(&[("s", &["k", "items"])],
        "select s.k, f.value as v from s, lateral flatten(input => s.items) f",
        &["s.items -> t.k rows", "s.k -> t.k copy", "s.items -> t.v derive"]);
    copy_outranks_rows: traces(&[("s", &["a"])], "select a from s where a > 0", &["s.a -> t.a copy"]);
    derive_outranks_rows: traces(&[("s", &["a"])], "select a + 1 as x from s where a > 0", &["s.a -> t.x derive"]);
    a_literal_or_count_has_no_parent:
        assert!(trace(&[("s", &["a"])], "select 1 as one, count(*) as n, current_date as d from s").is_empty());
    // The Write entry: a derived table's column list renames its columns by position.
    a_derived_tables_column_list_renames_by_position:
        traces(&[("s", &["k", "a"])], "select d.y from (select k, a from s) as d (x, y)", &["s.a -> t.y copy"]);
    // The `WHERE` of a subquery in one branch of a CTE bears on the column that the list names there,
    // `m`, and on no other.
    a_subquery_in_a_branch_bears_on_its_own_column: traces(
        &[("s", &["a"]), ("u", &["k", "b"]), ("w", &["a", "k"])],
        "with c as (select s.a, (select max(u.k) from u where u.b > 0) as m from s union all select w.a, w.k from w) \
         select m, a from c",
        &["u.b -> t.m rows", "u.k -> t.m derive", "w.k -> t.m copy", "s.a -> t.a copy", "w.a -> t.a copy"]);
    a_qualified_star_reads_its_derived_table_alone: answered(&[("s", &["a", "b"]), ("u", &["k"])],
        "select d.* from (select a, b from s) d join u on u.k = d.a", json!(["a", "b"]), &[
        "s.a -> t.a copy",
        "u.k -> t.a rows",
        "s.a -> t.b rows",
        "s.b -> t.b copy",
        "u.k -> t.b rows",
    ]);
    // An unaliased derived table is read as an aliased one: its `c` groups the rows of `n`.
    a_group_through_an_unaliased_derived_table_decides_rows: traces(&[("s", &["id"])],
        "select c, count(*) as n from (select id as c from s) group by c", &["s.id -> t.c copy", "s.id -> t.n rows"]);
    // The Answer entry's `rows`: `DISTINCT ON`, where the dialect has it, decides rows as
    // `DISTINCT` and `GROUP BY` do.
    distinct_on_decides_rows: for dialect in ["duckdb", "postgresql"] {
        let expected = ["s.a -> t.a copy", "s.k -> t.a rows"];
        traces_in(dialect, &[("s", &["k", "a"])], "select distinct on (k) a from s", &expected);
    };
    // The Answer entry's `rows`: under a `DISTINCT ON`, `ORDER BY` chooses the row that each key
    // keeps, so that it reaches what the other clauses of its `SELECT` reach.
    order_under_distinct_on_decides_rows: for dialect in ["duckdb", "postgresql"] {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "a", "ts"]), ("u", &["k", "x"])];
        let chosen = "select distinct on (k) a from s order by k, ts desc";
        let kept = ["s.a -> t.a copy", "s.k -> t.a rows", "s.ts -> t.a rows"];
        let steps = format!("with c as ({chosen}) select a from c");
        for sql in [chosen, &steps, &format!("select d.a from ({chosen}) as d")] {
            traces_in(dialect, catalog, sql, &kept);
        }
        let held = format!("select x from u where x in ({chosen})");
        let held_kept = ["s.a -> t.x rows", "s.k -> t.x rows", "s.ts -> t.x rows", "u.x -> t.x copy"];
        traces_in(dialect, catalog, &held, &held_kept);
        // The `ORDER BY` of the whole `UNION` keeps every row.
        let whole = "select distinct on (k) a from s union all select x from u order by a";
        traces_in(dialect, catalog, whole, &["s.a -> t.a copy", "s.k -> t.a rows", "u.x -> t.a copy"]);
    };
    a_clause_in_a_cte_reaches_every_column: traces(&[("s", &["a", "b"])],
        "with c as (select a from s where b > 0), d as (select a from c) select a from d",
        &["s.a -> t.a copy", "s.b -> t.a rows"]);
    twin_derived_tables_are_two_steps: assert_eq!(stepped(&[("s", &["id"])], TWINS), [
        vec!["derived_table x 1:49", "derived_table y 1:71"],
        vec!["s.id -> t.id derive"],
        vec!["x.id copy; y.id copy"],
    ]);
    twin_subqueries_of_one_column_are_two_steps: assert_eq!(
        stepped(&[("s", &["a"]), ("u", &["k"])], "select (select max(k) from u) + (select max(k) from u) as x from s"),
        [vec!["subquery - 1:26", "subquery - 1:51"], vec!["u.k -> t.x derive"], vec!["0.- derive; 1.- derive"]]);
    twin_derived_set_operations_are_two_steps: assert_eq!(
        stepped(&[("s", &["id"]), ("u", &["id"])], &TWINS.replace("s)", "s union select id from u)"))[2],
        ["1.id copy, x.id copy; 1.id copy, x.id rows; 4.id copy, y.id copy; 4.id copy, y.id rows",
            "2.id copy, x.id copy; 2.id copy, x.id rows; 5.id copy, y.id copy; 5.id copy, y.id rows"]);
    twin_derived_tables_that_write_no_name_are_two_steps: assert_eq!(
        stepped(&[("s", &["id"])], "select s.id from s, (select 1) x, (select 1) y")[0],
        ["derived_table x -", "derived_table y -"]);
    // A derived table of `VALUES` with an alias stands at its `VALUES`, as one of a `SELECT` at its
    // `SELECT` (`docs/reference/protocol.md`, `steps`), and twins each at its own, as the Write entry places each
    // step, whether its rows read a column, as T-SQL's `CROSS APPLY` of one does, or not; the view's
    // query starts at the offset 17.
    a_derived_table_of_values_is_placed: {
        let placed = |query| stepped(&[("s", &["id"])], query).remove(0);
        assert_eq!(placed("select v.id from (values (1, 'a')) as v (id, name)"), ["derived_table v 1:36"]);
        assert_eq!(placed("select s.id from s, (values (1)) x, (values (1)) y"), [
            "derived_table x 1:39", "derived_table y 1:55",
        ]);
        let applied = "create view t as select v.x from s cross apply (values (s.a), (s.b)) as v (x)";
        let step = &answer_in("tsql", &[("s", &["a", "b"])], applied)["steps"];
        assert_eq!(step, &json!([{"kind": "derived_table", "name": "v", "place": "1:49"}]));
    };
    // PostgreSQL's and DuckDB's `ARRAY (...)` holds a query, a subquery as any other: in a clause its
    // columns decide rows, in the select list the array is computed from them.
    a_query_in_an_array_is_a_subquery: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "x"]), ("u", &["k", "z"]), ("w", &["y"])];
        for (dialect, query) in [
            ("postgresql", "select z from u"),
            ("postgresql", "(select z from u) limit 3"),
            ("postgresql", "with c as (select z from u) select z from c"),
            ("duckdb", "select z from u"),
            ("duckdb", "from u select z"),
        ] {
            traces_in(dialect, catalog, &format!("select k from s where x = array({query})"),
                &["s.k -> t.k copy", "s.x -> t.k rows", "u.z -> t.k rows"]);
            traces_in(dialect, catalog, &format!("select array({query}) as a from s"), &["u.z -> t.a derive"]);
        }
        for query in ["select z from u union select y from w", "(select z from u) union (select y from w)"] {
            traces_in("postgresql", catalog, &format!("select k from s where x = any (array({query}))"),
                &["s.k -> t.k copy", "s.x -> t.k rows", "u.z -> t.k rows", "w.y -> t.k rows"]);
        }
        traces_in("postgresql", catalog, "select k from s where x = array(select z from u where k > 0)",
            &["s.k -> t.k copy", "s.x -> t.k rows", "u.k -> t.k rows", "u.z -> t.k rows"]);
    };
    // `array` may name a table too, which a query in parentheses writes.
    a_query_after_a_table_named_array_is_the_one_written: for (dialect, write) in [
        ("snowflake", "insert into array"),
        ("snowflake", "insert overwrite into array"),
        ("databricks", "insert overwrite table array"),
        ("tsql", "insert array"),
        ("tsql", "insert into dbo.array"),
        ("snowflake", "create table array"),
        ("duckdb", "create table if not exists array"),
    ] {
        let target = write.rsplit(' ').next().expect("a table");
        let catalog: &[(&str, &[&str])] = &[(target, &["k"]), ("u", &["k"])];
        let writes = request_in(dialect, catalog, &[(target, &format!("{write} (select k from u)"))]);
        assert_eq!(outlines(&writes), [[format!("u.k -> {target}.k copy")]], "{dialect}: {write}");
    };
    // A step stands at the word that opens it (`docs/reference/protocol.md`, `steps`), here after each `^`, in
    // the order of the places: DuckDB's may be its `FROM`, which `TRIM`, `EXTRACT`, `SUBSTRING` and
    // `IS DISTINCT FROM` write too, where no query opens; and Databricks's `EXCEPT` after a `*` opens
    // no branch.
    a_step_stands_at_the_word_that_opens_it: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "x"]), ("u", &["k", "z"]), ("t", &["k"])];
        for (dialect, marked) in [
            ("duckdb", "select k from s where k = (^from u select max(z))"),
            ("duckdb", "^from s select k union all ^from u select k"),
            ("duckdb", "^from s select k union all by name ^from u select k"),
            ("duckdb", "^select k from s union ^from u select k"),
            ("duckdb", "(^from u select k) union (^from s select k)"),
            ("duckdb", "select k from (^from u select k, z) d"),
            ("duckdb", "select k from (^from (^select k from s) e select k) d"),
            ("duckdb", "select k from (with ^c as (select k from s) ^from c select k) d"),
            ("duckdb", "with ^c as (from s select k) ^from c select k union all ^from u select k"),
            ("duckdb", "select k from s semi join (^from u select k) e using (k)"),
            ("duckdb", "insert into t ^from s select k union ^from u select k"),
            ("duckdb", "insert into t (k) ^from (^from s select k) d select k union ^select k from u"),
            ("duckdb", "create view t as ^from s select k union ^from u select k"),
            ("duckdb", "insert into t ^from s select k union distinct ^from u select k"),
            ("databricks", "insert into t replace where k is distinct from 1 ^select k from s union ^select k from u"),
            ("duckdb", "select k from (^from s select trim(from k) as k) d"),
            ("duckdb", "select k from (^select trim(from k) as k from s) d"),
            ("duckdb", "select k from (^select extract(year from k) as k from s) d"),
            ("postgresql", "select k from (^select substring(k from 2) as k from s) d"),
            ("postgresql", "select k from (^select (x is distinct from k) as k from s) d"),
            ("databricks", "select k from s where k in (^select * except (z) from u)"),
        ] {
            let places = marked.match_indices('^').enumerate().map(|(before, (at, _))| format!("1:{}", at - before + 1));
            let steps = &answer_in(dialect, catalog, &marked.replace('^', ""))["steps"];
            let found = steps.as_array().expect("steps").iter().map(|step| step["place"].as_str().unwrap_or("none"));
            assert_eq!(found.collect::<Vec<_>>(), places.collect::<Vec<_>>(), "{dialect}: {marked}");
        }
    };
    twin_subqueries_of_two_columns_are_two_steps: assert_eq!(
        stepped(&[("s", &["a"]), ("u", &["k"])],
            "select (select max(k) from u) as a, (select max(k) from u) as b from s"), [
        vec!["subquery - 1:26", "subquery - 1:55"],
        vec!["u.k -> t.a derive", "u.k -> t.b derive"],
        vec!["0.- derive", "1.- derive"],
    ]);
    each_written_branch_is_one_step: assert_eq!(
        stepped(&[("s", &["id"]), ("u", &["id"]), ("w", &["id"])],
            "select id from s union all select id from u union all select id from w"), [
        vec!["branch - 1:18", "branch - 1:45", "branch - 1:72"],
        vec!["s.id -> t.id copy", "u.id -> t.id copy", "w.id -> t.id copy"],
        vec!["0.id copy", "1.id copy", "2.id copy"],
    ]);
    a_filtering_branch_after_two_is_one_step: assert_eq!(
        stepped(&[("s", &["id"]), ("u", &["id"]), ("w", &["id"])],
            "select id from s union select id from u except select id from w"), [
        vec!["branch - 1:18", "branch - 1:41", "branch - 1:65"],
        vec!["s.id -> t.id copy", "u.id -> t.id copy", "w.id -> t.id rows"],
        vec!["0.id copy", "1.id copy", "2.id copy"],
    ]);
    a_filtering_branch_after_two_in_a_cte_decides_its_rows: assert_eq!(
        stepped(&[("s", &["id"]), ("u", &["id"]), ("w", &["id"])],
            "with c as (select id from s except select id from u union select id from w) select id from c")[2],
        ["1.id copy, c.id copy; 1.id copy, c.id rows", "2.id copy, c.id rows", "3.id copy, c.id copy; 3.id copy, c.id rows"]);
}

#[test]
fn paths_too_many_to_follow_are_unknown() {
    // CTEs each of whose columns reads both of the one before: 2^(n - 1) paths per edge, `null`
    // past the protocol's 1,000 reads; three CTEs after the first give their four.
    let chain = |n: usize| {
        let ctes = (1..=n).map(|at| format!(", c{at} as (select a + b as a, a - b as b from c{})", at - 1));
        format!("with c0 as (select a, b from s){} select a from c{n}", ctes.collect::<String>())
    };
    let paths = |n| stepped(&[("s", &["a", "b"])], &chain(n)).pop().expect("the paths");
    assert_eq!(paths(12), ["-", "-"]);
    assert!(paths(3).iter().all(|paths| paths.split("; ").count() == 4), "{:?}", paths(3));
}

#[test]
fn paths_of_a_use_go_down_and_on() {
    // Beside the columns `a` and `b` of the chain above, `k` and `j`, read by the `WHERE` of one CTE
    // alone: 2^(at - 2) routes down from there to `s.k`, each with the 2^(n - at) on to `t.a`. One
    // reference gives 1,000 paths at most, and each side alone stays far below.
    let paths = |n: usize, at: usize| {
        let ctes = (1..=n).map(|to| {
            let (from, kept) = (to - 1, if to == at { format!(" where k{} > 0", to - 1) } else { String::new() });
            let sums = ["a", "k"].iter().zip(["b", "j"]).map(|(one, other)| {
                format!("{one}{from} + {other}{from} as {one}{to}, {one}{from} - {other}{from} as {other}{to}")
            });
            format!(", c{to} as (select {} from c{from}{kept})", sums.collect::<Vec<_>>().join(", "))
        });
        let sql = format!(
            "with c0 as (select a as a0, b as b0, k as k0, j as j0 from s){} select a{n} as a from c{n}",
            ctes.collect::<String>()
        );
        let found = stepped(&[("s", &["a", "b", "k", "j"])], &sql);
        let at = found[1].iter().position(|edge| edge == "s.k -> t.a rows").expect("the edge of the `WHERE`");
        found[2][at].clone()
    };
    assert_eq!(paths(8, 2).split("; ").count(), 64);
    assert_eq!(paths(12, 6), "-");
}

#[test]
fn paths_come_in_the_order_of_the_query() {
    let sql = "select a from (select a from s union all select a from s union all select a from s) d";
    let answer = answer_in("snowflake", &[("s", &["a"])], &format!("create view t as {sql}"));
    let paths = answer["edges"][0]["paths"].as_array().expect("the paths").iter();
    let branches: Vec<_> = paths.filter_map(|path| path[0]["step"].as_u64()).collect();
    assert!(branches.len() == 3 && branches.is_sorted(), "{answer}");
}

#[test]
fn paths_go_through_a_branch_in_parentheses() {
    // As through the same branch without them.
    for operation in ["union all", "intersect", "except"] {
        let sql = format!("with c as (select a from s) (select a from c) {operation} select a from u");
        assert_eq!(stepped(&[("s", &["a"]), ("u", &["a"])], &sql)[2][0], "c.a copy, 1.a copy", "{sql}");
    }
}

#[test]
fn a_column_in_parentheses_is_copied_along_its_path() {
    assert_eq!(stepped(&[("s", &["a"])], "with c as (select (a) as b from s) select b from c")[2], ["c.b copy"]);
}

#[test]
fn a_step_that_two_pieces_hold_is_listed_once() {
    // The rows proposed, that an update reads as `excluded`, are those that the statement inserts.
    let catalog: &[(&str, &[&str])] = &[("s", &["k", "a", "b"]), ("t", &["k", "a", "b"])];
    let insert = "with c as (select k, a from s where b > 0) insert into t (k, a) select k, a from c \
                  on conflict (k) do update set b = excluded.a";
    let steps = &answer_in("postgresql", catalog, insert)["steps"];
    let names: Vec<&str> = steps.as_array().expect("steps").iter().filter_map(|step| step["name"].as_str()).collect();
    assert_eq!(names, ["c", "excluded"], "{steps}");
    let branches = "insert into t replace using (k) select k, a, b from s union select a, k, b from s";
    let steps = &answer_in("databricks", catalog, branches)["steps"];
    let places: Vec<&str> = steps.as_array().expect("steps").iter().filter_map(|step| step["place"].as_str()).collect();
    assert_eq!(places, ["1:33", "1:33", "1:61"], "{steps}");
}

#[test]
fn a_step_that_names_only_an_alias_has_a_place() {
    // The protocol's `place`: null only where the step's own scope writes no name.
    let steps = |list: &str| stepped(&[("s", &["a"])], &format!("select s.a from s, (select {list}) d")).swap_remove(0);
    assert_eq!(steps("1 as x"), ["derived_table d 1:38"]);
    assert_eq!(steps("1"), ["derived_table d -"]);
}

#[test]
fn a_route_visits_a_column_once() {
    // `r` reads itself: the route through its first branch is the one that ends.
    let sql = "with recursive r as (select a, k from s union all select r.a, u.k from r join u on u.k = r.k) \
               select a from r";
    let found = stepped(&[("s", &["a", "k"]), ("u", &["k"])], sql);
    assert_eq!((&*found[1][0], &*found[2][0]), ("s.a -> t.a copy", "1.a copy, r.a copy"));
}

#[test]
fn a_route_through_a_loop_is_listed_from_each_of_its_columns() {
    // Each column of `s` reaches `x` through the first branch alone, then through the second, which swaps the two.
    let sql = "with recursive c as (select a, b from s union all select b, a from c) select a + b as x from c";
    let answer = answer_in("duckdb", &[("s", &["a", "b"])], &format!("create view t as {sql}"));
    let through = |column: &str, other: &str| {
        let hop = |step: usize, column: &str| json!({"step": step, "column": column, "kind": "copy"});
        let first = [hop(1, column), hop(0, column)];
        json!([first, [first[0].clone(), first[1].clone(), hop(2, column), hop(0, other)]])
    };
    for (edge, (column, other)) in all_of(&answer["edges"]).zip([("a", "b"), ("b", "a")]) {
        assert_eq!((&edge["parent"]["column"], &edge["paths"]), (&json!(column), &through(column, other)));
    }
}

#[test]
fn no_route_comes_back_to_a_column_that_it_left() {
    // `x` also decides which rows of the second branch are kept: a way goes round from it to itself.
    let sql =
        "with recursive c (x, y) as (select a, b from s union all select y, x + 1 from c where x < 3) select x from c";
    let answer = answer_in("duckdb", &[("s", &["a", "b"])], &format!("create view t as {sql}"));
    let hop = |(step, column): (usize, &str)| json!({"step": step, "column": column, "kind": "copy"});
    let expected = [vec![(1, "a"), (0, "x")], vec![(1, "b"), (0, "y"), (2, "y"), (0, "x")]];
    let expected: Vec<serde_json::Value> =
        expected.into_iter().map(|route| route.into_iter().map(hop).collect()).collect();
    let found: Vec<serde_json::Value> =
        all_of(&answer["edges"]).flat_map(|edge| all_of(&edge["paths"])).cloned().collect();
    assert_eq!(found, expected);
    // Nor where the second branch reads no column but in what decides its rows.
    let sql = "with recursive c as (select a from s union all select 1 from c where a > 0) select a from c";
    let found = stepped(&[("s", &["a"])], sql);
    assert_eq!(found[1..], [["s.a -> t.a copy"], ["1.a copy, c.a copy"]]);
}

#[test]
fn aliases_that_each_read_the_last_one_twice_are_read_once() {
    // Forty aliases, each twice the one before: 2^40 ways to `a`, all of them the same. Who read each of them would
    // take all the memory of the machine, so the program is stopped where it is not done soon.
    let items = (1..=40).map(|at| format!(", x{} + x{} as x{at}", at - 1, at - 1)).collect::<String>();
    let request = request_in("duckdb", &[("s", &["a"])], &[("t", &format!("select a as x0{items} from s"))]);
    let mut program = binary().stdin(Stdio::piped()).stdout(Stdio::null()).spawn().expect("the program starts");
    program.stdin.take().expect("its input").write_all(request.to_string().as_bytes()).expect("it reads the request");
    let ended = (0..100).find_map(|_| {
        sleep(Duration::from_millis(50));
        program.try_wait().expect("the program is awaited")
    });
    program.kill().expect("the program is stopped");
    assert!(ended.expect("it is done soon").success(), "it answers");
}

#[test]
fn columns_that_are_not_the_parent_are_one_read() {
    // Thirty columns that each read the same forty: from the output column, the thirty, then the
    // parent and the thirty-nine others as one from each, 90 reads, where one for each column of
    // `s` would be 1,230. Each parent has a path through each of the thirty.
    let list = |name: &str, count: usize| (0..count).map(|at| format!("{name}{at}")).collect::<Vec<_>>();
    let (parents, wide) = (list("c", 40), list("y", 30));
    let columns: Vec<&str> = parents.iter().map(String::as_str).collect();
    let items: Vec<String> = wide.iter().map(|name| format!("coalesce({}) as {name}", parents.join(", "))).collect();
    let sql = format!("select coalesce({}) as x from (select {} from s) d", wide.join(", "), items.join(", "));
    let paths = stepped(&[("s", &columns)], &sql).pop().expect("the paths");
    assert_eq!(paths.iter().map(|paths| paths.split("; ").count()).collect::<Vec<_>>(), [30; 40]);
}

#[test]
fn a_column_read_twice_is_one_read() {
    // Twelve CTEs each of whose column reads the one before twice: one path of thirteen hops,
    // where reading each twice would follow 4,096 routes.
    let ctes = (1..=12).map(|at| format!(", c{at} as (select iff(a > 0, a, 0) as a from c{})", at - 1));
    let sql = format!("with c0 as (select a from s){} select a from c12", ctes.collect::<String>());
    let paths = stepped(&[("s", &["a"])], &sql).pop().expect("the paths");
    assert_eq!(paths.iter().map(|paths| paths.split(", ").count()).collect::<Vec<_>>(), [13]);
}

#[test]
fn twin_ctes_of_two_scopes_are_two_steps() {
    // Each derived table reads its own CTE `a`: `d`'s is the first step and `e`'s the third.
    let sql = "select d.id + e.id as id from (with a as (select id from s) select id from a) d, \
        (with a as (select id from s) select id from a) e";
    let answer = answer_in("snowflake", &[("s", &["id"])], &format!("create view t as {sql}"));
    let hop = |step| json!({"step": step, "column": "id", "kind": "copy"});
    assert_eq!(answer["edges"][0]["paths"], json!([[hop(0), hop(1)], [hop(2), hop(3)]]));
}

#[test]
fn an_order_that_another_query_heeds_is_a_hop_through_the_rows_of_its_step() {
    let answered = |sql: &str| answer_in("duckdb", &[("s", &["a", "b"])], &format!("create view t as {sql}"));
    let through = |answer: &serde_json::Value, kind: &str| {
        let edge =
            all_of(&answer["edges"]).find(|edge| edge["parent"]["column"] == "b").expect("the edge of the order");
        assert_eq!(edge["kind"], kind, "{edge}");
        assert_eq!(edge["paths"], json!([[{"step": 0, "column": null, "kind": kind}]]));
    };
    let limited = answered("select a from (select a from s order by b) d limit 3");
    through(&limited, "rows");
    let clauses: Vec<_> =
        all_of(&limited["clauses"]).map(|clause| json!([clause["keyword"], clause["reads"]])).collect();
    assert_eq!(clauses, [json!(["ORDER BY", [{"relation": "s", "column": "b"}]])]);
    // The order in which the rows of a step come is another stop than these rows: a way may go through both.
    let looped = answered(
        "with recursive c as ((select a from s order by b) union all (select a from c limit 1)) select count(*) as n from c",
    );
    let order = all_of(&looped["edges"]).find(|edge| edge["parent"]["column"] == "b").expect("the edge of the order");
    assert_ne!(order["paths"], json!([]), "{order}");
    // The order gives the number its value there, and decides no rows.
    let numbered = answered("select a, row_number() over () as n from (select a from s order by b) d");
    through(&numbered, "derive");
    assert_eq!(numbered["clauses"], json!([]));
}

#[test]
fn windows_named_alike_in_two_queries_are_read_as_written() {
    // Each function names a window of its own query, whatever a query beside it names.
    let sql = "with c as (select sum(a) over w as n, k from s window w as (partition by b)) \
        select sum(n) over w as m from c window w as (partition by k)";
    let answer = answer_in("duckdb", &[("s", &["k", "a", "b"])], &format!("create view t as {sql}"));
    let edges = answer["edges"].as_array().expect("the edges").iter();
    let paths: Vec<_> = edges.map(|edge| json!([edge["parent"]["column"], edge["paths"]])).collect();
    let through = json!([{"step": 0, "column": "n", "kind": "derive"}]);
    let key = json!([{"step": 0, "column": "k", "kind": "copy"}]);
    assert_eq!(paths, [json!(["a", [through]]), json!(["b", [through]]), json!(["k", [key]])]);
}

#[test]
fn a_request_gives_one_answer_each_time() {
    // Claim: answer.OneAnswer
    // The same request gives the same response (`docs/decisions.md`), twins' steps included.
    let first = stepped(&[("s", &["id"])], TWINS);
    assert!((0..8).all(|_| stepped(&[("s", &["id"])], TWINS) == first));
}

#[test]
fn edges_spell_names_as_given() {
    let answers = respond(&request(&[("Raw.Orders", &["Id"])], &[("Stg.T", "select ID as \"Key\" from raw.orders")]));
    assert_eq!(outline(&answers[0]), ["Raw.Orders.Id -> Stg.T.\"Key\" copy"]);
}

#[test]
fn traces_in_each_built_dialect() {
    for dialect in ["snowflake", "tsql", "duckdb", "postgresql", "redshift", "databricks"] {
        assert_eq!(trace_in(dialect, &[("s", &["a"])], "select a as b from s"), ["s.a -> t.b copy"], "{dialect}");
    }
}
