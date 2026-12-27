// SPDX-License-Identifier: EUPL-1.2
//! The rules of SQL that are easily broken, a line each: a query, in each dialect that has it, and all
//! that its answer tells. The kinds are those of the Answer entry; a rule of one product is the one that
//! its documentation gives, or, for DuckDB, that the product showed when it ran the query.

use super::{answer_in, trace_in};

/// The relations of a rule that names no others.
const S: &str = "s(k, a, b) u(k, x, z) w(k, y)";

/// The same, with the target of a contribute write.
const T: &str = "s(k, a, b) u(k, x, z) t(k, a, b)";

/// Every dialect.
const ALL: &str = "snowflake tsql duckdb postgresql redshift databricks";

/// Those that have `USING`.
const USING: &str = "snowflake duckdb postgresql redshift databricks";

/// Asserts that `sql`, in each of `dialects`, against the relations of `catalog`, gives to the target `t`
/// all of `expected` and nothing else: `s.a, s.b -> x, y rows` stands for four edges, and a gap or a
/// refusal is as [`super::outline`] writes it, with `;` between them.
#[track_caller]
fn rule(dialects: &str, catalog: &str, sql: &str, expected: &str) {
    let relations: Vec<(&str, Vec<&str>)> = catalog
        .split_terminator(')')
        .map(|relation| relation.trim().split_once('(').expect("a relation and its columns"))
        .map(|(name, columns)| (name, columns.split(", ").collect()))
        .collect();
    let relations: Vec<(&str, &[&str])> = relations.iter().map(|(name, columns)| (*name, columns.as_slice())).collect();
    let mut wanted = Vec::new();
    for told in expected.split("; ").filter(|told| !told.is_empty()) {
        let Some((parents, reached)) = told.split_once(" -> ") else {
            wanted.push(told.to_string());
            continue;
        };
        let (children, kind) = reached.rsplit_once(' ').expect("a kind");
        for parent in parents.split(", ") {
            wanted.extend(children.split(", ").map(|child| format!("{parent} -> t.{child} {kind}")));
        }
    }
    wanted.sort();
    for dialect in dialects.split(' ') {
        let mut found = trace_in(dialect, &relations, sql);
        found.sort();
        assert_eq!(found, wanted, "{dialect}: {sql}");
    }
}

cases! {
    // Names and case.
    snowflake_raises_a_bare_name: rule("snowflake", "s(ID, \"id\")", "select id, \"id\" as z from s",
        "s.ID -> id copy; s.\"id\" -> z copy");
    a_name_apart_by_case_alone_names_nothing: rule("snowflake postgresql", "s(k, \"Amount\")",
        "select \"Amount\" as x, amount as y from s", "s.\"Amount\" -> x copy; gap unresolved_reference - y");
    a_name_apart_by_case_names_nothing_through_a_pivot: rule("snowflake", "s(k, b, \"Amount\")",
        "select p.amount from (select k, b, \"Amount\" from s) pivot (sum(k) for b in ('x')) as p",
        "s.\"Amount\" -> amount rows; gap unresolved_reference - amount");
    a_column_of_a_pivot_is_named_by_the_rule_for_case: rule("snowflake", S,
        "select p.k, p.\"q1\" as m from s pivot (sum(a) for b in ('Q1' as q1)) as p",
        "s.k -> k copy; s.k -> m rows; gap unresolved_reference - m");
    a_column_of_an_unpivot_is_named_by_the_rule_for_case: rule("snowflake", S,
        "select \"v\" from s unpivot (v for n in (k, b))", "s.k, s.b -> \"v\" rows; gap unresolved_reference - \"v\"");
    a_delimited_qualifier_ignores_case: {
        rule("databricks", S, "select `X`.k from s as x", "s.k -> k copy");
        rule("tsql", S, "select [X].k from s as x", "s.k -> k copy");
        rule("redshift duckdb", S, "select \"X\".k from s as x", "s.k -> k copy");
    };
    an_alias_is_compared_by_the_rule_for_case: rule(ALL, S, "select o.a from s as O", "s.a -> a copy");
    tsql_ignores_the_case_of_every_letter: rule("tsql", S, "with [Été] as (select k from s) select k from été", "s.k -> k copy");
    a_quoted_name_apart_from_a_cte_by_case: {
        rule("snowflake", S, "with c as (select a from s) select a from \"c\"", "gap unknown_relation \"c\" -");
        rule("postgresql", S, "with c as (select a from s) select a from \"C\"", "gap unknown_relation \"C\" -");
        rule("duckdb redshift", S, "with c as (select a from s) select a from \"C\"", "s.a -> a copy");
    };
    relations_apart_by_case_are_two: rule("snowflake", "\"s\"(a) S(b)", "select x.a, y.b from \"s\" x, s y",
        "\"s\".a -> a copy; S.b -> b copy");
    a_quoted_relation_in_a_subquery: rule("snowflake", "\"Orders\"(id, items) u(id, x)",
        "select (select max(x) + items from u) as m from \"Orders\"", "\"Orders\".items, u.x -> m derive");
    postgresql_a_path_into_a_value_of_a_quoted_relation: rule("postgresql", "\"Orders\"(id, items)",
        "select (items).a as v from \"Orders\"", "\"Orders\".items -> v derive");
    snowflake_identifier_names_a_relation: rule("snowflake", "s.r(k)", "select k from identifier('s.r')", "s.r.k -> k copy");
    natural_pairs_columns_by_the_rule_for_case: rule("snowflake postgresql", "c(id, \"Amount\") d(id, amount)",
        "select * from c natural join d",
        "c.id, d.id -> id copy; c.\"Amount\" -> \"Amount\" copy; d.amount -> amount copy; c.id, d.id -> \"Amount\", amount rows");
    using_pairs_columns_by_the_rule_for_case: {
        rule("postgresql", "c(id, x) d(\"ID\", y)", "select * from c join d using (id)",
            "c.id -> id copy; c.x -> x copy; d.\"ID\" -> \"ID\" copy; d.y -> y copy; c.id -> x, \"ID\", y rows; gap unresolved_reference - -");
        rule("duckdb", "c(k) d(\"K\")", "select k from c join d using (K)", "c.k, d.\"K\" -> k copy");
    };
    tsql_a_string_names_a_column: rule("tsql", S, "select 'Total' = a, b as 'Sum', k 'Key' from s",
        "s.a -> [Total] copy; s.b -> [Sum] copy; s.k -> [Key] copy");
    tsql_a_national_string_names_a_column: rule("tsql", S, "select N'total' = a + 1 from s", "s.a -> [total] derive");
    tsql_an_alias_before_its_expression: rule("tsql", S, "select total = a + 1 from s", "s.a -> total derive");
    tsql_a_string_in_a_condition_is_a_value: rule("tsql", S, "select a from s where 'x' = b", "s.a -> a copy; s.b -> a rows");
    a_word_that_opens_a_clause_may_be_a_name: rule("snowflake", "s(output)", "select output from s", "s.output -> output copy");

    // Stars.
    a_star_ilike_keeps_what_fits: {
        rule("snowflake", "s(k, a, b, amount)", "select * ilike '%a%' replace (a + 1 as a) from s", "s.a -> a derive; s.amount -> amount copy");
        rule("snowflake", "s(k, a, b, amount)", "select * ilike 'a_ount' from s", "s.amount -> amount copy");
        rule("snowflake", S, "select * ilike 'zz%' from s", "");
    };
    a_star_as_an_argument_reads_every_column: {
        rule("snowflake", S, "select k, object_construct(*) as v from s", "s.k -> k copy; s.k, s.a, s.b -> v derive");
        rule("snowflake", S, "select array_construct(*) as v from s", "s.k, s.a, s.b -> v derive");
        rule("snowflake", S, "with c as (select k, hash(*) as v from s) select v from c", "s.k, s.a, s.b -> v derive");
        rule("snowflake", S, "select k from s where hash(*) > 0", "s.k -> k copy; s.a, s.b -> k rows");
        rule("databricks", S, "select struct(*) as v from s", "s.k, s.a, s.b -> v derive");
        rule("databricks", S, "select concat(k, to_json(struct(*))) as v from s", "s.k, s.a, s.b -> v derive");
        rule("snowflake", S, "with c as (select k, hash(*) as v from s) select v, hash(k) as w from c", "s.k, s.a, s.b -> v derive; s.k -> w derive");
        rule("snowflake databricks", "s(k)", "select *, hash(*) as v from s", "s.k -> k copy; s.k -> v derive");
    };
    a_star_as_an_argument_over_unknown_columns_is_a_gap: rule("snowflake", S, "select hash(*) as v from r",
        "gap unattributed_use - -; gap unknown_relation r -");
    a_star_that_is_counted_reads_no_column: {
        rule(ALL, S, "select k, count(*) as n from s group by k", "s.k -> k copy; s.k -> n rows");
        rule("tsql", S, "select k, count_big(*) as n from s group by k", "s.k -> k copy; s.k -> n rows");
    };
    a_star_over_a_list_gives_its_names: {
        rule(ALL, S, "with c (p) as (select a from s) select * from c", "s.a -> p copy");
        rule(ALL, S, "select * from (select a, b from s) as d (p, q)", "s.a -> p copy; s.b -> q copy");
    };
    a_star_lists_a_merged_key_first_but_in_duckdb: {
        let catalog = "c(a, k) d(k, x) t(k, a, b)";
        rule("snowflake postgresql redshift databricks", catalog, "insert into t select * from c join d using (k)",
            "c.k, d.k -> k copy; c.a -> a copy; d.x -> b copy; c.k, d.k -> a, b rows");
        rule("duckdb", catalog, "insert into t select * from c join d using (k)",
            "c.a -> k copy; c.k, d.k -> a copy; d.x -> b copy; c.k, d.k -> k, b rows");
    };
    an_item_after_a_star_keeps_its_place: rule(ALL, S, "select *, (select max(x) from u where u.k = s.k) as m from s",
        "s.k -> k copy; s.a -> a copy; s.b -> b copy; u.x -> m derive; u.k, s.k -> m rows");
    // Snowflake's `[<alias>.]$<position>` (*SELECT*).
    snowflake_a_place_names_a_column: {
        rule("snowflake", S, "select $1 as x, s.$2 as y, $4 as z from s where $3 > 0",
            "s.k -> x copy; s.a -> y copy; s.b -> x, y, z rows; gap unresolved_reference - z");
        rule("snowflake", S, "select $2 as x from s, u", "gap unresolved_reference - x");
        rule("postgresql", S, "select a, $2 as x from s", "s.a -> a copy");
    };
    a_sample_keeps_the_columns: {
        rule("snowflake", S, "select d.x from (select a as x from s) sample (10) as d", "s.a -> x copy");
        rule("duckdb", S, "select x from (select a as x from s) tablesample (10%)", "s.a -> x copy");
    };
    a_name_is_no_column_of_the_function_that_reads_it:
        rule("snowflake", S, "select t.value as x from s, lateral flatten(input => zz) t", "gap unresolved_reference - x");
    // Each form of the parser's tree that nothing reads is told, whatever else the write gives.
    each_form_that_nothing_reads_is_a_gap: for (dialect, sql) in [
        ("snowflake", "select k from s match_recognize (partition by k order by a measures last(b) as m pattern (x) define x as a > 1)"),
        ("snowflake", "select $1 as x from @stage/file"),
        ("snowflake", "select k from s join u using (k) pivot (sum(x) for a in ('p' as p))"),
        ("duckdb", "with recursive c(k, a) using key (k) as (select k, a from s union select c.k, u.x from c join u on c.k = u.k) select a from c"),
        ("postgresql", "select a from s union corresponding by (a) select x as a from u"),
        ("postgresql", "select a from s left join u join w using (k) using (k)"),
        ("databricks", "select a from s right semi join u on s.k = u.k"),
        ("databricks", "select a from s tablesample (bucket 1 out of 4 on k)"),
        ("tsql", "select a from db..s"),
    ] {
        let found = trace_in(dialect, &[("s", &["k", "a", "b"]), ("u", &["k", "x"]), ("w", &["k"])], sql);
        assert!(found.contains(&"gap analysis_failed - -".to_string()), "{dialect}: {sql}: {found:?}");
    };
    a_form_that_nothing_reads_keeps_its_relations: rule("snowflake", S,
        "select k from nowhere match_recognize (order by a measures last(b) as m pattern (x) define x as a > 1)",
        "gap analysis_failed - -; gap unknown_relation nowhere -");
    a_star_after_a_comment: rule(ALL, S, "select\n-- all\nx.* from s as x", "s.k -> k copy; s.a -> a copy; s.b -> b copy");

    // Joins and the keys that they merge.
    an_inner_key_copies_both_sides: rule(USING, S, "select k from s join u using (k)", "s.k, u.k -> k copy");
    // DuckDB (run) numbers the second ones, `k_1` and `a_1`, which are no keys; elsewhere, nobody can say which is one.
    a_side_of_a_natural_join_may_show_its_keys_twice: rule("duckdb", "s(k, a) w(k, a, y)",
        "select y from (select k, a, k, a from s) d natural join w", "w.y -> y copy; s.k, w.k, s.a, w.a -> y rows");
    a_side_that_shows_its_key_twice_is_told: rule("postgresql snowflake", "s(k, a) w(k, a, y)",
        "select y from (select k, a, k, a from s) d natural join w",
        "w.y -> y copy; w.k, w.a -> y rows; gap unresolved_reference - -; gap unresolved_reference - -");
    an_outer_key_copies_the_side_that_is_kept: {
        rule(USING, S, "select k from s left join u using (k)", "s.k -> k copy; u.k -> k rows");
        rule(USING, S, "select k from s right join u using (k)", "u.k -> k copy; s.k -> k rows");
        rule(USING, S, "select k from s full join u using (k)", "s.k, u.k -> k derive");
    };
    a_qualified_key_is_the_column_of_its_side: {
        rule(USING, S, "select s.k from s full join u using (k)", "s.k -> k copy; u.k -> k rows");
        rule(USING, S, "select u.k from s left join u using (k)", "u.k -> k copy; s.k -> k rows");
    };
    a_chain_merges_a_key_join_after_join: {
        rule(USING, S, "select k from s join u using (k) join w using (k)", "s.k, u.k, w.k -> k copy");
        rule(USING, S, "select k from s left join u using (k) full join w using (k)", "s.k, w.k -> k derive; u.k -> k rows");
    };
    a_relation_joined_to_itself_keeps_the_first_kind: {
        rule(USING, S, "select k from s as l join s as r using (k)", "s.k -> k copy");
        rule(USING, S, "select k from s as l full join s as r using (k)", "s.k -> k derive");
        rule(USING, S, "select k from s as l left join s as r using (k)", "s.k -> k copy");
    };
    a_key_merged_in_a_branch: rule(USING, S, "select k from s join u using (k) union all select k from w", "s.k, u.k, w.k -> k copy");
    a_key_merged_with_an_unknown_side: {
        rule(USING, S, "select k from s join r using (k)", "s.k -> k copy; gap unknown_relation r -");
        rule(USING, S, "select k from s full join r using (k)", "s.k -> k derive; gap unknown_relation r -");
    };
    a_merged_key_in_parentheses: rule(USING, S, "select (k) as m from s join u using (k)", "s.k, u.k -> m copy");
    a_key_that_a_side_lacks: rule(USING, S, "select s.a from s join u using (a)", "s.a -> a copy; gap unresolved_reference - -");
    a_comma_binds_looser_than_a_join: rule(USING, "c(k) d(z) e(k)", "select c.k from c, d join e using (k)",
        "c.k -> k copy; e.k -> k rows; gap unresolved_reference - -");
    a_condition_of_an_outer_join_decides_both_sides: rule(ALL, "o(id, cid) c(id, name)",
        "select o.id, c.name from o left join c on o.cid = c.id and c.name = 'x'",
        "o.id -> id copy; c.name -> name copy; o.cid, c.id -> id, name rows; c.name -> id rows");
    a_semi_join_hides_its_right_side: {
        rule("databricks", S, "select k from s left semi join u on s.k = u.x", "s.k -> k copy; u.x -> k rows");
        rule("duckdb", S, "select k from s semi join u using (k)", "s.k -> k copy; u.k -> k rows");
        rule("duckdb", S, "select k from s anti join u using (k)", "s.k -> k copy; u.k -> k rows");
        rule("databricks", S, "select * from s left anti join u on s.k = u.k",
            "s.k -> k copy; s.a -> a copy; s.b -> b copy; u.k -> k, a, b rows; s.k -> a, b rows");
    };

    // CTEs, derived tables and the lists after their names.
    a_derived_table_without_an_alias: rule("snowflake databricks duckdb", S, "select c, count(*) as n from (select k as c from s) group by c",
        "s.k -> c copy; s.k -> n rows");
    a_query_in_parentheses_is_the_query: {
        rule(ALL, S, "with c as ((select k from s where a > 0)) select k from c", "s.k -> k copy; s.a -> k rows");
        rule(ALL, S, "select k from ((select k from s where a > 0)) as d", "s.k -> k copy; s.a -> k rows");
        rule(ALL, S, "((select k from s where a > 0))", "s.k -> k copy; s.a -> k rows");
    };
    a_cte_that_nobody_reads_reaches_nothing: {
        rule(ALL, S, "with c as (select a from s), d as (select a from s where b > 0) select a from c", "s.a -> a copy");
        rule("snowflake duckdb postgresql", S, "select a from s where a in (with c as (select z from u where x > 0) select k from w)",
            "s.a -> a copy; w.k -> a rows");
    };
    a_cte_does_not_hide_its_own_name_within: rule(ALL, S, "with s as (select k from s) select k from s", "s.k -> k copy");
    duckdb_a_query_begins_with_its_from: {
        rule("duckdb", S, "select d.z from (from u select z where k > 0) as d", "u.z -> z copy; u.k -> z rows");
        rule("duckdb", S, "from s", "s.k -> k copy; s.a -> a copy; s.b -> b copy");
    };
    steps_that_double_the_ways: {
        let steps: String = (1..12).map(|at| format!(", c{at} as (select a + b as a, a - b as b from c{})", at - 1)).collect();
        rule(ALL, S, &format!("with c0 as (select a + b as a, a - b as b from s){steps} select a from c11"), "s.a, s.b -> a derive");
    };
    a_list_renames_by_place: {
        rule(ALL, S, "with c (p, q, r) as (select * from s) select q from c", "s.a -> q copy");
        rule(ALL, S, "select d.q from (select * from w) as d (p, q)", "w.y -> q copy");
        rule("snowflake duckdb postgresql", S, "select x.a as m from s as x (k, b, a)", "s.b -> m copy");
        rule("duckdb", S, "select d.p, d.b from (select a, b from s) as d (p)", "s.a -> p copy; s.b -> b copy");
        rule(ALL, S, "with c (p, q) as (select * from w union all select k, x from u) select q from c", "w.y, u.x -> q copy");
    };
    a_list_hides_the_names_that_it_replaces: {
        rule(ALL, S, "select d.a as m, d.q from (select a, b from s) as d (p, q)", "s.b -> q copy; gap unresolved_reference - m");
        rule("duckdb", S, "select x.a from s as x (p, q, r)", "gap unresolved_reference - a");
    };
    a_name_that_a_view_lists_in_quotes_is_exact: rule("snowflake", S, "create view t (\"a\") as select k from s", "s.k -> \"a\" copy");

    // Set operations.
    a_second_branch_that_filters_decides_every_column: {
        for operation in ["except", "intersect"] {
            for second in ["select k, a from s", "(select k, a from s)"] {
                rule(ALL, S, &format!("select x, z from u {operation} {second}"), "u.x -> x copy; u.z -> z copy; u.x -> z rows; u.z -> x rows; s.k, s.a -> x, z rows");
            }
        }
        rule("snowflake redshift databricks", S, "select a from s minus select k from u", "s.a -> a copy; u.k -> a rows");
    };
    // Two rows that are alike in every column are one: so each column decides the rows, as under a `DISTINCT`.
    a_set_operation_but_a_union_all_compares_every_column: {
        let compared = "s.a, u.x -> a copy; s.b, u.z -> b copy; s.b, u.z -> a rows; s.a, u.x -> b rows";
        rule(ALL, S, "select a, b from s union select x, z from u", compared);
        rule("duckdb postgresql databricks redshift", S, "select a, b from s union distinct select x, z from u", compared);
        rule(ALL, S, "select a from (select a, b from s union select x, z from u) d", "s.a, u.x -> a copy; s.b, u.z -> a rows");
        rule("duckdb snowflake", S, "select a from s union by name select x as c from u", "s.a -> a copy; u.x -> a rows; s.a -> c rows; u.x -> c copy");
        for operation in ["union", "intersect", "except"] {
            rule(ALL, S, &format!("select count(*) as n from (select a from s {operation} select x from u) d"), "s.a, u.x -> n rows");
        }
        rule("duckdb postgresql", S, "select count(*) as n from (select a from s intersect all select x from u) d", "s.a, u.x -> n rows");
        // Of three branches, the last operation compares what those before it give.
        rule(ALL, S, "select count(*) as n from (select a from s union all select b from s union select x from u) d", "s.a, s.b, u.x -> n rows");
        rule(ALL, S, "select count(*) as n from (select a from s union select b from s union all select x from u) d", "s.a, s.b -> n rows");
        // An INTERSECT takes its branches before any other operation does, unless parentheses say otherwise.
        for (sql, compared) in [
            ("select a, b from s union all select k, x from u intersect select k, y from w", "u.x, w.k, w.y -> a rows; u.k, w.k, w.y -> b rows"),
            ("select a, b from s union all select k, x from u intersect select k, y from w intersect select z, k from u",
                "u.x, u.z, w.k, w.y -> a rows; u.k, u.z, w.k, w.y -> b rows"),
            ("(select a, b from s union all select k, x from u) intersect select k, y from w",
                "s.b, u.x, w.k, w.y -> a rows; s.a, u.k, w.k, w.y -> b rows"),
        ] {
            rule(ALL, S, sql, &format!("s.a, u.k -> a copy; s.b, u.x -> b copy; {compared}"));
        }
        // The parser gives the first branch all that follows it.
        rule("duckdb", S, "select count(*) as n from (from s select a union all from s select b union from u select x) d",
            "s.b, u.x -> n rows; gap analysis_failed - -");
    };
    a_branch_in_parentheses_means_the_same: {
        rule(ALL, S, "select a from s union all (select x from u where z > 0)", "s.a, u.x -> a copy; u.z -> a rows");
        rule(ALL, S, "(select a from s where b > 0) union all select x from u", "s.a, u.x -> a copy; s.b -> a rows");
        rule(ALL, S, "select a from s except (select x from u where k > 0)", "s.a -> a copy; u.x, u.k -> a rows");
        rule("snowflake duckdb postgresql", "s(k, a, b) u(k, x, z) t(a)", "insert into t (a) (select a from s where b > 0) union all select x from u",
            "s.a, u.x -> a copy; s.b -> a rows");
    };
    a_branch_has_its_own_order_and_limit: {
        rule("duckdb postgresql", S, "(select distinct on (k) a from s order by k, b) union all select x from u", "s.a, u.x -> a copy; s.k, s.b -> a rows");
        rule("snowflake duckdb postgresql redshift databricks", S, "(select a from s order by b limit 1) union all select x from u", "s.a, u.x -> a copy; s.b -> a rows");
        rule("snowflake duckdb postgresql", S, "select a from s except (select x from u order by z limit 3)", "s.a -> a copy; u.x, u.z -> a rows");
        rule("snowflake duckdb postgresql", S, "(select a from s where b > 0 order by k) union all select x from u", "s.a, u.x -> a copy; s.b -> a rows");
    };
    a_branch_after_a_subquery_is_a_branch: {
        rule(ALL, S, "select k from s where a = (select max(x) from u) union all select y from w", "s.k, w.y -> k copy; s.a, u.x -> k rows");
        rule(ALL, S, "select k from s where not (a in (select x from u)) union all select y from w", "s.k, w.y -> k copy; s.a, u.x -> k rows");
        rule("snowflake duckdb", S, "select k from s where a = (select max(x) from u) /*+ x */ union all select y from w", "s.k, w.y -> k copy; s.a, u.x -> k rows");
    };
    a_set_operation_in_a_condition_reads_all_its_branches: {
        rule("snowflake duckdb postgresql", S, "select k from s where k in ((select k from u limit 1) union select y from w)", "s.k -> k copy; u.k, w.y -> k rows");
    };
    a_branch_whose_columns_are_unknown_is_told: {
        rule("snowflake", S, "select k from s union all select * from u pivot (max(x) for z in (any))",
            "s.k -> k copy; u.k -> k rows; gap wildcard - -");
        rule("duckdb postgresql", S, "select k from s union all select * from f(1)",
            "s.k -> k copy; gap unattributed_use f -; gap wildcard - -");
        rule("duckdb", S, "select k from s union all by name select * from f(1)", "gap unattributed_use f -; gap wildcard - -");
    };
    a_column_before_a_star_that_is_unknown_is_at_its_place: {
        rule(ALL, S, "select k, a from s union all select w.y, nope.* from w, nope",
            "s.k, w.y -> k copy; s.a -> a copy; gap unknown_relation nope -");
        rule(ALL, S, "select k, a from s union all select nope.*, w.y from w, nope",
            "s.k -> k copy; s.a -> a copy; gap unknown_relation nope -");
        rule(ALL, S, "select y from (select w.y, nope.* from w, nope union all select k, a from s) d",
            "w.y, s.k -> y copy; gap unknown_relation nope -");
        rule(ALL, S, "select y from (select w.y, nope.* from w, nope union all select k, a from s union all select b, a from s) d",
            "w.y, s.k, s.b -> y copy; gap unknown_relation nope -");
        rule(ALL, S, "select k, a from s union all select w.y, nope.* from w, nope union all select b, a from s",
            "s.k, w.y, s.b -> k copy; s.a -> a copy; gap unknown_relation nope -");
        rule(ALL, S, "select k, a from s union all (select w.y, nope.* from w, nope union all select b, k from s)",
            "s.k, w.y, s.b -> k copy; s.a -> a copy; s.k -> a copy; gap unknown_relation nope -");
        rule(ALL, S, "select k from s where a in (select nope.* from nope union all select x from u)",
            "s.k -> k copy; s.a, u.x -> k rows; gap unknown_relation nope -");
        // Paired by name, what `nope` has may stand before `k`, so that nobody can tell which column of `s` is beside it.
        rule("duckdb", S, "select k from ((select w.y, nope.* from w, nope union all by name select k from s) union all select b, a from s) d",
            "gap unknown_relation nope -");
    };
    // One item for several columns, `z` after two of them at least: DuckDB's *Star Expression* and, for a struct, its
    // `UNNEST` (run); PostgreSQL's *Composite Types*; Databricks' *Table-valued generator functions*.
    a_column_after_an_item_of_several_is_at_no_known_place: {
        let several = [
            ("duckdb", "columns('k|a')", false),
            ("duckdb", "unnest(s.a)", true),
            ("postgresql", "(s.a).*", false),
            ("databricks", "json_tuple(s.a, 'x', 'y')", false),
            ("databricks", "explode(s.a)", true),
            ("databricks", "posexplode(s.a)", true),
            ("databricks", "inline(s.a)", true),
            ("databricks", "stack(1, s.a, 0)", true),
        ];
        for (dialect, item, repeats) in several {
            let rows = if repeats { "s.a -> z rows; " } else { "" };
            rule(dialect, S, &format!("select z from (select {item}, b as z from s) d"), &format!("s.b -> z copy; {rows}"));
            rule(dialect, S, &format!("select z from (select {item}, b as z from s union all select x, z, k from u) d"),
                &format!("{rows}gap unresolved_reference - z"));
            rule(dialect, S, &format!("select z from (select {item}, b as z from s order by 2 limit 3) d"),
                &format!("s.b -> z copy; {rows}gap wildcard - -"));
            rule(dialect, T, &format!("insert into t select {item}, b from s"), "gap wildcard - -");
        }
    };
    // Each item gives one column at least, so that two of them for two columns give one each.
    items_as_many_as_the_columns_give_one_each: {
        let edges = "s.a -> p derive; s.b -> q copy; s.a -> q rows";
        for (dialect, item) in [("duckdb", "unnest(a)"), ("databricks", "explode(a)"), ("databricks", "explode_outer(a)")] {
            rule(dialect, "s(k, a, b) t(p, q)", &format!("insert into t select {item}, b from s"), edges);
            rule(dialect, S, &format!("select q from (select x as p, z as q from u union all select {item}, b from s) d"),
                "u.z -> q copy; s.b -> q copy; s.a -> q rows");
            rule(dialect, "s(k, a, b) t(p, q, r)", &format!("insert into t select {item}, b from s"), "gap wildcard - -");
        }
        rule("databricks", "s(k, a) u(k, x) t(p, q, r)", "insert into t select explode(a), * except (s.k) from s join u using (k)",
            "gap wildcard - -");
    };
    // The alias of `COLUMNS` may be a pattern of the names that it gives (DuckDB's *Star Expression*).
    duckdb_a_pattern_of_names_is_no_name: rule("duckdb", S, "select columns(['a', 'b']) as \"x_\\0\" from s", "refused unnamed_column");
    // Nobody knows which names such an item has, one of which may be a key of the join.
    a_natural_join_of_an_item_of_several_columns_is_told: {
        rule("duckdb", S, "select y from w natural join (select k, columns('^a$') from s) d",
            "w.y -> y copy; w.k, s.k -> y rows; gap unresolved_reference - -");
        rule("duckdb", S, "select d.a from (select a, columns(['b', 'k']) from s) d natural join (select b from u) e",
            "s.a -> a copy; gap unresolved_reference - -");
        rule("postgresql", S, "select y from w natural join (select k, (b).* from s) d",
            "w.y -> y copy; w.k, s.k -> y rows; gap unresolved_reference - -");
    };
    a_union_by_name_of_an_item_of_several_columns_is_told: {
        rule("duckdb", S, "select x from u union all by name select columns('k|a') from s", "gap wildcard - -");
        rule("duckdb", S, "select x from (select x from u union all by name select columns('k|a') from s) d",
            "u.x -> x copy; gap wildcard - -");
    };
    // DuckDB (run): `COLUMNS(*)` is `*`; a name that a choice of columns gives first is not the one of the item after it.
    a_choice_of_columns_by_a_star_is_the_star: {
        rule("duckdb", S, "select * from (select columns(* exclude (k)) from s) d", "s.a -> a copy; s.b -> b copy");
        rule("duckdb", S, "select k, k_1 from (select columns(s.*), x as k from s, u) d", "s.k -> k copy; u.x -> k_1 copy");
        rule("duckdb", T, "insert into t select columns(*) from s", "s.k -> k copy; s.a -> a copy; s.b -> b copy");
    };
    // DuckDB (run): a name that the second branch alone gives stands for its place, and for no column around.
    an_order_by_a_name_of_the_second_branch_is_told: {
        for dialect in ["duckdb", "postgresql"] {
            rule(dialect, S, "select d.k from (select k, a from s union all select x, z from u order by z limit 1) d, u",
                "s.k, u.x -> k copy; gap unresolved_reference - k");
            rule(dialect, S, "select k from u where x in (select k from s union all select k from s limit u.z)",
                "u.k -> k copy; u.x, u.z, s.k -> k rows");
        }
    };
    // DuckDB (run): an alias names the first column of a choice, and the others after it with a number.
    the_columns_that_an_alias_numbers_are_told: {
        for chosen in ["columns(*)", "columns('k|a')", "max(columns(['k', 'a']))"] {
            rule("duckdb", S, &format!("select {chosen} as c from s"), "gap wildcard - -");
            rule("duckdb", S, &format!("select * from (select {chosen} as c from s) d"), "gap wildcard - -");
            rule("duckdb", S, &format!("select c_1 from (select {chosen} as c from s) d"), "gap unresolved_reference - c_1");
        }
        rule("duckdb", S, "select coalesce(*columns('a|b')) as c, k from s", "s.k -> k copy; gap unattributed_use - -");
    };
    a_name_that_a_choice_of_columns_may_give_first_is_told: {
        for chosen in ["columns('k|a')", "columns(c -> c < 'b')", "columns(['k', 'a'])", "columns(* exclude (b)) + 1"] {
            rule("duckdb", S, &format!("select k from (select {chosen}, b as k from s) d"), "gap unresolved_reference - k");
            rule("duckdb", S, &format!("select k from (select b as k, {chosen} from s) d"), "s.b -> k copy");
            rule("duckdb", S, &format!("select z from (select {chosen}, b as z from s) d"), "s.b -> z copy");
        }
        let answer = answer_in("duckdb", &[("s", &["k", "a"])], "select d.k from (select columns('k|a') from s) d");
        assert_eq!(answer["gaps"][0]["detail"], "nobody can tell whether k is a column");
        rule("duckdb", S, "select k from (select columns(['b', 'a']), k from s) d", "s.k -> k copy");
        rule("duckdb", S, "select k from (select columns(*) as x, k from s) d", "s.k -> k copy");
        // The second of two alike has a number, which may be the name of a column after it.
        for sql in ["select k_1 from (select columns('k|a') as k, b as k_1 from s) d", "select k_1 from (select k, columns(['k', 'a']), b as k_1 from s) d",
            "select k_1_1 from (select k, columns(['k', 'a']), a as k_1, b as k_1_1 from s) d"] {
            let named = sql.split(' ').nth(1).expect("a name");
            rule("duckdb", S, sql, &format!("gap unresolved_reference - {named}"));
        }
        rule("duckdb", S, "select k_1 from (select columns(['a']), b as k_1 from s) d", "s.b -> k_1 copy");
        // The number of the second `k` is certain where all names are known alone.
        rule("duckdb", "s(k, a, b) v(k, k_1)", "select k_1 from (select columns('k_1'), s.k, v.k from v, s) d", "gap unresolved_reference - k_1");
        rule("duckdb", S, "select k_b from (select columns('k'), b as k_b from s) d", "s.b -> k_b copy");
    };
    // DuckDB (run): of two columns of a `*` that have one name, the first keeps it, and the second gets a number.
    a_name_that_a_source_before_it_may_have_is_doubted: {
        const CHOICE: &str = "(select columns('k|a') from s) x";
        const V: &str = "s(k, a, b) w(k, y) v(a, y)";
        let gap = |name: &str| format!("gap unresolved_reference - {name}");
        rule("duckdb", S, &format!("select k from (select * from {CHOICE}, u) d"), &gap("k"));
        rule("duckdb", S, &format!("select k from (select x.*, u.k from {CHOICE}, u) d"), &gap("k"));
        rule("duckdb", S, "with x as (select columns('k|a') from s) select k from (select * from x, u) d", &gap("k"));
        rule("duckdb", S, "select k_1 from (select * from (select columns('k|a') as k from s) x, u) d", &gap("k_1"));
        rule("duckdb", S, "select k from (select * from (select * from (select columns('k') from s) x) x, u) d", &gap("k"));
        rule("duckdb", S, "select k from (select * from (select columns('k|a') from s union all select k, x from u) x, u) d",
            &gap("k"));
        rule("duckdb", S, &format!("select j.k from ({CHOICE} join u on true) j"), &gap("k"));
        // The second `y` has a number that nobody can tell, `y_1` or another, so that a `y_1` after it is no more certain.
        rule("duckdb", V, "select y_1 from (select * from (select columns(['b', 'a']), w.y, w.y from w, s) d, (select y as y_1 from v) e) o",
            &gap("y_1"));
        rule("duckdb", V, "select y_1 from (select columns(['k', 'b']), w.y, w.y, v.y as y_1 from w, s, v) d", &gap("y_1"));
        // A key that a join merges stands where its left side does.
        rule("duckdb", S, &format!("select k from (select * from {CHOICE}, u join w using (k)) d"), &format!("u.k, w.k -> k rows; {}", gap("k")));
        rule("duckdb", S, &format!("select k from (select * from {CHOICE}, u natural join w) d"), &format!("u.k, w.k -> k rows; {}", gap("k")));
        // In a CTE that reads itself, the first branch names the columns.
        let looped = "(select columns('k|a') from s) union all select k, x from (select * from c, u) d where k < 0";
        rule("duckdb", S, &format!("with recursive c as ({looped}) select 1 as one from c"),
            "gap unresolved_reference - one");
        // A list may give its first names to the columns that nobody works out.
        rule("duckdb", S, "select x from (select * from (select columns('a') from s) c(x), u) d", &gap("x"));
        rule("duckdb", S, "with c(x) as (select columns('a') from s) select x from (select * from c, u) d", &gap("x"));
        rule("duckdb", S, "with c as (select columns('a') from s) select x from (select * from c as e(x), u) d", &gap("x"));
        rule("duckdb", S, "select z from (select * from (select * from r) c(x), u) d", "u.z -> z copy; gap unknown_relation r -");
        // By their names, those of the second branch are there too.
        let by_name = "(select columns('k') from w union all by name select columns('a') from s) x";
        rule("duckdb", V, &format!("select a from (select * from {by_name}, v) d"), &gap("a"));
        // The second `a` is an `a_1` before a list names the first, and a `b_1` where the list is the pivot's own.
        let own = |name: &str, pivot: &str| format!("select {name} from (select * from {pivot}, s) e");
        const PIVOT: &str = "(unpivot v on y into name n value a) d";
        const NAMED: &str = "v unpivot (a for n in (y)) as d(b)";
        rule("duckdb", V, &own("a", PIVOT), "v.a -> a copy; v.y -> a rows");
        rule("duckdb", V, &own("k", PIVOT), "s.k -> k copy; v.y -> k rows");
        rule("duckdb", V, &own("a", &format!("{PIVOT}(b)")), &format!("v.y -> a rows; {}", gap("a")));
        rule("duckdb", V, &own("a", NAMED), "s.a -> a copy; v.y -> a rows");
        rule("duckdb", V, &own("b_1", NAMED), &format!("v.y -> b_1 rows; {}", gap("b_1")));
        // One that stands before it, or that it cannot have, is known.
        rule("duckdb", S, &format!("select x from (select * from {CHOICE}, u) d"), "u.x -> x copy");
        rule("duckdb", S, &format!("select k from (select * from u, {CHOICE}) d"), "u.k -> k copy");
        rule("duckdb", S, &format!("select k from (select u.*, * from {CHOICE}, u) d"), "u.k -> k copy");
        rule("duckdb", S, &format!("select k from (select * from (select y from w) e semi join {CHOICE} on true join u on true) d"),
            "u.k -> k copy");
        rule("duckdb", S, "select k from (select * from (select x from (select columns('x') from u) c) x, s) d",
            "s.k -> k copy");
    };
    // The data name the columns of the first; the list those of the second.
    a_name_that_a_pivot_before_it_may_give_is_doubted: {
        rule("duckdb", S, "select y from (select * from (pivot u on x using sum(k)) p, w) d",
            "u.z -> y rows; gap unresolved_reference - y");
        rule("duckdb", S, "select y from (select * from (from u pivot (sum(k) for x in ('m', 'n'))) p, w) d",
            "u.z -> y rows; w.y -> y copy");
    };
    a_key_that_an_item_of_several_columns_may_give_is_told: rule("duckdb", S,
        "select s.a from s join (select columns('^k$'), x from u) d(k, q) using (k)",
        "s.a -> a copy; s.k -> a rows; gap unresolved_reference - -");
    // DuckDB (run). Elsewhere the name is ambiguous.
    a_merged_key_wins_over_another_column_of_its_name: {
        for sql in ["select k from s join u using (k) join w on true", "select k from w join (s join u using (k)) on true",
            "select k from w, s natural join u"] {
            rule("duckdb", S, sql, "s.k, u.k -> k copy");
            rule("postgresql", S, sql, "s.k, u.k -> k rows; gap unresolved_reference - k");
        }
        rule("duckdb", S, "select y from s join u using (k) join w on k = 1", "w.y -> y copy; s.k, u.k -> y rows");
        rule("duckdb", S, "select k from s join u using (k), w join (select z as k from u) v using (k)",
            "s.k, u.k, w.k, u.z -> k rows; gap unresolved_reference - k");
        for join in ["join (select z as k, x as q from u) v using (k)", "natural join (select z as k, x as q from u) v"] {
            rule("duckdb", S, &format!("select * from (select * from (select k, a from s) s join (select k from u) u using (k) join w on true {join}) d"),
                "s.k, u.k, u.z -> k copy; s.a -> a copy; w.k -> k_1 copy; w.y -> y copy; u.x -> q copy; s.k, u.k, u.z -> a, k_1, y, q rows");
        }
    };
    a_replaced_name_that_a_source_shows_twice_stands_once: {
        rule("duckdb", S, "select * replace (1 as k) from s join u on true", "s.a -> a copy; s.b -> b copy; u.x -> x copy; u.z -> z copy");
        rule("duckdb", S, "select k from (select * replace (s.a as k), z as v from s join u on true) d", "s.a -> k copy");
    };
    // DuckDB (run): a key that is named twice is one key.
    a_key_named_twice_is_one: rule("duckdb", S, "select * from s join u using (k, k)",
        "s.k, u.k -> k copy; s.a -> a copy; s.b -> b copy; u.x -> x copy; u.z -> z copy; s.k, u.k -> a, b, x, z rows");
    // DuckDB (run).
    a_key_that_the_hidden_side_of_a_join_merges_is_hidden: {
        rule("duckdb", S, "select * from w semi join (s join u using (k)) on true", "w.k -> k copy; w.y -> y copy; s.k, u.k -> k, y rows");
        rule("duckdb", S, "select y from w semi join (s full join u using (k)) using (k)", "w.y -> y copy; w.k, s.k, u.k -> y rows");
        rule("duckdb", S, "select s.a from s semi join (w semi join u on y = x) using (k)", "s.a -> a copy; s.k, w.k, w.y, u.x -> a rows");
        rule("duckdb", S, "select s.a from s natural join (w semi join u on y = x)", "s.a -> a copy; s.k, w.k, w.y, u.x -> a rows");
        rule("duckdb", S, "select * from s join (w semi join u on y = x) using (k)",
            "s.k, w.k -> k copy; s.a -> a copy; s.b -> b copy; w.y -> y copy; w.y, u.x -> k rows; s.k, w.k, w.y, u.x -> a, b rows; s.k, w.k, u.x -> y rows");
        rule("duckdb", S, "select k from w anti join (s join u using (k)) on y = u.k", "w.k -> k copy; w.y, s.k, u.k -> k rows");
    };
    // DuckDB (run): a source that shows a name twice numbers the second one. Elsewhere, the name is ambiguous.
    a_name_that_a_source_shows_twice_is_numbered: {
        rule("duckdb", S, "select k, k_1 from (select k, a as k from s) d", "s.k -> k copy; s.a -> k_1 copy");
        rule("duckdb", S, "select * exclude (k) from (select s.k, s.a, x, u.k from s join u on s.k = u.k) d",
            "s.a -> a copy; u.x -> x copy; u.k -> k_1 copy; s.k, u.k -> a, x rows; s.k -> k_1 rows");
        rule("duckdb", S, "select * from (select a as k, b as k_1, k from s) d", "s.a -> k copy; s.b -> k_1 copy; s.k -> k_2 copy");
        rule("duckdb", S, "select * exclude (b) from s as d(b)", "s.a -> a copy; s.b -> b_1 copy");
        rule("duckdb", S, "with c as (select a, k, b as k from s) select * from c as d(k)", "s.a -> k copy; s.k -> k_1 copy; s.b -> k_1_1 copy");
        rule("duckdb", S, "with c(x, y) as (select a, k, b as k from s) select * from c", "s.a -> x copy; s.k -> y copy; s.b -> k copy");
        rule("snowflake postgresql", S, "select k from (select k, a as k from s) d", "gap unresolved_reference - k");
    };
    // One alias names one column: DuckDB's `UNNEST` of a list (run), and Databricks' generators.
    an_item_of_one_alias_is_one_column: {
        rule("duckdb", "s(k, a) t(p, q)", "insert into t select unnest(a) as e, k from s", "s.a -> p derive; s.k -> q copy; s.a -> q rows");
        rule("databricks", "s(k, a) t(p, q)", "insert into t select explode(a) as e, k from s", "s.a -> p derive; s.k -> q copy; s.a -> q rows");
        rule("postgresql", "s(k, a) t(p, q)", "insert into t select unnest(a), k from s", "s.a -> p derive; s.k -> q copy; s.a -> q rows");
    };
    duckdb_a_union_by_name_pairs_names: rule("duckdb", S, "select k, a from s union all by name select x as a, k from u",
        "s.k, u.k -> k copy; s.a, u.x -> a copy");

    // Each set operation keeps the group that its text gives it, also after a branch that begins with `FROM`.
    duckdb_what_follows_a_branch_that_begins_with_from: {
        let two = "select k, a from s union all from u";
        rule("duckdb", "s(k, a) u(k, x) v(k, a)", &format!("{two} union all from v"), "s.k, u.k, v.k -> k copy; s.a, u.x, v.a -> a copy");
        for next in ["union all by name select a from v", "except from v"] {
            let sql = format!("{two} {next}");
            let found = trace_in("duckdb", &[("s", &["k", "a"]), ("u", &["k", "x"]), ("v", &["k", "a"])], &sql);
            assert!(found.contains(&"gap analysis_failed - -".to_string()), "{sql}: {found:?}");
        }
    };
    // The database refuses it, and the first branch says which columns there are.
    a_branch_of_more_columns_than_the_first: rule(ALL, S, "select k from s union all select k, x from u", "s.k, u.k -> k copy");

    // Aliases read in the same query.
    a_column_wins_over_an_earlier_alias: {
        rule(ALL, S, "select a as b, b as c from s", "s.a -> b copy; s.b -> c copy");
        rule(ALL, S, "select null as b, upper(b) as c from s", "s.b -> c derive");
        rule(ALL, S, "select a as b, sum(k) over (partition by b) as n from s", "s.a -> b copy; s.k, s.b -> n derive");
    };
    // DuckDB (run). PostgreSQL refuses such a name.
    duckdb_an_alias_of_two_items_is_the_last_one: {
        rule("duckdb", S, "select k from (select a as q, b as q, k from s order by q limit 1) d", "s.k -> k copy; s.b -> k rows");
        rule("duckdb", S, "select c from (select a as q, b as q, q + 1 as c from s) d", "s.b -> c derive");
    };
    duckdb_the_name_that_a_star_gives_is_an_alias: {
        rule("duckdb", S, "select k from (select * rename (b as a) from s order by a limit 1) d", "s.k -> k copy; s.b -> k rows");
        rule("duckdb", S, "select k from (select b as q, * rename (a as q) from s order by q limit 1) d", "s.k -> k copy; s.a -> k rows");
        rule("duckdb", S, "select k from (select a, * replace (b as a) from s order by a limit 1) d", "s.k -> k copy; s.b -> k rows");
        rule("duckdb", S, "select k from (select * rename (a as q) from s order by q + 0 limit 1) d", "s.k -> k copy; s.a -> k rows");
        rule("duckdb", S, "select k from (select * rename (b as a) from s order by a + 0 limit 1) d", "s.k -> k copy; s.a -> k rows");
    };
    duckdb_a_name_of_two_columns_of_a_set_operation_is_the_first_one: rule("duckdb", S,
        "select k from (select a as q, b as q, k from s union all select x, z, k from u order by q limit 1) d",
        "s.k, u.k -> k copy; s.a, u.x -> k rows");
    a_list_after_columns_of_no_known_place_leaves_them_no_name: rule("postgresql", S,
        "select b from (select (s.a).*, s.b from s) as d(x, y)", "gap unresolved_reference - b");
    an_alias_is_read_where_no_column_has_its_name: {
        rule("snowflake databricks redshift duckdb", S, "select a + 1 as p, p * 2 as q from s", "s.a -> p, q derive");
        rule("postgresql tsql", S, "select a + 1 as p, p * 2 as q from s", "s.a -> p derive; gap unresolved_reference - q");
    };
    an_order_reads_an_alias_first: {
        rule("snowflake duckdb postgresql redshift databricks", S, "select a as b, k from s order by b limit 3", "s.a -> b copy; s.k -> k copy; s.a -> k rows");
        rule("duckdb", S, "select a as b from s order by b + 0 limit 1", "s.a -> b copy; s.b -> b rows");
    };

    // Expressions, aggregates and windows.
    an_order_within_an_aggregate_goes_into_its_value: rule("snowflake", S, "select k, listagg(b, ',') within group (order by a) as l from s group by k",
        "s.k -> k copy; s.a, s.b -> l derive; s.k -> l rows");
    the_filter_of_an_aggregate_bears_on_its_value_alone: rule("duckdb postgresql databricks", S, "select k, sum(a) filter (where b > 0) as n from s group by k",
        "s.k -> k copy; s.a, s.b -> n derive; s.k -> n rows");
    a_query_in_an_array_is_a_subquery: {
        rule("duckdb postgresql", S, "select k from s where a = any(array(select z from u))", "s.k -> k copy; s.a, u.z -> k rows");
        rule("duckdb postgresql", S, "select array(select z from u) as m from s", "u.z -> m derive");
        rule("duckdb postgresql", S, "select array(with c as (select z from u) select z from c) as m from s", "u.z -> m derive");
    };
    a_window_names_another: rule("duckdb postgresql", S, "select sum(a) over w as n from s window v as (partition by k), w as (v order by b)",
        "s.a, s.k, s.b -> n derive");
    a_window_serves_every_clause: {
        rule("duckdb snowflake", S, "select a from s qualify row_number() over w = 1 window w as (partition by k order by b)", "s.a -> a copy; s.k, s.b -> a rows");
        rule("duckdb postgresql", S, "select a from s window w as (partition by k order by b) order by row_number() over w limit 3", "s.a -> a copy; s.k, s.b -> a rows");
        rule("duckdb postgresql", S, "select a from s window w as (partition by k order by b) order by row_number() over w", "s.a -> a copy");
    };
    a_key_of_a_window_may_be_a_subquery: rule("duckdb postgresql", S, "select sum(a) over w as n from s window w as (partition by (select max(x) from u))",
        "s.a, u.x -> n derive");
    a_lambda_hides_its_parameter_in_itself_alone: rule("duckdb", S, "select list_transform([a], b -> b + 1) as v, b from s",
        "s.a -> v derive; s.b -> b copy");
    a_frame_may_read_a_column: rule("duckdb", S, "select sum(a) over (order by b rows between k preceding and current row) as n from s",
        "s.a, s.b, s.k -> n derive");
    a_window_belongs_to_its_query: rule("postgresql", S,
        "select sum(a) over w as n from s where k in (select max(k) over w from u window w as (partition by z)) window w as (partition by b)",
        "s.a, s.b -> n derive; s.k, u.k, u.z -> n rows");

    // What decides the rows, orders and limits first among them.
    a_distinct_decides_by_what_nobody_reads: {
        rule(ALL, S, "select distinct a, b from s", "s.a -> a copy; s.b -> b copy; s.b -> a rows; s.a -> b rows");
        rule(ALL, S, "select a from (select distinct a, b from s) as d", "s.a -> a copy; s.b -> a rows");
        rule("duckdb postgresql", S, "select distinct on (k) a, b from s", "s.a -> a copy; s.b -> b copy; s.k -> a, b rows");
    };
    an_order_under_a_limit_decides: {
        rule(USING, S, "with c as (select a from s order by b limit 3) select a from c", "s.a -> a copy; s.b -> a rows");
        rule("tsql", S, "with c as (select top 3 a from s order by b) select a from c", "s.a -> a copy; s.b -> a rows");
        rule(USING, S, "with c as (select a, b from s union all select x, z from u order by b limit 3) select a from c", "s.a, u.x -> a copy; s.b, u.z -> a rows");
        rule("duckdb postgresql snowflake", S, "select a from s order by b offset 3", "s.a -> a copy; s.b -> a rows");
        rule("tsql", S, "select a from s order by b offset 3 rows", "s.a -> a copy; s.b -> a rows");
        rule("duckdb postgresql", S, "select a from s order by b offset (1)", "s.a -> a copy; s.b -> a rows");
        rule("postgresql", S, "select a from s order by b fetch first 3 rows only", "s.a -> a copy; s.b -> a rows");
    };
    an_order_outside_parentheses_is_that_of_the_query_in_them: {
        rule("duckdb postgresql snowflake", S, "(select a from s order by b) limit 3", "s.a -> a copy; s.b -> a rows");
        rule("duckdb postgresql snowflake", S, "(select a from s) order by b limit 3", "s.a -> a copy; s.b -> a rows");
        rule("duckdb postgresql snowflake", S, "((select a from s)) order by b limit 3", "s.a -> a copy; s.b -> a rows");
        rule("duckdb postgresql snowflake", S, "((select a from s order by b)) limit 3", "s.a -> a copy; s.b -> a rows");
        rule("duckdb postgresql snowflake", S, "select a from ((select a from s order by b) limit 3) d", "s.a -> a copy; s.b -> a rows");
        rule("snowflake", S, "(select a from s order by b limit 5) limit 3", "s.a -> a copy; s.b -> a rows");
    };
    an_order_without_a_limit_decides_nothing: {
        rule(ALL, S, "select a from s order by b", "s.a -> a copy");
        rule(USING, S, "with c as (select a, b from s limit 3) select a from c order by b", "s.a -> a copy");
        rule(USING, S, "select k from (select k from s order by a) d", "s.k -> k copy");
        rule("duckdb postgresql snowflake", S, "select a from s where a in (select x from u order by z) limit 3", "s.a -> a copy; u.x -> a rows");
    };
    an_order_that_a_limited_query_heeds_decides_its_rows: {
        for sql in [
            "select a from (select a, b from s order by b) as d limit 3",
            "with c as (select a from s order by b), d as (select a from c) select a from d limit 3",
            "(select a from (select a from s order by b) as d) limit 3",
            "((select a from (select a from s order by b) as d)) limit 3",
        ] {
            rule("duckdb postgresql", S, sql, "s.a -> a copy; s.b -> a rows");
        }
        rule("duckdb postgresql", S, "with c as (select a from s order by b) select a from c union all select x from u limit 3",
            "s.a, u.x -> a copy; s.b -> a rows");
        rule("duckdb postgresql", S, "select distinct on (k) k, a from (select k, a from s order by b) d",
            "s.k -> k copy; s.a -> a copy; s.k -> a rows; s.b -> k, a rows");
        // An order between them leaves that of the first where its own keys are equal; one after the limit decides nothing.
        rule("duckdb postgresql", S, "select a from (select a from (select a, b, k from s order by b) c order by k) d limit 3",
            "s.a -> a copy; s.b, s.k -> a rows");
        rule("duckdb postgresql", S, "(select a from (select a, k from s order by b) d limit 3) order by k", "s.a -> a copy; s.b -> a rows");
        // An order that a query which reads itself comes back to is read once.
        rule("duckdb postgresql", S, "with recursive c as (select a, b from s union all (select a, b from c order by b)) select a from c limit 3",
            "s.a -> a copy; s.b -> a rows");
        // What an order reads is unknown only where something heeds it.
        rule("duckdb", S, "select a from (select a from s order by nope) d limit 3", "s.a -> a copy; gap unresolved_reference - a");
        rule("duckdb", S, "select a from (select a from s order by nope) d", "s.a -> a copy");
    };
    a_number_of_rows_as_they_come_reads_their_order: {
        rule("duckdb snowflake", S, "with c as (select a from s order by b) select a from c qualify row_number() over (partition by a) = 1",
            "s.a -> a copy; s.b -> a rows");
        rule("duckdb snowflake", S, "with c as (select a from s order by b) select a, row_number() over (partition by a) as n from c",
            "s.a -> a copy; s.a, s.b -> n derive");
        rule("duckdb snowflake", S, "with c as (select a, b from s order by b) select a from c qualify row_number() over w = 1 window v as (order by a), w as (v)",
            "s.a -> a copy");
    };
    a_limit_may_be_a_subquery: {
        rule("duckdb postgresql", S, "select a from s limit (select max(x) from u)", "s.a -> a copy; u.x -> a rows");
        rule("duckdb postgresql", S, "select a from s offset (select max(x) from u)", "s.a -> a copy; u.x -> a rows");
        rule("duckdb postgresql", S, "(select a from s) limit (select max(x) from u)", "s.a -> a copy; u.x -> a rows");
        rule("tsql", S, "select top (select max(x) from u) a from s", "s.a -> a copy; u.x -> a rows");
        rule("snowflake", S, "(select a from s limit (select max(x) from u)) limit 3", "s.a -> a copy; u.x -> a rows");
    };
    snowflake_a_hierarchy_decides: rule("snowflake", S, "select a from s start with k = 1 connect by prior k = b", "s.a -> a copy; s.k, s.b -> a rows");
    databricks_a_sort_decides_under_a_limit: {
        rule("databricks", S, "select a from s sort by b", "s.a -> a copy");
        rule("databricks", S, "select a from s sort by b limit 3", "s.a -> a copy; s.b -> a rows");
    };
    a_group_by_a_set_of_keys: {
        rule("duckdb postgresql snowflake databricks tsql", S, "select sum(a) as n from s group by rollup (k, b)", "s.a -> n derive; s.k, s.b -> n rows");
        rule("duckdb postgresql snowflake", S, "select k, sum(a) as n from s group by grouping sets ((1), ())", "s.k -> k copy; s.a -> n derive; s.k -> n rows");
        rule("duckdb snowflake databricks redshift", S, "select k, sum(a) as n from s group by all", "s.k -> k copy; s.a -> n derive; s.k -> n rows");
    };
    // PostgreSQL's and SQL Server's `GROUP BY`: before keys, `ALL` only says which of their groups are kept.
    a_group_by_all_of_keys_groups_by_them: {
        rule("postgresql tsql", S, "select count(*) as n from s group by all a, b", "s.a, s.b -> n rows");
        rule("postgresql", S, "select k, sum(b) as n from s group by all k, rollup (a)",
            "s.k -> k copy; s.b -> n derive; s.a -> k rows; s.k, s.a -> n rows");
    };
    // DuckDB (run): a window is no key, and a query that would need it as one is refused.
    a_group_by_all_groups_by_no_window: {
        rule("duckdb snowflake databricks", S, "select k, rank() over (order by a) as r, sum(b) as n from s group by all",
            "s.k -> k copy; s.a -> r derive; s.b -> n derive; s.k -> r, n rows");
        rule("duckdb snowflake databricks", S, "select k, sum(sum(a)) over () as n from s group by all", "s.k -> k copy; s.a -> n derive; s.k -> n rows");
        rule("duckdb snowflake databricks", S, "select k, rank() over (order by sum(a)) as n from s group by all", "s.k -> k copy; s.a -> n derive; s.k -> n rows");
    };

    // Subqueries.
    a_scalar_subquery_computes_with_an_outer_column: rule(ALL, S, "select a, (select s.b + max(u.x) from u where u.k = s.k) as m from s",
        "s.a -> a copy; s.b, u.x -> m derive; s.k, u.k -> m rows");
    a_tuple_in_a_subquery_reads_every_column: rule("snowflake duckdb postgresql databricks redshift", S, "select a from s where (a, b) in (select x, k from u)",
        "s.a -> a copy; s.b, u.x, u.k -> a rows");
    an_exists_looks_at_no_value_but_those_that_are_compared: {
        rule(ALL, S, "select a from s where exists (select 1 union select k from u where z > 0)", "s.a -> a copy; u.z -> a rows");
        rule(ALL, S, "select a from s where exists (select k from u intersect select z from u)", "s.a -> a copy; u.k, u.z -> a rows");
        // Nor does it matter to it that rows are alike, but where the query counts them.
        rule(ALL, S, "select a from s where exists (select k from u union all select x from u union select z from u)", "s.a -> a copy");
        rule(ALL, S, "select a from s where exists (select k from u union select x from u union select z from u)", "s.a -> a copy");
        rule("duckdb postgresql snowflake", S, "select a from s where exists (select k from u union select z from u offset 1)", "s.a -> a copy; u.k, u.z -> a rows");
        rule(ALL, S, "select a from s where (select count(*) from (select k from u union select z from u) d) > 1", "s.a -> a copy; u.k, u.z -> a rows");
    };
    a_list_of_values_that_holds_another: rule("duckdb postgresql", S, "select m from (values ((select max(n) from (values (1)) as q (n)))) as v (m)", "");

    // Updates and merges.
    a_star_of_a_merge_maps_names: rule("databricks duckdb", "s(k, a, b) t(k, a, b)", "merge into t using s on t.k = s.k when matched then update set *",
        "refused not_a_query");
    a_value_of_the_targets_own_row: {
        rule(ALL, "t(k, a, b)", "update t set a = a + 1", "t.a -> a derive");
        rule(ALL, "t(k, a, b)", "update t set a = b where k > 0", "t.b -> a copy");
    };
    a_when_decides_the_columns_of_its_action: rule("snowflake tsql databricks postgresql duckdb", "s(k, x, f) t(a, b, k)",
        "merge into t using s on t.k = s.k when matched and s.f > 0 then update set a = s.x when not matched then insert (b) values (s.x)",
        "s.x -> a, b copy; s.f -> a rows; s.k -> a, b, k rows");
    a_returning_ends_a_delete: rule("duckdb postgresql", "s(k) t(k, a, b)", "delete from t using s where t.k = s.k returning t.a", "s.k -> k, a, b rows");

    // Pivots and unpivots.
    a_pivot_groups_by_what_it_does_not_name: {
        rule("snowflake", S, "select * from s pivot (sum(a) for b in ('x', 'y'))",
            "s.k -> k copy; s.a, s.b -> \"'x'\", \"'y'\" derive; s.k -> \"'x'\", \"'y'\" rows");
        rule("duckdb", S, "select k, x, y from s pivot (sum(a) for b in ('x', 'y'))", "s.k -> k copy; s.a, s.b -> x, y derive; s.k -> x, y rows");
        rule("tsql", S, "select k, [1] from s pivot (sum(a) for b in ([1])) as p", "s.k -> k copy; s.a, s.b -> [1] derive; s.k -> [1] rows");
        rule("snowflake databricks duckdb", S, "select p.x1 from s pivot (sum(a) for b in ('x' as x1)) as p", "s.a, s.b -> x1 derive; s.k -> x1 rows");
    };
    a_pivot_does_not_group_by_what_a_subquery_names: {
        rule("databricks", S, "select k from s pivot (sum((select max(x) from u where u.z = a)) for b in (1 as one, 2 as two))", "s.k -> k copy");
    };
    duckdb_an_alias_of_an_aggregate_names_the_columns: rule("duckdb", S, "select p_total as m from s pivot (sum(a) as total for b in ('p')) as d",
        "s.a, s.b -> m derive; s.k -> m rows");
    a_pivot_over_a_list: rule("tsql", S, "select p.[1] from (select k, a, b from s) as d (k, a, b) pivot (sum(a) for b in ([1])) as p",
        "s.a, s.b -> [1] derive; s.k -> [1] rows");
    a_pivot_is_the_source_in_the_place_of_what_it_reads: {
        rule("tsql", S, "with c as (select k, a, b from s) select k from c pivot (sum(a) for b in ([1])) as p where k > 0", "s.k -> k copy");
        rule("tsql", S, "with c as (select k, a, b from s) select k from c unpivot (v for n in (a, b)) as p where k > 0", "s.k -> k copy; s.a, s.b -> k rows");
    };
    // Snowflake adds the alias to each column's name, and does not say in which case.
    snowflake_an_alias_of_an_aggregate_is_a_gap: rule("snowflake", S, "select \"'p_TOTAL'\" as m from s pivot (sum(a) as total for b in ('p')) as d",
        "s.k -> m rows; gap unresolved_reference - m");
    a_pivot_reads_its_input_alone: rule("tsql", S, "select k, [1] as one from (select k, b from s) as d pivot (sum(a) for b in ([1])) as p",
        "s.k -> k copy; s.b -> one derive; s.k -> one rows; gap unresolved_reference - one");
    a_pivot_reads_a_pivot: {
        rule("snowflake", S, "select * from (select k, a, b as x, b as y from s) pivot (sum(a) for x in ('p' as p)) pivot (max(k) for y in ('q' as q))",
            "s.a, s.b -> p derive; s.k, s.b -> q derive; s.k -> p rows; s.a -> q rows");
        rule("duckdb", S, "select v from s pivot (sum(a) for b in ('p' as p, 'q' as q)) as d unpivot (v for n in (p, q)) as e", "s.a, s.b -> v derive; s.k -> v rows");
    };
    a_pivot_after_a_join_reads_the_whole_join: {
        rule("databricks duckdb", "s(k, a) u(j, x)", "select k, j, p from s join u on s.k = u.j pivot (sum(x) for a in ('p' as p, 'q' as q))",
            "s.k -> k copy; u.j -> j copy; u.x, s.a -> p derive; s.k, u.j -> p rows; u.j -> k rows; s.k -> j rows");
        rule("databricks duckdb", "s(k, a) u(j, x)", "select v from s join u on s.k = u.j unpivot (v for n in (k, j))", "s.k, u.j -> v copy");
        rule("tsql", "s(k, y, a) u(j, x)", "select [1] as one from (s join u on s.k = u.j) pivot (sum(x) for y in ([1])) as p",
            "u.x, s.y -> one derive; s.k, s.a, u.j -> one rows");
        // Snowflake does not say what a `PIVOT` reads there, and takes no `UNPIVOT`; Redshift takes neither.
        rule("snowflake redshift", "s(k, a) u(j, x)", "select k from s join u on s.k = u.j pivot (sum(x) for a in ('p' as p))",
            "s.k, u.j -> k rows; gap analysis_failed - -; gap unresolved_reference - k");
    };
    // DuckDB (run), and SQL Server's and Databricks's grammars: a pivot reads all that is joined on its left,
    // but for what a comma parts.
    a_pivot_after_a_join_without_a_condition_reads_the_whole_join: {
        rule("tsql databricks duckdb", "s(k, a, b) w(y)", "select k, y, p from s cross join w pivot (sum(a) for b in ('p' as p)) as d",
            "s.k -> k copy; w.y -> y copy; s.a, s.b -> p derive; s.k, w.y -> p rows; w.y -> k rows; s.k -> y rows");
        rule("duckdb", "s(k, a, b) w(k, y)", "select y from s natural join w pivot (sum(a) for b in ('p' as p)) as d",
            "w.y -> y copy; s.k, w.k -> y rows");
        rule("databricks duckdb", "s(k) u(x, y, z)", "select z, p from s, u pivot (sum(x) for y in ('p' as p)) as d",
            "u.z -> z copy; u.x, u.y -> p derive; u.z -> p rows");
        rule("databricks duckdb", "s(k, a, b) w(y)", "select k, y, v from s cross join w unpivot (v for n in (a, b)) as d",
            "s.k -> k copy; w.y -> y copy; s.a, s.b -> v copy; s.a, s.b -> k, y rows");
    };
    a_pivot_reads_its_subqueries: {
        rule("databricks", S, "select p from s pivot (sum(a + (select max(y) from w)) for b in ('p' as p))",
            "s.a, s.b, w.y -> p derive; s.k -> p rows");
        rule("databricks", "s(k, a, b) u(j, x) w(k, y)",
            "select p from s join u on s.k = u.j pivot (sum(a + (select max(y) from w)) for b in ('p' as p))",
            "s.a, s.b, w.y -> p derive; s.k, u.j, u.x -> p rows");
        // The `k` of the subquery is that of `w`, so that the pivot groups by the one of `s`.
        rule("databricks", S, "select k, p from s pivot (sum(a + (select max(k) from w)) for b in ('p' as p))",
            "s.k -> k copy; s.a, s.b, w.k -> p derive; s.k -> p rows");
    };
    // DuckDB (run): the pivot shows `k` and `p` alone.
    a_pivot_after_a_semi_join_groups_by_no_column_of_its_right_side: {
        rule("duckdb databricks", S, "select k, p from s semi join u using (k) pivot (sum(a) for b in ('p' as p))",
            "s.k -> k copy; s.a, s.b -> p derive; u.k -> k rows; s.k, u.k -> p rows");
        rule("databricks", S, "select k, p from s left anti join u on s.k = u.k pivot (sum(a) for b in ('p' as p))",
            "s.k -> k copy; s.a, s.b -> p derive; u.k -> k rows; s.k, u.k -> p rows");
    };
    a_pivot_after_a_lateral_reads_what_stands_before_it: {
        rule("tsql", S, "select p.k, p.[x] as v from s cross apply (values ('x', s.a), ('y', s.b)) c(col, val) pivot (max(val) for col in ([x], [y])) p",
            "s.k -> k copy; s.a, s.b -> k rows; s.a, s.b -> v derive; s.k -> v rows");
        rule("snowflake", S, "select l.v from s, lateral (select s.a as q, s.b as r) pivot (max(q) for r in ('1' as v)) l", "s.a, s.b -> v derive");
    };
    duckdb_a_pivot_statement_in_a_query: {
        rule("duckdb", S, "with p as (pivot s on a in (1, 2) using sum(k) group by b) select b from p", "s.b -> b copy");
        rule("duckdb", S, "with d as (pivot s on b in ('p') using sum(a) group by k) select k, p from d", "s.k -> k copy; s.k -> p rows; s.a, s.b -> p derive");
        rule("duckdb", S, "with d as (pivot s on b using sum(a) group by k) select * from d", "gap wildcard - -");
    };
    a_list_after_a_pivot: rule("redshift duckdb", S, "select r from s pivot (sum(a) for b in ('p', 'q')) as d (r, p2, q2)", "s.k -> r copy");
    an_unpivot_leaves_out_a_null: {
        rule("snowflake duckdb", S, "select k, n, v from s unpivot (v for n in (a, b))", "s.k -> k copy; s.a, s.b -> v copy; s.a, s.b -> k, n rows");
        rule("snowflake duckdb", S, "select k, n, v from s unpivot include nulls (v for n in (a, b))", "s.k -> k copy; s.a, s.b -> v copy");
        rule("snowflake", S, "with c as (select * from s unpivot (v for n in (k, a))) select v from c", "s.k, s.a -> v copy");
    };
    an_alias_in_an_unpivot_names_a_value: rule("snowflake duckdb", S, "select k, n, v from s unpivot (v for n in (a as k, b as j))",
        "s.k -> k copy; s.a, s.b -> v copy; s.a, s.b -> k, n rows");
    redshift_an_unpivot_walks_a_value: rule("redshift", S, "select o.k, v from s as o, unpivot o.a as v at z", "s.k -> k copy; s.a -> v derive; s.a -> k rows");

    // Functions that give rows, and laterals.
    snowflake_a_function_of_rows_is_written_in_many_ways: for from in
        ["lateral flatten(input => s.a) f", "table(flatten(input => s.a)) f"] {
        for join in [",", "cross join"] {
            rule("snowflake", S, &format!("select s.k, f.value as v from s{} {from}", if join == "," { ",".to_string() } else { format!(" {join}") }),
                "s.k -> k copy; s.a -> v derive; s.a -> k rows");
        }
    };
    a_function_over_literals_reads_nothing: rule("snowflake", S, "select f.value from table(split_to_table('x,y', ',')) f", "");
    redshift_a_walk_into_a_value: rule("redshift", S, "select o.k, f as item from s o, o.a f", "s.k -> k copy; s.a -> item derive; s.a -> k rows");
    // PostgreSQL's *Set Returning Functions* and those of its strings: what each gives is computed from its arguments.
    postgresql_a_function_of_rows_is_followed: {
        rule("postgresql", S, "select s.k, r.w from s, regexp_split_to_table(s.a, ',') as r (w)", "s.k -> k copy; s.a -> w derive; s.a -> k rows");
        rule("postgresql", S, "select g.n from s join generate_series(1, s.a) as g (n) on true", "s.a -> n derive");
    };
    // Databricks's *Table-valued functions*, Snowflake's *Table functions* and Redshift's *FROM clause*.
    a_function_of_rows_of_each_product_is_followed: {
        let followed = "s.k -> k copy; s.a -> c derive; s.a -> k rows";
        for (dialect, call) in [
            ("databricks", "lateral json_tuple(s.a, 'x') as j (c)"),
            ("databricks", "lateral parse_url_tuple(s.a, 'HOST') as j (c)"),
            ("databricks", "lateral variant_explode(s.a) as j (p, q, c)"),
            ("databricks", "lateral variant_explode_outer(s.a) as j (p, q, c)"),
            ("snowflake", "lateral split_to_table(s.a, ',') as j (p, q, c)"),
            ("snowflake", "lateral strtok_split_to_table(s.a, ',') as j (p, q, c)"),
            ("redshift", "unnest(s.a) as j (c)"),
        ] {
            rule(dialect, S, &format!("select s.k, j.c from s, {call}"), followed);
        }
        rule("snowflake", S, "select s.k from s join table(generator(rowcount => 3)) g on true", "s.k -> k copy");
    };
    // A function that the product lacks is the user's own, whatever another product has of this name.
    a_function_of_another_product_is_a_gap: {
        rule("postgresql", S, "select s.k from s, flatten(s.a) as f (x)", "s.k -> k copy; s.a -> k rows; gap unattributed_use flatten -");
        rule("snowflake", S, "select s.k from s, lateral explode(s.a) f", "s.k -> k copy; s.a -> k rows; gap unattributed_use explode -");
    };
    a_function_that_is_not_followed_is_a_gap: {
        rule("tsql", S, "select s.k, f.v as m from s join dbo.udf(1) as f on f.j = s.k",
            "s.k -> k copy; s.k -> m rows; gap unattributed_use dbo.udf -; gap unresolved_reference - k; gap unresolved_reference - m");
        rule("tsql", S, "select s.k from s cross apply dbo.udf(s.a) as f", "s.k -> k copy; s.a -> k rows; gap unattributed_use dbo.udf -");
        rule("tsql", S, "select s.k from s cross apply openjson(s.a) as j", "s.k -> k copy; s.a -> k rows; gap unattributed_use openjson -");
        rule("postgresql", S, "select f.v from f(1) as f", "gap unattributed_use f -; gap unresolved_reference - v");
    };
    an_alias_is_not_seen_beside_its_source: {
        rule("tsql", S, "select d.k from (select f.k as k from s) as d cross apply dbo.udf(d.k) as f", "refused invalid");
        rule("tsql", S, "select s.k from s where nope.a > 0", "refused invalid");
    };
    a_lateral_list_of_values: {
        rule("postgresql", S, "select s.k, column1 as m from s, lateral (values (s.a))", "s.k -> k copy; s.a -> m copy");
        rule("duckdb", S, "select s.k, col0 as m from s, lateral (values (s.a))", "s.k -> k copy; s.a -> m copy");
        rule("tsql", S, "select s.k, v.m from s cross apply (values (s.a), (s.b)) as v (m)", "s.k -> k copy; s.a, s.b -> m copy");
        rule("tsql", S, "select q.y from s cross apply (u join (select y from w where w.k = s.a) q on 1 = 1)", "w.y -> y copy; w.k, s.a -> y rows");
        // A join after the `APPLY` sees `s` no more.
        rule("tsql", S, "select q.y from s cross apply (select x from u) d join (select y from w where w.k = s.a) q on 1 = 1",
            "refused invalid");
    };

    // What the parser alone reads in its own way.
    a_hint_is_a_comment: rule(ALL, S, "select a + /*+ x */ k as c from s", "s.a, s.k -> c derive");
    a_view_that_begins_with_a_branch_in_parentheses: rule(ALL, S, "create view t as (select k from s) union all (select k from u)", "s.k, u.k -> k copy");
    a_word_as_a_name: {
        rule("tsql duckdb postgresql", S, "select a minus from s", "s.a -> minus copy");
        rule("duckdb postgresql snowflake databricks", S, "select a from s where a is distinct from (select max(z) from u)", "s.a -> a copy; u.z -> a rows");
        rule("databricks", S, "create table if not exists t (select a from s)", "s.a -> a copy");
    };
    postgresql_a_lock_decides_nothing: for lock in ["update", "share", "key share"] {
        rule("postgresql", S, &format!("select a from s for {lock}"), "s.a -> a copy");
    };
    // Which source a name reads, and what a `*` or a key says, wherever they stand.
    a_semi_join_shows_its_right_side_to_its_condition_alone: {
        rule("databricks", S, "select u.x from s left semi join u on s.k = u.k", "refused invalid");
        rule("databricks", S, "select u.* from s left semi join u on s.k = u.k", "gap wildcard - -");
        rule("databricks", S, "select struct(*) as v from s left semi join u on s.k = u.k",
            "s.k, s.a, s.b -> v derive; u.k -> v rows");
        rule("databricks duckdb", S, "select y as v from w as d where exists (select 1 from s semi join u as d on s.k = d.k where s.a = d.y)",
            "w.y -> v copy; s.a, s.k, u.k -> v rows");
        rule("databricks duckdb", S, "select a from s semi join u on exists (select 1 from w where w.y = u.x and w.k = s.b)",
            "s.a -> a copy; s.b, u.x, w.k, w.y -> a rows");
    };
    a_qualifier_of_several_parts_names_a_source_everywhere: {
        rule("snowflake", "p.s(k, a)", "select p.s.k from p.s", "p.s.k -> k copy");
        rule("snowflake", "p.s(k, a)", "select p.s.* from p.s", "p.s.k -> k copy; p.s.a -> a copy");
        rule("snowflake", "\"P\".s(k, a)", "select hash(\"P\".s.*) as v from \"P\".s", "\"P\".s.k, \"P\".s.a -> v derive");
    };
    a_qualifier_of_two_sources_names_neither: {
        rule("snowflake", "p.s(k, a) q.s(k, b)", "select s.b as v from p.s, q.s", "gap unresolved_reference - v");
        rule("snowflake", "p.s(k, a) q.s(k, b)", "select s.* from p.s, q.s", "gap wildcard - -");
        rule("snowflake", "p.s(k, a) q.s(k, b)", "select hash(s.*) as v from p.s, q.s", "gap unattributed_use - -");
    };
    a_star_in_a_call_leaves_out_what_it_says: {
        rule("snowflake", S, "select object_construct(* exclude (a)) as v from s", "s.k, s.b -> v derive");
        rule("snowflake", S, "select object_construct(* ilike 'a%') as v from s", "s.a -> v derive");
        rule("databricks", S, "select struct(* except (b)) as v from s", "s.k, s.a -> v derive");
        rule("snowflake", S, "select a from s where hash(* exclude (a)) > 0", "s.a -> a copy; s.k, s.b -> a rows");
    };
    a_star_leaves_out_a_column_by_its_qualified_name: {
        rule("duckdb", S, "select * exclude (s.k) from s", "s.a -> a copy; s.b -> b copy");
        rule("duckdb", S, "select * exclude (u.k) from s join u on s.k = u.k",
            "s.k -> k copy; s.a -> a copy; s.b -> b copy; u.x -> x copy; u.z -> z copy; \
             s.k -> a, b, x, z rows; u.k -> k, a, b, x, z rows");
    };
    // DuckDB (run): the merged key goes only where the `*` leaves out both its sides; without the first one alone it
    // stands among the columns of the other, so that `a` is the first column.
    duckdb_a_star_keeps_a_key_of_which_it_leaves_out_a_side: {
        rule("duckdb", "s(k, a) u(k, x)", "select * exclude (u.k) from s join u using (k)",
            "s.k, u.k -> k copy; s.a -> a copy; u.x -> x copy; s.k, u.k -> a, x rows");
        rule("duckdb", "s(k, a) u(k, x)", "select k from (select * exclude (u.k) from s natural join u) d", "s.k, u.k -> k copy");
        rule("duckdb", "s(k, a) u(k, x)", "select * exclude (s.k, u.k) from s join u using (k)",
            "s.a -> a copy; u.x -> x copy; s.k, u.k -> a, x rows");
        rule("duckdb", "s(k, a) u(k, x)", "select * exclude (s.k) from s join u using (k)",
            "s.k, u.k -> k copy; s.a -> a copy; u.x -> x copy; s.k, u.k -> a, x rows");
        rule("duckdb", "s(k, a) u(k, x)", "select x from (select distinct on (1) * exclude (s.k) from s join u using (k)) d",
            "u.x -> x copy; s.k, u.k, s.a -> x rows");
        rule("duckdb", "s(k, a) u(x, k) w(k, y) t(p, q, r, s)", "insert into t select * exclude (s.k, u.k) from s join u using (k) join w using (k)",
            "s.a -> p copy; u.x -> q copy; s.k, u.k, w.k -> r copy; w.y -> s copy; s.k, u.k, w.k -> p, q, s rows");
    };
    // Databricks' *Star clause*: the field that `EXCEPT` names goes from its struct.
    a_star_that_leaves_out_a_field_computes_its_column: rule("databricks", S, "select * except (a.f) from s",
        "s.k -> k copy; s.a -> a derive; s.b -> b copy");
    // PostgreSQL's *SELECT*: the keys of `DISTINCT ON` are read by the rules of `ORDER BY`.
    a_key_of_distinct_on_is_a_place_or_a_name: {
        rule("postgresql duckdb", S, "select distinct on (1) a as p, b from s", "s.a -> p copy; s.b -> b copy; s.a -> b rows");
        rule("postgresql duckdb", S, "select distinct on (b) k as b, a from s", "s.k -> b copy; s.a -> a copy; s.k -> a rows");
        rule("duckdb", S, "select k from (select distinct on (a) b as a, a, k from s order by a, k) d", "s.k -> k copy; s.b -> k rows");
    };
    a_sample_by_a_column_is_told_under_an_alias: rule("databricks", S,
        "select d.a from (select k, a from s) tablesample (bucket 1 out of 4 on k) as d",
        "s.a -> a copy; gap analysis_failed - -");
    snowflake_a_place_orders_a_window: rule("snowflake", S,
        "select row_number() over (order by $1) as n from (select k from s order by a) as d", "s.k -> n derive");
    a_path_names_its_column_by_its_last_part: {
        rule("duckdb databricks", S, "select s.a.f from s", "s.a -> f derive");
        rule("duckdb databricks", S, "select a.f from s", "s.a -> f derive");
    };
    a_subquery_reads_the_aliases_before_its_item: rule("snowflake duckdb databricks redshift", S,
        "select a as m, (select m) as y, (select n) as z, b as n from s",
        "s.a -> m copy; s.a -> y copy; s.b -> n copy; gap unresolved_reference - z");
    a_function_of_a_schema_is_not_the_products_own: rule("tsql", S, "select f.v from s cross apply dbo.flatten(s.a) as f",
        "s.a -> v rows; gap unattributed_use dbo.flatten -; gap unresolved_reference - v");
    a_window_is_named_by_the_rule_for_case: rule("postgresql", S,
        "select sum(a) over \"W\" as n from s window w as (partition by k), \"W\" as (partition by b)",
        "s.a, s.b -> n derive");
    // PostgreSQL's *INSERT*: `excluded` holds the row proposed, and the keys choose the rows to change.
    an_update_on_conflict_reads_the_proposed_row: {
        rule("postgresql duckdb", T, "insert into t (k, a) select k, a from s on conflict (k) do update set b = excluded.a + t.b",
            "s.k -> k copy; s.a -> a copy; s.a, t.b -> b derive; s.k -> a, b rows");
        rule("postgresql duckdb", T, "insert into t select k, b, a from s on conflict (k) do update set a = excluded.a where excluded.b > 0",
            "s.k -> k copy; s.b -> a copy; s.a -> b copy; s.k, s.a -> a rows; s.k -> b rows");
        // The target's own columns decide nothing there, as in the condition of an UPDATE.
        rule("postgresql duckdb", T, "insert into t (k, a) select k, a from s on conflict (k) do update set a = excluded.a where t.b > 0",
            "s.k -> k copy; s.a -> a copy; s.k -> a rows");
        rule("postgresql duckdb", T, "insert into t (k) select k from s on conflict (k) do update set b = (select max(x) from u)",
            "s.k -> k copy; u.x -> b derive; s.k -> b rows");
        rule("postgresql", T, "insert into t as q (k, a) select k, a from s where a > 0 on conflict (k) do update set b = q.a",
            "s.k -> k copy; s.a -> a copy; s.a -> k rows; s.k -> a rows; t.a -> b copy; s.k, s.a -> b rows");
    };
    // PostgreSQL's *INSERT*, DuckDB's (run): no row comes in whose key another has.
    the_key_of_an_insert_decides_which_rows_come_in: {
        rule("postgresql duckdb", T, "insert into t (k, a) select k, a from s on conflict (k) do nothing",
            "s.k -> k copy; s.a -> a copy; s.k -> a rows");
        rule("postgresql duckdb", T, "insert into t select a, k, b from s where b > 0 on conflict (k, a) do nothing",
            "s.a -> k copy; s.k -> a copy; s.b -> b copy; s.k, s.b -> k rows; s.a, s.b -> a rows; s.k, s.a -> b rows");
        rule("postgresql", T, "insert into t (k, a) select k, a from s on conflict (lower(k)) do nothing",
            "s.k -> k copy; s.a -> a copy; s.k -> a rows");
        rule("postgresql", T, "with c as (select k + 1 as n, a from s) insert into t (k, a) select n, a from c on conflict (k) do nothing",
            "s.k -> k derive; s.a -> a copy; s.k -> a rows");
        rule("postgresql duckdb", S, "insert into t (k, a) select k, a from s on conflict (k) do nothing",
            "s.k -> k copy; s.a -> a copy; s.k -> a rows; gap unknown_relation t -");
        // DuckDB (run): of two rows with one key, the first comes in, in the order of the query.
        rule("postgresql duckdb", T, "insert into t (k, a) select k, a from s order by b on conflict (k) do nothing",
            "s.k -> k copy; s.a -> a copy; s.k -> a rows; s.b -> k, a rows");
        rule("postgresql duckdb", T, "insert into t (k, a) select k, a from (select * from s order by b) d on conflict (k) do nothing",
            "s.k -> k copy; s.a -> a copy; s.k -> a rows; s.b -> k, a rows");
        rule("postgresql duckdb", T, "insert into t (k, a) select k, a from s order by b", "s.k -> k copy; s.a -> a copy");
        // The rows that it reads from its own target decide as any others do.
        rule("postgresql duckdb", T, "insert into t (k, a) select k + 1, a from t on conflict (k) do nothing",
            "t.k -> k derive; t.a -> a copy; t.k -> a rows");
        // The condition of the index: another row conflicts with none. A column that is left to its default has no parent.
        rule("postgresql", T, "insert into t (k, a) select k, a from s on conflict (k) where a > 0 and b is null do nothing",
            "s.k -> k copy; s.a -> a copy; s.a -> k rows; s.k -> a rows");
        rule("postgresql duckdb", T, "insert into t (a) select a from s on conflict (k) do nothing", "s.a -> a copy");
        rule("postgresql duckdb", T, "insert into t (a) select a from s on conflict (x) do nothing",
            "s.a -> a copy; gap unresolved_reference - a");
    };
    // DuckDB's *MERGE INTO*: an action without a list pairs the columns by name or by place.
    a_merge_action_without_a_list_is_refused: {
        rule("duckdb", T, "merge into t using s on t.k = s.k when matched then update", "refused not_a_query");
        rule("duckdb", T, "merge into t using s on t.k = s.k when not matched then insert", "refused not_a_query");
        rule("duckdb", T, "merge into t using s on t.k = s.k when matched then delete", "s.k -> k, a, b rows");
    };
    a_merge_pairs_its_rows_by_the_keys_of_using: rule("duckdb", T,
        "merge into t using s using (k) when matched then update set a = s.a", "s.a -> a copy; s.k -> k, a, b rows");
    // DuckDB's *Star Expression*: `COLUMNS` of a list of names, or of a pattern, which the data's names meet.
    duckdb_columns_of_a_list_are_read: {
        rule("duckdb", S, "select coalesce(*columns(['a', 'b'])) as c from s", "s.a, s.b -> c derive");
        rule("duckdb", S, "select k from s where columns(['a', 'b']) > 0", "s.k -> k copy; s.a, s.b -> k rows");
        rule("duckdb", S, "select c from (select sum(columns(* exclude (k, b))) as c from s) d", "s.a -> c derive");
    };
    duckdb_columns_of_a_pattern_are_told: {
        rule("duckdb", S, "select c from (select max(columns('a|b')) as c from s) d", "gap unattributed_use - -");
        rule("duckdb", S, "select k from s where columns(c -> c = 'a') > 0", "s.k -> k copy; gap unattributed_use - -");
        rule("duckdb", S, "with c as (unpivot s on columns('a|b') into name n value v) select k, v from c",
            "s.k -> k copy; gap unattributed_use - -");
    };
    duckdb_an_unpivot_names_its_columns_after_into: rule("duckdb", S,
        "with c as (unpivot s on a, b into name n value v) select k, n, v from c",
        "s.k -> k copy; s.a, s.b -> v copy; s.a, s.b -> k, n rows");
    // T-SQL's *FOR Clause* makes one text of the rows, in their order.
    rows_made_into_one_text_are_computed: {
        rule("tsql", S, "select (select x from u where u.k = s.k for xml path('')) as c from s", "u.x -> c derive; u.k, s.k -> c rows");
        rule("tsql", S, "select (select x, z from u for json path) as c from s", "u.x, u.z -> c derive");
        rule("tsql", S, "select stuff((select ',' + x from u order by z for xml path(''), type).value('.', 'varchar(max)'), 1, 1, '') as c from s",
            "u.x, u.z -> c derive");
    };
    // PostgreSQL's *Array Constructors*; DuckDB's array follows the order (run).
    an_array_of_a_query_is_in_its_order: rule("postgresql duckdb", S,
        "select array(select x from u order by z) as c from s", "u.x, u.z -> c derive");
    // Databricks' *IDENTIFIER clause*; T-SQL's *SELECT Clause*.
    a_name_that_a_value_gives_is_told: {
        rule("databricks", S, "select identifier('s.a') as c from s", "s.a -> c copy");
        rule("databricks", S, "select identifier(:c) as c from s", "gap unresolved_reference - c");
        rule("databricks", S, "select a from s where identifier(:c) = 1", "s.a -> a copy; gap unresolved_reference - a");
        rule("tsql", S, "select $identity as c, $rowguid as d from s", "gap unresolved_reference - c; gap unresolved_reference - d");
    };
    redshift_an_absolute_value_reads_its_column: rule("redshift", S, "select @ a as c from s where @ b > 1",
        "s.a -> c derive; s.b -> c rows");
    // Each product's page on the function: its first argument is a part of a date, or a type.
    a_part_of_a_date_is_no_column: {
        let relations = "s(k, a, b, day)";
        rule("databricks", relations, "select dateadd(day, k, a) as c, datediff(day, a, b) as d from s", "s.k, s.a -> c derive; s.a, s.b -> d derive");
        rule("databricks", relations, "select date_add(day, 1) as c, datediff(day, a) as d from s", "s.day -> c derive; s.day, s.a -> d derive");
        rule("databricks", S, "select timestampadd(MONTH, 1, a) as c, date_diff(MONTH, a, b) as d from s", "s.a -> c derive; s.a, s.b -> d derive");
        rule("tsql", S, "select date_bucket(week, 1, a) as c from s", "s.a -> c derive");
        rule("redshift", S, "select convert(int, a) as c from s", "s.a -> c derive");
    };
    duckdb_the_key_of_a_struct_is_no_column: {
        rule("duckdb", S, "select {k: a, 'j': b} as c from s", "s.a, s.b -> c derive");
        rule("duckdb", S, "select map {k: a} as c from s", "s.k, s.a -> c derive");
    };
    // PostgreSQL's *SELECT*: `LIMIT ALL` and `LIMIT NULL` keep every row.
    a_limit_of_nothing_keeps_every_row: {
        rule("postgresql duckdb redshift databricks", S, "select a from s order by b limit all", "s.a -> a copy");
        rule("postgresql duckdb", S, "select a from s order by b limit null", "s.a -> a copy");
    };
    // SQL Server's *CREATE FUNCTION*: a scalar function is called by a name of two parts at least.
    a_function_of_a_schema_reads_its_arguments: {
        rule(ALL, S, "select sch.f(a, b) as c from s where sch.g(k) = 1", "s.a, s.b -> c derive; s.k -> c rows");
        rule("tsql", S, "select db.sch.f(a) as c from s", "s.a -> c derive");
        rule("tsql", S, "select s.a.value('.', 'int') as c, b.value('.', 'int') as d from s", "s.a -> c derive; s.b -> d derive");
        rule("duckdb", S, "select a.upper() as c from s", "s.a -> c derive");
    };
    a_variable_is_no_column: {
        rule("snowflake", S, "select a from s where b = $p and k = :q", "s.a -> a copy; s.b, s.k -> a rows");
        rule("tsql", S, "select top (@n) a from s where b = @p and @@rowcount > 0 order by k offset @m rows",
            "s.a -> a copy; s.b, s.k -> a rows");
    };
    // Snowflake's *Using Sequences*; SQL Server's *NEXT VALUE FOR*.
    the_number_of_a_sequence_has_no_parent: {
        rule("snowflake", S, "select sq.nextval as i, a from s", "s.a -> a copy");
        rule("snowflake", S, "select db.sch.sq.nextval + a as i from s", "s.a -> i derive");
        rule("tsql", S, "select next value for dbo.sq as i, next value for dbo.sq over (order by k) as j from s", "s.k -> j derive");
    };
    a_default_has_no_parent: {
        rule("tsql postgresql redshift duckdb databricks", T, "update t set a = default, b = s.b from s where s.k = t.k",
            "s.b -> b copy; s.k -> a, b rows");
        rule("tsql", T, "merge into t using s on t.k = s.k when not matched then insert (k, a) values (s.k, default);",
            "s.k -> k copy; s.k -> a, b rows");
    };
    a_list_of_values_without_parentheses_has_its_alias: rule("databricks snowflake", S,
        "select v.x, s.a from s join values (1, 2) as v (x, y) on s.k = v.y", "s.a -> a copy; s.k -> x, a rows");
    // DuckDB's *FROM and JOIN Clauses*: the word `LATERAL` is optional.
    duckdb_a_derived_table_reads_what_stands_before_it: rule("duckdb", S,
        "select s.a, l.y from s, (select s.b + 1 as y) l", "s.a -> a copy; s.b -> y derive");
    // The list after a CTE or a derived table names its columns outside alone (DuckDB, run).
    a_list_after_a_step_renames_nothing_inside: {
        rule(ALL, S, "with c (q, p, r) as (select a as p, b as q, k as z from s) select q, p, r from c",
            "s.a -> q copy; s.b -> p copy; s.k -> r copy");
        rule("duckdb snowflake databricks redshift", S,
            "with c (q, p, r) as (select a as p, b as q, p + 1 as z from s) select r from c", "s.a -> r derive");
        rule("duckdb postgresql snowflake databricks redshift", S,
            "with c (m, q) as (select x as z, k from u order by z limit 1) select q from c", "u.k -> q copy; u.x -> q rows");
        rule("duckdb postgresql snowflake databricks redshift", S,
            "select d.k from (select k as b, z as x from u order by x limit 1) as d (k, a)", "u.k -> k copy; u.z -> k rows");
        rule("tsql", S, "with c (m, q) as (select top 1 x as z, k from u order by z) select q from c", "u.k -> q copy; u.x -> q rows");
        rule("duckdb postgresql", S,
            "with c (b, q) as (select a, b from s union all select x, z from u order by b limit 1) select q from c",
            "s.b, u.z -> q copy");
    };
    // DuckDB (run): a column comes before the word; the other products reserve some of them.
    a_word_that_a_column_has_is_the_column: {
        let relations = "n(k, interval, now, list, type, user, \"current_date\", \"array\")";
        rule("postgresql duckdb databricks", relations, "select max(interval) as c, k from n where interval > 1 group by k",
            "n.interval -> c derive; n.k -> k copy; n.interval -> k rows; n.k -> c rows");
        rule("postgresql tsql duckdb databricks", relations, "select now as c, k from n where now > 1",
            "n.now -> c copy; n.k -> k copy; n.now -> k rows");
        rule("duckdb postgresql", relations, "select list[1] as c, \"list\"[k] as d, \"array\"[1] as e from n",
            "n.list -> c derive; n.list, n.k -> d derive; n.\"array\" -> e derive");
        rule("snowflake databricks", "n(k, array)", "select array[1] as c, array[k, 2] as d from n", "n.array -> c derive; n.k -> d derive");
        rule("duckdb", relations, "select type.upper() as c from n", "n.type -> c derive");
        rule("duckdb postgresql redshift", relations, "select \"current_date\" as c from n", "n.\"current_date\" -> c copy");
        rule("duckdb", relations, "select current_date as c, user as d from n", "n.\"current_date\" -> c copy; n.user -> d copy");
        rule("postgresql redshift", relations, "select current_date as c, user as d from n", "");
        rule("tsql", "n([getdate])", "select [getdate] as c, getdate() as d from n", "n.[getdate] -> c copy");
    };
    a_word_that_no_column_has_reads_nothing: rule(ALL, S, "select a, current_timestamp as c from s", "s.a -> a copy");
    // PostgreSQL's *JSON Functions and Operators*: it has no lambda, so that `->` is always its operator.
    an_arrow_in_a_function_reads_the_value: {
        rule("postgresql duckdb", S, "select nullif(a -> 'x', 'null') as c from s where f(b -> 'y')", "s.a -> c derive; s.b -> c rows");
        rule("postgresql", S, "select nullif(a -> 'x' ->> 'y', '') as c, f(s.a -> b) as d from s", "s.a -> c derive; s.a, s.b -> d derive");
        rule("databricks", S, "select transform(a, b -> b + k) as c from s", "s.a, s.k -> c derive");
    };
    the_ctes_before_a_statement_are_read_by_its_query: {
        rule("postgresql duckdb", "s(k, a) u(k, x) t(k, a)", "with s as (select x as a from u) insert into t (a) (select a from s)", "u.x -> a copy");
        rule("postgresql duckdb", "s(k, a) u(k, x) t(k, a)",
            "with w as (select x as y from u) insert into t (a) with s as (select y as a from w) select a from s", "u.x -> a copy");
    };
    a_name_beside_a_source_that_is_unknown_may_be_of_either: rule(ALL, S, "select z from s, nope",
        "gap unknown_relation nope -; gap unresolved_reference - z");
    a_list_after_a_star_that_is_unknown_names_nothing: rule(ALL, S, "with c (p, q) as (select nope.*, s.a from nope, s) select p, q from c",
        "gap unknown_relation nope -");
    a_recursive_cte_reads_itself: {
        let sql = "c as (select k, a from s union all select u.k, c.a from u join c on c.k = u.x) select a from c";
        let expected = "s.a -> a copy; s.k, u.k, u.x -> a rows";
        rule("postgresql snowflake duckdb databricks redshift", S, &format!("with recursive {sql}"), expected);
        // Neither product needs the word.
        rule("tsql snowflake", S, &format!("with {sql}"), expected);
    };
    // PostgreSQL's *SELECT*: with `RECURSIVE`, a query may read one that is later in the list.
    postgresql_a_recursive_list_has_no_order: rule("postgresql", S,
        "with recursive c as (select k from u), u as (select a as k from s) select k from c", "s.a -> k copy");
    // Snowflake's *Querying Semi-structured Data*.
    snowflake_an_index_in_a_path_reads_its_column: {
        rule("snowflake", S, "select a:x[b] as c, a:x[b].c[k] as d, a:x[0]['y'] as e from s",
            "s.a, s.b -> c derive; s.a, s.b, s.k -> d derive; s.a -> e derive");
    };
    // DuckDB (run): a row for each element, none for an empty list; PostgreSQL's *Set Returning Functions*;
    // Databricks' *explode*.
    a_function_that_repeats_rows_decides_them: {
        rule("duckdb postgresql", S, "select k, unnest(a) as e from s", "s.k -> k copy; s.a -> e derive; s.a -> k rows");
        rule("postgresql", S, "select k, generate_series(1, a) as e from s", "s.k -> k copy; s.a -> e derive; s.a -> k rows");
        rule("postgresql", S, "select k, (jsonb_each(a)).key as e from s", "s.k -> k copy; s.a -> e derive; s.a -> k rows");
        rule("databricks", S, "select k, explode(a) as e from s", "s.k -> k copy; s.a -> e derive; s.a -> k rows");
        rule("databricks", S, "select k, posexplode(split(a, b)) from s", "refused unnamed_column");
        rule("duckdb", S, "select k, generate_series(1, a) as e from s", "s.k -> k copy; s.a -> e derive");
        rule("duckdb", S, "select count(*) as n from (select unnest(a) as e from s)", "s.a -> n rows");
    };
    // An action runs where the condition of none before it holds (DuckDB, run).
    a_merge_action_waits_for_those_before_it: {
        rule("tsql snowflake databricks postgresql duckdb", T,
            "merge into t using s on t.k = s.k when matched and s.a > 0 then update set b = s.b when matched then update set a = 1;",
            "s.b -> b copy; s.k, s.a -> a, b rows; s.k -> k rows");
        rule("tsql snowflake databricks postgresql duckdb", T,
            "merge into t using s on t.k = s.k when matched and s.a > 0 then update set b = s.b when not matched then insert (k) values (s.k);",
            "s.b -> b copy; s.k -> k copy; s.k, s.a -> b rows; s.k -> a rows");
        rule("postgresql", T,
            "merge into t using s on t.k = s.k when matched and s.a > 0 then do nothing when matched then update set b = 1",
            "s.k -> k, a, b rows; s.a -> b rows");
    };
    // DuckDB (run): a column that the query groups by, then an alias, then any other; the last alone in an
    // aggregate.
    a_having_reads_an_alias_before_a_column_not_grouped: {
        rule("duckdb snowflake databricks", S, "select max(a) as b, k from s group by k having b > 1",
            "s.a -> b derive; s.k -> k copy; s.k -> b rows; s.a -> k rows");
        rule("duckdb", S, "select k as q, max(a) as k from s group by s.k having k > 5", "s.k -> q copy; s.a -> k derive; s.k -> k rows");
        rule("duckdb", S, "select k as q, max(a) as k from s group by 1 having k > 5", "s.k -> q copy; s.a -> k derive; s.k -> k rows");
        rule("duckdb snowflake", S, "select k, min(a) as b from s group by k having max(b) > 1",
            "s.k -> k copy; s.a -> b derive; s.b -> k, b rows; s.k -> b rows");
        rule("postgresql tsql", S, "select k, min(a) as b from s group by k, b having b > 1",
            "s.k -> k copy; s.a -> b derive; s.b -> k, b rows; s.k -> b rows");
    };
    // Databricks' *INSERT INTO*: the rows of the table whose keys the query gives are replaced.
    databricks_an_insert_replaces_the_rows_of_its_keys: rule("databricks", T,
        "insert into t replace using (k) select k, a, b from s", "s.k -> k copy; s.a -> a copy; s.b -> b copy; s.k -> a, b rows");
    // The key is that of a constraint, which nothing here says.
    a_key_that_a_statement_does_not_name_is_told: {
        rule("postgresql", T, "insert into t (k, a) select k, a from s on conflict on constraint c do update set b = excluded.a",
            "s.k -> k copy; s.a -> a copy; s.a -> b copy; gap analysis_failed - -");
        rule("duckdb", T, "insert into t (k, a) select k, a from s on conflict do update set b = excluded.a",
            "s.k -> k copy; s.a -> a copy; s.a -> b copy; gap analysis_failed - -");
        rule("postgresql", T, "insert into t (k, a) select k, a from s on conflict (lower(k)) do update set b = excluded.a",
            "s.k -> k copy; s.a -> a copy; s.a -> b copy; s.k -> a, b rows");
        for conflict in ["on conflict do nothing", "on conflict on constraint c do nothing"] {
            rule("postgresql", T, &format!("insert into t (k, a) select k, a from s {conflict}"), "s.k -> k copy; s.a -> a copy; gap analysis_failed - -");
        }
        for insert in ["insert or replace into", "insert or ignore into"] {
            rule("duckdb", T, &format!("{insert} t (k, a) select k, a from s"), "s.k -> k copy; s.a -> a copy; gap analysis_failed - -");
        }
        // Nothing names the columns that the row proposed has.
        rule("postgresql duckdb", S, "insert into t select k, a from s on conflict (a) do update set b = excluded.a",
            "gap analysis_failed - -; gap unknown_relation t -");
    };
}
