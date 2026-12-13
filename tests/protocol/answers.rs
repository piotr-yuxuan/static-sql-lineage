// SPDX-License-Identifier: EUPL-1.2
//! The parts of an answer: its columns, its refusals and its gaps, as
//! `docs/protocol.md` and the Answer entry of `docs/concepts.md` define them, and the
//! names of T-SQL, which compare as SQL Server's default collation compares them,
//! ignoring case, bare or delimited.

use serde_json::json;

use super::{
    answered, lacks, outline, outlines, refused, request, request_in, respond, trace, trace_in, traces, traces_in,
};

cases! {
    columns_name_a_write_with_no_edge: answered(&[("s", &["a"])], "select count(*) as n from s", json!(["n"]), &[]);
    // MINUS is no set operator of T-SQL, DuckDB or PostgreSQL: a name there.
    minus_without_its_dialect_is_a_name: for dialect in ["tsql", "duckdb", "postgresql"] {
        let catalog: &[(&str, &[&str])] = &[("s", &["a"]), ("u", &["a"])];
        traces_in(dialect, catalog, "select a minus from s", &["s.a -> t.minus copy"]);
        traces_in(dialect, catalog, "select a from s minus select a from u", &["refused unparsed"]);
    };
    sql_that_does_not_parse_is_refused: {
        traces(&[("s", &["a"])], "select from where", &["refused unparsed"]);
        traces(&[("s", &["a"])], "select a from s; select a from s", &["refused unparsed"]);
    };
    relations_alike_but_for_case_are_ambiguous: traces(&[("\"Orders\"", &["x"]), ("orders", &["y"])],
        "select o.x as p, p.y as q from \"Orders\" o join orders p on o.x = p.y", &["gap ambiguous_relation - -"]);
    a_column_reported_as_two_declared_is_unresolved:
        traces(&[("w", &["\"a\"", "A"])], "select \"a\" as x from w", &["gap unresolved_reference - x"]);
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
    // too, the answers of the catalogue's and the Edge entry's clauses.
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
    // Under PostgreSQL `"C"` names the relation `C`, not the CTE `c`, which the engine takes it
    // for: the write is not traced.
    postgresql_a_quoted_name_beside_a_cte_is_a_gap: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a"]), ("\"C\"", &["a", "z"])];
        let ambiguous = ["gap ambiguous_relation - -"];
        traces_in("postgresql", catalog, "with c as (select a from s) select a from \"C\"", &ambiguous);
        traces_in("postgresql", catalog, "with c as (select a from s) select z from \"C\"", &ambiguous);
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
    // A column that a relation lacks keeps its refusal in a write that holds a derived
    // table's column list, where the Answer entry gives a gap, as `docs/differences.md` says:
    // one that the list hides, beside another list or not, and one that it names over a `*`.
    a_column_that_a_derived_tables_list_hides_is_refused: {
        let catalog: &[(&str, &[&str])] = &[("s", &["a", "b"]), ("u", &["k"])];
        let (hidden, starred) = ("select d.a from (select a, b from s) as d (p, q)", "(select * from s) as d (p, q)");
        for sql in [
            hidden.to_string(),
            format!("select b from {starred}"),
            format!("select d.q from {starred}"),
            format!("{hidden} cross join (select k from u) as e (a)"),
            format!("{hidden} where exists (select 1 from (select k from u) as e (a))"),
            format!("select d.a from {starred} cross join (select k from u) as e (a)"),
            "select e.a from (select a from s) as d (a), (select a, b from s) as e (p, q)".to_string(),
        ] {
            traces(catalog, &sql, &["refused invalid"]);
        }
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
            ("a quoted qualifier", "snowflake", "select a from s where \"s\".amount > 0".into()),
            ("a quoted alias", "snowflake", "select a from s as \"x\" where X.amount > 0".into()),
            ("postgresql, a quoted qualifier", "postgresql", "select a from s where \"S\".Amount > 0".into()),
            ("postgresql lateral", "postgresql",
                "select s.a, l.k from s, lateral (select u.k from u where u.k = s.Amount) l".into()),
        ] {
            let found = trace_in(dialect, catalog, &sql);
            assert!(found.contains(&"s.a -> t.a copy".to_string()), "{case}: {found:?}");
            assert!(found.iter().any(|line| line.starts_with("gap unresolved_reference ")), "{case}: {found:?}");
            lacks(&found, |line| line.starts_with("s.\"Amount\" "));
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
        let id = "gap unresolved_reference - id";
        traces(&[("a", &["id", "\"Amount\""]), ("b", &["id", "amount"])], "select a.id from a natural join b",
            &["a.id -> t.id copy", "b.id -> t.id rows", id, id]);
        traces_in("duckdb", &[("s", &["\"Amount\""])], "select amount as a from s", &["s.\"Amount\" -> t.a copy"]);
    };
    // polyglot-sql, folding case, takes two columns apart by case alone for one key that a
    // `NATURAL` join or a `USING` merges, and names fewer output columns than the `*` selects: an
    // analysis that failed, a gap, and no edge; the write keeps its columns.
    a_star_over_columns_apart_by_case_in_a_join_is_a_gap: {
        let catalog: &[(&str, &[&str])] = &[("a", &["id", "\"Amount\""]), ("b", &["id", "amount"])];
        let (sql, gap) = ("select * from a natural join b", "gap analysis_failed - -");
        answered(catalog, sql, json!(["id", "\"Amount\"", "amount"]), &[gap]);
        traces_in("postgresql", catalog, sql, &[gap]);
        let catalog: &[(&str, &[&str])] = &[("a", &["id", "x"]), ("b", &["\"ID\"", "y"])];
        traces_in("postgresql", catalog, "select * from a join b using (id)", &[gap, "gap unresolved_reference - -"]);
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
            (format!("with c (id) as (select id from buyers) {joined} c using (id)"), true),
            (format!("{joined} (select id from buyers) as b (id) using (id)"), true),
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
    // its column spelt as T-SQL quotes an identifier (`docs/differences.md`), and a string compared in
    // a `WHERE` as a comparison.
    tsql_a_string_before_its_expression_is_a_name: traces_in("tsql", &[("s", &["k", "y", "a"])],
        "select k, 'Total' = a, N'it''s' = a + 1 from s where 'x' = k", &[
        "s.k -> t.k copy", "s.a -> t.[Total] copy", "s.k -> t.[Total] rows", "s.a -> t.[it's] derive",
        "s.k -> t.[it's] rows",
    ]);
    // Such a name in a CTE, which a `*` reads, and in a derived table, under a pivot whose aggregate
    // reads it (the Edge entry's `edge.pivot-groups-and-derives`).
    tsql_a_string_alias_in_a_cte_under_a_star: traces_in("tsql", &[("s", &["k", "y", "a"])],
        "with c as (select k, '2010' = a from s) select * from c", &["s.k -> t.k copy", "s.a -> t.[2010] copy"]);
    // SQL Server's select list names the column of `a as '2010'` and `a '2011'` by the string's
    // text, spelt as T-SQL quotes an identifier, in a query as in a `SELECT ... INTO`
    // (`docs/differences.md`).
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
    let literal =
        &respond(&request_in("tsql", catalog, &[("t", "with [Été] as (select 1 as x) select x from été")]))[0];
    assert_eq!(literal["columns"], json!(["x"]));
    assert!(outline(literal).is_empty(), "{literal}");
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
