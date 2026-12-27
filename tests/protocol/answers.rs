// SPDX-License-Identifier: EUPL-1.2
//! The parts of an answer: its columns, its refusals and its gaps, as
//! `docs/reference/protocol.md` and the Answer entry define them, and the names of T-SQL, which
//! compare as SQL Server's default collation compares them, ignoring case, bare or
//! delimited.

use serde_json::json;

use super::{
    answer_in, answered, clauses_and_expressions, lacks, outline, outlines, refused, request, request_in, respond,
    trace, trace_in, traces, traces_in,
};

cases! {
    columns_name_a_write_with_no_edge: answered(&[("s", &["a"])], "select count(*) as n from s", json!(["n"]), &[]);
    // MINUS is no set operator of T-SQL, DuckDB or PostgreSQL: a name there.
    minus_without_its_dialect_is_a_name: for dialect in ["tsql", "duckdb", "postgresql"] {
        let catalog: &[(&str, &[&str])] = &[("s", &["a"]), ("u", &["a"])];
        traces_in(dialect, catalog, "select a minus from s", &["s.a -> t.minus copy"]);
        traces_in(dialect, catalog, "SELECT a MINUS FROM s", &["s.a -> t.MINUS copy"]);
        traces_in(dialect, catalog, "select a from s minus select a from u", &["refused unparsed"]);
        // That of a derived table, as any other: it is a step.
        let joined = "select s.a from s join (select a from u) minus on s.a = minus.a";
        let step = json!([{"kind": "derived_table", "name": "minus", "place": "1:25"}]);
        assert_eq!(answer_in(dialect, catalog, joined)["steps"], step, "{dialect}");
    };
    // T-SQL's `IF` takes a condition, then a statement (SQL Server's *IF...ELSE*): a text that ends before the
    // statement is none, wherever its `IF` stands.
    tsql_if_without_a_statement_is_refused: for sql in ["if (1 = 1)", "if (1 = 1", "if (", "select a from s where if ((a = 1)"] {
        traces_in("tsql", &[("s", &["a"])], sql, &["refused unparsed"]);
    };
    // Databricks's `if` is a function (its *if function*): the text ends with its arguments.
    an_if_that_is_a_function_ends_a_text: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b", "k"])];
        let expected = ["s.a -> t.a copy", "s.b -> t.a rows", "s.k -> t.a rows"];
        traces_in("databricks", catalog, "select a from s where k = if(b, 1, 2)", &expected);
    };
    // The engine takes no text longer than 16 MiB: one is refused, and the program goes on.
    a_text_longer_than_the_engine_takes_is_refused:
        traces(&[("s", &["a"])], &format!("select a, '{}' as c from s", "x".repeat(17 << 20)), &["refused unparsed"]);
    sql_that_does_not_parse_is_refused: {
        traces(&[("s", &["a"])], "select from where", &["refused unparsed"]);
        traces(&[("s", &["a"])], "select a from s; select a from s", &["refused unparsed"]);
    };
    a_column_apart_by_case_from_another_is_read_as_written:
        traces(&[("w", &["\"a\"", "A"])], "select \"a\" as x from w", &["w.\"a\" -> t.x copy"]);
    an_unsure_reference_is_unresolved:
        traces(&[("s", &["a"]), ("u", &["a"])], "select a from s, u", &["gap unresolved_reference - a"]);
    an_unknown_star_makes_its_target_unknown: assert_eq!(
        outlines(&request(&[], &[("u", "select * from r"), ("v", "select a from u")]))[1],
        ["gap unknown_relation u -"]
    );
    a_quoted_relation_is_completed_by_defaults: {
        let mut request = request(&[("db.s.\"Orders\"", &["id"])], &[("t", "select id from \"Orders\"")]);
        request["defaults"] = json!({"database": "db", "schema": "s"});
        assert_eq!(outline(&respond(&request)[0]), ["db.s.\"Orders\".id -> t.id copy"]);
    };
    // A quoted name names its relation through a `*`, a key of `USING` and a path into a value
    // too, the answers of the catalogue's and the Answer entry's clauses.
    a_star_over_a_quoted_relation_copies_its_columns:
        traces(&[("\"s\"", &["k", "a"])], "select * from \"s\"", &["\"s\".k -> t.k copy", "\"s\".a -> t.a copy"]);
    an_inner_using_key_of_a_quoted_relation_copies_both: traces(&[("\"s\"", &["k", "a"]), ("u", &["k", "c"])],
        "select k, a, c from \"s\" inner join u using (k)", &[
        "\"s\".k -> t.k copy",
        "u.k -> t.k copy",
        "\"s\".a -> t.a copy",
        "\"s\".k -> t.a rows",
        "u.k -> t.a rows",
        "\"s\".k -> t.c rows",
        "u.c -> t.c copy",
        "u.k -> t.c rows",
    ]);
    a_path_into_a_value_of_a_quoted_relation_derives: traces(&[("\"Orders\"", &["payload"])],
        "select payload:a.b::string as x from \"Orders\"", &["\"Orders\".payload -> t.x derive"]);
    // A comment bears on nothing, `/*+ ... */` in an expression too, in a request as in a
    // script (`commands::tsql_comments_in_a_script_bear_on_nothing`).
    a_hint_in_an_expression_is_a_comment: {
        let sql = "select a /*+ note */, a + /*+ x */ k as c from s";
        let expected = ["s.a -> t.a copy", "s.a -> t.c derive", "s.k -> t.c derive"];
        traces_in("snowflake", &[("s", &["a", "k"])], sql, &expected);
        traces_in("tsql", &[("s", &["a", "k"])], sql, &expected);
    };
    // Under Snowflake `"c"` names the relation `c`, not the CTE `C`, a step.
    a_quoted_name_beside_a_cte_names_a_relation: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a"]), ("\"c\"", &["a", "z"])];
        traces(catalog, "with c as (select a from s) select a from \"c\"", &["\"c\".a -> t.a copy"]);
        traces(catalog, "with c as (select a from s) select z from \"c\"", &["\"c\".z -> t.z copy"]);
        traces(catalog, "with c as (select a from s) select a from C", &["s.a -> t.a copy"]);
    };
    // So too where a key of `USING` reads it, and in the reverse spelling, `"c"` the CTE and `c`
    // the relation `C`; an inner join's key copies from each side.
    a_quoted_name_beside_a_cte_names_a_relation_through_using: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "k"]), ("\"c\"", &["a", "k", "z"]), ("C", &["a", "k"]), ("u", &["k", "b"])];
        traces(catalog, "with c as (select a, k from s) select k from \"c\" join u using (k)", &["\"c\".k -> t.k copy", "u.k -> t.k copy"]);
        traces(catalog, "with \"c\" as (select a, k from s) select k from c join u using (k)", &["C.k -> t.k copy", "u.k -> t.k copy"]);
    };
    // Under PostgreSQL `"C"` names the relation `C`, not the CTE `c`.
    postgresql_a_quoted_name_beside_a_cte_names_a_relation: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a"]), ("\"C\"", &["a", "z"])];
        traces_in("postgresql", catalog, "with c as (select a from s) select a from \"C\"", &["\"C\".a -> t.a copy"]);
        traces_in("postgresql", catalog, "with c as (select a from s) select z from \"C\"", &["\"C\".z -> t.z copy"]);
        traces_in("postgresql", catalog, "with c as (select a from s) select a from C", &["s.a -> t.a copy"]);
    };
    // The Answer entry: a column that a relation lacks gives a gap for each output column
    // that it reaches, wherever the write reads it, and the rest is traced.
    a_missing_column_is_a_gap_wherever_it_is_read: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"]), ("u", &["k", "x"])];
        let (a, nope) = ("gap unresolved_reference - a", "gap unresolved_reference - nope");
        traces(catalog, "select a, b from s where nope > 0",
            &["s.a -> t.a copy", "s.b -> t.b copy", a, "gap unresolved_reference - b"]);
        traces(catalog, "select a, count(*) as n from s group by a, nope",
            &["s.a -> t.a copy", "s.a -> t.n rows", a, "gap unresolved_reference - n"]);
        traces(catalog, "select s.a, u.x from s join u on s.a = u.nope",
            &["s.a -> t.a copy", "s.a -> t.x rows", "u.x -> t.x copy", a, "gap unresolved_reference - x"]);
        traces(catalog, "with c as (select a, nope from s) select a, nope from c", &["s.a -> t.a copy", nope]);
        traces(catalog, "select s.nope, a from s", &["s.a -> t.a copy", nope]);
    };
    // The Answer entry: a column that a derived table's list hides is one that it lacks, a gap,
    // beside another list or not; and one that the list names over a `*` is found.
    a_column_that_a_derived_tables_list_hides_is_a_gap: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"]), ("u", &["k"])];
        let (hidden, starred) = ("select d.a from (select a, b from s) as d (p, q)", "(select * from s) as d (p, q)");
        for sql in [
            hidden.to_string(),
            format!("select a from {starred}"),
            format!("{hidden} cross join (select k from u) as e (a)"),
            format!("{hidden} where exists (select 1 from (select k from u) as e (a))"),
            format!("select d.a from {starred} cross join (select k from u) as e (a)"),
            "select e.a from (select a from s) as d (a), (select a, b from s) as e (p, q)".to_string(),
        ] {
            traces(catalog, &sql, &["gap unresolved_reference - a"]);
        }
        traces(catalog, &format!("select d.q from {starred}"), &["s.b -> t.q copy"]);
    };
    // The Answer entry: a column that the dialect tells from a relation's only by case is one
    // that the relation lacks, a gap, with no edge from the column that the engine folds it
    // onto and the other edges kept, read where SQL scopes it; DuckDB ignores case.
    a_column_matched_by_folding_case_is_a_gap: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "a", "\"Amount\""]), ("u", &["k", "x"])];
        let exists = "select a from s where exists (select 1 from u where";
        for (case, dialect, sql) in [
            ("a filter", "snowflake", "select a from s where amount > 0".to_string()),
            ("exists", "snowflake", format!("{exists} u.k = s.amount)")),
            ("exists, unqualified", "snowflake", format!("{exists} u.k = amount)")),
            ("a qualifier in another case", "snowflake", format!("{exists} u.k = S.amount)")),
            ("two levels down", "snowflake", format!("{exists} exists (select 1 from u as v where v.k = s.amount))")),
            ("a CTE's subquery", "snowflake", format!("with c as ({exists} u.k = s.amount)) select a from c")),
            ("a scalar subquery", "snowflake", "select a, (select max(x) from u where u.k = s.amount) as m from s".into()),
            ("in", "snowflake", "select a from s where k in (select k from u where u.x = s.amount)".into()),
            ("lateral", "snowflake", "select s.a, l.k from s, lateral (select u.k from u where u.k = s.amount) l".into()),
            ("postgresql", "postgresql", format!("{exists} u.k = s.Amount)")),
            ("postgresql, a qualifier in another case", "postgresql", format!("{exists} u.k = S.Amount)")),
            ("postgresql lateral", "postgresql",
                "select s.a, l.k from s, lateral (select u.k from u where u.k = s.Amount) l".into()),
        ] {
            let found = trace_in(dialect, catalog, &sql);
            assert!(found.contains(&"s.a -> t.a copy".to_string()), "{case}: {found:?}");
            assert!(found.iter().any(|line| line.starts_with("gap unresolved_reference ")), "{case}: {found:?}");
            lacks(&found, |line| line.starts_with("s.\"Amount\" "));
        }
        // A qualifier apart by case alone from each source names none, as any other: not valid.
        for (dialect, sql) in [
            ("snowflake", "select a from s where \"s\".amount > 0"),
            ("snowflake", "select a from s as \"x\" where X.amount > 0"),
            ("postgresql", "select a from s where \"S\".Amount > 0"),
        ] {
            traces_in(dialect, catalog, sql, &["refused invalid"]);
        }
        assert!(trace(catalog, &format!("{exists} u.k = s.\"Amount\")")).contains(&"s.\"Amount\" -> t.a rows".into()));
        traces(&[("s", &["\"Amount\"", "b"])], "with c as (select \"Amount\" as x, b from s) select amount, x from c",
            &["s.\"Amount\" -> t.x copy", "gap unresolved_reference - amount"]);
        let joined = "select s.a, amount as m from s join u on s.k = u.k";
        traces(&[("s", &["a", "k"]), ("u", &["k", "\"Amount\""])], joined, &[
            "s.a -> t.a copy",
            "s.k -> t.a rows",
            "u.k -> t.a rows",
            "s.k -> t.m rows",
            "u.k -> t.m rows",
            "gap unresolved_reference - m",
        ]);
        traces(&[("a", &["id", "\"Amount\""]), ("b", &["id", "amount"])], "select a.id from a natural join b",
            &["a.id -> t.id copy", "b.id -> t.id rows"]);
        traces_in("duckdb", &[("s", &["\"Amount\""])], "select amount as a from s", &["s.\"Amount\" -> t.a copy"]);
    };
    // Two columns apart by case alone are no key that a `NATURAL` join or a `USING` merges: the `*`
    // selects both.
    a_star_over_columns_apart_by_case_in_a_join_selects_both: {
        let catalog: &[(&str, &[&str])] = &[("a", &["id", "\"Amount\""]), ("b", &["id", "amount"])];
        for dialect in ["snowflake", "postgresql"] {
            let answer = answer_in(dialect, catalog, "select * from a natural join b");
            assert_eq!(answer["columns"], json!(["id", "\"Amount\"", "amount"]), "{dialect}");
        }
    };
    // The Answer entry: a key of `USING` that a side lacks is a column that it lacks, a gap,
    // as where a side's columns are unknown, its key there or not; a relation unknown to the
    // catalog has its own gap, and a key of both sides none.
    a_key_of_using_that_a_side_lacks_is_a_gap: {
        let catalog: &[(&str, &[&str])] = &[("orders", &["id", "amount"]), ("buyers", &["id", "region"])];
        let (joined, lacked) = ("select o.amount from orders o join", "gap unresolved_reference - -");
        traces(catalog, &format!("{joined} buyers b using (amount)"), &["orders.amount -> t.amount copy", lacked]);
        traces(catalog, "select o.amount, b.region from orders o join buyers b using (region)", &[
            "buyers.region -> t.amount rows",
            "orders.amount -> t.amount copy",
            "buyers.region -> t.region copy",
            lacked,
        ]);
        for (sql, gap) in [
            (format!("with c (id) as (select id from buyers) {joined} c using (id)"), false),
            (format!("with c (n) as (select id from buyers) {joined} c using (id)"), true),
            (format!("{joined} (select id from buyers) as b (id) using (id)"), false),
            (format!("{joined} buyers b using (id) join buyers c using (amount)"), true),
            (format!("{joined} buyers b using (id) join orders p using (amount)"), false),
        ] {
            assert_eq!(trace(catalog, &sql).contains(&lacked.to_string()), gap, "{sql}");
        }
        let unknown = trace(catalog, &format!("{joined} nowhere n using (id)"));
        assert!(unknown.contains(&"gap unknown_relation nowhere -".to_string()) && !unknown.contains(&lacked.into()));
        let both = ["buyers.id -> t.amount rows", "orders.amount -> t.amount copy", "orders.id -> t.amount rows"];
        traces(catalog, &format!("{joined} buyers b using (id)"), &both);
        let folded = &[("orders", &["id", "\"Amount\""][..]), ("buyers", &["id", "\"Amount\""])];
        let found = trace(folded, "select o.id from orders o join buyers b using (amount)");
        assert!(found.contains(&"orders.id -> t.id copy".into()) && found.contains(&lacked.into()), "{found:?}");
        lacks(&found, |line| line.contains(".\"Amount\" -> "));
    };
    tsql_declarations_alike_but_for_case_are_refused: {
        let catalog: &[(&str, &[&str])] = &[("[dbo].[T]", &["a"]), ("dbo.t", &["b"])];
        refused(&request_in("tsql", catalog, &[("u", "select a from dbo.t")]), "dbo.t twice");
        refused(&request_in("tsql", &[("[dbo].[T]", &["[A]", "a"])], &[("u", "select a from dbo.t")]), "a twice");
    };
    tsql_a_string_alias_is_a_name: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a"])];
        let (total, capitals) = (["s.a -> t.total copy"], ["s.a -> t.TOTAL copy"]);
        traces_in("tsql", catalog, "with c as (select a as 'Total' from s) select total from c", &total);
        traces_in("tsql", catalog, "with c as (select a 'Total' from s) select TOTAL from c", &capitals);
        traces_in("tsql", catalog, "select x.total from (select a as 'Total' from s) as x", &total);
    };
    // SQL Server reads `'<name>' = <expression>` in a select list, and `N'<name>'` of the same text,
    // as an alias of the string's text (its deprecated features: "String literals as column aliases"),
    // its column spelled as T-SQL quotes an identifier (`docs/reference/differences.md`), and a string compared in
    // a `WHERE` as a comparison.
    tsql_a_string_before_its_expression_is_a_name: traces_in("tsql", &[("s", &["k", "y", "a"])],
        "select k, 'Total' = a, N'it''s' = a + 1 from s where 'x' = k", &[
        "s.k -> t.k copy", "s.a -> t.[Total] copy", "s.k -> t.[Total] rows", "s.a -> t.[it's] derive",
        "s.k -> t.[it's] rows",
    ]);
    // Such a name in a CTE, which a `*` reads, and in a derived table, under a pivot whose aggregate
    // reads it (the scenario `edge.pivot-groups-and-derives`).
    tsql_a_string_alias_in_a_cte_under_a_star: traces_in("tsql", &[("s", &["k", "y", "a"])],
        "with c as (select k, '2010' = a from s) select * from c", &["s.k -> t.k copy", "s.a -> t.[2010] copy"]);
    // SQL Server's select list names the column of `a as '2010'` and `a '2011'` by the string's
    // text, spelled as T-SQL quotes an identifier, in a query as in a `SELECT ... INTO`
    // (`docs/reference/differences.md`).
    tsql_a_string_after_its_expression_is_a_name: for sql in
        ["select k, a as '2010', a '2011' from s", "select k, a as '2010', a '2011' into t from s"]
    {
        traces_in("tsql", &[("s", &["k", "a"])], sql, &["s.k -> t.k copy", "s.a -> t.[2010] copy", "s.a -> t.[2011] copy"]);
    };
    // Elsewhere a string keeps its spelling, as a relation, read from a file, and as a name.
    duckdb_strings_keep_their_spelling: {
        traces_in("duckdb", &[("s", &["a"])], "select a from 'data.csv'", &["gap unknown_relation 'data.csv' -"]);
        traces_in("duckdb", &[("s", &["a"])], "select a as 'x' from s", &["s.a -> t.'x' copy"]);
    };
    tsql_a_string_alias_under_a_pivot: traces_in("tsql", &[("s", &["k", "y", "a"])],
        "select k, [1] from (select k, y, 'v' = a from s) as d pivot (sum(v) for y in ([1])) as p",
        &["s.k -> t.k copy", "s.a -> t.[1] derive", "s.k -> t.[1] rows", "s.y -> t.[1] derive"]);
    // Redshift's FROM navigates a `SUPER` value, as `o.items` after `s.t o`, which names no
    // relation: `f` derives from `s.t.items`.
    redshift_a_navigation_derives: traces_in("redshift", &[("s.t", &["k", "items"])],
        "select f from s.t o, o.items f", &["s.t.items -> t.f derive"]);
    // PostgreSQL 17.12 finds no relation `orders` beside `"Orders"`, and reads `"Orders"` exactly.
    postgresql_quoted_names_are_exact: {
        let catalog: &[(&str, &[&str])] = &[("\"Orders\"", &["\"OrderId\""])];
        traces_in("postgresql", catalog, "select orderid from orders", &["gap unknown_relation orders -"]);
        traces_in("postgresql", catalog, "select \"OrderId\" from \"Orders\"",
            &["\"Orders\".\"OrderId\" -> t.\"OrderId\" copy"]);
    };
    // A table alias read in another case, or quoted, each quoted as the dialect quotes; in
    // T-SQL, polyglot-sql's lineage of the piece's own text does not follow `x` to `[X]`.
    aliases_ignore_case_in_tsql_redshift_and_databricks:
        for (dialect, open, close) in [("tsql", '[', ']'), ("redshift", '"', '"'), ("databricks", '`', '`')] {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"])];
        let expected = ["s.a -> t.a copy", "s.b -> t.b copy"];
        traces_in(dialect, catalog, "select o.a, O.b from s as O", &expected);
        traces_in(dialect, catalog, &format!("select {open}X{close}.a, x.b from s as x"), &expected);
        traces_in(dialect, catalog, &format!("select q.a, Q.b from (select a, b from s) as {open}Q{close}"), &expected);
        let amount = format!("{open}Amount{close}");
        let catalog: &[(&str, &[&str])] = &[("s", &[amount.as_str()]), ("u", &[amount.as_str()])];
        let cte = format!("with c as (select {amount} from s intersect select {amount} from u)");
        let expected = [format!("s.{amount} -> t.amount copy"), format!("u.{amount} -> t.amount rows")];
        assert_eq!(trace_in(dialect, catalog, &format!("{cte} select x.amount from c as {open}X{close}")), expected);
    };
    tsql_a_filter_branch_in_a_cte_reads_bracketed_names: {
        let catalog: &[(&str, &[&str])] = &[("s", &["[Amount]"]), ("u", &["[Amount]"])];
        let cte = "with c as (select [Amount] from s intersect select [Amount] from u)";
        let expected = ["s.[Amount] -> t.amount copy", "u.[Amount] -> t.amount rows"];
        traces_in("tsql", catalog, &format!("{cte} select amount from c"), &expected);
    };
}

#[test]
fn tsql_names_ignore_case_delimited_or_not() {
    let cases = [
        ("OrderId", "[OrderId]"),
        ("OrderId", "ORDERID"),
        ("OrderId", "\"orderID\""),
        ("[OrderId]", "orderid"),
        ("[OrderId]", "[ORDERID]"),
        ("\"orderid\"", "[OrderID]"),
    ];
    for (declared, read) in cases {
        let found = trace_in("tsql", &[("s", &[declared])], &format!("select {read} as x from s"));
        assert_eq!(found, [format!("s.{declared} -> t.x copy")], "{declared} read as {read}");
    }
}

#[test]
fn tsql_relations_ignore_case_delimited_or_not() {
    for relation in ["dbo.customer", "[DBO].[CUSTOMER]", "\"dbo\".\"customer\"", "Dbo.[customer]"] {
        let found = trace_in("tsql", &[("[dbo].[Customer]", &["Id"])], &format!("select id from {relation}"));
        assert_eq!(found, ["[dbo].[Customer].Id -> t.id copy"], "{relation}");
    }
    let mut request = request_in("tsql", &[("[Sales].[dbo].[Customer]", &["Id"])], &[("t", "select id from CUSTOMER")]);
    request["defaults"] = json!({"database": "sales", "schema": "[DBO]"});
    assert_eq!(outline(&respond(&request)[0]), ["[Sales].[dbo].[Customer].Id -> t.id copy"]);
}

#[test]
fn tsql_a_view_read_by_another_spelling_is_known() {
    let writes = [
        ("[dbo].[vOrders]", "create view dbo.vorders as select [OrderId], amount as [Total] from dbo.orders"),
        ("u", "select orderid, TOTAL from DBO.VORDERS"),
    ];
    let found = outlines(&request_in("tsql", &[("[dbo].[Orders]", &["[OrderId]", "[Amount]"])], &writes));
    let view = [
        "[dbo].[Orders].[OrderId] -> [dbo].[vOrders].[OrderId] copy",
        "[dbo].[Orders].[Amount] -> [dbo].[vOrders].[Total] copy",
    ];
    let reader = ["[dbo].[vOrders].[OrderId] -> u.orderid copy", "[dbo].[vOrders].[Total] -> u.TOTAL copy"];
    assert_eq!(found, [view.to_vec(), reader.to_vec()]);
}

#[test]
fn tsql_a_cte_named_in_another_case_is_read() {
    let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"])];
    let literal = answer_in("tsql", catalog, "with [Été] as (select 1 as x) select x from été");
    assert_eq!(literal["columns"], json!(["x"]));
    assert!(outline(&literal).is_empty(), "{literal}");
    let starred = "with [Été] as (select a from s) select [été].* from [Été]";
    assert_eq!(trace_in("tsql", catalog, starred), ["s.a -> t.a copy"]);
    let filtered = "with [Été] as (select a from s where b > 0) select a from été";
    assert_eq!(trace_in("tsql", catalog, filtered), ["s.a -> t.a copy", "s.b -> t.a rows"]);
}

#[test]
fn tsql_edges_keep_their_spellings() {
    let catalog: &[(&str, &[&str])] = &[("[dbo].[Orders]", &["[OrderId]", "Amount"])];
    let writes = [("t", "select ORDERID as [Id], [amount] from DBO.ORDERS"), ("u", "select * from dbo.orders")];
    let found = respond(&request_in("tsql", catalog, &writes));
    assert_eq!(found[0]["columns"], json!(["[Id]", "[amount]"]));
    assert_eq!(
        outline(&found[0]),
        ["[dbo].[Orders].[OrderId] -> t.[Id] copy", "[dbo].[Orders].Amount -> t.[amount] copy"]
    );
    assert_eq!(found[1]["columns"], json!(["[OrderId]", "Amount"]));
    assert_eq!(
        outline(&found[1]),
        ["[dbo].[Orders].[OrderId] -> u.[OrderId] copy", "[dbo].[Orders].Amount -> u.Amount copy"]
    );
}

// The Answer entry's part clauses and the Write entry's location part (T3), in Snowflake but
// where a row names its dialect.
cases! {
    clauses_of_joins: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "a"]), ("u", &["k"]), ("w", &["k"])];
        clauses_and_expressions("snowflake", catalog, "select s.a from s join u using (k)", &["USING 1:26 1:34 s.k, u.k", "1:8 1:10"]);
        clauses_and_expressions("snowflake", catalog, "select s.a from s natural join u", &["NATURAL JOIN 1:19 1:32 s.k, u.k", "1:8 1:10"]);
        let comma = "select s.a from s, u left join w on u.k = w.k where s.k = u.k";
        clauses_and_expressions("snowflake", catalog, comma, &["ON 1:34 1:45 u.k, w.k", "WHERE 1:47 1:61 s.k, u.k", "1:8 1:10"]);
    };
    a_clause_of_an_insert_lists_all_that_it_reads: {
        let catalog: &[(&str, &[&str])] = &[("s", &["x", "y", "z"]), ("t", &["a"])];
        let sql = "insert into t (a) select x from s where y > 0 and z > 0";
        clauses_and_expressions("snowflake", catalog, sql, &["WHERE 1:35 1:55 s.y, s.z", "-"]);
    };
    // DuckDB reads `end` after a dot as a name, which closes no `CASE`.
    a_column_named_end_closes_no_case: {
        let sql = "select s.end, case when a > 0 then b end as c from s where b > 0";
        clauses_and_expressions("duckdb", &[("s", &["a", "b", "end"])], sql, &["WHERE 1:54 1:64 s.b", "1:8 1:12", "1:15 1:40"]);
    };
    clauses_of_selects: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b", "c"])];
        // `ALL` begins no item of the list.
        clauses_and_expressions("snowflake", catalog, "select all a from s", &["1:12 1:12"]);
        clauses_and_expressions("snowflake", catalog, "select distinct a, b from s", &["SELECT 1:1 1:20 s.a, s.b", "1:17 1:17", "1:20 1:20"]);
        clauses_and_expressions("snowflake", catalog, "select a, count(*) as n from s group by all", &["SELECT 1:1 1:23 s.a", "1:8 1:8", "1:11 1:18"]);
        let grouped = "select a, count(*) as n from s group by a having max(b) > 0 qualify row_number() over (order by c) = 1";
        let clauses = ["GROUP BY 1:32 1:41 s.a", "HAVING 1:43 1:59 s.b", "QUALIFY 1:61 1:102 s.c", "1:8 1:8", "1:11 1:18"];
        clauses_and_expressions("snowflake", catalog, grouped, &clauses);
        // The clause that names a window holds what it reads.
        let windowed = "select a, sum(b) over w as n from s window w as (partition by c) qualify row_number() over w = 1";
        clauses_and_expressions("snowflake", catalog, windowed, &["QUALIFY 1:66 1:96 s.c", "1:8 1:8", "1:11 1:23"]);
        clauses_and_expressions("snowflake", catalog, "select a from s order by b limit 3", &["ORDER BY 1:17 1:26 s.b", "1:8 1:8"]);
        clauses_and_expressions("snowflake", catalog, "select a from s order by b", &["1:8 1:8"]);
    };
    // Listed by its words, after those that have a place.
    a_clause_without_a_place_is_listed_all_the_same: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "a", "b"])];
        for (sql, expected) in [
            ("with p as (pivot s on a in (1) using sum(k) group by b) select b from p", ["PIVOT - - s.b", "1:64 1:64"]),
            ("with p as (unpivot s on a, b into name n value v) select n from p", ["UNPIVOT - - s.a, s.b", "1:58 1:58"]),
        ] {
            clauses_and_expressions("duckdb", catalog, sql, &expected);
        }
    };
    clauses_end_at_their_last_character: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b", "offset", "fetch"])];
        let closing = [("tsql", "option (recompile)"), ("postgresql", "offset 5"), ("postgresql", "for update"),
            ("snowflake", "fetch first 3 rows only"), ("snowflake", "fetch 3 rows only"), ("tsql", "for xml path('')"), ("postgresql", "for share"),
            ("snowflake", "fetch next 3 rows only"), ("tsql", "for json auto"), ("tsql", "for browse"), ("postgresql", "for key share")];
        for (dialect, words) in closing {
            clauses_and_expressions(dialect, catalog, &format!("select a from s where b > 0 {words}"), &["WHERE 1:17 1:27 s.b", "1:8 1:8"]);
        }
        let options = [("tsql", "with check option"), ("postgresql", "with cascaded check option"), ("redshift", "with no schema binding")];
        for (dialect, words) in options {
            clauses_and_expressions(dialect, catalog, &format!("create view t as select a from s where b > 0 {words}"), &["WHERE 1:34 1:44 s.b", "1:25 1:25"]);
        }
        for words in ["with data", "with no data"] {
            clauses_and_expressions("postgresql", catalog, &format!("create table t as select a from s where b > 0 {words}"), &["WHERE 1:35 1:45 s.b", "1:26 1:26"]);
        }
        clauses_and_expressions("snowflake", catalog, "select a, offset from s where offset > 0", &["WHERE 1:25 1:40 s.offset", "1:8 1:8", "1:11 1:16"]);
        clauses_and_expressions("snowflake", catalog, "select a, fetch from s where fetch > 0", &["WHERE 1:24 1:38 s.fetch", "1:8 1:8", "1:11 1:15"]);
        clauses_and_expressions("snowflake", catalog, "select a from s where b > a::timestamp with local time zone and a > 0", &["WHERE 1:17 1:69 s.a, s.b", "1:8 1:8"]);
        // An OFFSET whose count is no number, or a word that the location part does not read, is
        // taken for part of the clause before it, which runs to the text's end (docs/reference/differences.md).
        clauses_and_expressions("postgresql", catalog, "select a from s where b > 0 offset (5)", &["WHERE 1:17 1:38 s.b", "1:8 1:8"]);
        clauses_and_expressions("postgresql", catalog, "create view t as select a from s where b > 0 with local check option", &["WHERE 1:34 1:68 s.b", "1:25 1:25"]);
        let returning = "insert into t select a from s where b > 0 returning a";
        clauses_and_expressions("postgresql", &[("s", &["a", "b"]), ("t", &["a"])], returning, &["WHERE 1:31 1:53 s.b", "-"]);
        let unread = [("databricks", "sort by a"), ("databricks", "distribute by a"), ("databricks", "cluster by a")];
        for (dialect, words) in unread {
            let sql = format!("select a from s where b > 0 {words}");
            clauses_and_expressions(dialect, catalog, &sql, &[&format!("WHERE 1:17 1:{} s.b", sql.len()), "1:8 1:8"]);
        }
        let connected = "select a from s where b > 0 start with a = 1 connect by prior a = b";
        clauses_and_expressions("snowflake", catalog, connected, &["WHERE 1:17 1:67 s.b", "CONNECT BY - - s.a, s.b", "1:8 1:8"]);
    };
    clauses_around_subqueries: {
        let catalog: &[(&str, &[&str])] = &[("s", &["id", "a", "b"]), ("u", &["k", "j", "x"]), ("w", &["j", "k"])];
        let exists = "select id from s where exists (select 1 from u where u.k = s.id)";
        clauses_and_expressions("snowflake", catalog, exists, &["WHERE 1:18 1:64 s.id, u.k", "1:8 1:9"]);
        clauses_and_expressions("snowflake", catalog, "select a from s where a > any (select k from u)", &["WHERE 1:17 1:47 s.a, u.k", "1:8 1:8"]);
        let scalar = "select a, (select max(x) from u where u.k = s.b) as m from s";
        clauses_and_expressions("snowflake", catalog, scalar, &["SELECT 1:1 1:53 s.b, u.k", "1:8 1:8", "1:11 1:48"]);
        let nested = "select a from s where a in (select k from u where j in (select j from w))";
        clauses_and_expressions("snowflake", catalog, nested, &["WHERE 1:17 1:73 s.a, u.j, u.k, w.j", "1:8 1:8"]);
        let joined = "select s.a from s join u on s.id = u.k join w on w.k = u.k and w.j in (select k from u)";
        clauses_and_expressions("snowflake", catalog, joined, &["ON 1:26 1:38 s.id, u.k", "ON 1:47 1:87 u.k, w.j, w.k", "1:8 1:10"]);
        let distinct = "select a from s where a is not distinct from (select max(k) from u where u.x > 0) and id > 0";
        clauses_and_expressions("snowflake", catalog, distinct, &["WHERE 1:17 1:92 s.a, s.id, u.k, u.x", "1:8 1:8"]);
        // A subquery without a place: its clause has none either.
        let nameless = "select a from s where exists (select 1 union select k from u where u.k = s.b)";
        clauses_and_expressions("snowflake", catalog, nameless, &["WHERE - - s.b, u.k", "1:8 1:8"]);
    };
    clauses_of_pivots_and_table_functions: {
        let pivot = "select * from s pivot (sum(amount) for quarter in ('Q1', 'Q2')) as p";
        clauses_and_expressions("snowflake", &[("s", &["region", "quarter", "amount"])], pivot, &["FROM 1:10 1:68 s.region", "-"]);
        let flatten = "select s.id, f.value from s, lateral flatten(input => s.v) f";
        clauses_and_expressions("snowflake", &[("s", &["id", "v"])], flatten, &["FROM 1:22 1:60 s.v", "1:8 1:11", "1:14 1:20"]);
        let apply = "select s.a from s cross apply dbo.f(s.k) as f";
        clauses_and_expressions("tsql", &[("s", &["a", "k"])], apply, &["CROSS APPLY 1:19 1:45 s.k", "1:8 1:10"]);
    };
    clauses_of_a_conflict: clauses_and_expressions("postgresql", &[("s", &["k", "a", "b"]), ("t", &["k", "a", "b"])],
        "insert into t (k, a) select k, a from s where b > 0 on conflict (k) do update set b = excluded.a",
        &["WHERE 1:41 1:51 s.b", "ON - - s.k", "-"]);
    clauses_of_set_operations: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"]), ("u", &["a", "b"]), ("w", &["a"])];
        clauses_and_expressions("snowflake", catalog, "select a from s intersect select a from u", &["INTERSECT 1:17 1:41 s.a, u.a", "1:8 1:8"]);
        let derived = "select a from s except select a from (select a from u where b > 0) d";
        clauses_and_expressions("snowflake", catalog, derived, &["EXCEPT 1:17 1:68 s.a, u.a, u.b", "1:8 1:8"]);
        let union = "select a from s except (select a from u union select a from w)";
        clauses_and_expressions("snowflake", catalog, union, &["EXCEPT 1:17 1:62 s.a, u.a, w.a", "1:8 1:8"]);
        let minus = "select a from s minus select a from u where u.a > 0";
        for dialect in ["snowflake", "redshift", "databricks"] {
            clauses_and_expressions(dialect, catalog, minus, &["MINUS 1:17 1:51 s.a, u.a", "1:8 1:8"]);
        }
        // Each `UNION` that compares lists what it compares, the one that begins its second branch.
        let unions = "select a from s union all select b from s union select a from u union (select b from u union select a from w)";
        let clauses = ["UNION 1:43 1:63 s.a, s.b, u.a", "UNION 1:65 1:109 s.a, s.b, u.a, u.b, w.a", "UNION 1:88 1:108 u.b, w.a", "1:8 1:8"];
        clauses_and_expressions("snowflake", catalog, unions, &clauses);
        // An `INTERSECT` compares what the ones before it give, and nothing of the `UNION ALL` before them.
        let intersects = "select a from s union all select b from s intersect select a from u intersect select a from w";
        let clauses = ["INTERSECT 1:43 1:67 s.b, u.a", "INTERSECT 1:69 1:93 s.b, w.a", "1:8 1:8"];
        clauses_and_expressions("snowflake", catalog, intersects, &clauses);
        let held = "select a from s where a in (select b from (select a, b from u union select b, a from s) d)";
        clauses_and_expressions("snowflake", catalog, held, &["WHERE 1:17 1:90 s.a, s.b, u.a, u.b", "1:8 1:8"]);
        let ordered = "select a from s where b > 0 union all select a from u where b < 0 order by a limit 5";
        let clauses = ["WHERE 1:17 1:27 s.b", "WHERE 1:55 1:65 u.b", "ORDER BY 1:67 1:76 s.a, u.a", "1:8 1:8"];
        clauses_and_expressions("snowflake", catalog, ordered, &clauses);
    };
    clauses_in_steps: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"]), ("u", &["k", "a", "b"])];
        let derived = "select a from (select a, b from s where b > 0) d where a > 1";
        clauses_and_expressions("snowflake", catalog, derived, &["WHERE 1:35 1:45 s.b", "WHERE 1:50 1:60 s.a", "1:8 1:8"]);
        let union = "with c as (select a from s where b > 0 union all select a from u where b < 0) select a from c";
        clauses_and_expressions("snowflake", catalog, union, &["WHERE 1:28 1:38 s.b", "WHERE 1:66 1:76 u.b", "1:86 1:86"]);
        let joined = "select d.a from (select a, b from s where b > 0) d join u on u.k = d.b";
        clauses_and_expressions("snowflake", catalog, joined, &["WHERE 1:37 1:47 s.b", "ON 1:59 1:70 s.b, u.k", "1:8 1:10"]);
        let except = "select * except (b) from (select a, b from s where a > 0) d";
        clauses_and_expressions("databricks", catalog, except, &["WHERE 1:46 1:56 s.a", "-"]);
        let ctes = "with a as (select id, flag from s), b as (select id from a where flag) select id from b";
        clauses_and_expressions("snowflake", &[("s", &["id", "flag"])], ctes, &["WHERE 1:60 1:69 s.flag", "1:79 1:80"]);
        // A derived table in two pairs of parentheses has no place, nor has its clause.
        clauses_and_expressions("snowflake", catalog, "select a from ((select a from s where b > 0)) d", &["WHERE - - s.b", "1:8 1:8"]);
    };
    clauses_of_a_query_that_begins_with_its_from: {
        let catalog: &[(&str, &[&str])] = &[("s", &["k", "a"])];
        let sql = "select d.k from (from s select k where a > 0) as d";
        clauses_and_expressions("duckdb", catalog, sql, &["WHERE 1:34 1:44 s.a", "1:8 1:10"]);
        // `TRIM (FROM ...)` holds no query, but its operand may.
        let trimmed = "select trim(from (select k from s where a > 0)) as x from s";
        clauses_and_expressions("duckdb", catalog, trimmed, &["SELECT 1:1 1:52 s.a", "1:8 1:47"]);
    };
    clauses_of_parenthesized_queries: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"]), ("u", &["k"])];
        clauses_and_expressions("snowflake", catalog, "create view t as (select a from s where b > 0)", &["WHERE 1:35 1:45 s.b", "1:26 1:26"]);
        clauses_and_expressions("snowflake", catalog, "(select a from s where b > 0)", &["WHERE 1:18 1:28 s.b", "1:9 1:9"]);
        clauses_and_expressions("snowflake", &[("s", &["a", "b"]), ("t", &["a"])], "insert into t (select a from s where b > 0)", &["WHERE 1:32 1:42 s.b", "-"]);
        // The parentheses' query is the outermost, before an ORDER BY or a LIMIT, or after its CTEs.
        clauses_and_expressions("snowflake", catalog, "(select a from s where b > 0) order by a", &["WHERE 1:18 1:28 s.b", "1:9 1:9"]);
        clauses_and_expressions("duckdb", catalog, "(select a from s where b > 0) limit 3", &["WHERE 1:18 1:28 s.b", "1:9 1:9"]);
        // A CTE named as a pair that closes a clause, `with data`, after the clause's first word.
        let ctes = "with data as (select a, b from s) (select a from data where b > 0)";
        clauses_and_expressions("duckdb", catalog, ctes, &["WHERE 1:55 1:65 s.b", "1:43 1:43"]);
        // A subquery of an ORDER BY, a LIMIT, an OFFSET or a FETCH, after the parentheses or inside them, is none.
        for (dialect, after, read) in [("snowflake", "order by", None), ("duckdb", "limit", Some("LIMIT 1:31 1:70 u.k")), ("postgresql", "offset", Some("OFFSET - - u.k, WHERE - - u.k"))] {
            let read = read.iter().flat_map(|read| read.split(", "));
            let expected: Vec<&str> = ["WHERE 1:18 1:28 s.b"].into_iter().chain(read).chain(["1:9 1:9"]).collect();
            clauses_and_expressions(dialect, catalog, &format!("(select a from s where b > 0) {after} (select max(k) from u where k > 0)"), &expected);
        }
        let inside = "(select a from s where b > 0 order by (select max(k) from u where k > 0) fetch first (select max(k) from u) rows only)";
        clauses_and_expressions("snowflake", catalog, inside, &["WHERE 1:18 1:28 s.b", "ORDER BY 1:30 1:72 u.k", "FETCH - - u.k", "1:9 1:9"]);
    };
    clauses_of_contribute_writes: {
        let catalog: &[(&str, &[&str])] = &[("t", &["k", "a", "b"]), ("s", &["k", "a", "b", "x"]), ("u", &["k", "z"])];
        let merge = "merge into t using s on t.a = s.k when matched and s.b > 0 then update set b = s.b";
        clauses_and_expressions("snowflake", catalog, merge, &["ON 1:22 1:33 s.k", "WHEN 1:35 1:70 s.b", "-"]);
        clauses_and_expressions("snowflake", &[("s", &["k", "b"])], merge, &["WHEN 1:35 1:70 s.b", "-"]);
        let derived = "merge into t using (select k, b from s where b > 1) d on t.a = d.k when matched and d.b > 0 then update set b = d.b";
        clauses_and_expressions("snowflake", catalog, derived, &["WHERE 1:40 1:50 s.b", "ON 1:55 1:66 s.k", "WHEN 1:68 1:103 s.b", "-"]);
        let set = "merge into t using u on t.k = u.k when matched then update set a = (select max(x) from s where s.k = u.z)";
        clauses_and_expressions("snowflake", catalog, set, &["ON 1:22 1:33 u.k", "SET 1:60 1:105 s.k, u.z", "-"]);
        clauses_and_expressions("snowflake", catalog, "update t set a = (select max(x) from s where s.k = t.k)", &["SET 1:10 1:55 s.k", "-"]);
        let update = "update t set b = s.a from s join u on s.k = u.k where s.a > 0";
        clauses_and_expressions("snowflake", catalog, update, &["ON 1:36 1:47 s.k, u.k", "WHERE 1:49 1:61 s.a", "-"]);
        let aliased = "update a set b = s.a from t as a join s on a.a = s.k join u on s.k = u.k where u.k > 0";
        clauses_and_expressions("tsql", catalog, aliased, &["ON 1:41 1:52 s.k", "ON 1:61 1:72 s.k, u.k", "WHERE 1:74 1:86 u.k", "-"]);
        clauses_and_expressions("snowflake", catalog, "delete from t where a in (select k from s)", &["WHERE 1:15 1:42 s.k", "-"]);
        clauses_and_expressions("snowflake", catalog, "delete from t using s where t.a = s.k", &["WHERE 1:23 1:37 s.k", "-"]);
        clauses_and_expressions("tsql", catalog, "delete t from t join s on t.a = s.k where s.k > 0", &["ON 1:24 1:35 s.k", "WHERE 1:37 1:49 s.k", "-"]);
        clauses_and_expressions("snowflake", catalog, "delete from t where b < 0", &["-"]);
        // The target's own column gives an edge by its value alone, so that the clause lists none of it.
        let own = "update t set a = a + b where a > 0 and k in (select k from u)";
        clauses_and_expressions("snowflake", catalog, own, &["WHERE 1:24 1:61 u.k", "-"]);
        clauses_and_expressions("snowflake", catalog, "update t set a = a + b where a > 0", &["-"]);
        // The conditions of a join in parentheses stand in that join.
        let held = "update t set b = s.a from s left join (u join s as r on r.k = u.k) on u.k = s.k where s.k = t.k";
        clauses_and_expressions("postgresql", catalog, held, &["LEFT JOIN 1:29 1:66 s.k, u.k", "ON 1:68 1:79 s.k, u.k", "WHERE 1:81 1:95 s.k", "-"]);
        // A column that the target lacks: no edge, so no clause (Answer::merged).
        clauses_and_expressions("snowflake", catalog, "update t set nope = s.x from s where s.k = t.k", &["-"]);
        // The first WHEN's use gives an edge to that column alone; its s.b reaches t.a through the VALUES only.
        let nope = "merge into t using s on t.k = s.k when matched and s.b > 0 then update set nope = s.x when not matched then insert (a) values (s.b)";
        clauses_and_expressions("snowflake", &[("t", &["k", "a"]), ("s", &["k", "a", "b", "x"])], nope, &["ON 1:22 1:33 s.k", "-"]);
    };
    expressions_of_output_columns: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b", "x"]), ("u", &["a", "b"])];
        clauses_and_expressions("snowflake", catalog, "select a, b c, a + 1 as d from s", &["1:8 1:8", "1:11 1:11", "1:16 1:20"]);
        clauses_and_expressions("tsql", catalog, "select top 3 a, x = a + 1 from s", &["1:14 1:14", "1:21 1:25"]);
        // TOP's words only after TOP, each after the one before it: a column percent or ties is an item.
        let named: &[(&str, &[&str])] = &[("s", &["a", "percent", "ties"])];
        clauses_and_expressions("snowflake", named, "select percent as p, a from s", &["1:8 1:14", "1:22 1:22"]);
        clauses_and_expressions("snowflake", named, "select ties, a from s", &["1:8 1:11", "1:14 1:14"]);
        clauses_and_expressions("tsql", named, "select top 3 ties, a from s", &["1:14 1:17", "1:20 1:20"]);
        clauses_and_expressions("tsql", named, "select top (3) percent with ties a from s", &["1:34 1:34"]);
        clauses_and_expressions("snowflake", catalog, "select a from s union select a from u", &["UNION 1:17 1:37 s.a, u.a", "1:8 1:8"]);
        clauses_and_expressions("snowflake", catalog, "create view t (c) as select a from s", &["1:29 1:29"]);
        for star in ["select * from s", "select s.* from s", "select * exclude (x) from s"] {
            clauses_and_expressions("duckdb", catalog, star, &["-"]);
        }
        clauses_and_expressions("duckdb", catalog, "select distinct on (b) a from s order by b", &["SELECT 1:1 1:15 s.b", "ORDER BY 1:33 1:42 s.b", "-"]);
        clauses_and_expressions("postgresql", catalog, "select distinct on (b) a, x from s order by b", &["SELECT 1:1 1:15 s.b", "ORDER BY 1:36 1:45 s.b", "-"]);
        clauses_and_expressions("snowflake", catalog, "(select a from s) union (select a from u)", &["UNION 1:19 1:41 s.a, u.a", "-"]);
        let first = "create view t as (select a from s where b > 0) union select b as a from u";
        clauses_and_expressions("snowflake", catalog, first, &["WHERE 1:35 1:45 s.b", "UNION 1:48 1:73 s.a, u.b", "-"]);
        // A name spelled as a clause's word cuts the select list (docs/reference/differences.md).
        clauses_and_expressions("snowflake", &[("s", &["output", "a"])], "select output, a from s where a > 0", &["WHERE 1:25 1:35 s.a", "-"]);
        clauses_and_expressions("snowflake", catalog, "select a, a from s", &["-"]);
        clauses_and_expressions("snowflake", catalog, "select * from s pivot (sum(a) for b in ('x')) as p (c, d)", &["FROM 1:10 1:57 s.x", "-"]);
    };
}
