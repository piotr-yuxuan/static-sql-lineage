// SPDX-License-Identifier: EUPL-1.2
//! The columns that a write mentions, and what the commands make of them: which statements fail without a
//! column, and what nothing uses. A column is mentioned where the write cannot run once it is dropped, which
//! each case that DuckDB runs was seen to do there, its column renamed.

use serde_json::{Value, json};

use super::commands::{end, scratch};
use super::{all_of, lines, printed_json, request_in, respond, text};

/// Asserts that `sql`, a query or a statement that fills `t`, mentions all of `expected`, separated by spaces,
/// and nothing else, against `s(k, a, b)`, `u(k, x)` and `t(k, a)`.
#[track_caller]
fn mentions(dialect: &str, sql: &str, expected: &str) {
    let catalog: &[(&str, &[&str])] = &[("s", &["k", "a", "b"]), ("u", &["k", "x"]), ("t", &["k", "a"])];
    let answer = &respond(&request_in(dialect, catalog, &[("t", sql)]))[0];
    assert!(answer["refusal"].is_null(), "{sql}: {answer}");
    let found = answer["mentions"].as_array().expect("mentions").iter();
    let found: Vec<String> = found.map(|end| format!("{}.{}", text(&end["relation"]), text(&end["column"]))).collect();
    assert_eq!(found.join(" "), expected, "{sql}");
}

cases! {
    a_column_that_a_step_alone_reads: mentions("duckdb", "with c as (select k, b from s) select k from c", "s.b s.k");
    a_step_that_nothing_reads: mentions("postgresql", "with c as (select b from s) select k from u", "s.b u.k");
    an_order_that_keeps_every_row: mentions("duckdb", "select k from s order by b", "s.b s.k");
    an_order_by_an_alias: mentions("duckdb", "select k as z from s order by z", "s.k");
    an_order_in_a_step: mentions("duckdb", "select k from (select k from s order by b) d", "s.b s.k");
    a_window_that_nothing_reads: mentions("postgresql", "select k from s window w as (partition by a order by b)",
        "s.a s.b s.k");
    a_star_names_nothing: mentions("duckdb", "select * from s", "");
    a_star_through_a_step_names_nothing: mentions("duckdb", "with c as (select * from s) select * from c", "");
    a_name_that_a_star_of_a_step_gives: mentions("duckdb", "with c as (select * from s) select a from c", "s.a");
    a_name_that_both_stars_of_a_union_give: mentions("duckdb",
        "select a from (select * from s union all select * from s) d", "s.a");
    // The CTEs of a statement are steps of its write, whatever the form of its query.
    a_step_before_an_insert_of_a_pivot: mentions("duckdb",
        "with c as (select k, a, b from s) insert into t (k, a) pivot c on b in ('1') using sum(a) group by k",
        "s.a s.b s.k t.a t.k");
    a_step_before_an_insert_of_an_unpivot: mentions("duckdb",
        "with c as (select k, a from s) insert into t (k, a) unpivot c on a into name n value v", "s.a s.k t.a t.k");
    // Taken by their places: without one of them, the others would move, or be too few.
    a_list_of_names_over_a_star: mentions("postgresql", "with c (p, q) as (select * from s) select p from c", "s.a s.k");
    a_list_of_names_over_a_relation: mentions("postgresql", "select p from s as d (p, q)", "s.a s.k");
    a_star_beside_another_branch: mentions("duckdb",
        "select a from (select * from s union all select *, 1 as y from t) d", "s.a s.b s.k t.a t.k");
    a_star_beside_a_branch_that_names_the_same: mentions("duckdb",
        "select a from (select * from s union all select k, a, b from s) d", "s.a s.b s.k");
    a_star_beside_two_of_the_same: mentions("duckdb", "select a from
        (select * from s where k = 1 union all select * from s where k = 2 union all select * from s) d", "s.a s.k");
    a_star_in_a_branch_paired_by_name: mentions("duckdb",
        "select a from (select * from s union all by name select * from u) d", "s.a");
    the_number_of_a_column_of_a_star: mentions("postgresql", "select a from (select * from s order by 2) d", "s.a s.k");
    a_star_that_a_comparison_takes: mentions("postgresql", "select 1 as n from u where (k, x) in (select * from t)",
        "t.a t.k u.k u.x");
    a_star_that_only_exists: mentions("postgresql", "select k from u where exists (select * from t)", "u.k");
    a_star_that_an_insert_takes: mentions("snowflake", "insert into t (k, a) select u.* from u", "t.a t.k u.k u.x");
    an_order_by_a_name_that_a_star_gives: {
        for dialect in ["databricks", "duckdb", "postgresql", "redshift", "snowflake"] {
            mentions(dialect, "with c as (select * from s order by b) select k from c", "s.b s.k");
        }
        mentions("tsql", "with c as (select top 3 * from s order by b) select k from c", "s.b s.k");
        mentions("duckdb", "with c as (from s order by b) select k from c", "s.b s.k");
        mentions("databricks", "with c as (select * from s sort by b) select k from c", "s.b s.k");
        mentions("databricks", "with c as (select * from s cluster by b) select k from c", "s.b s.k");
    };
    what_the_rows_are_spread_by: mentions("databricks", "select k from s distribute by b", "s.b s.k");
    the_key_of_a_conflict: {
        mentions("postgresql", "insert into t (k) select k from s on conflict (a) do nothing", "s.k t.a t.k");
        mentions("duckdb", "insert into t (k) select k from s on conflict (k) where a > 1 do nothing", "s.k t.a t.k");
    };
    what_a_star_leaves_out: mentions("duckdb", "select * exclude (b) from s", "s.b");
    what_a_star_leaves_out_of_one_source: mentions("duckdb", "select s.* exclude (k), x from s, u", "s.k u.x");
    what_a_star_replaces: mentions("duckdb", "select * replace (1 as b) from s", "s.b");
    what_a_star_renames: mentions("snowflake", "select * rename (b as c) from s", "s.b");
    the_keys_of_a_join: mentions("duckdb", "select x from s join u using (k)", "s.k u.k u.x");
    a_natural_join_names_nothing: mentions("duckdb", "select x from s natural join u", "u.x");
    the_keys_of_a_pivot: mentions("duckdb", "from (pivot s on b in (1) using sum(a) group by k)", "s.a s.b s.k");
    a_query_in_a_pivot_that_is_not_read: mentions("snowflake",
        "select k from s join u on s.k = u.k pivot (sum(a) for b in (select max(x) from u))", "s.k u.k u.x");
    a_query_that_only_exists: mentions("duckdb", "select k from u where exists (select b from s)", "s.b u.k");
    a_name_that_two_sources_have_is_no_mention: mentions("duckdb", "select x from s, u order by k", "u.x");
    the_list_of_an_insert: mentions("duckdb", "insert into t (a) select b from s", "s.b t.a");
    an_insert_without_a_list: mentions("duckdb", "insert into t select k, b from s", "s.b s.k t.a t.k");
    what_an_update_sets_and_reads: mentions("duckdb", "update t set a = u.x from u where u.k = t.k",
        "t.a t.k u.k u.x");
    what_a_delete_reads: mentions("duckdb", "delete from t using u where u.k = t.k", "t.k u.k");
    what_a_merge_reads_and_sets: mentions("snowflake",
        "merge into t using u on t.k = u.k when matched then update set a = u.x", "t.a t.k u.k u.x");
    what_an_insert_gives_back: mentions("duckdb", "insert into t (k) select k from s returning a + 1", "s.k t.a t.k");
    what_an_insert_gives_back_by_its_alias: mentions("postgresql",
        "insert into t as z (k) select k from s returning *, z.a as b, (select max(x) from u)", "s.k t.a t.k u.x");
    what_an_update_gives_back: mentions("postgresql", "update t set k = 1 from s where s.k = 2 returning t.a, s.b",
        "s.b s.k t.a t.k");
    what_an_insert_gives_back_from_its_own_ctes: mentions("postgresql",
        "with c as (select a as z from s) insert into t (k) select k from s returning (select max(z) from c)", "s.a s.k t.k");
    a_column_after_an_item_of_several: mentions("duckdb", "select y from (select unnest(a), k from s) d (x, y)", "s.a s.k");
    what_a_delete_gives_back: mentions("duckdb", "delete from t where k = 1 returning a", "t.a t.k");
    what_a_merge_gives_back: mentions("postgresql",
        "merge into t using u on t.k = u.k when matched then delete returning t.a, u.x", "t.a t.k u.k u.x");
    what_an_insert_puts_out: mentions("tsql", "insert into t (k) output inserted.a select k from s", "s.k t.a t.k");
    what_an_update_puts_out: mentions("tsql",
        "update t set k = 1 output deleted.a, s.b, inserted.* from t join s on s.k = 2", "s.b s.k t.a t.k");
    what_a_delete_puts_out: mentions("tsql", "delete from t output deleted.a where k = 1", "t.a t.k");
    what_a_merge_puts_out: mentions("tsql",
        "merge into t using u on t.k = u.k when matched then delete output $action, deleted.a, u.x;", "t.a t.k u.k u.x");
}

/// The edges and the gaps of `sql`, in `dialect`, against the relations of [`mentions`].
fn traced(dialect: &str, sql: &str) -> [Value; 2] {
    let catalog: &[(&str, &[&str])] = &[("s", &["k", "a", "b"]), ("t", &["k", "a"])];
    let answer = &respond(&request_in(dialect, catalog, &[("t", sql)]))[0];
    [answer["edges"].clone(), answer["gaps"].clone()]
}

#[test]
fn what_a_statement_gives_back_gives_no_edge_and_no_gap() {
    for (dialect, sql, given) in [
        ("duckdb", "insert into t (k) select k from s", " returning a, nosuch"),
        ("postgresql", "update t set k = s.k from s where s.a = t.a", " returning s.b, nosuch"),
        ("duckdb", "delete from t using s where s.a = t.a", " returning a, nosuch"),
    ] {
        assert_eq!(traced(dialect, &format!("{sql}{given}")), traced(dialect, sql), "{sql}");
    }
}

#[test]
fn what_an_insert_gives_back_is_no_reading_of_its_target() {
    let sql = "create view v as select k from t;
insert into t (k) select k from s returning k;
with c as (select a as z from s) insert into t (k) select k from s returning (select max(x) from u where x in (select z from c));
";
    let path = &scratch("given-back.sql", sql);
    let place = |line: usize| format!("{path}:{line}:1");
    let expected = [
        format!("{} t <- s", place(2)),
        format!("{} t <- s, u", place(3)),
        format!("{} v <- t", place(1)),
        "skipped: 0".into(),
    ];
    assert_eq!(lines(&["graph", "--dialect", "postgresql", path]), expected);
}

/// Eight statements over one table, two of which mention `placed_at` and give no edge from it.
const SHOP: &str = "create table orders (id int, amount int, placed_at date, junk int, source int);
create view stg_orders as with o as (select id, amount, placed_at from orders) select id, amount from o;
create view recent as select id from orders order by placed_at;
create view late as select id from orders where placed_at > date '2026-01-01';
create view dated as select id, placed_at from orders;
create view starred as select * exclude (junk) from orders;
create view later as select id from dated order by placed_at;
create view latest as select placed_at from starred;
";

#[test]
fn uses_tells_which_statements_fail_without_a_column() {
    let path = &scratch("shop-uses.sql", SHOP);
    let told = |start: &str| lines(&["uses", "--dialect", "duckdb", start, path]);
    let placed = told("orders.placed_at");
    let expected = [
        "orders.placed_at, which no write fills",
        "fail without it (4): stg_orders, recent, late, dated",
        "fail without a column that its value reaches (2): later, latest",
        "1 orders -> dated: copy placed_at",
    ];
    assert_eq!(placed[..4], expected);
    assert_eq!(told("orders.junk")[1..3], ["fail without it (1): starred", "its value reaches no column"]);
    // A `*` takes it, and still runs without it.
    assert_eq!(told("orders.source")[1..3], ["no write mentions it", "1 orders -> starred: copy source"]);
    let whole = told("orders");
    assert!(whole.contains(&"mentioned, but reach no column: junk".to_string()), "{whole:?}");
    // JSON gives the writes by their ids, for each column that the value reaches.
    let json = printed_json(&["uses", "--json", "--dialect", "duckdb", "orders.placed_at", path]);
    let ids = |lines: &[usize]| lines.iter().map(|line| format!("{path}:{line}:1")).collect::<Vec<_>>();
    let mention = |relation: &str, lines: &[usize]| json!({"column": end(relation, "placed_at"), "writes": ids(lines)});
    let mentions = [mention("orders", &[2, 3, 4, 5]), mention("dated", &[7]), mention("starred", &[8])];
    assert_eq!(json["mentions"], json!(mentions));
    // A depth bounds the edges alone: a statement further on fails all the same.
    let near = lines(&["uses", "--depth", "1", "--dialect", "duckdb", "orders.placed_at", path]);
    assert_eq!(near[..3], expected[..3]);
}

#[test]
fn uses_tells_which_statements_fail_without_a_relation() {
    // `counted` names no column of `orders`, and the insert only fills `kept`: each fails without the relation.
    let sql = "create table orders (id int, amount int);\ncreate table kept (id int);\n\
               create view counted as select count(*) as n from orders;\n\
               create view paid as select id, amount as total from orders;\n\
               insert into kept select id from paid order by total;\n";
    let path = &scratch("shop-relation.sql", sql);
    let told = |start: &str| lines(&["uses", "--dialect", "duckdb", start, path]);
    let expected = [
        "orders, which no write fills",
        "fail without it (2): counted, paid",
        "fail without a column that its value reaches (1): kept",
    ];
    assert_eq!(told("orders")[..3], expected);
    assert_eq!(told("kept")[1], "fail without it (1): kept");
    assert_eq!(told("counted")[1], "no write reads it");
    for (relation, places) in [("orders", &["3:1", "4:1"][..]), ("kept", &["5:1"])] {
        let json = printed_json(&["uses", "--json", "--dialect", "duckdb", relation, path]);
        let expected: Vec<String> = places.iter().map(|place| format!("{path}:{place}")).collect();
        assert_eq!(json["needed_by"], json!(expected), "{relation}");
    }
}

#[test]
fn unused_tells_what_leads_to_no_last_relation() {
    let path = &scratch("shop-unused.sql", SHOP);
    let told = lines(&["unused", "--dialect", "duckdb", path]);
    let expected = [
        "no statement of these files uses what follows, but a dashboard or another query may",
        "a column under a DISTINCT, or in a UNION without ALL, decides the rows of its own relation too",
        "relations that no other write reads (5): stg_orders, recent, late, later, latest",
        "columns that no write mentions, and that lead to none of these relations (3)",
        "  starred: id, amount, source",
        "columns that a write mentions, but that lead to none of these relations (1)",
        "  dated: placed_at",
        "skipped: 0",
    ];
    assert_eq!(told, expected);
}

#[test]
fn a_relation_that_only_its_own_write_reads_is_read_by_no_other() {
    let sql = "create table s (k int);\ncreate table t as select k from s;\ninsert into t select k + 1 as k from t;\n";
    let json = printed_json(&["unused", "--json", "--dialect", "duckdb", &scratch("unused-itself.sql", sql)]);
    assert_eq!((&json["relations"], &json["named"]), (&json!(["t"]), &json!([])));
}

#[test]
fn a_column_that_its_replace_write_does_not_give_is_not_told_unused() {
    // Claim: catalog.Story
    // The view replaces the relation that the list describes, and has its query's columns alone. No statement fills
    // `s`, of which nothing is told.
    let sql = "create table s (a int);\ncreate table t (a int, b int);\ncreate view t as select a from s;\n\
               create view u as select 1 as c from t;\n";
    let json = printed_json(&["unused", "--json", "--dialect", "duckdb", &scratch("unused-replaced.sql", sql)]);
    assert_eq!((&json["unnamed"], &json["named"]), (&json!([end("t", "a")]), &json!([])));
}

#[test]
fn a_column_that_leads_only_to_unused_ones_is_unused_too() {
    let sql = "create table r (k int, a int);\ncreate view one as select k, a from r;\n\
               create view two as select k, a + 1 as b from one;\ncreate view last as select k from two;\n";
    let path = &scratch("unused-chain.sql", sql);
    let json = printed_json(&["unused", "--json", "--dialect", "duckdb", path]);
    let columns = (&json["relations"], &json["unnamed"], &json["named"], &json["untold"]);
    assert_eq!(columns, (&json!(["last"]), &json!([end("two", "b")]), &json!([end("one", "a")]), &json!([])));
}

#[test]
fn what_a_gap_or_a_refusal_may_use_is_told_apart() {
    let sql = "create table r (k int, a int);\ncreate view one as select k, a from r;\n\
               create view two as select one.k from one;\ncreate view last as select x.k from two x;\n\
               create view other as select one.k from one, missing where b > 1;\n";
    let path = &scratch("unused-gap.sql", sql);
    let told = lines(&["unused", "--dialect", "duckdb", path]);
    assert_eq!(told[0], "no write uses what follows, but what is told at the end may, or a dashboard");
    let hidden = "columns of which what is told below may hide a use (1)".to_string();
    let at = told.iter().position(|line| *line == hidden).unwrap_or_else(|| panic!("{told:?}"));
    assert_eq!(told[at + 1], "  one: a");
    assert!(told[at + 2].starts_with("gap: unknown_relation missing in other"), "{told:?}");
    // So may a gap that concerns one column alone.
    let sql = "create view one as select 1 as k, 2 as a;\ncreate view last as select k, nope as z from one;\n";
    let json = printed_json(&["unused", "--json", "--dialect", "duckdb", &scratch("unused-column-gap.sql", sql)]);
    assert_eq!((&json["untold"], &json["unnamed"]), (&json!([end("one", "a")]), &json!([])));
    // A statement that is not read may read anything: the first line says so.
    let path = &scratch("unused-unread.sql", "create view v as select 1 as a;\nexec('select a from v');\n");
    let told = lines(&["unused", "--dialect", "duckdb", path]);
    let head = "no write uses what follows, but what is told at the end may, or a dashboard";
    assert_eq!(told[0], head);
    // So may a statement that is no write.
    let path = &scratch("unused-skipped.sql", "create view v as select 1 as a;\nselect a from v;\n");
    assert_eq!(lines(&["unused", "--dialect", "duckdb", path])[0], head);
    let json = printed_json(&["unused", "--json", "--dialect", "duckdb", path]);
    assert_eq!(json["skipped_by"], json!([{"keyword": "SELECT", "count": 1}]));
}

#[test]
fn what_a_statement_that_is_refused_or_has_a_gap_may_use_is_told_apart() {
    // Refused, a reader may use any column of what it reads, and an `UPDATE`, a `DELETE` or an `INSERT` any of its
    // target; what makes a relation anew uses none of it.
    let script = |target: &str, last: &str| {
        let sql = format!("create table s (k int, a int);\n{target};\ncreate view f as select k from t;\n{last};\n");
        let path = &scratch("unused-refused.sql", &sql);
        let json = printed_json(&["unused", "--json", "--dialect", "duckdb", path]);
        assert_eq!(all_of(&json["refusals"]).chain(all_of(&json["gaps"])).count(), 1, "{last}: {json}");
        (json["unnamed"].clone(), json["untold"].clone())
    };
    let (column, none) = (json!([end("t", "a")]), json!([]));
    for last in [
        "create view g as select nosuch.q from t where a > 0",
        "delete from t where nosuch.q = a",
        "update t set k = nosuch.q where a > 0",
        "insert into t (k, a) select nosuch.q, 1 from s",
        // A gap: `a` may be of `missing`, which nobody describes.
        "delete from t using missing where a > 0",
    ] {
        assert_eq!(script("create view t as select k, a from s", last), (none.clone(), column.clone()), "{last}");
    }
    let anew = script("create table t (k int, a int)", "create table t as select nosuch.q as k, 1 as a from s");
    assert_eq!(anew, (column, none));
}

#[test]
fn a_statement_that_reads_what_nobody_can_name_is_told_of_every_relation() {
    // The tool reads neither T-SQL's name without a schema nor a `DELETE` in a CTE, which both read `queue`: its
    // columns must not be told as ones that nothing uses.
    for (dialect, last) in [
        ("tsql", "create view v as select id, body from Sales..queue"),
        (
            "postgresql",
            "with moved as (delete from queue returning id, body) insert into kept select id, body from moved",
        ),
    ] {
        let sql = format!(
            "create table src (id int, body int);\ncreate table queue (id int, body int);\n\
             create table kept (id int, body int);\ninsert into queue (id, body) select id, body from src;\ncreate view w as select id from queue;\n{last};\n"
        );
        let path = &scratch(&format!("unnamed-{dialect}.sql"), &sql);
        for start in ["queue.body", "queue"] {
            let json = printed_json(&["uses", "--json", "--dialect", dialect, start, path]);
            let gaps: Vec<_> = all_of(&json["gaps"]).filter(|gap| gap["reason"] == "analysis_failed").collect();
            assert_eq!(gaps.len(), 1, "{dialect} {start}: {json}");
        }
        let json = printed_json(&["unused", "--json", "--dialect", dialect, path]);
        assert_eq!([&json["unnamed"], &json["untold"]], [&json!([]), &json!([end("queue", "body")])], "{dialect}");
        assert!(lines(&["unused", "--dialect", dialect, path])[0].contains("what is told at the end may"));
        // It fills nothing on the way back from `queue`.
        let json = printed_json(&["trace", "--json", "--dialect", dialect, "queue.body", path]);
        assert_eq!(json["gaps"], json!([]), "{dialect}");
    }
}

#[test]
fn a_write_that_adds_to_a_relation_that_nobody_describes_is_told() {
    // The entry of Lineage: such a write may mention any column of it, unless it names each one that it fills, and
    // reads none, as the first `insert` does. Nobody knows which columns the second one fills, nor whether the `a` of
    // the two last writes is one of `t`.
    let sql = "create table s (a int);\ncreate table z (x int);\ninsert into t (a) select a from s;\n\
               insert into t select x from z;\nupdate t set b = 1 where a > 0;\n\
               insert into t (b) select x from z returning a;\n";
    let path = &scratch("adds-to-what-nobody-describes.sql", sql);
    let id = |line: usize| json!(format!("{path}:{line}:1"));
    for start in ["t.a", "t"] {
        let json = printed_json(&["uses", "--json", "--dialect", "duckdb", start, path]);
        let unknown = all_of(&json["gaps"]).filter(|gap| gap["reason"] == "unknown_relation");
        assert_eq!(unknown.map(|gap| &gap["write"]).collect::<Vec<_>>(), [&id(4), &id(5), &id(6)], "{start}: {json}");
    }
}

#[test]
fn a_write_that_adds_to_a_relation_further_on_is_told() {
    // The entry of Lineage: each write that mentions a column that this one's value reaches, however far, and the
    // refusal of one that fills a relation on the way without replacing it. The second `insert` reads nothing that
    // comes from `s`, and fails all the same once `t.a` goes with `s.a`.
    let sql = "create table s (a int);\ncreate table z (x int);\ncreate table t (a int);\n\
               insert into t (a) select a from s;\ninsert into t (a) select x from z;\n\
               insert into t (a) select x, x from z;\ncreate view v as select x from z;\n";
    let path = &scratch("adds-further-on.sql", sql);
    let id = |line: usize| format!("{path}:{line}:1");
    for start in ["s.a", "s"] {
        let json = printed_json(&["uses", "--json", "--dialect", "duckdb", "--depth", "2", start, path]);
        let mentions =
            json!([{"column": end("s", "a"), "writes": [id(4)]}, {"column": end("t", "a"), "writes": [id(4), id(5)]}]);
        assert_eq!(json["mentions"], mentions, "{start}");
        let refused = all_of(&json["refusals"]).map(|refusal| (&refusal["write"], &refusal["reason"]));
        assert_eq!(refused.collect::<Vec<_>>(), [(&json!(id(6)), &json!("invalid"))], "{start}");
    }
    // It is no reason to run it again.
    assert_eq!(
        lines(&["graph", "--dialect", "duckdb", "--after", "s", path]),
        [format!("{} t <- s", id(4)), "skipped: 0".into()]
    );
}

#[test]
fn a_refused_insert_is_told_of_the_columns_of_its_target() {
    // It names `u.b`, and fails without it, though nothing of a refused statement is traced.
    let sql = "create table s (k int, a int);\ncreate table u (k int, b int);\n\
               insert into u (k, b) select nosuch.s.k, 1 from s;\n";
    let path = &scratch("uses-refused-insert.sql", sql);
    let refused = |verb: &str, start: &str| {
        all_of(&printed_json(&[verb, "--json", "--dialect", "duckdb", start, path])["refusals"]).count()
    };
    assert_eq!([refused("uses", "u.b"), refused("uses", "u"), refused("uses", "s.a"), refused("trace", "u.b")], [1; 4]);
}

#[test]
fn a_relation_that_an_output_fills_is_told_as_not_read() {
    let sql = "create table t (k int, b int);\ncreate table kept (b int);\n\
               delete from t output deleted.b into kept (b) where k = 1;\ndelete from t output deleted.b;\n";
    let path = &scratch("output-into.sql", sql);
    for (verb, start) in [("trace", "kept.b"), ("uses", "t.b")] {
        let json = printed_json(&[verb, "--json", "--dialect", "tsql", start, path]);
        let not_read = json!([{"place": format!("{path}:3:1"), "detail": "what its OUTPUT puts INTO"}]);
        assert_eq!(json["not_read"], not_read, "{verb}");
    }
    let json = printed_json(&["uses", "--json", "--dialect", "tsql", "t.b", path]);
    let mentions = json!([{"column": end("t", "b"), "writes": [format!("{path}:3:1"), format!("{path}:4:1")]}]);
    assert_eq!(json["mentions"], mentions);
}
