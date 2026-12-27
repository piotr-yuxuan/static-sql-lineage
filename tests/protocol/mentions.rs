// SPDX-License-Identifier: EUPL-1.2
//! The columns that a write mentions. A column is mentioned where the write cannot run once it is dropped, which
//! each case that DuckDB runs was seen to do there, its column renamed.

use super::{request_in, respond, text};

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
    what_a_star_leaves_out: mentions("duckdb", "select * exclude (b) from s", "s.b");
    what_a_star_leaves_out_of_one_source: mentions("duckdb", "select s.* exclude (k), x from s, u", "s.k u.x");
    what_a_star_replaces: mentions("duckdb", "select * replace (1 as b) from s", "s.b");
    what_a_star_renames: mentions("snowflake", "select * rename (b as c) from s", "s.b");
    the_keys_of_a_join: mentions("duckdb", "select x from s join u using (k)", "s.k u.k u.x");
    a_natural_join_names_nothing: mentions("duckdb", "select x from s natural join u", "u.x");
    the_keys_of_a_pivot: mentions("duckdb", "from (pivot s on b in (1) using sum(a) group by k)", "s.a s.b s.k");
    a_query_that_only_exists: mentions("duckdb", "select k from u where exists (select b from s)", "s.b u.k");
    a_name_that_two_sources_have_is_no_mention: mentions("duckdb", "select x from s, u order by k", "u.x");
    the_list_of_an_insert: mentions("duckdb", "insert into t (a) select b from s", "s.b t.a");
    an_insert_without_a_list: mentions("duckdb", "insert into t select k, b from s", "s.b s.k");
    what_an_update_sets_and_reads: mentions("duckdb", "update t set a = u.x from u where u.k = t.k",
        "t.a t.k u.k u.x");
    what_a_delete_reads: mentions("duckdb", "delete from t using u where u.k = t.k", "t.k u.k");
    what_a_merge_reads_and_sets: mentions("snowflake",
        "merge into t using u on t.k = u.k when matched then update set a = u.x", "t.a t.k u.k u.x");
}
