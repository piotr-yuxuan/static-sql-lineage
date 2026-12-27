// SPDX-License-Identifier: EUPL-1.2
//! The engine's suite: a row per fault of polyglot-sql's parser that bears on the answers, filed or
//! not, each named after its issue where it has one and calling the engine, never the
//! binary. A row's expectation is a behavior: one that its issue states, or that SQL's or
//! the dialect's documented rule gives, cited in its comment, or a place or a spelling that
//! the SQL text shows; never the engine's output. A fault for which none can be stated has
//! no row. A row is ignored while the engine of our build fails it, its reason saying where
//! the fault is handled. A fact that the engine has no variant for yet is read through its
//! `Debug` text.

use DialectType::{Databricks, DuckDB, PostgreSQL, Redshift, Snowflake, TSQL};
use polyglot_sql::expressions::Expression;
use polyglot_sql::traversal::ExpressionWalk;
use polyglot_sql::{DialectType, is_aggregate, parse, parse_one};

#[macro_use]
#[path = "protocol/rows.rs"]
mod rows;

/// The dialects of the build.
const ALL: [DialectType; 6] = [Snowflake, TSQL, DuckDB, PostgreSQL, Redshift, Databricks];

/// The `Debug` text of the tree of `sql` in `dialect`.
fn printed(sql: &str, dialect: DialectType) -> String {
    format!("{:?}", parse_one(sql, dialect).unwrap_or_else(|error| panic!("{sql}: {error}")))
}

/// Whether the first item of the select list of `sql`, a T-SQL `SELECT`, is an alias named
/// `total`.
fn aliased_total(sql: &str) -> bool {
    let Ok(Expression::Select(select)) = parse_one(sql, TSQL) else { panic!("{sql} is no select") };
    matches!(&select.expressions[0], Expression::Alias(alias) if alias.alias.name == "total")
}

cases! {
    polyglot_561: for clause in ["", " rename (a as z)", " replace (a + 1 as a)"] {
        assert!(parse_one(&format!("select * ilike '%a%'{clause} from s.t"), Snowflake).is_ok(), "{clause}");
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
    // T-SQL's `IF` takes a condition and then a statement (SQL Server's IF...ELSE): text that
    // ends within the condition or right after it is no statement. Not filed.
    #[ignore = "src/engine/workaround.rs with_ended_if"]
    tsql_if_without_a_statement: for sql in ["if (1 = 1)", "if (1 = 1", "if ("] {
        assert!(parse_one(sql, TSQL).is_err(), "{sql}");
    };
    // SQL Server's CREATE TABLE puts a table on a filegroup or on a partition scheme by `ON`.
    tsql_on_a_filegroup: for sql in ["on [primary]", "on ps_a (a)", "on \"default\""] {
        assert!(parse_one(&format!("create table t (a int) {sql}"), TSQL).is_ok(), "{sql}");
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
    // A comment is a separator in SQL's grammar; `/*+ ... */` is a hint only right after a
    // `SELECT`, in a dialect that reads hints, and a comment elsewhere.
    #[ignore = "src/engine/workaround.rs uncommented"]
    hint_in_an_expression: for dialect in ALL {
        for sql in ["select a /*+ x */ from s.t", "select a + /*+ x */ k as c from s.t"] {
            assert!(parse_one(sql, dialect).is_ok(), "{dialect:?}: {sql}");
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
    // As above: `s.t cross join s.u` is a `table_source`, so that the pivot after it reads both. So it does in
    // Databricks and in DuckDB, where `select * from s cross join u pivot (max(a) for b in (1))` gives the columns
    // of `s` too. Not filed.
    #[ignore = "src/engine/workaround.rs joined_and_pivots"]
    a_pivot_after_a_cross_join_reads_the_join: for dialect in [TSQL, Databricks, DuckDB] {
        let sql = "select * from s.t cross join s.u pivot (sum(x) for a in ([1]))";
        let sql = if dialect == TSQL { sql.to_string() } else { sql.replace("[1]", "1") };
        let Ok(Expression::Select(select)) = parse_one(&sql, dialect) else { panic!("{sql} is no select") };
        assert!(matches!(select.joins[0].this, Expression::Table(_)), "{sql}");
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
    // Not filed.
    #[ignore = "src/engine/workaround.rs minus_as_a_name"]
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
    // A set operation joins two whole queries (SQL's <query expression body>), and the parentheses
    // of a subquery end it, whether a condition compares it or a join reads it, whose alias
    // Snowflake and Databricks let one leave out: the query is the UNION. Not filed.
    #[ignore = "src/engine/workaround.rs operands"]
    set_operation_after_a_subquery: {
        let compared = ["where k =", "where not", "group by k having k >"];
        let compared = ALL.iter().flat_map(|dialect| compared.map(|clause| (*dialect, clause)));
        for (dialect, clause) in compared.chain([(Snowflake, "cross join"), (Databricks, "cross join")]) {
            let sql = format!("select k from s.t {clause} (select max(k) from s.u) union all select k from s.w");
            assert!(matches!(parse_one(&sql, dialect), Ok(Expression::Union(_))), "{dialect:?}: {sql}");
        }
    };
    // A branch of a set operation may be another in parentheses (SQL's <query primary>), whose own
    // first branch stands in some. Not filed.
    #[ignore = "nowhere yet: refused unparsed"]
    set_operation_after_one_in_parentheses: for dialect in ALL {
        let sql = "select k from s where k in (((select k from s) union select k from u) except select k from w)";
        assert!(parse_one(sql, dialect).is_ok(), "{dialect:?}");
    };
    // ARRAY makes an array of the rows of the query in its parentheses (PostgreSQL's *Array
    // Constructors*), which may begin with its WITH. Not filed.
    #[ignore = "src/engine/workaround.rs arrays"]
    query_of_an_array: for dialect in [PostgreSQL, DuckDB] {
        let sql = "select k from s.t where x = array(with c as (select z from s.u) select z from c)";
        assert!(parse_one(sql, dialect).is_ok(), "{dialect:?}");
    };
    // A WITH's CTEs serve the query that follows it, a query in parentheses with its own ORDER BY,
    // LIMIT or OFFSET among them (PostgreSQL's *SELECT* and *WITH Queries*): the tree holds that of
    // `c`, which reads `s.t`. Not filed.
    #[ignore = "nowhere yet: an unknown_relation gap (docs/reference/differences.md)"]
    ctes_before_a_parenthesized_query_with_a_tail: for dialect in [PostgreSQL, DuckDB, Snowflake] {
        let sql = "with c as (select a, b from s.t) (select a from c where b > 0) offset 1";
        assert!(printed(sql, dialect).contains("name: \"t\""), "{dialect:?}");
    };
    // SQL Server reads a string before `=` in a select list as its column's alias, a form that
    // its deprecated features list as "String literals as column aliases", `'string_alias' =
    // expression`.
    tsql_string_alias_before_its_expression: assert!(aliased_total("select 'total' = a from t"));
    // `N'...'` is a national string of the same text: before `=`, the same alias.
    #[ignore = "src/engine/workaround.rs string_aliased"]
    tsql_national_string_alias_before_its_expression: assert!(aliased_total("select N'total' = a from t"));
    // A step stands at its `SELECT`: in the first query, the derived table at 1:16, the offset 15; in
    // the second, the subquery at the offset 30; in the third, the second branch at the offset 24.
    #[ignore = "src/engine/workaround.rs unplaced_queries"]
    step_place: for (sql, start) in [
        ("select x from (select a as x from s.t) d", 15),
        ("select k from s.t where k in (select x from s.u)", 30),
        ("select k from s.t union select k from s.u", 24),
    ] {
        assert!(printed(sql, Snowflake).contains(&format!("start: {start},")), "{sql}");
    };
    // The derived table of `select v.id from (values (1, 'a')) as v (id, name)` stands at its
    // `VALUES`, 1:19, the offset 18, as one of a `SELECT` stands at its `SELECT` (row
    // `step_place`).
    #[ignore = "src/engine/workaround.rs unplaced_values"]
    values_step_place: {
        assert!(printed("select v.id from (values (1, 'a')) as v (id, name)", Snowflake).contains("start: 18,"));
    };
    // A quoted item of a view's column list names that exact case, quoted, at its place, 15.
    #[ignore = "src/engine/workaround.rs view_columns"]
    view_column_list: {
        let Ok(Expression::CreateView(v)) = parse_one("create view v (\"a\") as select 1", Snowflake) else { panic!() };
        assert!(v.columns[0].name.quoted && v.columns[0].name.span.is_some_and(|span| span.start == 15));
    };
    // SQL Server's FROM takes `user_defined_function` as `[ schema_name. ] function_name`, each
    // part an identifier that brackets may delimit, a dot inside one included: the call keeps its
    // name's parts, `dbo` and `my.udf`, or the span of `[dbo].[my.udf]`, from the offset 16 to 30,
    // exclusive.
    #[ignore = "src/engine/workaround.rs name_written"]
    function_name_parts: {
        let found = parse_one("select f.k from [dbo].[my.udf](1) as f", TSQL).expect("it parses");
        let call = found.dfs().find_map(|e| if let Expression::Function(c) = e { Some(c) } else { None }).expect("a call");
        let parts: Vec<&str> = call.qualified_name.iter().map(|part| part.name.as_str()).collect();
        assert!(parts == ["dbo", "my.udf"] || call.span.is_some_and(|span| span.start == 16 && span.end == 30), "{parts:?}");
    };
    // Snowflake's CONNECT_BY_ROOT takes a column, `CONNECT_BY_ROOT <column_name>`: its name stands at
    // the offset 23. Not filed.
    #[ignore = "src/engine/workaround.rs worded"]
    name_after_connect_by_root: {
        let sql = "select connect_by_root a as r from s.t connect by prior k = p";
        assert!(printed(sql, Snowflake).contains("start: 23,"));
    };
    // Functions that each product lists among its aggregate ones: Databricks' *Built-in functions*, Snowflake's
    // *Aggregate functions*. Not filed.
    #[ignore = "nowhere yet: `GROUP BY ALL` groups by them, which gives `rows` edges too many"]
    aggregates_of_one_product: for (dialect, names) in [
        (Databricks, "try_sum percentile_approx some first_value histogram_numeric count_min_sketch hll_sketch_agg"),
        (Snowflake, "minhash array_union_agg bitor_agg"),
    ] {
        for name in names.split(' ') {
            let Ok(Expression::Select(select)) = parse_one(&format!("select {name}(a) from t"), dialect) else { panic!("{name}") };
            assert!(is_aggregate(&select.expressions[0]), "{name}");
        }
    };
    // The key of JSON_OBJECTAGG is an expression (PostgreSQL's *Aggregate Functions*), a column here,
    // whose name stands at the offset 22. Not filed.
    #[ignore = "src/engine/workaround.rs worded"]
    key_of_a_json_aggregate: {
        assert!(printed("select json_objectagg(k: a) as o from s.t", PostgreSQL).contains("start: 22,"));
    };
    // The bounds of a slice are two expressions (PostgreSQL's *Accessing Arrays*), columns here, the
    // second at the offset 11. Not filed.
    #[ignore = "src/engine/workaround.rs arrowed"]
    postgresql_slice_between_columns: {
        assert!(printed("select a[b:c] from s.t", PostgreSQL).contains("start: 11,"));
    };
    // Redshift's *Mathematical operator symbols*: `@` is the absolute value of what follows it, `a` here,
    // at the offset 9. Not filed.
    #[ignore = "src/engine/workaround.rs absolute"]
    redshift_absolute_value: {
        assert!(printed("select @ a from t", Redshift).contains("start: 9,"));
    };
    // PostgreSQL has no lambda: `->` takes a field of what stands before it, a column here (PostgreSQL's *JSON
    // Functions and Operators*), also among the arguments of a function. Not filed.
    #[ignore = "src/engine/workaround.rs arrowed"]
    postgresql_arrow_in_a_function: {
        assert!(!printed("select f(a -> 'k') from t", PostgreSQL).contains("Lambda"));
    };
    // The index of an element stands in square brackets (Snowflake's *Accessing elements of an array*); it is a
    // name here, at the offset 11. Not filed.
    #[ignore = "src/engine/workaround.rs indexed"]
    snowflake_index_in_a_path: {
        assert!(printed("select a:x[b] from t", Snowflake).contains("start: 11,"));
    };
    // A quoted identifier is a name, never a key word (PostgreSQL's *Lexical Structure*); and `list` is no word
    // that DuckDB reserves (its *Keywords and Identifiers*), so that `list[1]` is an element of the column
    // (run). Not filed.
    #[ignore = "src/engine/workaround.rs paired"]
    name_that_is_a_word: for (sql, dialect) in
        [("select \"now\" from t", PostgreSQL), ("select list[1] from t", DuckDB), ("select \"array\"[1] from t", DuckDB)]
    {
        let named = |node: &Expression| matches!(node, Expression::Column(_) | Expression::Identifier(_));
        assert!(parse_one(sql, dialect).is_ok_and(|tree| tree.dfs().any(named)), "{sql}");
    };
    // Databricks' *VALUES clause*: `VALUES (...) [, ...] [table_alias]`: `v` stands at the offset 28. Not
    // filed.
    #[ignore = "src/engine/workaround.rs unplaced_name"]
    alias_of_values_without_parentheses: {
        assert!(printed("select x from values (1) as v (x)", Databricks).contains("start: 28,"));
    };
    // Snowflake's *SELECT*: `[<object_name>|<alias>.]*`, a relation's name being of several parts: `p`
    // stands at the offset 7, `s` at the offset 9. Not filed.
    #[ignore = "src/engine/workaround.rs qualified"]
    qualified_star: {
        assert!(printed("select p.s.* from t", Snowflake).contains("end: 8,"));
    };
    // DuckDB takes a qualified name in `EXCLUDE (s.k)` (run): `s` and `k` are two names. Not filed.
    #[ignore = "src/engine/workaround.rs qualified"]
    qualified_name_that_a_star_leaves_out: {
        assert!(!printed("select * exclude (s.k) from s", DuckDB).contains("\"s.k\""));
    };
    // A quoted name keeps its case (PostgreSQL's *Lexical Structure*), that of a window among them. Not
    // filed.
    #[ignore = "src/engine/workaround.rs written"]
    quoted_window_name: {
        assert!(printed("select sum(a) over \"W\" from t window \"W\" as (order by b)", PostgreSQL).contains("quoted: true"));
    };
    // Redshift's FROM walks into a value with the name of its index, `o.items AS f AT i` (Redshift's
    // *Querying semi-structured data*): the path has two names, the second at the offset 23, as it has
    // without `AT i`. Not filed.
    #[ignore = "src/engine/workaround.rs path_in_one_name"]
    redshift_navigation_with_an_index: {
        assert!(printed("select f from s.t o, o.items as f at i", Redshift).contains("start: 23,"));
    };
    // Redshift's FROM: `UNPIVOT expression AS value_alias [ AT attribute_alias ]`, the expression a
    // `SUPER` value of a relation that the `FROM` names before it, as `UNPIVOT c.c_orders[0] AS
    // val`: `v` and `a` are two names. Not filed.
    #[ignore = "src/engine/workaround.rs walked"]
    redshift_super_unpivot: {
        let tree = printed("select o.k, v from s.t o, unpivot o.items as v at a", Redshift);
        assert!(!tree.to_lowercase().contains("\"v at a\""), "{tree}");
    };
    // A set operation takes the one before it for its first branch, whatever that one holds (DuckDB's *Set
    // Operations*; run): the last one here is the outermost. Not filed.
    #[ignore = "src/engine/workaround.rs overreaching"]
    from_first_branch_takes_what_follows: {
        let tree = parse_one("select k from s union all from u except select k from w", DuckDB).expect("it parses");
        assert!(matches!(tree, Expression::Except(_)));
    };
    // INTERSECT takes its branches before UNION and EXCEPT do (DuckDB's *Set Operations*, run; PostgreSQL's
    // *Combining Queries*; SQL Server's, Snowflake's, Redshift's and Databricks's set operators): the UNION is the
    // outermost. Not filed.
    #[ignore = "src/engine/workaround.rs compared"]
    intersect_takes_its_branches_first: for dialect in [DuckDB, PostgreSQL, TSQL, Snowflake, Redshift, Databricks] {
        let tree = parse_one("select k from s union all select k from u intersect select k from w", dialect).expect("it parses");
        assert!(matches!(tree, Expression::Union(_)), "{dialect:?}");
    };
    // DuckDB's PIVOT statement reads a relation, `PIVOT <dataset> ON ...`, `s.t` here (DuckDB's
    // *Pivot Statement*). Not filed.
    #[ignore = "src/engine/workaround.rs pivoted"]
    duckdb_pivot_statement_reads_a_relation: {
        let tree = parse_one("pivot s.t on a using sum(k)", DuckDB).expect("it parses");
        assert!(tree.dfs().any(|expression| matches!(expression, Expression::Table(_))));
    };
}
