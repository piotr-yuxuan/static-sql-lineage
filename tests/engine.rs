// SPDX-License-Identifier: EUPL-1.2
//! The engine's suite: a row per fault of polyglot-sql that bears on the answers, filed or
//! not, each named after its issue where it has one and calling the engine, never the
//! binary. A row's expectation is a behavior: one that its issue states, or that SQL's or
//! the dialect's documented rule gives, cited in its comment, or a place or a spelling that
//! the SQL text shows; never the engine's output. A fault for which none can be stated has
//! no row. A row is ignored while the engine of our build fails it, its reason saying where
//! the fault is handled. A fact that the engine has no variant for yet is read through its
//! `Debug` text.

use std::collections::HashMap;

use DialectType::{Databricks, DuckDB, PostgreSQL, Redshift, Snowflake, TSQL};
use polyglot_sql::expressions::{Expression, Identifier};
use polyglot_sql::optimizer::normalize_identifiers::{get_normalization_strategy, normalize_identifier};
use polyglot_sql::scope::{SourceKind, build_scope_for_dialect};
use polyglot_sql::traversal::ExpressionWalk;
use polyglot_sql::validation::{
    SchemaValidationOptions, mapping_schema_from_validation_schema_with_dialect, validate_with_schema,
};
use polyglot_sql::{
    AnalyzeQueryOptions, ColumnReferenceFact, ColumnUseContext, DialectType, QueryAnalysis, ReferenceConfidence,
    TransformKind as Transform, ValidationSchema, ValidationSeverity, analyze_query, generate, lineage_at_with_schema,
    parse, parse_one,
};
use serde_json::json;

#[macro_use]
#[path = "protocol/rows.rs"]
mod rows;

/// The dialects of the build.
const ALL: [DialectType; 6] = [Snowflake, TSQL, DuckDB, PostgreSQL, Redshift, Databricks];
/// The table of most issues' reproductions.
const T: &[(&str, &[&str])] = &[("s.t", &["k", "status", "amount", "c"])];
/// The tables of the reproductions of #562 and #563.
const TU: &[(&str, &[&str])] = &[("s.t", &["k", "a"]), ("s.u", &["k", "x"])];
/// The table of the reproductions of #564, #565 and #568.
const KAB: &[(&str, &[&str])] = &[("s.t", &["k", "a", "b VARCHAR"])];
/// The table of the reproductions of #566 and #567.
const KABI: &[(&str, &[&str])] = &[("s.t", &["k", "a", "b VARCHAR", "items VARIANT"])];

/// A schema of `tables`, each `schema.table` or `table` with its columns, each `name` or
/// `name TYPE`, `INT` by default.
fn schema(tables: &[(&str, &[&str])]) -> ValidationSchema {
    let column = |column: &&str| {
        let (name, kind) = column.split_once(' ').unwrap_or((column, "INT"));
        json!({"name": name, "type": kind})
    };
    let table = |(relation, columns): &(&str, &[&str])| {
        let (schema, name) = relation.rsplit_once('.').map_or((None, *relation), |(schema, name)| (Some(schema), name));
        json!({"name": name, "schema": schema, "columns": columns.iter().map(column).collect::<Vec<_>>()})
    };
    serde_json::from_value(json!({"tables": tables.iter().map(table).collect::<Vec<_>>()})).expect("a schema")
}

/// The analysis of `sql` in `dialect` against `tables`, as [`schema`] reads them.
fn analysis(dialect: DialectType, tables: &[(&str, &[&str])], sql: &str) -> QueryAnalysis {
    let options = AnalyzeQueryOptions { dialect, schema: Some(schema(tables)), ..Default::default() };
    analyze_query(sql, options).unwrap_or_else(|error| panic!("{sql}: {error}"))
}

/// The codes of the errors of `sql` in `dialect` against `tables`, every optional check on;
/// none for valid SQL.
fn checked(dialect: DialectType, tables: &[(&str, &[&str])], sql: &str) -> Vec<String> {
    let options =
        SchemaValidationOptions { semantic: true, check_references: true, check_types: true, ..Default::default() };
    let errors = validate_with_schema(sql, dialect, &schema(tables), &options).errors.into_iter();
    errors.filter(|error| error.severity == ValidationSeverity::Error).map(|error| error.code).collect()
}

/// The output columns' names.
fn names(analysis: &QueryAnalysis) -> Vec<String> {
    analysis.projections.iter().map(|p| p.name.clone().unwrap_or_default()).collect()
}

/// The upstream of the output column at `at`, each `source.column` in lower case, sorted.
fn upstream(analysis: &QueryAnalysis, at: usize) -> Vec<String> {
    named(analysis.projections[at].upstream.iter())
}

/// Each of `references` as `source.column` in lower case, sorted.
fn named<'a>(references: impl Iterator<Item = &'a ColumnReferenceFact>) -> Vec<String> {
    let name = |r: &ColumnReferenceFact| format!("{}.{}", r.source_name.as_deref().unwrap_or("?"), r.column);
    let mut found: Vec<String> = references.map(|r| name(r).to_lowercase()).collect();
    found.sort();
    found
}

/// Each use as the issues print it, `Context: expression`, the expression in lower case.
fn uses(analysis: &QueryAnalysis) -> Vec<String> {
    analysis.column_uses.iter().map(|u| format!("{:?}: {}", u.context, u.expression_sql.to_lowercase())).collect()
}

/// Whether the first item of the select list of `sql`, a T-SQL `SELECT`, is an alias named
/// `total`.
fn aliased_total(sql: &str) -> bool {
    let Ok(Expression::Select(select)) = parse_one(sql, TSQL) else { panic!("{sql} is no select") };
    matches!(&select.expressions[0], Expression::Alias(alias) if alias.alias.name == "total")
}

/// Asserts that the first output column of `sql`, a T-SQL query of the CTE `c` over `s.t`,
/// reads `s.t.k`, and that it and every use resolve each reference.
#[track_caller]
fn assert_read_once_from_the_cte(sql: &str) {
    let found = analysis(TSQL, &[("s.t", &["k", "y", "a"])], sql);
    let read = found.column_uses.iter().flat_map(|u| &u.references).map(|r| &r.reference);
    assert!(found.projections[0].upstream.iter().chain(read).all(|r| r.confidence == ReferenceConfidence::Resolved));
    assert_eq!(upstream(&found, 0), ["s.t.k"]);
}

cases! {
    polyglot_556: {
        for function in ["object_construct(*)", "hash(*)"] {
            let found = analysis(Snowflake, T, &format!("select k, {function} as obj from s.t"));
            assert_eq!(upstream(&found, 1), ["s.t.amount", "s.t.c", "s.t.k", "s.t.status"], "{function}");
            assert!(found.projections[1].upstream.iter().all(|r| r.path_transform_kind == Some(Transform::Expression)));
        }
        assert!(upstream(&analysis(Snowflake, T, "select k, count(*) as n from s.t group by k"), 1).is_empty());
    };
    polyglot_557: for sql in [
        "select t.k, f.value as v from s.t t, lateral flatten(input => t.items) f",
        "select t.k, f.value as v from s.t t, table(flatten(input => t.items)) f",
        "select t.k, f.value as v from s.t t cross join table(flatten(input => t.items)) f",
        "select s.value from table(split_to_table('x,y', ',')) s",
    ] {
        assert_eq!(checked(Snowflake, &[("s.t", &["k", "a", "items VARIANT"])], sql), [""; 0], "{sql}");
    };
    polyglot_558: for (sql, name) in [("select id from s.t", "ID"), ("select \"id\" from s.t", "id")] {
        let found = analysis(Snowflake, &[("S.T", &["ID", "\"id\""])], sql);
        assert_eq!([&names(&found)[0], &found.projections[0].upstream[0].column], [name; 2], "{sql}");
    };
    polyglot_559: {
        let sql = "select * from (select k, status, amount from s.t) \
                   pivot (sum(amount) for status in ('placed', 'shipped'))";
        assert!(uses(&analysis(Snowflake, T, sql)).contains(&"Group: k".to_string()));
    };
    // The row pins 0.14.4's form of the fix, `Filter` uses, which the issue left open.
    polyglot_560: {
        let found = analysis(Snowflake, T, "select k, metric, val from s.t unpivot (val for metric in (amount, c))");
        assert!(upstream(&found, 1).is_empty());
        assert_eq!(uses(&found), ["Filter: amount", "Filter: c"]);
        let sql = "select k, metric, val from s.t unpivot include nulls (val for metric in (amount, c))";
        assert!(uses(&analysis(Snowflake, T, sql)).is_empty());
    };
    polyglot_561: {
        for clause in ["", " rename (a as z)", " replace (a + 1 as a)"] {
            assert!(parse_one(&format!("select * ilike '%a%'{clause} from s.t"), Snowflake).is_ok(), "{clause}");
        }
        let tables: &[(&str, &[&str])] = &[("s.t", &["k", "a", "b", "amount"])];
        for (pattern, columns) in [("%a%", &["A", "AMOUNT"][..]), ("a_ount", &["AMOUNT"])] {
            assert_eq!(names(&analysis(Snowflake, tables, &format!("select * ilike '{pattern}' from s.t"))), columns);
        }
    };
    // The row pins 0.14.4's form of the fix, the projection's step in `scope_path`, one of
    // the two that the issue offered.
    polyglot_562: for (at, sql) in [
        (1, "select k, (select max(u.x) from s.u u where u.k = t.k) as top, a from s.t t"),
        (2, "select k, a, (select max(u.x) from s.u u where u.k = t.k) as top from s.t t"),
    ] {
        let paths: Vec<String> = analysis(Snowflake, TU, sql).column_uses.into_iter().map(|u| u.scope_path).collect();
        assert_eq!(paths, [format!("root.expressions[{at}].subqueries[0]")], "{sql}");
    };
    polyglot_563: for (join, sides, kind) in [
        ("left", &["s.t.k"][..], Transform::Direct),
        ("right", &["s.u.k"], Transform::Direct),
        ("full", &["s.t.k", "s.u.k"], Transform::Expression),
    ] {
        let found = analysis(Snowflake, TU, &format!("select k from s.t {join} join s.u using (k)"));
        assert_eq!(upstream(&found, 0), sides, "{join}");
        assert!(found.projections[0].upstream.iter().all(|r| r.path_transform_kind == Some(kind)), "{join}");
        let joined = found.column_uses.iter().filter(|u| u.context == ColumnUseContext::Join);
        assert!(named(joined.flat_map(|u| &u.references).map(|r| &r.reference)).contains(&"s.u.k".into()), "{join}");
    };
    polyglot_564: for sql in [
        "select listagg(b, ',') from s.t",
        "select listagg(b, ',') within group (order by a) from s.t",
        "select k, listagg(b, ',') within group (order by a) from s.t group by k",
    ] {
        assert_eq!(checked(Snowflake, KAB, sql), [""; 0], "{sql}");
    };
    polyglot_565: for grouping in ["k", "all"] {
        let sql = format!("select k, count(*) from s.t group by {grouping} having a > 0");
        assert!(checked(Snowflake, KAB, &sql).contains(&"E230".into()), "{sql}");
    };
    polyglot_566: {
        let pivot = "select * from (select k, b, a from s.t) pivot (sum(a) for b in ('x', 'y'))";
        assert_eq!(names(&analysis(Snowflake, KABI, pivot)), ["K", "'x'", "'y'"]);
    };
    // Snowflake names a second `a` of a select list `A_1`, as tobilg/polyglot#566 states. The
    // owner closed #566 on 2026-11-28, and this part of it is not filed.
    #[ignore = "the code's general rule: two output columns named alike are refused"]
    snowflake_repeated_column_name: assert_eq!(
        names(&analysis(Snowflake, KABI, "select a * 2, upper(b), a, a from s.t")), ["A * 2", "UPPER(B)", "A", "A_1"]);
    polyglot_567: for (sql, columns) in [
        ("select x.* from s.t t, lateral split_to_table(t.b, ',') x", &["SEQ", "INDEX", "VALUE"][..]),
        ("select f.* from s.t t, lateral flatten(input => t.items) f",
            &["SEQ", "KEY", "PATH", "INDEX", "VALUE", "THIS"]),
    ] {
        assert_eq!(names(&analysis(Snowflake, KABI, sql)), columns, "{sql}");
    };
    polyglot_568: {
        assert_eq!(checked(Snowflake, KAB, "select k from s.t where k in (select k from s.t)"), [""; 0]);
        let sql = "select k from s.t where k in (select k, a from s.t)";
        assert!(checked(Snowflake, KAB, sql).contains(&"E217".into()));
    };
    polyglot_569: for (key, valid) in [("id", true), ("amount", false), ("missing_column", false)] {
        let tables: &[(&str, &[&str])] = &[("orders", &["id", "amount"]), ("buyers", &["id"])];
        let sql = format!("select o.amount from orders o join buyers b using ({key})");
        assert_eq!(checked(Databricks, tables, &sql).is_empty(), valid, "{sql}");
    };
    // `USING (k)` is the equality of `k` on each side (PostgreSQL's joined table): the join reads
    // `k` of a side that lacks it, a reference that resolves to nothing. 0.14.6 fixes #569 in its
    // validation alone. The row reads the join's use, the equality: a `*`'s projections already
    // hold the merged key's `b.k`.
    #[ignore = "src/engine/workaround.rs keys_a_side_lacks, a gap"]
    using_key_that_a_side_lacks: {
        let found = analysis(PostgreSQL, &[("a", &["k", "x"]), ("b", &["y"])], "select * from a join b using (k)");
        let joined = found.column_uses.iter().filter(|u| u.context == ColumnUseContext::Join);
        let references = joined.flat_map(|u| &u.references).map(|r| &r.reference);
        let unresolved = references.filter(|r| r.confidence != ReferenceConfidence::Resolved);
        assert!(named(unresolved).contains(&"b.k".into()), "{:?}", uses(&found));
    };
    polyglot_573: for (dialect, sql) in [
        (Snowflake, "select o.a from s.t as O"),
        (DuckDB, "select o.a from s.t as O"),
        (PostgreSQL, "select o.a from s.t as O"),
        (Redshift, "select \"X\".a from s.t as x"),
    ] {
        assert_eq!(upstream(&analysis(dialect, &[("s.t", &["a"])], sql), 0), ["s.t.a"], "{dialect:?}: {sql}");
    };
    polyglot_574: {
        let tables: &[(&str, &[&str])] = &[("s.t", &["a", "b"]), ("s.u", &["x", "c"])];
        let found = analysis(Snowflake, tables, "select a from s.t where (a, b) in (select x, c from s.u)");
        let references = found.column_uses.iter().flat_map(|u| &u.references).map(|r| &r.reference);
        assert!(named(references).contains(&"s.u.c".into()));
    };
    polyglot_575: {
        let sql = "select a, (select t.b + max(u.x) from s.u u where u.k = t.k) as m from s.t t";
        let tables: &[(&str, &[&str])] = &[("s.t", &["k", "a", "b"]), ("s.u", &["k", "x"])];
        assert_eq!(upstream(&analysis(Snowflake, tables, sql), 1), ["s.t.b", "s.u.x"]);
    };
    polyglot_576: {
        let tables: &[(&str, &[&str])] = &[("s.t", &["a"]), ("s.c", &["z"])];
        let cte = "with c as (select a from s.t) select";
        assert_ne!(upstream(&analysis(Snowflake, tables, &format!("{cte} a from \"c\"")), 0), ["s.t.a"]);
        let found = analysis(Snowflake, tables, &format!("{cte} z from \"c\""));
        assert!(found.projections[0].upstream.iter().all(|r| r.source_kind != SourceKind::Cte));
    };
    // Snowflake keeps a quoted identifier's case and folds an unquoted one (its identifier
    // requirements): `"c"` and `c` are two names, so `"c"` beside a CTE `c` is a table. 0.14.6
    // fixes #576 in its analysis alone: `build_scope` takes no dialect, and
    // `build_scope_for_dialect` is `pub(crate)`. Not filed; handled by the fork, 78991ff, which
    // makes `build_scope_for_dialect` public.
    quoted_name_beside_a_cte_in_a_scope: {
        let sql = "with c as (select a from s.t) select a from \"c\"";
        let scope = build_scope_for_dialect(&parse_one(sql, Snowflake).expect("it parses"), &HashMap::new(), Some(Snowflake));
        assert_eq!(scope.sources.get("c").map(|c| &c.kind), Some(&SourceKind::Table));
    };
    // As above, `"c"` beside a CTE `c` is a table in Snowflake, in the engine's lineage too:
    // `k` reaches the table `"c"`, and not `s.t`, which the CTE reads. Not filed; handled by
    // the fork, 53e9f3d, whose lineage builds its scope under the dialect.
    quoted_name_beside_a_cte_in_a_lineage: {
        let sql = "with c as (select a, k from s.t) select k from \"c\" join s.u using (k)";
        let tables: &[(&str, &[&str])] = &[("s.t", &["a", "k"]), ("c", &["a", "k"]), ("s.u", &["k"])];
        let known = mapping_schema_from_validation_schema_with_dialect(&schema(tables), Snowflake);
        let tree = parse_one(sql, Snowflake).expect("it parses");
        let node = lineage_at_with_schema(0, &tree, Some(&known), Some(Snowflake), false).expect("it traces");
        let table = node.walk().any(|node| node.source_name == "c" && node.source_kind == SourceKind::Table);
        assert!(table && node.walk().all(|node| node.source_name != "s.t"), "{node:?}");
    };
    // PostgreSQL keeps a quoted identifier's case and lowers an unquoted one (its identifiers
    // and key words): `"C"` and `c` are two names, so `"C"` beside a CTE `c` is a table. Its
    // scopes, built under the dialect, compare a CTE's name ignoring ASCII case in every dialect
    // but Snowflake. Not filed.
    #[ignore = "src/engine/workaround.rs taken_for_ctes, a gap"]
    postgresql_quoted_name_beside_a_cte_in_a_scope: {
        let sql = "with c as (select a from s.t) select a from \"C\"";
        let scope = build_scope_for_dialect(&parse_one(sql, PostgreSQL).expect("it parses"), &HashMap::new(), Some(PostgreSQL));
        assert_eq!(scope.sources.get("C").map(|c| &c.kind), Some(&SourceKind::Table));
    };
    polyglot_577: for sql in ["select total = a from t", "select total = a + 1 from t"] {
        assert!(aliased_total(sql), "{sql}");
    };
    polyglot_578: for sql in [
        "insert t (k, a) select k, x from u",
        "delete from t from t join u on t.k = u.k",
        "alter table t nocheck constraint ck_a",
        "alter table t check constraint ck_a",
        "alter table t with check check constraint ck_a",
    ] {
        assert!(parse_one(sql, TSQL).is_ok(), "{sql}");
    };
    polyglot_579: for sql in [
        "create table t (a int, index ix_a nonclustered (a))",
        "create table t (a int index ix_a nonclustered)",
        "create table t (a int not null, constraint pk primary key nonclustered hash (a) with (bucket_count = 8)) \
         with (memory_optimized = on)",
        "create table t (a varchar(10) masked with (function = 'default()'))",
        "create table t (a varchar(10) collate Latin1_General_BIN2 encrypted with (column_encryption_key = k1, \
         encryption_type = deterministic, algorithm = 'AEAD_AES_256_CBC_HMAC_SHA_256'))",
        "create table t (a int, b varchar(max)) on [primary] textimage_on [primary]",
        "create table t (id uniqueidentifier rowguidcol not null)",
    ] {
        assert!(parse_one(sql, TSQL).is_ok(), "{sql}");
    };
    polyglot_580: for (dialect, sql) in [
        (Snowflake, "create table t (a int) cluster by (a) comment = 'x'"),
        (Snowflake, "create table t (a varchar with masking policy p)"),
        (PostgreSQL, "create table t (a int) tablespace ts"),
        (PostgreSQL, "create table t (a int) with (fillfactor = 70) tablespace ts"),
        (PostgreSQL, "create temp table t (a int) on commit drop"),
        (Redshift, "create table t (a int, b int) interleaved sortkey (a, b)"),
        (Databricks, "create table t (a int, b string) using delta partitioned by (a) comment 'z'"),
        (Databricks, "create table t (a int, b string) using delta partitioned by (a) tblproperties ('x' = 'y') \
                      comment 'z'"),
    ] {
        assert!(parse_one(sql, dialect).is_ok(), "{dialect:?}: {sql}");
    };
    // Snowflake's CREATE TABLE takes `WITH PROJECTION POLICY` after a column's type, and `WITH
    // AGGREGATION POLICY`, `WITH JOIN POLICY` and `ENABLE_SCHEMA_EVOLUTION` after the columns:
    // each declares the table of its columns. Not filed.
    #[ignore = "nowhere yet: a refused declaration"]
    snowflake_create_table_clauses: for clause in [
        "(a int with projection policy p)",
        "(a int) with aggregation policy p",
        "(a int) with join policy p",
        "(a int) enable_schema_evolution = true",
    ] {
        let sql = format!("create table t {clause}");
        let Ok(Expression::CreateTable(table)) = parse_one(&sql, Snowflake) else { panic!("{sql} declares no table") };
        assert_eq!(table.columns.iter().map(|column| column.name.name.as_str()).collect::<Vec<_>>(), ["a"], "{sql}");
    };
    // Snowflake's CREATE VIEW takes `[ WITH ] AGGREGATION POLICY` and `[ WITH ] JOIN POLICY` before
    // its AS, as it takes ROW ACCESS POLICY and TAG, which the engine reads. Not filed.
    #[ignore = "nowhere yet: refused unparsed"]
    snowflake_view_policies: for policy in ["aggregation policy p", "join policy p"] {
        assert!(parse_one(&format!("create view v with {policy} as select a from s.t"), Snowflake).is_ok(), "{policy}");
    };
    // KEY is no reserved word of Snowflake (its *Reserved and limited keywords*): a `*`'s RENAME
    // gives it as a name, as an alias does, which the engine reads. Not filed.
    #[ignore = "nowhere yet: refused unparsed"]
    snowflake_star_renames_to_key: {
        assert!(parse_one("select * rename (k as key) from s.t", Snowflake).is_ok());
    };
    polyglot_581: {
        let parsed = parse_one("select N'it''s' as a", TSQL).expect("it parses");
        let generated = generate(&parsed, TSQL).expect("it generates");
        assert!(generated.contains("N'it''s'") && parse_one(&generated, TSQL).is_ok(), "{generated}");
    };
    polyglot_582: {
        let sql = "select o.k, f as item from s.t o, o.items f";
        let found = analysis(Redshift, &[("s.t", &["k", "items SUPER"])], sql);
        assert_eq!(upstream(&found, 1), ["s.t.items"]);
        assert!(!found.relations.iter().any(|relation| relation.name == "o.items"));
    };
    // Redshift's FROM navigates a `SUPER` value, as `o.items` after `s.t o`: an iteration over a
    // column of `o`, which names no relation. 0.14.6 fixes #582 in its analysis alone:
    // `build_scope` takes no dialect, and `build_scope_for_dialect` is `pub(crate)`. Not filed;
    // handled by the fork, 78991ff, which makes `build_scope_for_dialect` public.
    redshift_navigation_in_a_scope: {
        let sql = "select f from s.t o, o.items f";
        let scope = build_scope_for_dialect(&parse_one(sql, Redshift).expect("it parses"), &HashMap::new(), Some(Redshift));
        assert!(scope.sources.get("f").is_none_or(|f| f.kind != SourceKind::Table));
    };
    polyglot_583: {
        let tables: &[(&str, &[&str])] = &[("s.t", &["k", "a", "b"])];
        assert_eq!(uses(&analysis(Snowflake, tables, "select distinct a, b from s.t")), ["Distinct: a", "Distinct: b"]);
        assert_eq!(uses(&analysis(DuckDB, tables, "select distinct on (k) a, b from s.t")), ["Distinct: k"]);
        let sql = "select a from (select distinct a, b from s.t) as d";
        assert_eq!(uses(&analysis(DuckDB, tables, sql)), ["Distinct: a", "Distinct: b"]);
    };
    // SQL's derived column list renames a derived table's columns by position: `y` is `a`.
    derived_column_aliases: {
        let found = analysis(Snowflake, TU, "select d.y from (select k, a from s.t) as d (x, y)");
        assert_eq!(upstream(&found, 0), ["s.t.a"]);
    };
    // A derived table without an alias, which Snowflake allows, is read as one with an alias.
    unaliased_derived_tables: {
        let found = analysis(Snowflake, TU, "select c, count(*) as n from (select k as c from s.t) group by c");
        assert_eq!(upstream(&found, 0), ["s.t.k"]);
        let grouped = found.column_uses.iter().filter(|u| u.context == ColumnUseContext::Group);
        assert_eq!(named(grouped.flat_map(|u| &u.references).map(|r| &r.reference)), ["s.t.k"]);
    };
    // T-SQL's `IF` takes a condition and then a statement (SQL Server's IF...ELSE): text that
    // ends within the condition or right after it is no statement. Handled by the fork, 45173c6.
    tsql_if_without_a_statement: for sql in ["if (1 = 1)", "if (1 = 1", "if ("] {
        assert!(parse_one(sql, TSQL).is_err(), "{sql}");
    };
    // A comment is a separator in SQL's grammar; `/*+ ... */` is a hint only right after a
    // `SELECT`, in a dialect that reads hints, and a comment elsewhere.
    // The functions that read select lists, those of `src/engine/naming.rs`, `Routes::reads`,
    // `Kind::expressed`, `listed_reads`, `listed_holders`, `star_listed`, `wildcard_arguments`,
    // `traced_in_ctes` and `strings_aliased`, rest on `uncommented`, which leaves them no
    // `Annotated`, polyglot-sql's wrapping of an item after a comment, a `*` among them; the
    // statement that `sp_executesql` runs keeps its comments, but is read for its relations and its
    // steps' places only, and its answer reads it again through `Write::pieces`. Removing
    // `uncommented` once a version of polyglot-sql passes this row means having those functions
    // unwrap the `Annotated` again.
    #[ignore = "src/engine/workaround.rs uncommented"]
    hint_in_an_expression: for dialect in ALL {
        for sql in ["select a /*+ x */ from s.t", "select a + /*+ x */ k as c from s.t"] {
            assert!(parse_one(sql, dialect).is_ok(), "{dialect:?}: {sql}");
        }
    };
    // A comment is a separator: `x.*` after one is every column of `x`.
    // The functions that read select lists, those of `src/engine/naming.rs`, `Routes::reads`,
    // `Kind::expressed`, `listed_reads`, `listed_holders`, `star_listed`, `wildcard_arguments`,
    // `traced_in_ctes` and `strings_aliased`, rest on `uncommented`, which leaves them no
    // `Annotated`, polyglot-sql's wrapping of an item after a comment, a `*` among them; the
    // statement that `sp_executesql` runs keeps its comments, but is read for its relations and its
    // steps' places only, and its answer reads it again through `Write::pieces`. Removing
    // `uncommented` once a version of polyglot-sql passes this row means having those functions
    // unwrap the `Annotated` again.
    #[ignore = "src/engine/workaround.rs uncommented"]
    qualified_star_after_a_comment: for dialect in ALL {
        for comment in ["-- all", "/* all */"] {
            let sql = format!("select\n{comment}\nx.* from s.t as x");
            assert_eq!(analysis(dialect, TU, &sql).projections.len(), 2, "{dialect:?}: {sql}");
        }
    };
    // A query in parentheses is a query (SQL's <query primary>): a view over
    // `(select ...) union all (select ...)` is one over the union.
    #[ignore = "src/engine/workaround.rs unparenthesized; nowhere yet, for a branch with its own ORDER BY, LIMIT or WITH"]
    parenthesized_first_branch: for dialect in ALL {
        let union = "(select k from s.t) union all (select k from s.u)";
        for query in [union.to_string(), format!("(\n{union}\n)")] {
            let sql = format!("create view v as {query}");
            assert!(parse_one(&sql, dialect).is_ok(), "{dialect:?}: {sql}");
        }
    };
    // Snowflake's CREATE TABLE and CREATE VIEW take `CLUSTER BY (...)`, then `COPY GRANTS`,
    // and `WITH TAG (...)`, a view's columns too, before `AS`.
    #[ignore = "src/engine/workaround.rs without_grants_and_tags"]
    snowflake_grants_and_tags: for sql in [
        "create or replace transient table t2 cluster by (k) copy grants as select k from s.t",
        "create or replace view v with tag (t1 = 'x') as select k from s.t",
        "create view v (k with tag (t1 = 'x')) as select k from s.t",
    ] {
        assert!(parse_one(sql, Snowflake).is_ok(), "{sql}");
    };
    // A `*` over a join's `USING` lists the merged keys first, then the left side's other
    // columns, then the right's: SQL's <joined table>, and Snowflake's, PostgreSQL's,
    // Redshift's and Databricks's documented order.
    #[ignore = "src/engine/workaround.rs reordered, unswapped, unswapped_by_derived_tables, order_without_cte_lists"]
    star_order_over_using: for dialect in [Snowflake, PostgreSQL, Redshift, Databricks] {
        let tables: &[(&str, &[&str])] = &[("s.t", &["a", "k"]), ("s.u", &["x", "k"])];
        let found = names(&analysis(dialect, tables, "select * from s.t join s.u using (k)"));
        assert_eq!(found.iter().map(|name| name.to_lowercase()).collect::<Vec<_>>(), ["k", "a", "x"], "{dialect:?}");
    };
    // SQL's `WITH`: a CTE's column list renames its query's columns by position, a `*`'s too.
    #[ignore = "src/engine/workaround.rs order_without_cte_lists"]
    cte_column_list_over_a_star: for dialect in [Snowflake, DuckDB] {
        let found = analysis(dialect, TU, "with c (p, q) as (select * from s.t) select p, q from c");
        assert_eq!([upstream(&found, 0), upstream(&found, 1)], [["s.t.k"], ["s.t.a"]], "{dialect:?}");
    };
    // SQL Server's CREATE TABLE puts a table on a filegroup or on a partition scheme by `ON`.
    tsql_on_a_filegroup: for sql in ["on [primary]", "on ps_a (a)", "on \"default\""] {
        assert!(parse_one(&format!("create table t (a int) {sql}"), TSQL).is_ok(), "{sql}");
    };
    // Snowflake's `OBJECT_CONSTRUCT(*)` and `HASH(*)` read every column of the `*`, in a
    // CTE's select list as in the outermost one.
    snowflake_star_argument_in_a_cte: for function in ["object_construct(*)", "hash(*)"] {
        let found = analysis(Snowflake, T, &format!("with c as (select k, {function} as v from s.t) select v from c"));
        assert_eq!(upstream(&found, 0), ["s.t.amount", "s.t.c", "s.t.k", "s.t.status"], "{function}");
    };
    // Snowflake's `ARRAY_CONSTRUCT(*)` and Databricks's `struct(*)` read every column of the `*`.
    #[ignore = "src/engine/workaround.rs wildcard_arguments, traced_in_ctes, a gap"]
    star_argument_other_functions: for (dialect, call) in [(Snowflake, "array_construct"), (Databricks, "struct")] {
        let found = analysis(dialect, T, &format!("select k, {call}(*) as v from s.t"));
        assert_eq!(upstream(&found, 1), ["s.t.amount", "s.t.c", "s.t.k", "s.t.status"], "{dialect:?}: {call}");
    };
    // An inner join's `USING` key is equal on both sides, so its value is each side's
    // (SQL's <named columns join>, the `COALESCE` of equal values).
    #[ignore = "src/engine/workaround.rs listed_reads, merged_keys, merged_at, sides_of, own_kind, side_kind, lineage_kind, lineages"]
    inner_using_key: {
        let found = analysis(Snowflake, TU, "select k from s.t join s.u using (k)");
        assert_eq!(upstream(&found, 0), ["s.t.k", "s.u.k"]);
        assert!(found.projections[0].upstream.iter().all(|r| r.path_transform_kind == Some(Transform::Direct)));
    };
    // `s.u.a` decides which rows of `s.t` the outer `WHERE` keeps, through its subquery: a use
    // of that `WHERE`, in the outermost scope, reads it.
    #[ignore = "src/engine/workaround.rs in_filtering_branch, listed_holders, clause_holders, later_clause_holders, subqueries_held, holders_at"]
    holding_clause: {
        let sql = "select k from s.t where k in (select x from s.u where s.u.a > 0)";
        let found = analysis(Snowflake, &[("s.t", &["k"]), ("s.u", &["x", "a"])], sql);
        let top = found.column_uses.iter().filter(|u| u.context == ColumnUseContext::Filter && u.scope_path == "root");
        assert!(named(top.flat_map(|u| &u.references).map(|r| &r.reference)).contains(&"s.u.a".into()));
    };
    // `EXCEPT` gives its first branch's rows that the second lacks: its values are the first's.
    #[ignore = "src/engine/workaround.rs filtering_kind, lineage_kind, lineages"]
    filtering_branch: assert_eq!(
        upstream(&analysis(Snowflake, TU, "select k from s.t except select k from s.u"), 0), ["s.t.k"]);
    // A scalar subquery gives one value (Snowflake's Working with Subqueries), here `MAX(x)`
    // over the rows of `s.u`, the CTE's column `m`; the main query reads a CTE's columns by
    // name (Snowflake's WITH), the outermost `m` reading `c`'s `m`, as the SQL text spells
    // them. So `m` reads `s.u.x`, and its reference names `c`'s column `m`, which its path
    // crosses, read through the fact's `Debug` text, in either spelling.
    #[ignore = "src/engine/workaround.rs passing_through, lineages"]
    reference_through_a_cte_column: {
        let sql = "with c as (select k, (select max(x) from s.u where s.u.a > 0) as m from s.t) select m from c";
        let found = analysis(Snowflake, &[("s.t", &["k"]), ("s.u", &["x", "a"])], sql);
        assert_eq!(upstream(&found, 0), ["s.u.x"]);
        let text = format!("{:?}", found.projections[0].upstream[0]).to_lowercase();
        assert!(text.contains("\"c.m\"") || text.contains("\"c\"") && text.contains("\"m\""), "{text}");
    };
    // A quoted item of a view's column list names that exact case, quoted, at its place, 15.
    #[ignore = "src/engine/workaround.rs view_columns"]
    view_column_list: {
        let Ok(Expression::CreateView(v)) = parse_one("create view v (\"a\") as select 1", Snowflake) else { panic!() };
        assert!(v.columns[0].name.quoted && v.columns[0].name.span.is_some_and(|span| span.start == 15));
    };
    // Snowflake's `IDENTIFIER('s.t')` names `s.t`, its parts where the literal writes them, 26 and
    // 28.
    #[ignore = "src/engine/workaround.rs identifier_literals"]
    snowflake_identifier_literal: {
        let sql = "select k from identifier('s.t')";
        let scope = build_scope_for_dialect(&parse_one(sql, Snowflake).expect("it parses"), &HashMap::new(), Some(Snowflake));
        assert!(["start: 26,", "start: 28,"].iter().all(|place| format!("{:?}", scope.sources).contains(place)));
    };
    // `été` names the CTE `[Été]`, as T-SQL compares names, ignoring case.
    #[ignore = "the code's general rule: a table reference that names a CTE under the dialect is no relation"]
    tsql_cte_name_by_dialect: assert_eq!(
        upstream(&analysis(TSQL, TU, "with [Été] as (select k from s.t) select k from été"), 0), ["s.t.k"]);
    // A pivot's output columns, one per value of its `IN`, are a query's to select (SQL
    // Server's PIVOT), not columns of its input.
    #[ignore = "the code's general rule: a column that a relation lacks is a gap; nowhere yet beside a derived table's column list, refused by unlisted"]
    pivot_output_validation: {
        let sql = "select p.[2020] from (select k, y, a from s.t) as src pivot (sum(a) for y in ([2020], [2021])) as p";
        assert_eq!(checked(TSQL, &[("s.t", &["k", "y", "a"])], sql), [""; 0]);
    };
    // Snowflake's UNPIVOT: an alias in its `IN` names a value of its name column, as `jan AS
    // january` gives `JANUARY`, and no column, so a column of that name stays a column.
    #[ignore = "the code's general rule: an analysis_failed gap"]
    unpivot_value_alias: {
        let found = names(&analysis(Snowflake, KAB, "select * from s.t unpivot (v for n in (a as k, b as x))"));
        assert_eq!(found.iter().map(|name| name.to_lowercase()).collect::<Vec<_>>(), ["k", "n", "v"]);
    };
    // Snowflake reads an unquoted name in upper case, an unpivot's value column among them, so
    // that `v`, read through a CTE over the unpivot, reads the columns that it lists.
    unpivot_columns_through_a_query: {
        let sql = "with c as (select * from s.t unpivot (v for n in (k, a))) select v from c";
        assert_eq!(upstream(&analysis(Snowflake, TU, sql), 0), ["s.t.a", "s.t.k"]);
    };
    // Snowflake's PIVOT adds an underscore and the alias of its aggregate to each value's text,
    // inside its quotes: its example names `'2023_Q1_TOTAL'` the column of `'2023_Q1'` under
    // `AS total`.
    #[ignore = "src/engine/workaround.rs misnamed_pivots, a gap"]
    pivot_aggregate_alias: {
        let found = names(&analysis(Snowflake, KAB, "select * from s.t pivot (sum(a) as total for b in ('x', 'y'))"));
        assert_eq!(found.iter().map(|name| name.to_lowercase()).collect::<Vec<_>>(), ["k", "'x_total'", "'y_total'"]);
    };
    // Databricks's PIVOT and UNPIVOT follow a `table_reference`, which may be a join, and name
    // their columns by an `IN` value's alias and by their name and value columns.
    #[ignore = "src/engine/workaround.rs unread_pivots, a gap"]
    pivot_after_a_join: for (operator, columns) in
        [("pivot (sum(x) for a in ('p' as p, 'q' as q))", ["p", "q"]), ("unpivot (v for n in (k, j))", ["n", "v"])]
    {
        let sql = format!("select * from s.t t join s.u u on t.k = u.j {operator}");
        let found = names(&analysis(Databricks, &[("s.t", &["k", "a"]), ("s.u", &["j", "x"])], &sql));
        assert!(columns.iter().all(|column| found.contains(&column.to_string())), "{sql}: {found:?}");
    };
    // A statement, generated, parses again (tobilg/polyglot#581 asks it of a string), one whose
    // UNPIVOT follows a join among them, as Databricks's UNPIVOT, after a `table_reference`, may.
    #[ignore = "nowhere yet: refused unparsed"]
    unpivot_after_a_join_generated: {
        let sql = "create view v as select * from s.t t join s.u u on t.k = u.j unpivot (w for n in (k, j))";
        let generated = generate(&parse_one(sql, Databricks).expect("it parses"), Databricks).expect("it generates");
        assert!(parse_one(&generated, Databricks).is_ok(), "{generated}");
    };
    // SQL Server's FROM: `<pivoted_table> ::= table_source PIVOT ...`, a `<joined_table>` and a
    // pivoted table each being a `table_source`.
    #[ignore = "nowhere yet: refused unparsed"]
    tsql_pivots_parse: for sql in [
        "select * from s.t t join s.u u on t.k = u.j pivot (sum(x) for a in ([1], [2])) as p",
        "select * from (select k, y, a from s.t) as d pivot (sum(a) for y in ([1])) as p \
         unpivot (w for n in ([1])) as u",
    ] {
        assert!(parse_one(sql, TSQL).is_ok(), "{sql}");
    };
    // A pivot or an unpivot may read another, or a join (SQL Server's `<pivoted_table> ::=
    // table_source PIVOT ...`, a pivoted and a joined table each being a `table_source`).
    #[ignore = "src/engine/workaround.rs unread_pivots, a gap"]
    pivots_over_a_pivot_or_a_join: for (sql, read) in [
        ("select w from s.t pivot (sum(a) for y in ([1], [2])) as p unpivot (w for n in ([1], [2])) as u",
            ["s.t.a", "s.t.y"]),
        ("select [1] as one from (s.t t join s.u u on t.k = u.j) pivot (sum(x) for y in ([1])) as p",
            ["s.t.y", "s.u.x"]),
    ] {
        let tables: &[(&str, &[&str])] = &[("s.t", &["k", "y", "a"]), ("s.u", &["j", "x"])];
        assert_eq!(upstream(&analysis(TSQL, tables, sql), 0), read, "{sql}");
    };
    // A query reads the columns of its FROM, so that a chain of pivots over a query reads that
    // query's relation, a column that it lacks being an error, as in Snowflake's PIVOT, whose
    // multidimensional example chains two over one subquery; and a pivot over a join reads the
    // join's relations, SQL Server's `[ ( ] <joined_table> [ ) ]` being a `table_source`. Handled
    // by the fork, a911942.
    pivot_input_scopes: {
        let tables: &[(&str, &[&str])] = &[("s.t", &["k", "a", "b"]), ("s.u", &["j", "x"])];
        let chain = "select * from (select a, b as x, b as y, nope from s.t) \
                     pivot (sum(a) for x in ('p')) pivot (max(nope) for y in ('p'))";
        assert!(checked(Snowflake, tables, chain).contains(&"E201".into()));
        let join = "select * from (s.t t join s.u u on t.k = u.j) pivot (sum(x) for a in ('p')) as p";
        let read: Vec<String> = analysis(Snowflake, tables, join).relations.into_iter().map(|r| r.name).collect();
        assert!(["s.t", "s.u"].iter().all(|relation| read.contains(&relation.to_string())), "{read:?}");
    };
    // DuckDB's PIVOT statement may stand in a query, as a CTE or a subquery (DuckDB's PIVOT).
    #[ignore = "src/engine/workaround.rs unread_pivots, a gap"]
    duckdb_pivot_statement_in_a_query: {
        let sql = "with p as (pivot s.t on a in (1, 2) using sum(k) group by b) select b from p";
        assert_eq!(upstream(&analysis(DuckDB, KAB, sql), 0), ["s.t.b"]);
    };
    // Redshift's FROM: a table alias's column list names a pivot's columns, as it does those of any
    // complex table reference; its examples of PIVOT give the columns that it groups by first.
    #[ignore = "src/engine/workaround.rs unread_pivots, a gap"]
    pivot_column_list_hides_names: {
        let sql = "select r from s.t pivot (sum(a) for b in ('x', 'y')) as p (r, x2, y2)";
        assert_eq!(upstream(&analysis(Redshift, KAB, sql), 0), ["s.t.k"]);
    };
    // Redshift's FROM: `UNPIVOT expression AS value_alias [ AT attribute_alias ]`, the expression a
    // `SUPER` value of a relation that the `FROM` names before it, as `UNPIVOT c.c_orders[0] AS
    // val`.
    #[ignore = "nowhere yet: refused invalid"]
    redshift_super_unpivot: {
        let sql = "select o.k, v from s.t o, unpivot o.items as v at a";
        assert_eq!(checked(Redshift, &[("s.t", &["k", "items SUPER"])], sql), [""; 0]);
    };
    // Snowflake reads an unquoted name in upper case: `amount` names no column of a pivot of
    // `s.t`, whose one such column is `"Amount"`, nor of one of a query of it.
    #[ignore = "src/engine/workaround.rs folded_through_pivots"]
    columns_apart_by_case_through_a_pivot: for sql in [
        "select p.amount from s.t pivot (sum(k) for b in ('x')) as p",
        "select p.amount from (select k, b, \"Amount\" from s.t) pivot (sum(k) for b in ('x')) as p",
    ] {
        let found = analysis(Snowflake, &[("s.t", &["k", "b", "\"Amount\""])], sql).projections.remove(0).upstream;
        assert!(found.iter().all(|r| r.confidence != ReferenceConfidence::Resolved), "{sql}");
    };
    // Snowflake reads an unquoted name in upper case: `"x1"` does not name the column `X1` of
    // `'x' as x1`, nor `"v"` an unpivot's value column `V`.
    #[ignore = "src/engine/workaround.rs folded_pivot_columns"]
    pivot_columns_apart_by_case: for sql in [
        "select p.\"x1\" from s.t pivot (sum(k) for b in ('x' as x1)) as p",
        "select \"v\" from s.t unpivot (v for n in (k, b))",
    ] {
        let found = analysis(Snowflake, &[("s.t", &["k", "b", "\"Amount\""])], sql).projections.remove(0).upstream;
        assert!(found.iter().all(|r| r.confidence != ReferenceConfidence::Resolved), "{sql}");
    };
    // Under Snowflake `"s"` is the relation `s` and `s` the relation `S`: two relations.
    #[ignore = "src/engine/workaround.rs ambiguous_relations, a gap"]
    snowflake_quoted_relations_apart: {
        let found = analysis(Snowflake, &[("s", &["a"]), ("S", &["b"])], "select x.a, y.b from \"s\" x, s y");
        assert_ne!(found.projections[0].upstream[0].source_name, found.projections[1].upstream[0].source_name);
    };
    // A quoted identifier keeps its case and an unquoted one is folded (Snowflake's identifier
    // requirements, PostgreSQL's identifiers and key words): a column of a table reference named
    // `"Orders"`, or `s` under the alias `"x"` (`"X"` in PostgreSQL), unqualified, in a scalar
    // subquery's select list, through `*` or the reference's own, as a key of `USING`, or under a
    // path into its value (Snowflake's `items:a`, PostgreSQL's field selection `(items).a`), is
    // that table's. Not filed; handled by the fork, c69fba5.
    unquoted_qualifier_of_a_quoted_table_reference: for (dialect, alias, path) in
        [(Snowflake, "\"x\"", "items:a"), (PostgreSQL, "\"X\"", "(items).a")]
    {
        let tables: &[(&str, &[&str])] = &[("\"Orders\"", &["id", "items"]), ("s", &["id", "items"]), ("u", &["id", "x"])];
        for (from, name, table) in [("\"Orders\"".to_string(), "\"Orders\"", "orders"), (format!("s as {alias}"), alias, "s")] {
            for (sql, at, column) in [
                (format!("select id from {from}"), 0, "id"),
                (format!("select (select max(x) + items from u) as m from {from}"), 0, "items"),
                (format!("select * from {from}"), 1, "items"),
                (format!("select {name}.* from {from}"), 1, "items"),
                (format!("select id from {from} left join u using (id)"), 0, "id"),
                (format!("select {path} as v from {from}"), 0, "items"),
            ] {
                let found = analysis(dialect, tables, &sql).projections.remove(at).upstream;
                assert!(named(found.iter()).contains(&format!("{table}.{column}")), "{dialect:?}: {sql}: {found:?}");
                assert!(found.iter().all(|r| r.source_kind == SourceKind::Table), "{dialect:?}: {sql}: {found:?}");
            }
        }
    };
    // Databricks's `` `X` `` names the alias `x`: its names ignore case.
    delimited_qualifier_case: assert_eq!(upstream(&analysis(Databricks, TU, "select `X`.k from s.t as x"), 0), ["s.t.k"]);
    // T-SQL's `[X]` names the alias `x`: its names ignore case, delimited or not.
    #[ignore = "the code's general rule: the Dialect entry's rule for case, which Grammar::polyglot_text gives the engine"]
    tsql_delimited_qualifier_case: assert_eq!(upstream(&analysis(TSQL, TU, "select [X].k from s.t as x"), 0), ["s.t.k"]);
    // SQL Server's default collation compares names ignoring case, delimited or not.
    #[ignore = "the code's general rule: Dialect's table states each dialect's rule for case"]
    tsql_ignores_case: {
        let normalized = |name: Identifier| normalize_identifier(name, get_normalization_strategy(Some(TSQL))).name;
        assert_eq!(normalized(Identifier::quoted("A")), normalized(Identifier::new("a")));
    };
    // The derived table of `select x from (select a as x from s.t) d` stands at its `SELECT`,
    // 1:16, the offset 15.
    #[ignore = "src/engine/workaround.rs unplaced_queries"]
    step_place: {
        let sql = "select x from (select a as x from s.t) d";
        let scope = build_scope_for_dialect(&parse_one(sql, Snowflake).expect("it parses"), &HashMap::new(), Some(Snowflake));
        assert!(format!("{:?}", scope.derived_table_scopes[0]).contains("start: 15,"));
    };
    // A subquery stands at its `SELECT`, as a derived table does: `step_place`, kept as it was,
    // states a derived table alone, and this row the rest of its fault. In
    // `select k from s.t where k in (select x from s.u)`, the offset 30.
    #[ignore = "src/engine/workaround.rs unplaced_queries"]
    subquery_place: {
        let sql = "select k from s.t where k in (select x from s.u)";
        let scope = build_scope_for_dialect(&parse_one(sql, Snowflake).expect("it parses"), &HashMap::new(), Some(Snowflake));
        assert!(format!("{:?}", scope.subquery_scopes[0]).contains("start: 30,"));
    };
    // A branch of a set operation stands at its `SELECT` too, as `step_place`'s derived table:
    // in `select k from s.t union select k from s.u`, the second at the offset 24.
    #[ignore = "src/engine/workaround.rs unplaced_queries"]
    branch_place: {
        let sql = "select k from s.t union select k from s.u";
        let scope = build_scope_for_dialect(&parse_one(sql, Snowflake).expect("it parses"), &HashMap::new(), Some(Snowflake));
        assert!(format!("{:?}", scope.union_scopes[1]).contains("start: 24,"));
    };
    // A derived table's column list renames its `*`'s columns too: `q` is `a`.
    #[ignore = "src/engine/workaround.rs unlisted, which keeps the base's refusal"]
    derived_column_list_validation: assert_eq!(
        checked(Snowflake, TU, "select d.q from (select * from s.t) as d (p, q)"), [""; 0]);
    // SQL's derived column list renames a table's columns under its alias too: `x` has `p` and
    // `q` alone, so `a` names no column of it, qualified or not, and `x.p` is `s.t`'s first
    // column, `k`, by position, as `x.a` is where the list is `(a, k)`.
    #[ignore = "src/engine/workaround.rs listed_tables, a gap"]
    table_column_list_hides_names: {
        for sql in ["select x.a from s.t as x (p, q)", "select a from s.t as x (p, q)"] {
            let found = analysis(Snowflake, TU, sql).projections.remove(0).upstream;
            assert!(found.iter().all(|r| r.confidence != ReferenceConfidence::Resolved), "{sql}");
        }
        for sql in ["select x.p from s.t as x (p, q)", "select x.a from s.t as x (a, k)"] {
            assert_eq!(upstream(&analysis(Snowflake, TU, sql), 0), ["s.t.k"], "{sql}");
        }
    };
    // SQL Server reads a string before `=` in a select list as its column's alias, a form that
    // its deprecated features list as "String literals as column aliases", `'string_alias' =
    // expression`.
    tsql_string_alias_before_its_expression: assert!(aliased_total("select 'total' = a from t"));
    // `N'...'` is a national string of the same text: before `=`, the same alias.
    #[ignore = "src/engine/workaround.rs strings_aliased"]
    tsql_national_string_alias_before_its_expression: assert!(aliased_total("select N'total' = a from t"));
    // A pivot reads only its input (SQL Server's PIVOT: its aggregate's column is a column of the
    // table source): a column that a derived table or a CTE lacks names nothing, as one that a
    // relation lacks.
    #[ignore = "src/engine/workaround.rs dropped_through_pivots, a gap"]
    pivot_input_lacks_a_column: for sql in [
        "select k, [1] from (select k, y from s.t) as d pivot (sum(a) for y in ([1])) as p",
        "with c as (select k, y from s.t) select k, [1] from c pivot (sum(a) for y in ([1])) as p",
    ] {
        let found = analysis(TSQL, &[("s.t", &["k", "y", "a"])], sql).projections.remove(1).upstream;
        assert!(found.iter().any(|r| r.confidence != ReferenceConfidence::Resolved), "{sql}");
    };
    // A pivot is the one source of the query around it (SQL Server's FROM: a `<pivoted_table>` is a
    // `table_source`): `k`, which its aggregate and its `FOR` do not read, is read once, from the
    // CTE under it, in the select list and in the `WHERE`. Handled by the fork, 3e0b1b8.
    cte_under_a_pivot_is_no_source: assert_read_once_from_the_cte(
        "with c as (select k, y, a from s.t) select k from c pivot (sum(a) for y in ([1])) as p where k > 0");
    // An unpivot is the one source of the query around it (SQL Server's FROM: an
    // `<unpivoted_table>` is a `table_source`): `k`, which it does not list, is read once, from the
    // CTE under it, in the select list and in the `WHERE`. Handled by the fork, 3e0b1b8.
    cte_under_an_unpivot_is_no_source: assert_read_once_from_the_cte(
        "with c as (select k, y, a from s.t) select k from c unpivot (v for n in (y, a)) as u where k > 0");
    // SQL Server's FROM takes `user_defined_function [ [ AS ] table_alias ]` as a table source, and
    // PostgreSQL's a function call with an alias and its column list: the alias names the
    // function's rows, so that a column that it qualifies is no unknown alias.
    #[ignore = "src/engine/workaround.rs unread_functions, without_function_columns, a gap"]
    table_function_sources: for (dialect, sql) in
        [(TSQL, "select f.k from dbo.udf() as f"), (PostgreSQL, "select g.n from generate_series(1, 3) as g (n)")]
    {
        assert!(!checked(dialect, T, sql).contains(&"E222".to_string()), "{sql}");
    };
    // SQL Server's FROM takes `user_defined_function` as `[ schema_name. ] function_name`, each
    // part an identifier that brackets may delimit, a dot inside one included: the call keeps its
    // name's parts, `dbo` and `my.udf`, or the span of `[dbo].[my.udf]`, from the offset 16 to 30,
    // exclusive.
    #[ignore = "src/engine/workaround.rs unread_functions"]
    function_name_parts: {
        let found = parse_one("select f.k from [dbo].[my.udf](1) as f", TSQL).expect("it parses");
        let call = found.dfs().find_map(|e| if let Expression::Function(c) = e { Some(c) } else { None }).expect("a call");
        let parts: Vec<&str> = call.qualified_name.iter().map(|part| part.name.as_str()).collect();
        assert!(parts == ["dbo", "my.udf"] || call.span.is_some_and(|span| span.start == 16 && span.end == 30), "{parts:?}");
    };
    // SQL Server's OPENJSON is a table-valued function, whose rows come from the JSON text that it
    // takes: under `CROSS APPLY`, its argument is a table function's input, as `dbo.udf`'s is.
    #[ignore = "nowhere yet: no rows edge from its argument"]
    openjson_input: {
        let found = analysis(TSQL, &[("s.t", &["k", "c VARCHAR"])], "select t.k from s.t t cross apply openjson(t.c) as l");
        assert!(found.column_uses.iter().any(|u| u.context == ColumnUseContext::TableFunctionInput), "{:?}", uses(&found));
    };
    // The derived table of `select v.id from (values (1, 'a')) as v (id, name)` stands at its
    // `VALUES`, 1:19, the offset 18, as one of a `SELECT` stands at its `SELECT` (row
    // `step_place`).
    #[ignore = "src/engine/workaround.rs unplaced_values"]
    values_step_place: {
        let sql = "select v.id from (values (1, 'a')) as v (id, name)";
        let scope = build_scope_for_dialect(&parse_one(sql, Snowflake).expect("it parses"), &HashMap::new(), Some(Snowflake));
        assert!(format!("{:?}", scope.derived_table_scopes[0]).contains("start: 18,"));
    };
    // SQL's derived column list renames a derived table's columns (its <derived column list>):
    // `d` has `x` and `y` alone, so `a` names no column of it, qualified or not.
    #[ignore = "src/engine/workaround.rs unlisted"]
    derived_column_list_hides_names: for sql in [
        "select a from (select * from s.t) as d (x, y)",
        "select d.a from (select k, a from s.t) as d (x, y)",
    ] {
        let found = analysis(Snowflake, TU, sql).projections.remove(0).upstream;
        assert!(found.iter().all(|r| r.confidence != ReferenceConfidence::Resolved), "{sql}");
    };
    // Snowflake resolves an unquoted name in upper case and a quoted one as written, and
    // PostgreSQL lowers an unquoted one: `amount` names no column of `s.t`, whose one such
    // column is `"Amount"`, as `nope` names none, nor does a key of `USING` or a `NATURAL`
    // join, which merges the columns of one name on its two sides: a `*` over the `NATURAL`
    // join lists `k`, which it merges, then `"Amount"`, then `amount`, three columns.
    #[ignore = "src/engine/workaround.rs folded, folded_keys, folded_natural; the code's general rule: an analysis_failed gap"]
    columns_apart_by_case: {
        let tables: &[(&str, &[&str])] = &[("s.t", &["k", "\"Amount\""]), ("s.u", &["k", "amount"])];
        for (dialect, sql) in [(Snowflake, "select amount as a from s.t"), (PostgreSQL, "select Amount as a from s.t")] {
            let found = analysis(dialect, tables, sql).projections.remove(0).upstream;
            assert!(found.iter().all(|r| r.confidence != ReferenceConfidence::Resolved), "{dialect:?}");
        }
        for sql in ["select t.k from s.t t join s.u u using (amount)", "select t.k from s.t t natural join s.u u"] {
            let found = analysis(Snowflake, tables, sql);
            let references = found.column_uses.iter().flat_map(|u| &u.references).map(|r| &r.reference);
            assert!(!named(references).contains(&"s.t.amount".into()), "{sql}");
        }
        let found = names(&analysis(Snowflake, tables, "select * from s.t natural join s.u"));
        assert_eq!(found, ["K", "Amount", "AMOUNT"]);
    };
    // SQL Server's CREATE TABLE takes `SPARSE` and `FILESTREAM` columns, `FILESTREAM_ON`, and
    // `ON` a filegroup, before `WITH` its options or named `Date`, which is no reserved word.
    #[ignore = "src/engine/workaround.rs declared_list, without_sparse_or_filestream, without_storage_clauses"]
    tsql_storage_clauses: for sql in [
        "create table t (a int sparse null)",
        "create table t (a varbinary(max) filestream)",
        "create table t (a int) filestream_on fg",
        "create table t (a int) on [primary] with (data_compression = page)",
        "create table t (a int) on date",
    ] {
        assert!(parse_one(sql, TSQL).is_ok(), "{sql}");
    };
    // T-SQL ends a statement with `;` or none (SQL Server's Transact-SQL syntax conventions).
    #[ignore = "src/engine/workaround.rs stop"]
    tsql_statement_without_semicolon: assert_eq!(parse("select 1 select 2", TSQL).map(|all| all.len()).ok(), Some(2));
    // T-SQL's `IF` holds the statement after its condition.
    #[ignore = "nowhere yet"]
    tsql_if_reads_its_statement: {
        let tree = parse_one("if (1 = 1) insert into t select k from u", TSQL).expect("it parses");
        assert!(tree.dfs().any(|expression| matches!(expression, Expression::Insert(_))));
    };
    // MINUS is no set operator of DuckDB, PostgreSQL or T-SQL, whose set operators are UNION,
    // INTERSECT and EXCEPT (DuckDB's *Set Operations*, PostgreSQL's *Combining Queries*, SQL
    // Server's *Set Operators*), nor a reserved word of any: after an expression, it is its alias.
    // Not filed; handled by the fork, 34e1de7, whose tokenizer of these three dialects has no
    // keyword MINUS.
    minus_is_a_name: for dialect in [TSQL, DuckDB, PostgreSQL] {
        let tree = parse_one("select a minus from s.t", dialect).expect("it parses");
        assert!(!tree.dfs().any(|expression| matches!(expression, Expression::Except(_))), "{dialect:?}");
    };
    // A query of Snowflake, SQL Server, PostgreSQL or Redshift starts with no FROM (the syntax of
    // each one's SELECT); one that starts with FROM is DuckDB's FROM-first syntax (DuckDB's *FROM
    // and JOIN Clauses*). Databricks is left out: its SQL pipe syntax starts a query with FROM.
    // Not filed.
    #[ignore = "nowhere yet: no answer to SQL that the dialect accepts is wrong, as none starts a query with FROM"]
    a_query_starts_with_from_only_where_its_dialect_allows: for dialect in [Snowflake, TSQL, PostgreSQL, Redshift] {
        assert!(parse_one("from s.t", dialect).is_err(), "{dialect:?}");
    };
    // PostgreSQL's locking clause takes the lock strengths UPDATE, NO KEY UPDATE, SHARE and KEY
    // SHARE (PostgreSQL's *SELECT*, *The Locking Clause*); `Location::closer` ends the clause before
    // each. Not filed.
    #[ignore = "nowhere yet: refused unparsed"]
    postgresql_lock_strengths: for strength in ["update", "no key update", "share", "key share"] {
        assert!(parse_one(&format!("select a from s.t for {strength}"), PostgreSQL).is_ok(), "{strength}");
    };
    // ORDER BY and LIMIT may be attached to a query in parentheses (PostgreSQL's *Combining
    // Queries*), whose ORDER BY then decides which rows the LIMIT keeps: a use of the column that
    // it orders by, as without the parentheses. Not filed.
    #[ignore = "nowhere yet: no rows edge from its ORDER BY (docs/differences.md)"]
    order_of_a_parenthesized_query: {
        let found = analysis(PostgreSQL, &[("s.t", &["a", "c"])], "(select a, c from s.t) order by c limit 3");
        assert!(found.column_uses.iter().any(|u| u.context == ColumnUseContext::Order), "{:?}", uses(&found));
    };
    // A branch of a set operation in parentheses may hold an ORDER BY (PostgreSQL's *Combining
    // Queries*), and its clauses read the columns of its own FROM: `b` and `c` are those of `s.t`,
    // as they are without that ORDER BY. Not filed.
    #[ignore = "nowhere yet: an unresolved_reference gap (docs/differences.md)"]
    order_of_a_parenthesized_branch: {
        let tables: &[(&str, &[&str])] = &[("s.t", &["a", "b", "c"]), ("s.u", &["a"])];
        let sql = "(select a from s.t where b > 0 order by c) union all select a from s.u";
        let found = analysis(PostgreSQL, tables, sql);
        let references = found.column_uses.iter().flat_map(|u| &u.references).map(|used| &used.reference);
        assert_eq!(named(references), ["s.t.b", "s.t.c"]);
    };
    // The second branch of an INTERSECT or an EXCEPT filters in parentheses as without them (SQL's
    // <query primary>): what it reads is of the table of its own FROM. Not filed.
    #[ignore = "src/engine/workaround.rs unparenthesized"]
    filtering_branch_in_parentheses: for operation in ["intersect", "except"] {
        let tables: &[(&str, &[&str])] = &[("s.t", &["a"]), ("s.u", &["a"])];
        let found = analysis(PostgreSQL, tables, &format!("select a from s.t {operation} (select a from s.u)"));
        let references = found.column_uses.iter().flat_map(|u| &u.references).map(|used| &used.reference);
        assert_eq!(named(references), ["s.u.a"], "{operation}");
    };
    // Any later branch of a set operation filters in parentheses as without them (SQL's <query
    // primary>): `b` is of the table of its own FROM. Not filed.
    #[ignore = "src/engine/workaround.rs unparenthesized"]
    filter_of_a_later_branch_in_parentheses: for operation in ["union all", "union", "intersect", "except"] {
        let tables: &[(&str, &[&str])] = &[("s.t", &["a"]), ("s.u", &["a", "b"])];
        let sql = format!("select a from s.t {operation} (select a from s.u where b > 0)");
        let found = analysis(PostgreSQL, tables, &sql);
        let references = found.column_uses.iter().flat_map(|u| &u.references).map(|used| &used.reference);
        assert!(named(references).contains(&"s.u.b".to_string()), "{operation}");
    };
    // A set operation joins two whole queries (SQL's <query expression body>), and the parentheses
    // of a subquery end it, whether a condition compares it or a join reads it, whose alias
    // Snowflake and Databricks let one leave out: the query is the UNION. Not filed.
    #[ignore = "workaround::operands"]
    set_operation_after_a_subquery: {
        let compared = ["where k =", "where not", "group by k having k >"];
        let compared = ALL.iter().flat_map(|dialect| compared.map(|clause| (*dialect, clause)));
        for (dialect, clause) in compared.chain([(Snowflake, "cross join"), (Databricks, "cross join")]) {
            let sql = format!("select k from s.t {clause} (select max(k) from s.u) union all select k from s.w");
            assert!(matches!(parse_one(&sql, dialect), Ok(Expression::Union(_))), "{dialect:?}: {sql}");
        }
    };
    // IN takes a query (SQL's <in predicate value>), a set operation whose first branch is in
    // parentheses with its own LIMIT among them: `k` is read in each branch. Not filed.
    #[ignore = "workaround::subqueried"]
    set_operation_in_an_in_after_a_parenthesized_branch: {
        let tables: &[(&str, &[&str])] = &[("s.t", &["k"]), ("s.u", &["k"]), ("s.w", &["k"])];
        let sql = "select k from s.t where k in ((select k from s.u limit 1) union all select k from s.w)";
        let found = analysis(PostgreSQL, tables, sql);
        let references = named(found.column_uses.iter().flat_map(|u| &u.references).map(|used| &used.reference));
        assert!(["s.u.k", "s.w.k"].iter().all(|k| references.contains(&k.to_string())), "{references:?}");
    };
    // ARRAY makes an array of the rows of the query in its parentheses (PostgreSQL's *Array
    // Constructors*), which reads `z` as any subquery does. Not filed.
    #[ignore = "workaround::arrays"]
    query_of_an_array: {
        let tables: &[(&str, &[&str])] = &[("s.t", &["k", "x"]), ("s.u", &["z"])];
        let found = analysis(PostgreSQL, tables, "select k from s.t where x = array(select z from s.u)");
        let references = named(found.column_uses.iter().flat_map(|u| &u.references).map(|used| &used.reference));
        assert!(references.contains(&"s.u.z".to_string()), "{references:?}");
    };
    // A window that names another takes its PARTITION BY and its ORDER BY (PostgreSQL's *SELECT*,
    // *WINDOW Clause*): a sum over `w` is computed over `v`'s partitions too. Not filed.
    #[ignore = "workaround::written_out"]
    window_that_names_another: {
        let sql = "select sum(k) over w as n from s.t window v as (partition by a), w as (v)";
        assert_eq!(upstream(&analysis(PostgreSQL, TU, sql), 0), ["s.t.a", "s.t.k"]);
    };
    // The windows of a WINDOW clause are for the functions of its SELECT's ORDER BY as for those of
    // its list (PostgreSQL's *SELECT*, *WINDOW Clause*), and for those of its QUALIFY (DuckDB's
    // *Window Functions*): each clause reads `a`, as it does by the window in its OVER. Not filed.
    #[ignore = "workaround::windowed"]
    window_named_outside_the_select_list: for (dialect, sql) in [
        (PostgreSQL, "select k from s.t window w as (partition by a) order by row_number() over w limit 3"),
        (DuckDB, "select k from s.t window w as (partition by a) qualify row_number() over w = 1"),
    ] {
        let found = analysis(dialect, TU, sql);
        let clauses = [ColumnUseContext::Order, ColumnUseContext::Qualify];
        let clause = found.column_uses.iter().filter(|u| clauses.contains(&u.context));
        assert_eq!(named(clause.flat_map(|u| &u.references).map(|used| &used.reference)), ["s.t.a"], "{sql}");
    };
    // The keys of a window that a function names are those of its OVER (PostgreSQL's *SELECT*,
    // *WINDOW Clause*), a subquery among them. Not filed.
    #[ignore = "nowhere yet: no edge from what the subquery reads (docs/differences.md)"]
    subquery_of_a_named_window: {
        let sql = "select sum(k) over w as n from s.t window w as (partition by (select max(x) from s.u))";
        assert_eq!(upstream(&analysis(PostgreSQL, TU, sql), 0), ["s.t.k", "s.u.x"]);
    };
    // A WITH's CTEs serve the query that follows it, a query in parentheses with its own ORDER BY,
    // LIMIT or OFFSET among them (PostgreSQL's *SELECT* and *WITH Queries*): `c` reads `s.t`. The
    // engine's tree holds no WITH there, in DuckDB and Snowflake too. Not filed.
    #[ignore = "nowhere yet: an unknown_relation gap (docs/differences.md)"]
    ctes_before_a_parenthesized_query_with_a_tail: assert_eq!(upstream(&analysis(PostgreSQL, &[("s.t", &["a", "b"])], "with c as (select a, b from s.t) (select a from c where b > 0) offset 1"), 0), ["s.t.a"]);
    // A name in the select list is a column of the FROM before it is the alias of another output
    // column (Databricks's *Name resolution*, Snowflake's *Object name resolution*, Redshift's
    // *SELECT list*; DuckDB runs it so, and PostgreSQL and T-SQL give an alias no such use): `b` is
    // `s.t.b`, whatever `a as b` says. Not filed.
    #[ignore = "nowhere yet: the edge comes from the alias's column (docs/differences.md)"]
    alias_named_as_a_column: for dialect in [PostgreSQL, TSQL, DuckDB, Snowflake, Databricks, Redshift] {
        let found = analysis(dialect, &[("s.t", &["a", "b"])], "select a as b, b as c from s.t");
        assert_eq!(upstream(&found, 1), ["s.t.b"], "{dialect:?}");
    };
}
