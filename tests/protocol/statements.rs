// SPDX-License-Identifier: EUPL-1.2
//! Writes given as statements, as the Write entry reads them: replace statements,
//! contribute statements, and the statements that are not writes. Expectations from it, the
//! owner's rulings, and checks on Snowflake.

use serde_json::{Value, json};

use super::{all_of, answer_in, answered, end, outline, outlines, request, request_in, respond, trace_in, traces_in};

/// The probe's relations: `s` and `u` read, `t` the target of most writes.
const CATALOG: &[(&str, &[&str])] = &[("s", &["k", "x", "y", "flag"]), ("u", &["k", "z"]), ("t", &["k", "a", "b"])];

/// The request of `writes`, each a target, also its id, and its SQL, in `dialect`
/// against `CATALOG`.
fn writes(dialect: &str, writes: &[(&str, &str)]) -> Value {
    request_in(dialect, CATALOG, writes)
}

/// The outline of each answer to `writes` in `dialect`.
fn traced(dialect: &str, writes: &[(&str, &str)]) -> Vec<Vec<String>> {
    outlines(&self::writes(dialect, writes))
}

/// Asserts that the outline of the answer to `sql`, its target `t`, in `dialect` against
/// `CATALOG` is `expected`.
#[track_caller]
fn expect(dialect: &str, sql: &str, expected: &[&str]) {
    traces_in(dialect, CATALOG, sql, expected);
}

cases! {
    a_view_column_list_renames_its_outputs: {
        answered(CATALOG, "create view t (kk, \"Xx\") as select k, x from s", json!(["kk", "\"Xx\""]),
            &["s.k -> t.kk copy", "s.x -> t.\"Xx\" copy"]);
        expect("tsql", "create view t (kk, [Xx]) as select k, x from s", &["s.k -> t.kk copy", "s.x -> t.[Xx] copy"]);
    };
    // A view's first branch in parentheses is read, after `AS` as after dbt's `(`; one that
    // holds its own `LIMIT`, `ORDER BY`, `WITH` or set operation stays refused, as
    // `docs/reference/differences.md` says, since without its parentheses it would mean another query.
    a_view_whose_first_branch_is_parenthesized_is_read: {
        let expected = ["s.k -> t.k copy", "u.k -> t.k copy", "s.x -> t.x copy", "u.z -> t.x copy"];
        let union = "(select k, x from s) union all (select k, z from u)";
        for query in [union.to_string(), format!("(\n  {union}\n)")] {
            expect("snowflake", &format!("create or replace view t as {query}"), &expected);
            expect("tsql", &format!("create view t as {query}"), &expected);
        }
        for first in [
            "select k, x from s limit 1",
            "select k, x from s order by k",
            "with w as (select k, x from s) select k, x from w",
            "select k, x from s union select k, z from u",
        ] {
            let sql = format!("create view t as ({first}) union all (select k, z from u)");
            expect("snowflake", &sql, &["refused unparsed"]);
        }
    };
    // A branch in parentheses means what it means without them: its condition decides rows, and
    // its clauses read them, whichever branch it is.
    a_branch_in_parentheses_reads_as_without_them: {
        let edges = ["s.k -> t.k copy", "s.x -> t.k rows", "u.k -> t.k copy", "u.z -> t.k rows"];
        let (first, later) = ("select k from s where x > 0", "select k from u where z > 0");
        for (dialect, operation) in [("postgresql", "union all"), ("tsql", "union"), ("duckdb", "union all by name")] {
            for (first, later) in [(first.to_string(), format!("({later})")), (format!("({first})"), format!("({later})"))] {
                expect(dialect, &format!("{first} {operation} {later}"), &edges);
                expect(dialect, &format!("with c as ({first} {operation} {later}) select k from c"), &edges);
            }
        }
        let filters = ["s.k -> t.k copy", "u.k -> t.k rows", "u.z -> t.k rows"];
        for operation in ["intersect", "except"] {
            expect("snowflake", &format!("select k from s {operation} ({later})"), &filters);
        }
        // After an `INSERT`'s target with its columns, and after a list of CTEs; in two pairs of
        // parentheses too.
        for before in ["insert into t (k)", "with c as (select 1 as one)"] {
            expect("postgresql", &format!("{before} ({first}) union all ({later})"), &edges);
            expect("postgresql", &format!("{before} (({first})) union all (({later}))"), &edges);
        }
        // T-SQL's `WITH` of a table's hint opens no CTE.
        let hinted = "select k from s where x > 0 union all (select k from u with (nolock) where z > 0)";
        expect("tsql", hinted, &edges);
    };
    // Nor is DuckDB's derived table after a `FROM` with no `SELECT` before it.
    a_derived_table_of_a_query_that_begins_with_from_is_no_branch: expect("duckdb",
        "create view t as from (select k from s where x > 0) union all select k from u",
        &["s.k -> t.k copy", "s.x -> t.k rows", "u.k -> t.k copy"]);
    // In parentheses of its own, a set operation begins anew: the `SELECT` before them is not its.
    a_first_branch_inside_a_condition_is_read: traces_in("postgresql",
        &[("s", &["k"]), ("u", &["k", "z"]), ("w", &["k"])],
        "select k from s where k in ((select k from u where z > 0) union select k from w)",
        &["s.k -> t.k copy", "u.k -> t.k rows", "u.z -> t.k rows", "w.k -> t.k rows"]);
    // The words of a set operation after a subquery end it: they join the branch that holds it and
    // the next one, whether that branch is in parentheses or not.
    a_branch_that_ends_with_a_subquery_hides_no_later_branch: {
        let tables: &[(&str, &[&str])] = &[("s", &["k"]), ("u", &["k", "z"]), ("w", &["k", "y"]), ("t", &["k"])];
        let copies = ["s.k -> t.k copy", "u.k -> t.k copy"];
        for (ends, reads) in [
            ("where z = (select max(y) from w)", &["u.z -> t.k rows"][..]),
            ("where z = ((select max(y) from w))", &["u.z -> t.k rows"]),
            ("where z > 0 and not (select true from w)", &["u.z -> t.k rows"]),
            ("where z between 1 and (select max(y) from w)", &["u.z -> t.k rows"]),
            ("where z = (with c as (select y from w) select max(y) from c)", &["u.z -> t.k rows"]),
            ("where z is distinct from (select max(y) from w)", &["u.z -> t.k rows"]),
            ("where z like some (select y from w)", &["u.z -> t.k rows"]),
            ("group by k, z, (select max(y) from w)", &["u.z -> t.k rows"]),
            ("group by k having k > (select max(y) from w)", &[]),
            ("cross join (select y from w)", &[]),
            (", (select y from w)", &[]),
        ] {
            for before in ["", "create view t as ", "insert into t (k) "] {
                for branch in [format!("select k from u {ends}"), format!("(select k from u {ends})")] {
                    let sql = format!("{before}select k from s union all {branch} union all select y from w");
                    let expected = [&copies[..], reads, &["w.y -> t.k copy"]].concat();
                    assert_eq!(trace_in("snowflake", tables, &sql), expected, "{sql}");
                }
            }
        }
    };
    // Nor does a comment beside its parentheses, `/*+ ... */` too, nor a query that begins with its
    // `FROM`, as DuckDB's may.
    a_subquery_beside_a_comment_or_that_begins_with_from_hides_no_later_branch: {
        let tables: &[(&str, &[&str])] = &[("s", &["k"]), ("u", &["z"]), ("w", &["k", "y"])];
        let edges = ["s.k -> t.k copy", "u.z -> t.k rows", "w.k -> t.k copy"];
        for query in ["(select max(z) from u) /*+ h */", "(/*+ h */ select max(z) from u)", "(select max(z) from u) -- h\n", "(from u select max(z))"] {
            for before in ["", "create view t as "] {
                let sql = format!("{before}select k from s where k = {query} union all select k from w");
                assert_eq!(trace_in("duckdb", tables, &sql), edges, "{sql}");
            }
        }
        let commented = "select k from s union all /*+ h */ (select k from w where y > 0)";
        assert_eq!(trace_in("duckdb", tables, commented), ["s.k -> t.k copy", "w.k -> t.k copy", "w.y -> t.k rows"]);
        // What `TRIM` takes from a column is no query.
        let trimmed = "select trim(from k) as k from s union all select k from w";
        assert_eq!(trace_in("duckdb", tables, trimmed), ["s.k -> t.k derive", "w.k -> t.k copy"]);
    };
    // A column is named as the query names it, whatever its conditions hold.
    a_subquery_before_a_set_operation_respells_no_column: for condition in ["k = 1", "k = (select max(k) from s)"] {
        let sql = format!("select k as \"A b\" from s where {condition} union all select k from s");
        assert_eq!(answer_in("tsql", &[("s", &["k"])], &sql)["columns"], json!(["\"A b\""]), "{sql}");
    };
    // `IN`, a comparison and a select list take a query, a set operation whose first branch is in
    // parentheses with its own limit among them.
    a_set_operation_in_an_expression_is_read: {
        let tables: &[(&str, &[&str])] = &[("s", &["k"]), ("u", &["k", "z"]), ("w", &["k"])];
        let set = "(select k from u where z > 0 limit 1) union all select k from w";
        let read = ["s.k -> t.k copy", "u.k -> t.k rows", "u.z -> t.k rows", "w.k -> t.k rows"];
        for before in ["", "create view t as "] {
            for holds in ["k in", "k not in", "k =", "k like"] {
                let sql = format!("{before}select k from s where {holds} ({set})");
                assert_eq!(trace_in("postgresql", tables, &sql), read, "{sql}");
            }
            let sql = format!("{before}select ({set}) as k from s");
            let listed = ["u.k -> t.k copy", "u.z -> t.k rows", "w.k -> t.k copy"];
            assert_eq!(trace_in("postgresql", tables, &sql), listed, "{sql}");
        }
    };
    // A subquery in a select list is no branch, though the word `EXCEPT` stands before it.
    a_subquery_after_an_except_of_a_star_is_no_branch: traces_in("databricks",
        &[("s", &["k", "x"]), ("u", &["k", "z"])],
        "select * except (x), (select max(z) from u) as m from s union all select k, z from u where z > 0",
        &["s.k -> t.k copy", "u.k -> t.k copy", "u.z -> t.k rows", "u.z -> t.m derive"]);
    // Parentheses after `FROM` hold a derived table, not a branch, whatever follows them.
    a_derived_table_before_a_set_operation_is_no_branch: expect("duckdb",
        "select k from (select k from s where x > 0) union all select k from u",
        &["s.k -> t.k copy", "s.x -> t.k rows", "u.k -> t.k copy"]);
    // Snowflake's `COPY GRANTS` and tags bear on no lineage, in a request as in a script
    // (`commands::snowflake_copy_grants_and_tags_in_a_script_bear_on_nothing`).
    snowflake_copy_grants_and_tags_bear_on_nothing: for sql in [
        "create or replace transient table t cluster by (k) copy grants as select k, x from s",
        "create or replace view t with tag (t1 = 'x') as select k, x from s",
        "create view t (k with tag (t1 = 'x'), x) as select k, x from s",
    ] {
        expect("snowflake", sql, &["s.k -> t.k copy", "s.x -> t.x copy"]);
    };
    // T-SQL's alias before its expression names its output column, as the Write entry does,
    // in a bare query, a view and `SELECT ... INTO`, a subquery's step placed at its `SELECT`.
    tsql_an_alias_before_its_expression_names_the_column: {
        let list = "k, Total = x + 1, [Top] = (select max(z) from u where u.k = s.k)";
        let top = ["s.k -> t.[Top] rows", "u.k -> t.[Top] rows", "u.z -> t.[Top] derive"];
        let expected = [&["s.k -> t.k copy", "s.x -> t.Total derive"][..], &top].concat();
        let into = format!("select {list} into t from s");
        for sql in [format!("select {list} from s"), format!("create view t as select {list} from s"), into] {
            expect("tsql", &sql, &expected);
        }
        let answer = &respond(&writes("tsql", &[("t", &format!("select {list} from s"))]))[0];
        assert_eq!(answer["steps"][0]["place"], "1:35");
    };
    a_table_column_list_renames_its_outputs: assert_eq!(
        traced("snowflake", &[
            ("t", "create table t (kk int, \"Aa\" int) as select k, x + 1 from s"),
            ("v", "select \"Aa\" from t"),
        ]),
        [vec!["s.k -> t.kk copy", "s.x -> t.\"Aa\" derive"], vec!["t.\"Aa\" -> v.\"Aa\" copy"]]
    );
    a_column_list_of_another_length_is_refused: {
        expect("snowflake", "create view t (kk) as select k, x from s", &["refused invalid"]);
        expect("snowflake", "create table t (kk int, aa int, bb int) as select k, x from s", &["refused invalid"]);
    };
    statements_that_are_not_writes_are_refused: {
        expect("snowflake", "insert into t (k, a) values (1, 2)", &["refused not_a_query"]);
        expect("snowflake", "create table t (k int, a int)", &["refused not_a_query"]);
        // A declaration, though the parser does not know the word: a request reads it as a script's is read.
        expect("tsql", "create table t (k int, a int sparse)", &["refused not_a_query"]);
        expect("duckdb", "insert into t by name select x as a, k from s", &["refused not_a_query"]);
        // The tree of a `SUMMARIZE` has no place for the `WITH`: read without it, `c` would be a relation.
        expect("duckdb", "with c as (select k, x from s) insert into t summarize c", &["refused not_a_query"]);
        expect("snowflake", "insert all into t (k, a) values (k, x) select k, x from s", &["refused not_a_query"]);
        expect("snowflake", "truncate table t", &["refused not_a_query"]);
    };
    a_statement_that_is_not_a_write_keeps_its_target:
        for sql in ["insert into t (k, a) values (1, 2)", "create view v as select k, x from s"] {
            assert_eq!(traced("snowflake", &[("t", sql), ("w", "select b from t")])[1], ["t.b -> w.b copy"], "{sql}");
        };
    // The Catalog entry: such a statement says nothing of its target's columns, nor does a contribute
    // write that does not parse, so that the target's replace write tells them, and its spelling.
    a_refused_statement_leaves_its_target_to_its_replace_write: for sql in [
        "insert into t (k, a) values (1, 2)",
        "create view v as select k, x from s",
        "insert into t select from from",
    ] {
        let writes = [("t", sql), ("T", "create view t as select b from s"), ("w", "select b from t")];
        assert_eq!(outlines(&request(&[("s", &["b"])], &writes))[2], ["T.b -> w.b copy"], "{sql}");
    };
    // The Catalog entry: a write that is refused cannot tell the columns of its target, whatever another says of it;
    // a script answers alike.
    a_write_of_a_form_that_is_not_read_makes_its_target_unknown: {
        let writes = [
            ("t", "create or refresh streaming table t as select a from s"),
            ("T", "create view t as select b from s"),
            ("w", "select b from t"),
        ];
        let answers = outlines(&request_in("databricks", &[("s", &["a", "b"])], &writes));
        assert_eq!(answers[0], ["refused not_a_query"]);
        assert_eq!(answers[2], ["gap unknown_relation t -"]);
    };
    // Nor does it say anything of the relation that it names.
    a_statement_for_another_target_says_nothing_of_the_one_it_names: {
        let named = [("t", "create view v as select a from s"), ("v", "select b from s"), ("w", "select * from v")];
        let found = outlines(&request(&[("s", &["a", "b"])], &named));
        assert_eq!(found[..], [["refused other_target"], ["s.b -> v.b copy"], ["v.b -> w.b copy"]]);
    };
    // `docs/reference/reading-sql.md`, *What the catalog knows*, as the next row: the write given first is answered
    // first, and what it reads of the others is unknown but for the lists.
    a_cycle_is_answered_in_the_order_given: {
        let (named, star) = (("a", "select x from b"), ("b", "select * from a"));
        let unknown = ["gap unknown_relation a -", "gap wildcard a -"];
        assert_eq!(outlines(&request(&[], &[named, star])), [["gap unknown_relation b -"], ["a.x -> b.x copy"]]);
        assert_eq!(outlines(&request(&[], &[star, named])), [&unknown[..], &["gap unknown_relation b -"]]);
        let listed = outlines(&request(&[("a", &["x"])], &[star, named]));
        assert_eq!(listed, [["a.x -> b.x copy"], ["b.x -> a.x copy"]]);
    };
    a_query_of_its_own_target_finds_there_the_lists_alone: {
        let writes = [("t", "select b from s"), ("T", "select * from t")];
        let unknown = outlines(&request(&[("s", &["b"])], &writes));
        assert_eq!(unknown[1], ["gap unknown_relation t -", "gap wildcard t -"]);
        assert_eq!(outlines(&request(&[("s", &["b"]), ("t", &["b"])], &writes))[1], ["t.b -> T.b copy"]);
    };
    a_broken_replace_statement_makes_its_target_unknown: for sql in [
        "select from where",
        "with c as (select a from s) select from where",
        "with c as (select a from s) select from where for update",
        "create view t as select from where",
        "create table t as select from where",
    ] {
        // The catalog lists no `t`: with a list, the list counts, `catalog.list-counts`.
        let found = outlines(&request(&[], &[("t", sql), ("w", "select b from t")]));
        assert_eq!(found, [["refused unparsed"], ["gap unknown_relation t -"]], "{sql}");
        // Whatever the other write of `t` says.
        let writes = [("t", sql), ("T", "create view t as select b from s"), ("w", "select b from t")];
        assert_eq!(outlines(&request(&[("s", &["b"])], &writes))[2], ["gap unknown_relation t -"], "{sql}");
    };
    // The Catalog entry, *record*: a statement that fills another relation than the one that it was given for, and one
    // that is neither a list nor a write, make nothing unknown, whether they parse or not.
    a_broken_statement_that_replaces_another_relation_changes_nothing: {
        let after = |dialect: &str, sql: &str| {
            let writes = [("t", "select b from s"), ("t", sql), ("w", "select b from t")];
            let writes = writes.iter().enumerate().map(|(at, (target, sql))| json!({"id": at.to_string(), "target": target, "sql": sql}));
            let catalog = json!([{"relation": "s", "columns": ["b"]}]);
            let asked = json!({"protocol": 1, "dialect": dialect, "catalog": catalog, "writes": writes.collect::<Vec<_>>()});
            outlines(&asked).swap_remove(2)
        };
        for sql in ["create view u as select from where", "create view public.t as select from where", "grant ) x", "insert into t select from where"] {
            assert_eq!(after("postgresql", sql), ["t.b -> w.b copy"], "{sql}");
        }
        // Where no name reads there, it may be that of the target.
        for sql in ["create view identifier('t') as select from where", "create view as select from where", "create view T as select from where"] {
            assert_eq!(after("snowflake", sql), ["gap unknown_relation t -"], "{sql}");
        }
    };
    insert_maps_its_list_by_position: {
        // Ordered by the target's columns, `k`, `a`, `b`, which are its answer's.
        answered(CATALOG, "insert into t (b, a, k) select x, y + 1, k from s where flag = 1", json!(["k", "a", "b"]), &[
            "s.flag -> t.k rows",
            "s.k -> t.k copy",
            "s.flag -> t.a rows",
            "s.y -> t.a derive",
            "s.flag -> t.b rows",
            "s.x -> t.b copy",
        ]);
        let answer = &respond(&writes("snowflake", &[("t", "insert into t (b, a) select x, y from s")]))[0];
        assert_eq!(answer["columns"], json!(["a", "b"]));
    };
    insert_without_a_list_maps_the_targets_columns: expect("snowflake", "insert into t select k, x, y from s",
        &["s.k -> t.k copy", "s.x -> t.a copy", "s.y -> t.b copy"]);
    an_insert_of_unnamed_outputs_is_read: expect("snowflake", "insert into t select k, x + 1, k from s",
        &["s.k -> t.k copy", "s.x -> t.a derive", "s.k -> t.b copy"]);
    insert_overwrite_keeps_the_targets_columns: assert_eq!(
        traced("snowflake", &[("t", "insert overwrite into t (k, a) select k, x from s"), ("v", "select b from t")]),
        [vec!["s.k -> t.k copy", "s.x -> t.a copy"], vec!["t.b -> v.b copy"]]
    );
    insert_of_another_count_is_refused:
        for sql in ["insert into t (k, a) select k, x, y from s", "insert into t select k, x from s"] {
            expect("snowflake", sql, &["refused invalid"]);
        };
    insert_into_a_column_the_target_lacks_gives_a_gap: answered(CATALOG, "insert into t (k, nope) select k, x from s",
        json!(["k"]), &["s.k -> t.k copy", "gap unresolved_reference - nope"]);
    a_with_before_a_statement_is_read: {
        let expected = ["s.flag -> t.k rows", "s.k -> t.k copy", "s.flag -> t.a rows", "s.x -> t.a copy"];
        let cte = "with c as (select k, x from s where flag = 1)";
        expect("snowflake", &format!("{cte} insert into t (k, a) select k, x from c"), &expected);
        expect("snowflake", &format!("insert into t (k, a) {cte} select k, x from c"), &expected);
        expect("snowflake", "insert into t (k, a) (select k, x from s)", &["s.k -> t.k copy", "s.x -> t.a copy"]);
    };
    // T-SQL's `WITH` before an `INSERT` holds for every branch of its query.
    a_with_before_an_insert_of_a_set_operation_is_read: for (operation, kind) in [("union", "copy"), ("intersect", "rows"), ("except", "rows")] {
        let sql = format!("with c as (select k from s) insert into t (k) select k from c {operation} select k from u");
        expect("tsql", &sql, &["s.k -> t.k copy", &format!("u.k -> t.k {kind}")]);
    };
    update_copies_the_columns_it_sets: answered(CATALOG, "update t set b = s.x, a = s.y from s", json!(["a", "b"]),
        &["s.y -> t.a copy", "s.x -> t.b copy"]);
    update_from_decides_rows_of_the_columns_it_sets:
        expect("snowflake", "update t set a = s.x, b = s.y from s where t.k = s.k and s.flag = 1", &[
        "s.flag -> t.a rows",
        "s.k -> t.a rows",
        "s.x -> t.a copy",
        "s.flag -> t.b rows",
        "s.k -> t.b rows",
        "s.y -> t.b copy",
    ]);
    a_scalar_subquery_in_set_derives: expect("snowflake", "update t set a = (select max(x) from s where s.k = t.k)",
        &["s.k -> t.a rows", "s.x -> t.a derive"]);
    a_condition_on_the_targets_own_row_gives_no_edge:
        expect("snowflake", "update t set a = s.x from s where t.b > 0", &["s.x -> t.a copy"]);
    a_value_from_the_targets_own_row_is_an_edge: {
        expect("snowflake", "update t set a = a + 1 where b > 0", &["t.a -> t.a derive"]);
        expect("snowflake", "update t set b = a", &["t.a -> t.b copy"]);
    };
    set_of_a_column_the_target_lacks_gives_a_gap:
        answered(CATALOG, "update t set nope = s.x from s", json!([]), &["gap unresolved_reference - nope"]);
    tsql_update_through_an_alias_finds_its_target: {
        let expected = ["s.k -> t.a rows", "s.x -> t.a copy"];
        expect("tsql", "update tt set a = s.x from t as tt join s on tt.k = s.k", &expected);
        expect("snowflake", "update t as tt set a = s.x from s where tt.k = s.k", &expected);
    };
    tsql_update_from_its_target_joined:
        expect("tsql", "update t set a = s.x from t join s on t.k = s.k", &["s.k -> t.a rows", "s.x -> t.a copy"]);
    tsql_with_before_an_update_is_read:
        expect("tsql", "with c as (select k, x from s where flag = 1) update t set a = c.x from c where t.k = c.k",
        &["s.flag -> t.a rows", "s.k -> t.a rows", "s.x -> t.a copy"]);
    tsql_with_before_a_merge_is_read:
        expect("tsql", "with c as (select k, x from s where flag = 1) merge into t using c on t.k = c.k when matched then update set a = c.x;",
        &["s.flag -> t.k rows", "s.k -> t.k rows", "s.flag -> t.a rows", "s.k -> t.a rows", "s.x -> t.a copy", "s.flag -> t.b rows", "s.k -> t.b rows"]);
    delete_using_decides_rows_of_every_column:
        answered(CATALOG, "delete from t using s where t.k = s.k and s.flag = 0", json!(["k", "a", "b"]), &[
        "s.flag -> t.k rows",
        "s.k -> t.k rows",
        "s.flag -> t.a rows",
        "s.k -> t.a rows",
        "s.flag -> t.b rows",
        "s.k -> t.b rows",
    ]);
    tsql_delete_from_a_join_decides_rows:
        for sql in ["delete t from t join s on t.k = s.k", "delete tt from t as tt join s on tt.k = s.k"] {
            expect("tsql", sql, &["s.k -> t.k rows", "s.k -> t.a rows", "s.k -> t.b rows"]);
        };
    merge_on_decides_rows_of_every_column:
        expect("snowflake", "merge into t using s on t.k = s.k when matched then update set a = s.x",
        &["s.k -> t.k rows", "s.k -> t.a rows", "s.x -> t.a copy", "s.k -> t.b rows"]);
    merge_update_copies_the_columns_it_sets:
        expect("snowflake", "merge into t using s on t.k = s.k when matched then update set b = s.y + 1, a = s.x",
        &["s.k -> t.k rows", "s.k -> t.a rows", "s.x -> t.a copy", "s.k -> t.b rows", "s.y -> t.b derive"]);
    merge_insert_maps_its_list:
        expect("snowflake", "merge into t using s on t.k = s.k when not matched then insert (b, k) values (s.x, s.k)",
        &["s.k -> t.k copy", "s.k -> t.a rows", "s.k -> t.b rows", "s.x -> t.b copy"]);
    // polyglot's validation refuses it, reading the values as the target's columns;
    // Snowflake maps them by position.
    merge_insert_without_a_list_is_read:
        expect("snowflake", "merge into t using s on t.k = s.k when not matched then insert values (s.k, s.x, s.y)",
        &["s.k -> t.k copy", "s.k -> t.a rows", "s.x -> t.a copy", "s.k -> t.b rows", "s.y -> t.b copy"]);
    merge_delete_decides_rows_of_every_column:
        expect("snowflake", "merge into t using s on t.k = s.k when matched and s.flag = 0 then delete", &[
        "s.flag -> t.k rows",
        "s.k -> t.k rows",
        "s.flag -> t.a rows",
        "s.k -> t.a rows",
        "s.flag -> t.b rows",
        "s.k -> t.b rows",
    ]);
    a_when_condition_decides_rows_of_its_columns_only:
        expect("snowflake", "merge into t using s on t.k = s.k when matched and s.flag = 1 then update set a = s.x",
        &["s.k -> t.k rows", "s.flag -> t.a rows", "s.k -> t.a rows", "s.x -> t.a copy", "s.k -> t.b rows"]);
    merge_of_a_column_the_target_lacks_gives_a_gap: {
        let merge = "merge into t using s on t.k = s.k when";
        let rest = ["s.k -> t.a rows", "s.k -> t.b rows", "gap unresolved_reference - nope"];
        let set = format!("{merge} matched then update set nope = s.x");
        expect("snowflake", &set, &[&["s.k -> t.k rows"][..], &rest].concat());
        let insert = format!("{merge} not matched then insert (k, nope) values (s.k, s.x)");
        expect("snowflake", &insert, &[&["s.k -> t.k copy"][..], &rest].concat());
    };
    // Its columns would be the target's, which the clause does not name: refused, not read as
    // no copy, in every dialect, as polyglot-sql parses it in every one.
    merge_of_a_star_is_refused: for dialect in ["databricks", "snowflake"] {
        let merge = "merge into t using s on t.k = s.k when";
        expect(dialect, &format!("{merge} matched then update set *"), &["refused not_a_query"]);
        expect(dialect, &format!("{merge} not matched then insert *"), &["refused not_a_query"]);
    };
    // Snowflake's `INSERT ALL BY NAME` is an action of another form, refused alike.
    merge_insert_by_name_is_refused: expect("snowflake",
        "merge into t using s on t.k = s.k when not matched then insert all by name", &["refused not_a_query"]);
    merge_into_an_alias_finds_its_target:
        expect("snowflake", "merge into t as tt using s as ss on tt.k = ss.k when matched then update set tt.a = ss.x",
        &["s.k -> t.k rows", "s.k -> t.a rows", "s.x -> t.a copy", "s.k -> t.b rows"]);
    a_column_listed_twice_is_refused: {
        expect("snowflake", "insert into t (a, a) select x, y from s", &["refused invalid"]);
        expect("snowflake", "update t set a = 1, a = 2", &["refused invalid"]);
        expect("snowflake", "merge into t using s on t.k = s.k when matched then update set a = s.x, A = s.y",
            &["refused invalid"]);
        // A replace write's list names its output columns, which may not be named alike.
        expect("snowflake", "create view t (kk, KK) as select k, x from s", &["refused duplicate_column"]);
    };
}

#[test]
fn replace_statements_are_replace_writes() {
    let query = "select k, x from s";
    let mut forms: Vec<(&str, String)> = (["view", "or replace view", "secure view", "materialized view"].iter())
        .chain(&["view if not exists", "table", "or replace table", "temporary table", "transient table"])
        .map(|kind| ("snowflake", format!("create {kind} t as {query}")))
        .collect();
    forms.push(("snowflake", format!("create dynamic table t target_lag = '1 minute' warehouse = w as {query}")));
    for kind in ["create view", "create or alter view", "alter view"] {
        forms.push(("tsql", format!("{kind} t as {query}")));
    }
    forms.push(("tsql", "select k, x into t from s".to_string()));
    for kind in ["view", "or replace view", "table", "or replace table"] {
        forms.push(("duckdb", format!("create {kind} t as {query}")));
    }
    let copied = ["s.k -> t.k copy", "s.x -> t.x copy"];
    for (dialect, sql) in &forms {
        // The target's columns become the query's: `x`, not the catalog's `a` and `b`.
        let found = traced(dialect, &[("t", sql), ("v", "select x from t")]);
        assert_eq!(found, [copied.to_vec(), vec!["t.x -> v.x copy"]], "{dialect}: {sql}");
    }
    // polyglot keeps the `INTO` of a set operation on its left branch.
    let union = "select k, x into t from s union all select k, z from u";
    expect("tsql", union, &["s.k -> t.k copy", "u.k -> t.k copy", "s.x -> t.x copy", "u.z -> t.x copy"]);
    let temporary = request_in("tsql", &[("s", &["k", "x"])], &[("#t", "select k, x into #t from s")]);
    assert_eq!(outline(&respond(&temporary)[0]), ["s.k -> #t.k copy", "s.x -> #t.x copy"]);
}

#[test]
fn a_view_answers_as_its_bare_query() {
    let query = "with c as (select k, x from s where flag = 1) \
        select c.k, c.x + u.z as total, (select max(y) from s) as top from c join u on c.k = u.k";
    let bare = &respond(&writes("snowflake", &[("t", query)]))[0];
    let view = &respond(&writes("snowflake", &[("t", &format!("create view t as {query}"))]))[0];
    assert!(!outline(bare).is_empty());
    // Alike but for the places of their steps, clauses and expressions, each in its own write's SQL.
    let unplaced = |answer: &Value| {
        let mut answer = answer.clone();
        answer["steps"].as_array_mut().into_iter().flatten().for_each(|step| step["place"] = Value::Null);
        let clauses = answer["clauses"].as_array_mut().into_iter().flatten();
        clauses.for_each(|clause| (clause["place"], clause["end"]) = (Value::Null, Value::Null));
        answer["expressions"] = Value::Null;
        answer
    };
    assert_eq!(unplaced(view), unplaced(bare));
}

#[test]
fn a_statement_for_another_target_is_refused() {
    expect("snowflake", "create view v as select k, x from s", &["refused other_target"]);
    // T-SQL's `into` names the target too: never traced under the request's name for it.
    expect("tsql", "select k, x into v from s", &["refused other_target"]);
    // A statement's target is completed by the defaults, as the request's is.
    let mut request = request_in("snowflake", &[("s", &["k"])], &[("t", "create view db.sch.t as select k from s")]);
    request["defaults"] = json!({"database": "db", "schema": "sch"});
    assert_eq!(outline(&respond(&request)[0]), ["s.k -> t.k copy"]);
}

#[test]
fn a_contribute_write_to_an_unknown_target_is_a_gap() {
    let gap = "gap unknown_relation w -";
    let answer = &respond(&writes("snowflake", &[("w", "insert into w (K, \"Aa\") select k, x from s")]))[0];
    assert_eq!(answer["columns"], Value::Null);
    // Spelled as the statement spells them, for the catalog does not.
    assert_eq!(outline(answer), ["s.k -> w.K copy", "s.x -> w.\"Aa\" copy", gap]);
    let statements: [(&str, &[&str]); 4] = [
        ("insert into w select k, x from s", &[gap]),
        ("update w set a = s.x from s where w.k = s.k", &["s.k -> w.a rows", "s.x -> w.a copy", gap]),
        ("delete from w using s where w.k = s.k", &[gap]),
        (
            "merge into w using s on w.k = s.k when matched then update set a = s.x \
                when not matched then insert values (s.k, s.x)",
            &["s.x -> w.a copy", gap],
        ),
    ];
    for (sql, expected) in statements {
        assert_eq!(traced("snowflake", &[("w", sql)]).remove(0), expected, "{sql}");
    }
}

#[test]
fn a_contribute_write_to_an_unknown_target_tells_what_it_reads() {
    // The entry of Answer: an answer tells each place where an edge may be missing, and each column that the write
    // mentions, even one from which no edge comes. No list tells the columns of `w`, nor does the statement.
    let gap = "gap unknown_relation w -";
    let statements: [(&str, &[&str], &[&str]); 7] = [
        ("insert into w select k from s where x > 1", &[gap], &["s.k", "s.x"]),
        ("insert into w select * from s", &[gap], &["s.flag", "s.k", "s.x", "s.y"]),
        ("insert into w select k + 1 from s", &[gap], &["s.k"]),
        ("insert into w select k, nope from s", &["gap unresolved_reference - -", gap], &["s.k"]),
        ("insert into w select a from q", &["gap unknown_relation q -", gap], &[]),
        ("delete from w where k in (select k from s)", &[gap], &["s.k"]),
        ("merge into w using s on w.k = s.k when not matched then insert values (s.x, 1)", &[gap], &["s.k", "s.x"]),
    ];
    for (sql, expected, mentions) in statements {
        let answer = &respond(&writes("snowflake", &[("w", sql)]))[0];
        let mut told = outline(answer);
        told.sort();
        let mut expected = expected.to_vec();
        expected.sort();
        assert_eq!(told, expected, "{sql}");
        assert_eq!(all_of(&answer["mentions"]).map(end).collect::<Vec<_>>(), mentions, "{sql}");
        assert_eq!(answer["columns"], Value::Null, "{sql}");
    }
}

#[test]
fn a_refused_replace_write_leaves_its_target_to_its_lists() {
    // The protocol's *What the catalog knows*: refused at its column list, or not parsed, it
    // cannot tell the columns of `t`, which the list tells where there is one.
    for (sql, reason) in [
        ("create view t (x) as select a, b from s", "refused invalid"),
        ("create view t as select from from", "refused unparsed"),
    ] {
        let writes = [("t", sql), ("u", "select x from t")];
        let read = |catalog: &[(&str, &[&str])]| outlines(&request_in("snowflake", catalog, &writes));
        assert_eq!(read(&[("s", &["a", "b"])]), [[reason], ["gap unknown_relation t -"]], "{sql}");
        assert_eq!(read(&[("s", &["a", "b"]), ("t", &["x"])]), [[reason], ["t.x -> u.x copy"]], "{sql}");
    }
}

#[test]
fn set_with_a_qualified_target_is_read() {
    let expected = ["s.k -> t.a rows", "s.x -> t.a copy"];
    for dialect in ["snowflake", "tsql", "duckdb"] {
        expect(dialect, "update t set t.a = s.x from s where t.k = s.k", &expected);
    }
    expect("tsql", "update x set x.a = s.x from t as x join s on x.k = s.k", &expected);
    expect("snowflake", "update t set t.b = s.y, a = s.x from s", &["s.x -> t.a copy", "s.y -> t.b copy"]);
    // A target that names no column, such as a tuple, is not read.
    expect("snowflake", "update t set (a, b) = (select x, y from s)", &["refused not_a_query"]);
}

#[test]
fn tsql_a_quote_in_a_national_string_is_read() {
    let condition = "where flag <> N'it''s'";
    let expected = ["s.flag -> t.k rows", "s.k -> t.k copy"];
    expect("tsql", &format!("create view t as select k from s {condition}"), &expected);
    expect("tsql", &format!("select k from s {condition}"), &expected);
}
