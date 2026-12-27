// SPDX-License-Identifier: EUPL-1.2
//! The scenarios of `docs/reference/concepts.md`, each test named after its identifier, with the
//! defaults of its section Scenarios: Snowflake, one write whose target is `t`, and a
//! catalog of what the query names.

use serde_json::{Value, json};

use super::commands::scratch;
use super::{
    answer_in, answers, clauses_and_expressions, finds, lacks, outline, outlines, refused, request, request_in,
    respond, trace, trace_in, traced, traces, traces_in, walked,
};

const CTE: &str = "with orders as (select id from raw.orders) select id from orders";

/// The two answers of `column.defined-quoted` and its reject, `second` the second query.
fn defined(second: &str) -> Vec<String> {
    outline(&respond(&request(&[("s", &["a"])], &[("u", "select a as \"Total\" from s"), ("v", second)]))[1])
}

/// The answer of `relation.completed-by-defaults`.
fn completed() -> Vec<String> {
    let mut request = request(&[("db.s.orders", &["id"])], &[("t", "select id from orders")]);
    request["defaults"] = json!({"database": "db", "schema": "s"});
    outline(&respond(&request)[0])
}

/// The two answers of `answer.refusal-spreads`.
fn spread() -> Vec<Vec<String>> {
    let writes = [
        ("t", "create view t as select a from s"),
        ("T", "create or replace view t as select a + 1 from s"),
        ("u", "create view u as select a from t"),
    ];
    outlines(&request(&[("s", &["a"])], &writes))
}

/// The two answers of `answer.missing-column-is-a-gap`.
fn missing() -> Vec<Vec<String>> {
    outlines(&request(&[("s", &["a"])], &[("t", "select a, nope from s"), ("u", "select a, nope from t")]))
}

/// The answer of `edge.outer-join-condition`.
fn preserved() -> Vec<String> {
    let query = "select o.id, c.name from o left join c on o.cid = c.id and c.name = 'x'";
    trace(&[("o", &["id", "cid"]), ("c", &["id", "name"])], query)
}

/// The answer of `edge.pivot-groups-and-derives`.
fn pivoted() -> Vec<String> {
    let query = "select * from s pivot (sum(amount) for quarter in ('Q1', 'Q2')) as p";
    trace(&[("s", &["region", "quarter", "amount"])], query)
}

/// The answer of `edge.unpivot-copies-values`.
fn unpivoted() -> Vec<String> {
    trace(&[("s", &["id", "a", "b"])], "select id, metric, val from s unpivot (val for metric in (a, b))")
}

/// The request of `dialect.not-built`.
fn bigquery() -> Value {
    request_in("bigquery", &[("s", &["a"])], &[("t", "select a from s")])
}

/// The two answers of `write.contribute-keeps-columns`.
fn contributed() -> Vec<Vec<String>> {
    let writes = [("t", "insert into t (a) select x from s"), ("u", "create view u as select a, b from t")];
    outlines(&request(&[("t", &["a", "b"]), ("s", &["x"])], &writes))
}

/// The answer to `sql` against the catalog of `write.delete-decides-rows`.
fn deleted(sql: &str) -> Vec<String> {
    trace(&[("t", &["a", "b"]), ("s", &["k"])], sql)
}

/// The second answer of `catalog.refused-contribute-keeps-target`.
fn kept() -> Vec<String> {
    let writes = [("t", "insert into t (a) select x, x from s"), ("u", "create view u as select a from t")];
    let answers = respond(&request(&[("t", &["a"]), ("s", &["x"])], &writes));
    assert_eq!(outline(&answers[0]), ["refused invalid"]);
    outline(&answers[1])
}

/// The second answer of `catalog.broken-contribute-keeps-target`, its first write `broken`.
fn kept_after(broken: &str) -> Vec<String> {
    let answers = respond(&request(&[("t", &["a"])], &[("t", broken), ("u", "create view u as select a from t")]));
    assert_eq!(outline(&answers[0]), ["refused unparsed"], "{broken}");
    outline(&answers[1])
}

/// The two answers of `catalog.list-counts`.
fn listed() -> Vec<Vec<String>> {
    let writes = [("t", "create view t as select a + 1 from s"), ("u", "create view u as select a from t")];
    outlines(&request(&[("s", &["a"]), ("t", &["a"])], &writes))
}

/// The three answers of `catalog.two-queries-differ`.
fn differing() -> Vec<Vec<String>> {
    let writes = [
        ("t", "create view t as select a from s"),
        ("T", "create view t as select a, b from s"),
        ("u", "create view u as select a from t"),
    ];
    outlines(&request(&[("s", &["a", "b"])], &writes))
}

/// The six orders of three writes.
const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

/// The answers of `catalog.order-changes-nothing` to its first, second and third write, given
/// in `order`, each answer found by its place in the response.
fn reordered(order: [usize; 3]) -> Vec<Vec<String>> {
    let writes = [
        ("t", "create view t as select a from s"),
        ("T", "insert into t select a from s"),
        ("u", "create view u as select a from t"),
    ];
    let request = request(&[("s", &["a"])], &order.map(|at| writes[at]));
    let answers = respond(&request);
    assert_eq!(answers.iter().map(|answer| answer["write"].clone()).collect::<Vec<_>>(), order.map(|at| writes[at].0));
    let at = |write: usize| order.iter().position(|&given| given == write).expect("each write is given");
    (0..3).map(|write| outline(&answers[at(write)])).collect()
}

/// The answer of `dialect.tsql-ignores-case`.
fn ignoring_case() -> Vec<String> {
    trace_in("tsql", &[("[dbo].[Orders]", &["[OrderId]"])], "select orderid from dbo.orders")
}

/// The catalog and the write of `write.condition-ends-placed`.
const FILTERED: (&[(&str, &[&str])], &str) = (
    &[("o", &["id", "cid"]), ("c", &["id", "region"])],
    "create view t as select o.id from o left join c on o.cid = c.id where o.id > 0",
);

/// The query of `write.steps-of-ctes`.
const CTES: &str = "with a as (select id, flag from s), b as (select id from a where flag) select id from b";

/// The answer to `create view t as <query>` against `catalog`, as protocol 1 spells it:
/// its steps, each `<kind> <name> <place>`; its outline; and the paths of each edge, `; `
/// between two, each its hops `<step>.<column> <kind>` from the parent, the step by its
/// name or else its index, `-` for null.
pub(super) fn stepped(catalog: &[(&str, &[&str])], query: &str) -> Vec<Vec<String>> {
    let answer = answer_in("snowflake", catalog, &format!("create view t as {query}"));
    let text = |value: &Value| value.as_str().map_or_else(|| value.to_string().replace("null", "-"), str::to_string);
    let all = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let steps = all(&answer["steps"]);
    let named = |at: &Value| {
        let name = steps.get(at.as_u64().map_or(usize::MAX, |at| at as usize)).map(|step| &step["name"]);
        name.filter(|name| name.is_string()).map_or_else(|| text(at), text)
    };
    let hop = |hop: &Value| format!("{}.{} {}", named(&hop["step"]), text(&hop["column"]), text(&hop["kind"]));
    let path = |path: &Value| all(path).iter().map(hop).collect::<Vec<_>>().join(", ");
    let paths = |edge: &Value| match &edge["paths"] {
        Value::Array(paths) => paths.iter().map(path).collect::<Vec<_>>().join("; "),
        unknown => text(unknown),
    };
    let listed =
        steps.iter().map(|step| format!("{} {} {}", text(&step["kind"]), text(&step["name"]), text(&step["place"])));
    vec![listed.collect(), outline(&answer), all(&answer["edges"]).iter().map(paths).collect()]
}

/// The relations of the scenarios that name no other.
const ALL: &[(&str, &[&str])] =
    &[("s", &["k", "a", "b", "f", "g", "x", "y"]), ("u", &["k", "x"]), ("t", &["k", "a", "b"])];

/// What each of `queries`, of a dialect, gives against [`ALL`].
#[track_caller]
fn each(queries: &[(&str, &str)], expected: &[&str]) {
    for (dialect, query) in queries {
        traces_in(dialect, ALL, query, expected);
    }
}

/// What `graph` finds in the script `sql`, named `name`, in `dialect`, without its place.
fn ordered(name: &str, dialect: &str, sql: &str) -> Vec<String> {
    let path = scratch(name, sql);
    finds(&["graph", "--dialect", dialect, &path]).iter().map(|line| line.replace(&path, "")).collect()
}

cases! {
    relation_named_by_a_string: traces(&[("raw.o", &["k"])], "select k from identifier('raw.o')", &["raw.o.k -> t.k copy"]);
    relation_usual_schema: assert_eq!(ordered("usual.sql", "snowflake", "create table db.public.s (a int);\nuse db;\ncreate view v as select a from s;"),
        [":3:1 v <- db.public.s", "skipped: 0"]);
    relation_search_path_names_nothing: assert_eq!(
        ordered("path.sql", "postgresql", "set search_path = z;\ncreate view v as select a from s;"),
        [":2:1 v <- s", "skipped: 1 (SET 1)"]);
    catalog_computed_column_declared: {
        let sql = "create table s (a int sparse, b as (a * 2));\ncreate view t as select a, b from s;";
        let path = scratch("computed.sql", sql);
        for column in ["a", "b"] {
            let found = walked("trace", "tsql", &format!("t.{column}"), &[&path]);
            assert_eq!(found, [format!("s.{column} -> t.{column} copy {path}:2:1"), "skipped: 0".to_string()]);
        }
    };
    write_step_begins_with_from: {
        let query = "create view t as select d.k from (from s select k) as d";
        let answer = answer_in("duckdb", ALL, query);
        assert_eq!(outline(&answer), ["s.k -> t.k copy"]);
        assert_eq!(answer["steps"], json!([{"kind": "derived_table", "name": "d", "place": "1:35"}]));
    };
    write_run_by_sp_executesql: assert_eq!(
        ordered("run.sql", "tsql", "exec dbo.sp_executesql @statement = N'create view v as select a from s'"),
        [":1:1 v <- s", "skipped: 0"]);
    write_run_in_another_database: assert_eq!(
        ordered("other.sql", "tsql", "exec other.sys.sp_executesql @statement = N'create view v as select a from s'"),
        ["not_read: :1:1 dynamic SQL", "skipped: 0"]);
    answer_unknown_target: traces(&[("s", &["x"])], "insert into t (a) select x from s",
        &["s.x -> t.a copy", "gap unknown_relation t -"]);
    answer_star_by_place:
        traces(ALL, "insert into t select * from r", &["gap unknown_relation r -", "gap wildcard r -"]);
    answer_star_as_an_argument: {
        traces(ALL, "select array_construct(*) as x from r", &["gap unattributed_use - -", "gap unknown_relation r -"]);
        let found = trace(ALL, "select array_construct(*) as x from s");
        assert!(!found.is_empty() && found.iter().all(|edge| edge.ends_with(" -> t.x derive")), "{found:?}");
    };
    answer_function_not_followed: traces_in("postgresql", &[], "select f.v from f(1) as f",
        &["gap unattributed_use f -", "gap unresolved_reference - v"]);
    answer_order_read_in_part: {
        let told = ["s.k -> t.k copy", "s.x -> t.k rows"];
        each(&[
            ("snowflake", "select k from (select k from s order by x) d limit 3"),
            ("snowflake", "(select k from (select k from s order by x) d) limit 3"),
            ("duckdb", "select distinct on (k) k from (select k from s order by x) d"),
        ], &told);
        traces_in("duckdb", ALL, "select k, row_number() over () as n from (select k from s order by x) d",
            &["s.k -> t.k copy", "s.x -> t.n derive"]);
        traces(ALL, "select k from (select k from s order by x) d union all select k from u limit 3",
            &["s.k -> t.k copy", "s.x -> t.k rows", "u.k -> t.k copy"]);
    };
    answer_order_read_whole: {
        traces(ALL, "select k from (select k from s order by x) d", &["s.k -> t.k copy"]);
        traces(ALL, "select k, row_number() over w as n from (select k from s order by x) d window w as (order by k)",
            &["s.k -> t.k copy", "s.k -> t.n derive"]);
    };
    edge_own_row: traces(ALL, "update t set a = a + 1", &["t.a -> t.a derive"]);
    edge_when_reaches_its_action: traces(ALL,
        "merge into t using s on t.k = s.k when matched and s.f > 0 then update set a = s.x \
         when not matched and s.g > 0 then insert (b) values (s.y)", &[
        "s.k -> t.k rows",
        "s.f -> t.a rows", "s.k -> t.a rows", "s.x -> t.a copy",
        "s.g -> t.b rows", "s.k -> t.b rows", "s.y -> t.b copy",
    ]);
    edge_second_branch_decides_rows: for operation in ["except", "intersect"] {
        traces(ALL, &format!("select a, b from s {operation} select k, x from u"), &[
            "s.a -> t.a copy", "s.b -> t.a rows", "u.k -> t.a rows", "u.x -> t.a rows",
            "s.a -> t.b rows", "s.b -> t.b copy", "u.k -> t.b rows", "u.x -> t.b rows",
        ]);
    };
    edge_key_decides_rows: {
        let insert = "insert into t (k, a) select k, a from s on conflict (k)";
        let inserted = ["s.k -> t.k copy", "s.a -> t.a copy", "s.k -> t.a rows"];
        traces_in("postgresql", ALL, &format!("{insert} do nothing"), &inserted);
        traces_in("postgresql", ALL, &format!("{insert} do update set b = excluded.a"),
            &[&inserted[..], &["s.a -> t.b copy", "s.k -> t.b rows"]].concat());
    };
    answer_key_not_named: traces_in("duckdb", ALL, "insert or replace into t (k, a) select k, a from s",
        &["s.k -> t.k copy", "s.a -> t.a copy", "gap analysis_failed - -"]);
    edge_union_compares_rows: {
        traces(ALL, "select a, b from s union select k, x from u", &[
            "s.a -> t.a copy", "s.b -> t.a rows", "u.k -> t.a copy", "u.x -> t.a rows",
            "s.a -> t.b rows", "s.b -> t.b copy", "u.k -> t.b rows", "u.x -> t.b copy",
        ]);
        traces(ALL, "select count(*) as n from (select a from s union select k from u) d", &["s.a -> t.n rows", "u.k -> t.n rows"]);
    };
    edge_union_all_compares_rows: {
        traces(ALL, "select a, b from s union all select k, x from u",
            &["s.a -> t.a copy", "u.k -> t.a copy", "s.b -> t.b copy", "u.x -> t.b copy"]);
        traces(ALL, "select count(*) as n from (select a from s union all select k from u) d", &[]);
    };
    edge_branch_in_parentheses: traces(ALL, "select a from s union all (select x from u where k > 0)",
        &["s.a -> t.a copy", "u.k -> t.a rows", "u.x -> t.a copy"]);
    edge_no_branch_lost: traces(ALL, "select a from s where a in (select k from u) union all select x from u",
        &["s.a -> t.a copy", "u.k -> t.a rows", "u.x -> t.a copy"]);
    edge_limit_on_parentheses: each(&[
        ("snowflake", "(select a from s order by b) limit 3"),
        ("snowflake", "(select a from s order by b limit 5) limit 3"),
    ], &["s.a -> t.a copy", "s.b -> t.a rows"]);
    edge_window_by_name: {
        traces(ALL, "select sum(a) over v as n from s window w as (partition by b), v as (w order by k)",
            &["s.a -> t.n derive", "s.b -> t.n derive", "s.k -> t.n derive"]);
        each(&[
            ("snowflake", "select a from s qualify row_number() over w = 1 window w as (partition by b)"),
            ("snowflake", "select a from s window w as (partition by b) order by row_number() over w limit 1"),
        ], &["s.a -> t.a copy", "s.b -> t.a rows"]);
    };
    edge_window_of_its_own_query: traces(ALL,
        "select sum(a) over w as n from s where k in (select max(k) over w from u window w as (partition by x)) \
         window w as (partition by b)",
        &["s.a -> t.n derive", "s.b -> t.n derive", "s.k -> t.n rows", "u.k -> t.n rows", "u.x -> t.n rows"]);
    edge_query_in_an_array: {
        each(&[("duckdb", "select array(select k from u) as x from s")], &["u.k -> t.x derive"]);
        each(&[("postgresql", "select a from s where a = any(array(select k from u))")],
            &["s.a -> t.a copy", "u.k -> t.a rows"]);
    };
    relation_cte_is_a_step: traces(&[("raw.orders", &["id"])], CTE, &["raw.orders.id -> t.id copy"]);
    relation_cte_is_an_end: lacks(&trace(&[("raw.orders", &["id"])], CTE), |line| line.starts_with("orders."));
    column_declared_bare: traces(&[("s", &["amount"])], "select AMOUNT as a from s", &["s.amount -> t.a copy"]);
    column_declared_quoted: {
        let answer = answer_in("snowflake", &[("s", &["\"Amount\""])], "select amount as a from s");
        assert_eq!(outline(&answer), ["gap unresolved_reference - a"]);
        assert!(answer["gaps"][0]["detail"].as_str().is_some_and(|detail| detail.contains("amount")));
    };
    column_folded_by_hand: lacks(&trace(&[("s", &["\"Amount\""])], "select amount as a from s"),
        |line| line.starts_with("s.\"Amount\" -> t.a"));
    relation_completed_by_defaults: assert_eq!(completed(), ["db.s.orders.id -> t.id copy"]);
    relation_defaults_ignored: lacks(&completed(), |line| line == "gap unknown_relation orders -");
    column_defined_quoted: assert_eq!(defined("select \"Total\" as x from u"), ["u.\"Total\" -> v.x copy"]);
    column_defined_folded: {
        let found = defined("select total as x from u");
        lacks(&found, |line| line.starts_with("u.\"Total\" -> v.x"));
        assert_eq!(found, ["gap unresolved_reference - x"]);
    };
    column_defined_through_star: {
        let first = "with c as (select a as \"Total\" from s) select * from c";
        let answers = respond(&request(&[("s", &["a"])], &[("u", first), ("v", "select \"Total\" as x from u")]));
        assert_eq!(outline(&answers[1]), ["u.\"Total\" -> v.x copy"]);
    };
    write_contribute_keeps_columns:
        assert_eq!(contributed(), [vec!["s.x -> t.a copy"], vec!["t.a -> u.a copy", "t.b -> u.b copy"]]);
    write_contribute_as_replace:
        lacks(&contributed()[1], |line| line.starts_with("gap") || line.starts_with("refused"));
    write_delete_decides_rows:
        assert_eq!(deleted("delete from t where a in (select k from s)"), ["s.k -> t.a rows", "s.k -> t.b rows"]);
    write_delete_own_condition: lacks(&deleted("delete from t where b < 0"), |line| line.contains(" -> "));
    write_steps_of_ctes: assert_eq!(stepped(&[("s", &["id", "flag"])], CTES)[..2],
        [vec!["cte a 1:23", "cte b 1:54"], vec!["s.flag -> t.id rows", "s.id -> t.id copy"]]);
    write_output_expression_placed: {
        clauses_and_expressions("snowflake", &[("s", &["a"])], "create view t as select a + 1 as b from s", &["1:25 1:29"]);
        traces(&[("s", &["a"])], "create view t as select a + 1 as b from s", &["s.a -> t.b derive"]);
    };
    write_condition_ends_placed: {
        let answer = answer_in("snowflake", FILTERED.0, FILTERED.1);
        let words = |clause: &Value| ["keyword", "place", "end"].map(|key| clause[key].as_str().unwrap_or("-")).join(" ");
        let listed: Vec<String> = answer["clauses"].as_array().into_iter().flatten().map(words).collect();
        assert!(["ON 1:49 1:63", "WHERE 1:65 1:78"].iter().all(|clause| listed.contains(&clause.to_string())), "{listed:?}");
    };
    answer_clauses_name_filters: {
        traces(FILTERED.0, FILTERED.1, &["c.id -> t.id rows", "o.cid -> t.id rows", "o.id -> t.id copy"]);
        clauses_and_expressions("snowflake", FILTERED.0, FILTERED.1,
            &["ON 1:49 1:63 c.id, o.cid", "WHERE 1:65 1:78 o.id", "1:25 1:28"]);
    };
    answer_clauses_only_from_rows: {
        let answer = answer_in("snowflake", FILTERED.0, FILTERED.1);
        let reads = answer["clauses"].as_array().into_iter().flatten().filter_map(|clause| clause["reads"].as_array());
        assert!(reads.flatten().any(|read| *read == json!({"relation": "o", "column": "id"})), "{answer}");
    };
    answer_clause_holds_its_subquery: {
        let (catalog, sql): (&[(&str, &[&str])], _) = (&[("s", &["a"]), ("u", &["k"])], "create view t as select a from s where a in (select k from u)");
        assert_eq!(stepped(catalog, &sql[17..])[..2], [vec!["subquery - 1:46"], vec!["s.a -> t.a copy", "u.k -> t.a rows"]]);
        clauses_and_expressions("snowflake", catalog, sql, &["WHERE 1:34 1:61 s.a, u.k", "1:25 1:25"]);
    };
    write_unnamed_output: traces(&[("s", &["a"])], "select a + 1 from s", &["refused unnamed_column"]);
    write_engine_label: lacks(&trace(&[("s", &["a"])], "select a + 1 from s"), |line| line.contains("-> t._col_"));
    write_duplicate_output: traces(&[("s", &["a"])], "select a, a as A from s", &["refused duplicate_column"]);
    write_quoted_as_duplicate:
        lacks(&trace(&[("s", &["a"])], "select a, a as \"a\" from s"), |line| line.starts_with("refused"));
    edge_alias_is_copy: traces(&[("s", &["id"])], "select id as order_id from s", &["s.id -> t.order_id copy"]);
    edge_coalesce_is_derive: traces(&[("s", &["a"])], "select coalesce(a, 0) as a from s", &["s.a -> t.a derive"]);
    edge_order_without_limit: traces(&[("s", &["a", "b"])], "select a from s order by b", &["s.a -> t.a copy"]);
    edge_order_is_rows:
        lacks(&trace(&[("s", &["a", "b"])], "select a from s order by b"), |line| line.starts_with("s.b "));
    edge_path_through_ctes: assert_eq!(stepped(&[("s", &["id", "flag"])], CTES)[1..],
        [vec!["s.flag -> t.id rows", "s.id -> t.id copy"], vec!["a.flag copy, b.id rows", "a.id copy, b.id copy"]]);
    edge_path_through_derived_table: assert_eq!(stepped(&[("s", &["id"])], "select x from (select id as x from s) d"),
        [vec!["derived_table d 1:33"], vec!["s.id -> t.x copy"], vec!["d.x copy"]]);
    edge_paths_of_a_union: assert_eq!(
        stepped(&[("s", &["id"]), ("u", &["id"])], "select id from s union all select id from u"), [
        vec!["branch - 1:18", "branch - 1:45"],
        vec!["s.id -> t.id copy", "u.id -> t.id copy"],
        vec!["0.id copy", "1.id copy"],
    ]);
    edge_path_through_subquery: assert_eq!(
        stepped(&[("s", &["id"]), ("u", &["k"])], "select id from s where id in (select k from u)"),
        [vec!["subquery - 1:48"], vec!["s.id -> t.id copy", "u.k -> t.id rows"], vec!["", "0.k copy"]]);
    edge_path_through_exists: assert_eq!(
        stepped(&[("s", &["id"]), ("u", &["k"])], "select id from s where exists (select 1 from u where u.k = s.id)"),
        [vec!["subquery - 1:49"], vec!["s.id -> t.id copy", "u.k -> t.id rows"], vec!["0.- rows", "0.- rows"]]);
    edge_path_splits_edge: assert_eq!(
        stepped(&[("s", &["id"])],
            "with a as (select id from s), b as (select id from s) select a.id + b.id as id from a, b")[1..],
        [vec!["s.id -> t.id derive"], vec!["a.id copy; b.id copy"]]);
    edge_distinct_as_group_by: traces(&[("s", &["a", "b"])], "select distinct a, b from s",
        &["s.a -> t.a copy", "s.b -> t.a rows", "s.a -> t.b rows", "s.b -> t.b copy"]);
    edge_distinct_without_rows:
        assert_ne!(trace(&[("s", &["a", "b"])], "select distinct a, b from s"), ["s.a -> t.a copy", "s.b -> t.b copy"]);
    edge_outer_join_condition: assert_eq!(preserved(), [
        "c.id -> t.id rows",
        "c.name -> t.id rows",
        "o.cid -> t.id rows",
        "o.id -> t.id copy",
        "c.id -> t.name rows",
        "c.name -> t.name copy",
        "o.cid -> t.name rows",
    ]);
    edge_outer_join_preserves: {
        let found = preserved();
        let reaches = |parent: &str| found.iter().any(|line| line.starts_with(&format!("{parent} -> t.id ")));
        assert!(reaches("c.id") && reaches("c.name"), "{found:?}");
    };
    edge_pivot_groups_and_derives: assert_eq!(pivoted(), [
        "s.region -> t.region copy",
        "s.amount -> t.\"'Q1'\" derive", "s.quarter -> t.\"'Q1'\" derive", "s.region -> t.\"'Q1'\" rows",
        "s.amount -> t.\"'Q2'\" derive", "s.quarter -> t.\"'Q2'\" derive", "s.region -> t.\"'Q2'\" rows",
    ]);
    edge_pivot_for_decides_rows: lacks(&pivoted(), |line| {
        line == "s.quarter -> t.\"'Q1'\" rows" || line.starts_with("s.quarter -> t.region ")
    });
    edge_unpivot_copies_values: assert_eq!(unpivoted(), [
        "s.a -> t.id rows", "s.b -> t.id rows", "s.id -> t.id copy",
        "s.a -> t.metric rows", "s.b -> t.metric rows",
        "s.a -> t.val copy", "s.b -> t.val copy",
    ]);
    edge_unpivot_name_copied: lacks(&unpivoted(), |line| line == "s.a -> t.metric copy");
    answer_silent_none: assert!(!trace(&[], "select * from r").is_empty());
    // Claim: answer.Story
    // Claim: catalog.NothingStale
    answer_refusal_spreads: assert_eq!(spread()[1..], [["refused unnamed_column"], ["gap unknown_relation t -"]]);
    answer_stale_shape: lacks(&spread()[2], |line| line == "t.a -> u.a copy");
    answer_missing_column_is_a_gap: assert_eq!(missing(),
        [vec!["s.a -> t.a copy", "gap unresolved_reference - nope"], vec!["t.a -> u.a copy", "t.nope -> u.nope copy"]]);
    answer_missing_column_refuses:
        lacks(&missing().concat(), |line| line.starts_with("refused") || line == "gap unknown_relation t -");
    catalog_refused_contribute_keeps_target: assert_eq!(kept(), ["t.a -> u.a copy"]);
    catalog_refused_contribute_as_unknown: lacks(&kept(), |line| line == "gap unknown_relation t -");
    catalog_broken_contribute_keeps_target: for broken in [
        "insert into t (a) select from where",
        "with c as (select a from s) insert into t (a) select from where",
        "with c as (select a from s) update t set a = from c",
        "update t set a = from s",
        "delete from t where where",
        "merge into t using s on when matched",
    ] {
        assert_eq!(kept_after(broken), ["t.a -> u.a copy"], "{broken}");
    };
    catalog_broken_contribute_as_unknown:
        lacks(&kept_after("insert into t (a) select from where"), |line| line == "gap unknown_relation t -");
    // Claim: catalog.TheListCounts
    catalog_list_counts: assert_eq!(listed(), [["refused unnamed_column"], ["t.a -> u.a copy"]]);
    catalog_list_forgotten: lacks(&listed().concat(), |line| line == "gap unknown_relation t -");
    // Claim: catalog.NeverOneOfTwo
    catalog_two_queries_differ: assert_eq!(differing()[2], ["gap unknown_relation t -"]);
    catalog_one_of_two_queries: lacks(&differing()[2], |line| line == "t.a -> u.a copy");
    catalog_order_changes_nothing: {
        // An edge spells its target as its write names it.
        let expected = [["s.a -> t.a copy"], ["s.a -> T.a copy"], ["t.a -> u.a copy"]];
        for order in ORDERS {
            assert_eq!(reordered(order), expected, "{order:?}");
        }
    };
    catalog_reader_given_first: lacks(&reordered([2, 0, 1]).concat(), |line| line == "gap unknown_relation t -");
    catalog_unknown_relation: traces(&[], "select a from r", &["gap unknown_relation r -"]);
    catalog_columns_guessed: lacks(&trace(&[], "select a from r"), |line| line.starts_with("r.a "));
    dialect_not_built: refused(&bigquery(), "bigquery");
    dialect_generic_fallback: assert!(answers(bigquery().to_string().as_bytes()).stdout.is_empty());
    dialect_tsql_ignores_case: assert_eq!(ignoring_case(), ["[dbo].[Orders].[OrderId] -> t.orderid copy"]);
    dialect_tsql_delimited_as_exact: lacks(&ignoring_case(), |line| line.starts_with("refused"));
    dialect_postgresql_lowers_unquoted: traces_in("postgresql", &[("\"orders\"", &["\"orderid\""])],
        "select OrderId from Orders", &["\"orders\".\"orderid\" -> t.OrderId copy"]);
    dialect_postgresql_unquoted_as_exact: lacks(
        &trace_in("postgresql", &[("\"orders\"", &["\"orderid\""])], "select OrderId from Orders"),
        |line| line.starts_with("refused") || line.starts_with("gap unknown_relation"));
    dialect_redshift_ignores_case: traces_in("redshift", &[("\"Orders\"", &["\"OrderId\""])],
        "select orderid from orders", &["\"Orders\".\"OrderId\" -> t.orderid copy"]);
    dialect_redshift_quoted_as_exact: lacks(
        &trace_in("redshift", &[("\"Orders\"", &["\"OrderId\""])], "select orderid from orders"),
        |line| line.starts_with("refused") || line.starts_with("gap unknown_relation"));
    dialect_databricks_ignores_case: traces_in("databricks", &[("`Orders`", &["`OrderId`"])],
        "select orderid from orders", &["`Orders`.`OrderId` -> t.orderid copy"]);
    dialect_databricks_quoted_as_exact: lacks(
        &trace_in("databricks", &[("`Orders`", &["`OrderId`"])], "select orderid from orders"),
        |line| line.starts_with("refused") || line.starts_with("gap unknown_relation"));
}

#[test]
fn answer_unknown_star() {
    let found = trace(&[], "select * from r");
    assert_eq!(found[0], "gap unknown_relation r -");
    assert!(matches!(found.as_slice(), [_, wildcard] if wildcard.starts_with("gap wildcard ")), "{found:?}");
}

#[test]
fn answer_star_gives_the_list() {
    // Claim: answer.FromItsNamesake
    let unknown = ["gap unknown_relation r -", "gap wildcard r -"];
    let edges = ["r.a -> t.a copy", "r.b -> t.b copy"];
    let answers = respond(&request(&[("t", &["a", "b"])], &[("t", "select * from r")]));
    assert_eq!(outline(&answers[0]), [&edges[..], &unknown].concat());
    // The columns are the list's, which the query does not tell.
    assert_eq!(answers[0]["columns"], Value::Null);
}

#[test]
fn answer_star_guesses_its_relation() {
    lacks(&trace(&[("t", &["a", "b"])], "select * from r, q"), |line| line.contains("->"));
}

/// The script of `catalog.declared-by-create-table`, read by the commands.
pub(super) const DECLARED: &str = "tests/scripts/snowflake/04-declared.sql";

#[test]
fn catalog_declared_by_create_table() {
    for (column, declared_as) in [("t.a", "a"), ("t.\"B\"", "\"B\"")] {
        let found = traced("trace", "snowflake", column, &[DECLARED]);
        let edge = json!({
            "parent": {"relation": "s", "column": declared_as},
            "child": {"relation": "t", "column": declared_as},
            "kind": "copy",
            "writes": [format!("{DECLARED}:2:1")],
            "depth": 1,
        });
        assert_eq!((&found["edges"], &found["gaps"]), (&json!([edge]), &json!([])), "{column}");
    }
}

#[test]
fn catalog_declaration_as_a_write() {
    let targets = finds(&["graph", "--dialect", "snowflake", DECLARED]);
    assert!(!targets.iter().any(|line| line.split(' ').nth(1) == Some("s")), "{targets:?}");
    let gaps = traced("trace", "snowflake", "t.a", &[DECLARED])["gaps"].clone();
    let unknown = |gap: &Value| gap["reason"] == "unknown_relation" && gap["relation"] == "s";
    assert!(!gaps.as_array().is_some_and(|gaps| gaps.iter().any(unknown)), "{gaps}");
}
