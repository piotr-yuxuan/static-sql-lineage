// SPDX-License-Identifier: EUPL-1.2
//! Output columns through a `*`, each a `copy` as the Edge entry of `docs/concepts.md`
//! says, and named as what the `*` reads names it, as its Relation entry says.

use serde_json::{Value, json};

use super::{answered, outline, request, request_in, respond, trace_in, traces, traces_in};

/// Two relations with the columns `k` and `a` in common, and `w2` with `w`'s columns in
/// another order.
const COMMON: &[(&str, &[&str])] = &[("s", &["k", "a", "b"]), ("w", &["k", "a", "y"]), ("w2", &["y", "a", "k"])];

/// The output columns of the answer to `sql` against `COMMON` in `dialect`.
fn columns_in(dialect: &str, sql: &str) -> Value {
    respond(&request_in(dialect, COMMON, &[("t", sql)]))[0]["columns"].clone()
}

cases! {
    a_star_copies_each_column:
        answered(&[("s", &["a", "b"])], "select * from s", json!(["a", "b"]), &["s.a -> t.a copy", "s.b -> t.b copy"]);
    a_qualified_star_reads_its_relation: traces(&[("s", &["k", "a"]), ("u", &["k", "c"])],
        "select x.* from s as x join u on x.k = u.k",
        &["s.k -> t.k copy", "u.k -> t.k rows", "s.a -> t.a copy", "s.k -> t.a rows", "u.k -> t.a rows"]);
    a_star_over_a_derived_table_keeps_its_quoting: answered(&[("s", &["a"])],
        "select * from (select a as \"X\" from s) d", json!(["\"X\""]), &["s.a -> t.\"X\" copy"]);
    exclude_drops_a_column: traces(&[("s", &["a", "b"])], "select * exclude (B) from s", &["s.a -> t.a copy"]);
    rename_renames_a_column: traces(&[("s", &["a", "b"])], "select * rename (a as \"Aa\") from s",
        &["s.a -> t.\"Aa\" copy", "s.b -> t.b copy"]);
    replace_keeps_the_name: traces(&[("s", &["a", "b"])], "select * replace (a + 1 as b) from s",
        &["s.a -> t.a copy", "s.a -> t.b derive"]);
    a_star_over_a_join_lists_both_relations: answered(&[("s", &["k", "a"]), ("u", &["j", "c"])],
        "select * from s join u on s.k = u.j", json!(["k", "a", "j", "c"]), &[
        "s.k -> t.k copy",
        "u.j -> t.k rows",
        "s.a -> t.a copy",
        "s.k -> t.a rows",
        "u.j -> t.a rows",
        "s.k -> t.j rows",
        "u.j -> t.j copy",
        "s.k -> t.c rows",
        "u.c -> t.c copy",
        "u.j -> t.c rows",
    ]);
    using_keys_come_first: for dialect in ["snowflake", "postgresql", "redshift", "databricks"] {
        assert_eq!(columns_in(dialect, "select * from s join w using (a, k)"), json!(["a", "k", "b", "y"]), "{dialect}");
        assert_eq!(columns_in(dialect, "select * from w2 join s using (k, a)"), json!(["k", "a", "y", "b"]), "{dialect}");
    };
    using_keys_stay_in_place_in_duckdb: {
        assert_eq!(columns_in("duckdb", "select * from s join w using (a, k)"), json!(["k", "a", "b", "y"]));
        assert_eq!(columns_in("duckdb", "select * from w2 join s using (k, a)"), json!(["y", "a", "k", "b"]));
    };
    natural_join_merges_common_columns: {
        assert_eq!(columns_in("snowflake", "select * from s natural join w"), json!(["k", "a", "b", "y"]));
        assert_eq!(columns_in("snowflake", "select * from w2 natural join s"), json!(["a", "k", "y", "b"]));
    };
    a_star_with_a_duplicate_name_is_refused: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "a", "b"]), ("w", &["k", "a", "y"]), ("v", &["k", "z"])];
        traces(catalog, "select * from s join v on s.k = v.k", &["refused duplicate_column"]);
        traces(catalog, "select * from s join w using (k) join v using (k)", &["refused duplicate_column"]);
    };
    a_star_in_polyglots_other_order_is_matched_by_name: answered(&[("s", &["a", "k"]), ("u", &["k", "c"])],
        "select * from s join u using (k)", json!(["k", "a", "c"]), &[
        "s.k -> t.k copy",
        "u.k -> t.k copy",
        "s.a -> t.a copy",
        "s.k -> t.a rows",
        "u.k -> t.a rows",
        "s.k -> t.c rows",
        "u.c -> t.c copy",
        "u.k -> t.c rows",
    ]);
    // `ANY` or a subquery gives a pivot the columns of the values that the data holds; SQL
    // Server's documentation does not order a pivot's columns; Snowflake's does not name the
    // column of a string holding a quote, nor state the case of an aggregate's alias, which it
    // adds to each column's name; and polyglot-sql does not read a pivot or an unpivot that
    // follows a join.
    a_star_over_a_pivot_of_unknown_columns_is_a_wildcard_gap: for (dialect, from) in [
        ("snowflake", "s pivot (sum(x) for q in (any order by q)) as p"),
        ("snowflake", "s pivot (sum(x) for q in (select q from s)) as p"),
        ("tsql", "s pivot (sum(x) for q in ([Q1], [Q2])) as p"),
        ("snowflake", "s pivot (sum(x) for q in ('it''s', 'Q2')) as p"),
        ("snowflake", "s pivot (sum(x) as total for q in ('Q1')) as p"),
        // Snowflake's `IN` takes values, which name its columns, or `ANY` or a subquery: an
        // identifier names none (the Relation entry, `Name::of_pivot_value`, "as Snowflake names it").
        ("snowflake", "s pivot (sum(x) for q in (q1, q2)) as p"),
        ("snowflake", "s join u on s.k = u.j pivot (sum(y) for q in ('Q1', 'Q2'))"),
        ("snowflake", "s join u on s.k = u.j unpivot (v for n in (x, y))"),
    ] {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "q", "x"]), ("u", &["j", "y"])];
        traces_in(dialect, catalog, &format!("select * from {from}"), &["gap wildcard - -"]);
    };
    a_column_after_a_comment_is_named: {
        let list = "select a,\n  -- the second\n  b\nfrom s";
        traces(&[("s", &["a", "b"])], list, &["s.a -> t.a copy", "s.b -> t.b copy"]);
        let star = format!("with c as ({list}) select * from c");
        traces(&[("s", &["a", "b"])], &star, &["s.a -> t.a copy", "s.b -> t.b copy"]);
    };
    // A comment bears on nothing: `x.*` on the line after one copies every column of `x`.
    a_qualified_star_after_a_comment_copies:
        for dialect in ["snowflake", "tsql", "duckdb", "postgresql", "redshift", "databricks"] {
            for comment in ["-- all", "/* all */"] {
                let sql = format!("select\n{comment}\nx.* from s as x");
                traces_in(dialect, &[("s", &["k", "a"])], &sql, &["s.k -> t.k copy", "s.a -> t.a copy"]);
            }
        };
    // Mapped by position, a `*` over `USING` maps in the dialect's order, keys first but in
    // DuckDB (the Write entry): a gap where the engine's order is another; else its edges.
    a_positional_star_over_using_is_a_gap: {
        let catalog: &[(&str, &[&str])] =
            &[("s", &["a", "k"]), ("s2", &["k", "a"]), ("u", &["x", "k"]), ("t", &["p", "q", "r"])];
        let values = |dialect, sql: &str| -> Vec<String> {
            trace_in(dialect, catalog, sql).into_iter().filter(|line| !line.ends_with(" rows")).collect()
        };
        let merged = "select * from s join u using (k)";
        let swapped = [
            format!("insert into t {merged}"),
            format!("insert into t select * from ({merged}) d"),
            format!("create view t (p, q, r) as {merged}"),
            format!("select d.p from ({merged}) as d (p, q, r)"),
            format!("select d.p from ({merged} union all {merged}) as d (p, q, r)"),
            format!("with c (p, q, r) as ({merged} union all {merged}) select p from c"),
            format!("select d.p from (select * from ({merged}) e) as d (p, q, r)"),
            format!("with e as ({merged}) select d.p from (select * from e) as d (p, q, r)"),
        ];
        for sql in swapped {
            assert_eq!(values("snowflake", &sql), ["gap analysis_failed - -"], "{sql}");
        }
        let keyed = ["s.k -> t.p copy", "u.k -> t.p copy", "s.a -> t.q copy", "u.x -> t.r copy"];
        assert_eq!(values("snowflake", &format!("insert into t select k, a, x from ({merged}) d")), keyed);
        let leading = keyed.map(|edge| edge.replace("s.", "s2."));
        assert_eq!(values("snowflake", "insert into t select * from s2 join u using (k)"), leading);
        let duckdb = ["s.a -> t.p copy", "s.k -> t.q copy", "u.k -> t.q copy", "u.x -> t.r copy"];
        assert_eq!(values("duckdb", &format!("insert into t {merged}")), duckdb);
        assert_eq!(values("duckdb", &format!("select d.p from ({merged}) as d (p, q, r)")), ["s.a -> t.p copy"]);
    };
    an_unnamed_output_through_a_star_is_a_wildcard_gap:
        traces(&[("s", &["a"])], "with c as (select a + 1 from s) select * from c", &["gap wildcard - -"]);
}

#[test]
fn a_star_over_one_undescribed_relation_gives_the_listed_columns() {
    // The protocol's *What the catalog knows*: the listed columns that no other item names come
    // from their namesakes, through CTEs too, and what else the query does with them is told.
    let unknown = ["gap unknown_relation r -", "gap wildcard r -"];
    let (a, b) = ("r.a -> t.a copy", "r.b -> t.b copy");
    let told: [(&[&str], &str, &[&str]); 7] = [
        (&["a", "b"], "select x.* from r as x where x.a > 0 and x.z > 0", &[a, "r.a -> t.b rows", b]),
        (&["a", "b"], "with c as (select * from r) select * from c", &[a, b]),
        (&["a", "b"], "select * exclude (z) from r", &[a, b]),
        (&["a", "b", "c"], "select *, 1 as c from r", &[a, b]),
        (&["c", "a", "b"], "select a + 1 as c, * from r", &["r.a -> t.c derive", a, b]),
        (&["a", "b", "c"], "with c as (select * from r) select *, a + 1 as c from c", &[a, b, "r.a -> t.c derive"]),
        (&["a", "b"], "select * from r union all select * from r", &[a, b]),
    ];
    for (listed, sql, edges) in told {
        traces(&[("t", listed)], sql, &[edges, &unknown].concat());
    }
    // No namesake: the relation joined to itself; a column renamed; a column more, or one less,
    // than the list has, or another order; and an item without a name.
    let untold = [
        "select * from r as x join r as y on x.a = y.b",
        "select * rename (z as b) from r",
        "select *, 1 as c from r",
        "select b, a, * exclude (a, b) from r",
        "select *, a + 1 from r",
    ];
    for sql in untold {
        traces(&[("t", &["a", "b"])], sql, &unknown);
    }
    // By their places: a statement's column list, and an `INSERT`.
    for sql in ["create view t (a, b) as select * from r", "insert into t select * from r"] {
        traces(&[("t", &["a", "b"])], sql, &unknown);
    }
}

#[test]
fn a_star_over_a_cte_with_a_column_list_is_a_wildcard_gap() {
    let firsts = [
        "with c (x) as (select a from s) select * from c",
        "select * from (select a from s) as d (x)",
        "select * from s as d (x)",
    ];
    for first in firsts {
        let answers = respond(&request(&[("s", &["a"])], &[("u", first), ("v", "select a as z from u")]));
        assert_eq!(answers[0]["columns"], Value::Null, "{first}");
        assert_eq!(outline(&answers[0]), ["gap wildcard - -"], "{first}");
        assert_eq!(outline(&answers[1]), ["gap unknown_relation u -"], "{first}");
    }
}
