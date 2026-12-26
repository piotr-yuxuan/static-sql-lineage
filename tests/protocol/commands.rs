// SPDX-License-Identifier: EUPL-1.2
//! The commands `graph`, `trace`, `uses` and `outline`, run as a caller runs them on the scripts of
//! `tests/scripts/`, as `docs/protocol.md` gives them. Expectations from plans 008 and 009,
//! the probe's observations of the scripts of SQL Server's tools, the rulings and the Answer
//! entry; and the README's examples.

use std::process::Output;

use serde_json::{Value, json};

use super::scenarios::DECLARED;
use super::{
    all_of, assert_refused, assert_says, assert_usage_error, command, fed, lacks, lines, printed_json, read, stdout,
    traced, walked,
};

/// Asserts that the command of the transcript `name` of `tests/scripts/expected/`, its
/// arguments split at spaces, prints from the repository's root what follows it there, byte
/// for byte.
#[track_caller]
fn prints(name: &str) {
    let file = read(&format!("tests/scripts/expected/{name}.txt"));
    let (command, expected) = transcript(&file).expect("the file is a transcript");
    assert_eq!(stdout(&command.split_whitespace().collect::<Vec<_>>()), expected, "{command}");
}

/// The command of the transcript `text`, the arguments after `$ static-sql-lineage ` on its
/// first line, and what follows that line; none for a text whose first line is no command.
fn transcript(text: &str) -> Option<(&str, &str)> {
    let (first, printed) = text.split_once('\n')?;
    Some((first.strip_prefix("$ static-sql-lineage ")?, printed))
}

/// The command of a `console` block that holds it alone, after `$ static-sql-lineage `, with
/// the language and the text of the `mermaid` or `dot` block right after it, from `after`, the
/// text after the `console` block's first line; none for any other block.
fn drawing(after: &str) -> Option<(&str, &str, &str)> {
    let (command, rest) = after.split_once("\n```\n\n```")?;
    let command = command.strip_prefix("$ static-sql-lineage ").filter(|command| !command.contains('\n'))?;
    let (language, drawn) = rest.split_once('\n')?;
    ["mermaid", "dot"].contains(&language).then_some((command, language, drawn.split_once("```")?.0))
}

/// The path of `name` in the tests' scratch directory, written with `sql`.
pub(super) fn scratch(name: &str, sql: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, sql).expect("a scratch script");
    path.display().to_string()
}

/// A DuckDB script whose names hold a line break, `<` and `>`: a declaration, a view that
/// reads it, and a view that reads a relation that no script declares.
const ODD: &str = "create table \"s\nt\" (\"x\ny\" int);\ncreate view \"Odd<b>x\" as select \"x\ny\" from \"s\nt\";\n\
                   create view w as select z from \"u\nv\";\n";

/// The binary's output for `graph` and `arguments`, run from the repository's root.
fn graph(arguments: &[&str]) -> Output {
    command(&[&["graph"], arguments].concat())
}

/// The lines that `graph` prints for `arguments`, which it does not refuse.
fn printed(arguments: &[&str]) -> Vec<String> {
    lines(&[&["graph"], arguments].concat())
}

/// The lines that `graph` prints for the scripts at `paths` in T-SQL.
fn tsql(paths: &[&str]) -> Vec<String> {
    printed(&[&["--dialect", "tsql"], paths].concat())
}

/// The ids of the writes among `lines`, the first word of each line that is no finding.
fn ids(lines: &[String]) -> Vec<&str> {
    let writes = lines.iter().filter(|line| !line.split(' ').next().is_some_and(|word| word.ends_with(':')));
    writes.filter_map(|line| line.split(' ').next()).collect()
}

cases! {
    a_command_without_a_dialect_is_refused: {
        assert_usage_error(&graph(&["tests/scripts/tsql"]), "--dialect");
        let unbuilt = graph(&["--dialect", "bigquery", "tests/scripts/tsql"]);
        assert_usage_error(&unbuilt, "bigquery");
        assert_usage_error(&unbuilt, "snowflake, tsql, duckdb");
        assert!(!tsql(&["tests/scripts/tsql"]).is_empty());
    };
    an_unknown_command_is_refused:
        assert_usage_error(&command(&["migrate", "--dialect", "tsql", "tests/scripts/tsql"]), "migrate");
    an_unknown_option_is_refused: {
        assert_usage_error(&graph(&["--dialect", "tsql", "--verbose", "tests/scripts/tsql"]), "--verbose");
        assert!(!tsql(&["tests/scripts/tsql"]).is_empty());
    };
    double_dash_ends_the_options: assert_eq!(
        stdout(&["graph", "--dialect", "duckdb", "--", "examples/tpch"]),
        stdout(&["graph", "--dialect", "duckdb", "examples/tpch"])
    );
    a_path_that_does_not_exist_is_refused: {
        let path = "tests/scripts/tsql/none.sql";
        assert_refused(&graph(&["--dialect", "tsql", path]), path);
        assert!(!tsql(&["tests/scripts/tsql/02-views.sql"]).is_empty());
    };
    // `go`, `GO 2` and `GO` end batches; `GO` in a comment or a string, and `[GO]`, do not.
    // The `INSERT` grows over the line of its `SELECT`, which starts a line.
    tsql_batches_end_at_go: prints("graph-05-load");
    tsql_sqlcmd_lines_end_a_batch: prints("graph-06-sqlpackage");
    // `COMMIT` and `WAITFOR` start statements: the `INSERT`s before them end there.
    tsql_transaction_words_end_a_statement: prints("graph-15-transaction");
    // polyglot stops after the `IF`'s condition, at `INSERT` or `ROLLBACK`: each a statement of
    // its own, the conditions and the `ROLLBACK` skipped. The `INSERT` of `dbo.t` reads `dbo.d`.
    tsql_a_statement_after_an_if_on_its_line_is_read: prints("graph-16-if-on-a-line");
    // An `IF` whose text ends within its condition or right after it holds no statement: each
    // is skipped, and the write after it read, past `GO` or on the next line.
    tsql_a_write_on_the_line_after_an_if_is_read: prints("graph-25-if-alone");
    // Comments bear on nothing, `/*+ ... */` in an expression and a line before `s.*` too: the
    // writes are read and none refused.
    tsql_comments_in_a_script_bear_on_nothing: prints("graph-26-comments");
    // Snowflake's `COPY GRANTS` and tags bear on no lineage: the writes, a parenthesized
    // branch's too, are read and none refused.
    snowflake_copy_grants_and_tags_in_a_script_bear_on_nothing: prints("graph-snowflake-06-clauses");
    // A refused write is reported with its place, and SQL Server's `INSERT` without `INTO`,
    // its `SELECT` on the next line, is one write.
    a_refused_write_is_reported_with_its_place: {
        let path = "tests/scripts/tsql/08-refused.sql";
        let found = tsql(&[path]);
        let writes = [(1, "dbo.StageA"), (2, "dbo.Source"), (4, "dbo.StageA")]
            .map(|(line, read)| format!("{path}:{line}:1 dbo.StageA <- {read}"));
        assert_eq!(found[..3], writes);
        // An `UPDATE` that T-SQL refuses, its value missing, is reported; the `IF` and the `DROP
        // VIEW` on one line, and a refused `ALTER TABLE`, which is no write, are counted.
        assert!(found[3].starts_with(&format!("refused: {path}:7:1 ")), "{found:?}");
        // At the place in the file where polyglot stops, on the `UPDATE`'s line, not its place in
        // the statement.
        assert!(found[3].contains(", at 7:") && !found[3].contains("line 1"), "{found:?}");
        assert_eq!(found[4..], ["skipped: 3 (ALTER TABLE 1, DROP VIEW 1, IF 1)"]);
    };
    // So is a procedure, whose `INSERT` is no write of the script.
    tsql_a_view_is_read_whole: prints("graph-07-routines");
    // `outline`'s line `columns: ` lists nothing when the answer's columns are known and none, as
    // those of an update that sets only a column that its target lacks.
    an_outline_of_an_update_of_no_column_of_its_target_lists_none: {
        let path = "tests/scripts/snowflake/07-update.sql";
        let found = walked("outline", "snowflake", &format!("{path}:3:1"), &[path]);
        assert!(found.contains(&"columns: ".to_string()), "{found:?}");
    };
    // `USE`, two `SET`s, the existence test and its `DROP VIEW`: four statements skipped, and
    // `USE`, which sets the defaults.
    tsql_preamble_is_skipped: prints("graph-02-views");
    // The write is named by its `EXEC`'s place.
    tsql_existence_check_is_read: prints("graph-03-existence-check");
    // `EXEC` of a string or a variable, `sp_executesql` of a variable or of a string that
    // does not parse; `DECLARE` and a procedure's `EXEC` skipped.
    other_dynamic_sql_is_not_read: prints("graph-04-dynamic");
    // A UTF-8 BOM, UTF-16 LE and UTF-16 BE, each with CRLF: one text, one place for each
    // token, in characters past an accented letter and before CRLF, the BOM not counted.
    a_bom_and_utf16_are_decoded: {
        prints("graph-11-utf8-bom");
        prints("graph-12-utf16le");
        prints("graph-13-utf16be");
    };
    // Windows-1252, with no BOM, is not UTF-8: reported by its path, and the others read.
    a_file_that_does_not_decode_is_reported: prints("graph-14-cp1252-02-views");
    // Its files ending `.sql`, in any case, at any depth, sorted by path; `notes.txt` is not
    // read.
    a_directory_is_read_in_path_order: prints("graph-order");
    // `USE SCHEMA SALES.MART` sets both defaults; `USE SCHEMA STAGE` keeps the database.
    snowflake_use_of_a_qualified_schema: prints("graph-snowflake-02-use");
    // A pivot and an unpivot read the relation that they turn, through a chain of them, and a pivot
    // that follows a join leaves the join's relations read, `IDENTIFIER`'s among them; a trace goes
    // through a pivot.
    snowflake_a_pivot_reads_its_relation: prints("graph-snowflake-08-pivot");
    snowflake_a_trace_goes_through_a_pivot: prints("trace-snowflake-08-pivot-w-q1");
    // A routine's dollar-quoted body holds `;` and splits nothing; it, `DO` and `SET` are skipped.
    postgresql_dollar_quotes_split_nothing: prints("graph-postgresql-01-dollar");
    redshift_dollar_quotes_split_nothing: prints("graph-redshift-01-dollar");
    databricks_dollar_quotes_split_nothing: prints("graph-databricks-01-dollar");
    // `USE CATALOG sales` sets the schema `default`; `USE mart` and `USE DATABASE stage` set
    // the schema; `USE SCHEMA crm.core` sets both.
    databricks_use_sets_the_schema: prints("graph-databricks-03-use");
    // A `MERGE` of `*`, which answers refuse, still reads its sources and writes its target.
    graph_orders_a_merge_of_a_star: prints("graph-databricks-04-merge");
    // Given in the order b, a, c, d: the writes of `dbo.Fact`, the cycle, the two writes of
    // `vA`, then `vB`, which reads `vA`, then `vC`, which reads `dbo.Fact` and `vB`.
    graph_orders_writes_after_what_they_read: prints("graph-migration-b-a-c-d");
    // No catalog knows `dbo.Fact`: the `DELETE` still reads `vGone` in its condition.
    graph_orders_a_contribute_write_to_an_undeclared_target: prints("graph-migration-g-undeclared");
    // `vY` and `vZ` are free first: `vY`, the earlier, comes first, then `vZ`, then `vX`.
    graph_keeps_reading_order_where_free: prints("graph-migration-e-free");
    // The `UPDATE` reads its own target and waits only on the `SELECT ... INTO` before it;
    // the `INSERT` waits on both; the view that reads `dbo.Fact`, on all three.
    graph_puts_a_write_of_its_own_target_after_earlier_ones: prints("graph-migration-f-own");
    // `vA` is created, then created or altered: reported, and `vB` comes after both.
    graph_reports_a_target_replaced_twice: prints("graph-migration-b-c-d");
    // From the view to the table that the loads fill, then to the tables that they read, which
    // no write fills; the refused load of the table is met on the way.
    trace_follows_edges_to_base_relations: prints("trace-lineage-vBase-Total");
    // Each load reads the other's target: the walk comes back to its column, and stops.
    trace_stops_at_a_cycle: prints("trace-19-cycle");
    // `vShared` is reached through `vLeft` and through `vRight`; what it reads is listed once,
    // and no cycle.
    trace_lists_a_shared_column_once: prints("trace-20-diamond");
    // From a table that a load reads to the table that it fills, then to the views over it;
    // the refused load reads the table too.
    uses_follows_edges_downstream: prints("uses-lineage-Stage-Amount");
    // No write fills `dbo.Stage2`: its column is no answer's output and no edge's child, only
    // the parent of its readers' edges.
    uses_of_a_base_column_known_only_by_its_readers: prints("uses-lineage-Stage2-Amount");
    // SSMS's table script: two `SET`s, `ALTER TABLE` and an extended property's `EXEC`; its
    // `USE` sets the defaults, and its `CREATE TABLE` declares. Counted across files.
    graph_counts_skipped_statements: {
        prints("graph-01-tables");
        prints("graph-01-tables-02-views");
    };
    // The view's `*` reads the declared columns, the column `sparse` and `[Blob]` among them;
    // another reads a declaration placed `ON PRIMARY`, the keyword.
    declarations_feed_the_catalog: {
        prints("trace-18-storage-vDoc-sparse");
        prints("trace-18-storage-vDoc-Blob");
        prints("trace-18-storage-vBare-Id");
    };
    // `s` and `u` in a file, then `S`, a refused write and `u` again in another: the
    // findings in reading order, `S` declared twice at its own file's place, before the
    // refused write, `u` refused in each, after it.
    graph_finds_a_relation_declared_again_in_another_file: prints("graph-duckdb-declared");
    // `s` with one column, then with two: which it has is unknown, in either order.
    // Claim: catalog.NeverOneOfTwo
    trace_keeps_neither_of_two_declarations_that_differ: {
        prints("trace-duckdb-declared-t-c");
        // The refused statements are told in reading order, the gap before them in both.
        let files = ["1", "2"].map(|name| format!("tests/scripts/duckdb/declared/{name}.sql"));
        let [mut one, mut other] = [[1, 0], [0, 1]]
            .map(|order| walked("trace", "duckdb", "t.c", &order.map(|at: usize| files[at].as_str())));
        assert!(one[0] == other[0] && one[0].starts_with("gap: "), "{one:?}");
        one.sort();
        other.sort();
        assert_eq!(one, other);
    };
    // No declaration, edge or output names these; nor does an argument with no relation.
    an_unknown_column_is_refused: {
        assert_refused(&command(&["trace", "--dialect", "tsql", "dbo.vBase.Nope", LINEAGE]), "dbo.vBase.Nope");
        assert_refused(&command(&["uses", "--dialect", "tsql", "dbo.Missing.Id", LINEAGE]), "dbo.Missing.Id");
        assert_refused(&command(&["trace", "--dialect", "tsql", "Total", LINEAGE]), "Total");
        // A known column with no edge downstream gives a walk of no edge.
        assert_eq!(walked("uses", "tsql", "dbo.vTop.Total", &[LINEAGE]), ["skipped: 0"]);
    };
    an_unknown_write_is_refused: {
        let id = format!("{LINEAGE}/2-load.sql:9:1");
        assert_refused(&command(&["outline", "--dialect", "tsql", &id, LINEAGE]), &id);
        assert_usage_error(&command(&["outline", "--dialect", "tsql", LINEAGE]), "outline");
    };
}

#[test]
fn statements_split_at_semicolons() {
    // A `;` in a string, a comment or a `$$` body splits nothing; `;;` holds no statement.
    let snowflake = printed(&["--dialect", "snowflake", "tests/scripts/snowflake/01-ported.sql"]);
    let path = "tests/scripts/snowflake/01-ported.sql";
    let writes = [format!("{path}:2:1 V_ORDERS <- RAW.ORDERS"), format!("{path}:11:1 FACT <- V_ORDERS")];
    // The procedure is skipped; a table that polyglot refuses is a refused declaration.
    assert_eq!(snowflake[..3], [writes.as_slice(), &[format!("{path}:13:1 FACT <- FACT")]].concat());
    assert!(snowflake[3].starts_with(&format!("refused: {path}:12:1 ")), "{snowflake:?}");
    assert_eq!(snowflake[4..], ["skipped: 1 (CREATE PROCEDURE 1)"]);
    // The declaration of `raw_orders` is not skipped; its `INSERT ... VALUES` is.
    prints("graph-duckdb-01-fixture");
}

#[test]
fn write_ids_are_their_places() {
    // The path as given, then the line and the column of the write's first token, from 1:
    // past an indent.
    let path = "./tests/scripts/tsql/05-load.sql";
    let places = ["5:1", "7:1", "8:3", "11:1", "15:1"].map(|place| format!("{path}:{place}"));
    assert_eq!(ids(&tsql(&[path])), places);
}

#[cfg(unix)]
#[test]
fn a_link_to_a_directory_is_not_followed() {
    // A link to its own directory, found under it, would read the directory again and again.
    let scratch = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("links-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("a scratch directory");
    std::fs::write(scratch.join("a.sql"), "CREATE VIEW dbo.vA AS SELECT Id FROM dbo.Orders\n").expect("a script");
    std::os::unix::fs::symlink(".", scratch.join("again")).expect("a link");
    let path = scratch.display().to_string();
    let found = tsql(&[&path]);
    std::fs::remove_dir_all(&scratch).expect("the scratch directory removed");
    assert_eq!(found, [format!("{path}/a.sql:1:1 dbo.vA <- dbo.Orders"), "skipped: 0".to_string()]);
}

/// The ids of the writes that `graph` prints for `paths` in `dialect`, with `options`.
fn ordered(dialect: &str, options: &[&str], paths: &[&str]) -> Vec<String> {
    let lines = printed(&[&["--dialect", dialect], options, paths].concat());
    ids(&lines).into_iter().map(str::to_string).collect()
}

#[test]
fn a_database_option_without_a_schema_takes_the_usual_one() {
    // `vTop` reads the database's view `vBase`, named without a schema: it comes after it only
    // when the usual schema completes that name, `dbo`, `PUBLIC`, `main`, `public` or `default`.
    let scripts = [
        ("tsql", "tests/scripts/tsql/10-defaults.sql", "Sales", 3),
        ("snowflake", "tests/scripts/snowflake/03-defaults.sql", "SALES", 2),
        ("duckdb", "tests/scripts/duckdb/02-defaults.sql", "sales", 2),
        ("postgresql", "tests/scripts/postgresql/02-defaults.sql", "sales", 2),
        ("redshift", "tests/scripts/redshift/02-defaults.sql", "sales", 2),
        ("databricks", "tests/scripts/databricks/02-defaults.sql", "sales", 2),
    ];
    for (dialect, path, database, line) in scripts {
        let (top, base) = (format!("{path}:1:1"), format!("{path}:{line}:1"));
        assert_eq!(ordered(dialect, &["--database", database], &[path]), [base.clone(), top.clone()], "{dialect}");
        assert_eq!(ordered(dialect, &[], &[path]), [top, base], "{dialect}");
    }
}

/// Asserts that `graph` orders the write at line `earlier` of the script of `USE` before
/// the one at line `later`.
#[track_caller]
fn used_before(earlier: usize, later: usize) {
    let path = "tests/scripts/tsql/09-use.sql";
    let found = ordered("tsql", &[], &[path]);
    // Where the write at `line` comes among those found, if it does.
    let place = |line| found.iter().position(|id| *id == format!("{path}:{line}:1"));
    assert!(matches!((place(earlier), place(later)), (Some(earlier), Some(later)) if earlier < later), "{found:?}");
}

cases! {
    // After `USE [Sales]`, `dbo.vBase` is the view that `vTop` reads, written before it.
    use_changes_the_defaults: used_before(9, 3);
    // After `USE [Sales]`, `vPlain` is `Sales.dbo.vPlain`, which `vBare` reads.
    use_without_a_schema_takes_the_usual_one: used_before(11, 5);
}

/// The path of the migration script `name`.
fn migration(name: &str) -> String {
    format!("tests/scripts/tsql/migration/{name}.sql")
}

#[test]
fn graph_reports_a_cycle() {
    // Claim: write.NoneIsLeft
    // Claim: write.Cycle
    // Two inserts that read each other's target, in reading order, at the earlier's turn.
    let path = migration("a-load");
    let found = tsql(&[&path]);
    let ids = [1, 2, 3, 5, 6].map(|line| format!("{path}:{line}:1"));
    assert_eq!(self::ids(&found), ids);
    assert_eq!(found[5..], [format!("cycle: {path}:5:1, {path}:6:1 (dbo.Loop1, dbo.Loop2)"), "skipped: 0".to_string()]);
}

#[test]
fn graph_json_lists_writes_and_findings() {
    let [a, c, d] = ["a-load", "c-base", "d-redefine"].map(migration);
    let (refused, cp1252) = ("tests/scripts/tsql/08-refused.sql", "tests/scripts/tsql/14-cp1252.sql");
    let mut graph = printed_json(&["graph", "--dialect", "tsql", "--json", &a, &c, &d, refused, cp1252]);
    // polyglot's message, text for a person.
    let message = graph["findings"][0]["detail"].take();
    assert!(message.as_str().is_some_and(|message| message.contains(", at 7:")), "{message}");
    let write = |id: String, target: &str, read: &str| json!({"id": id, "target": target, "reads": [read]});
    let writes = [
        write(format!("{a}:1:1"), "dbo.Fact", "dbo.Stage"),
        write(format!("{a}:2:1"), "dbo.Fact", "dbo.Stage2"),
        write(format!("{a}:3:1"), "dbo.Fact", "dbo.Fact"),
        write(format!("{a}:5:1"), "dbo.Loop1", "dbo.Loop2"),
        write(format!("{a}:6:1"), "dbo.Loop2", "dbo.Loop1"),
        write(format!("{c}:3:1"), "[dbo].[vA]", "dbo.Stage"),
        write(format!("{d}:1:1"), "dbo.vA", "dbo.Stage2"),
        write(format!("{refused}:1:1"), "dbo.StageA", "dbo.StageA"),
        write(format!("{refused}:2:1"), "dbo.StageA", "dbo.Source"),
        write(format!("{refused}:4:1"), "dbo.StageA", "dbo.StageA"),
    ];
    let findings = [
        json!({"kind": "refused", "place": format!("{refused}:7:1"), "detail": null}),
        json!({"kind": "not_read", "place": cp1252, "detail": "not UTF-8, nor UTF-16 after a byte order mark"}),
        json!({"kind": "cycle", "writes": [format!("{a}:5:1"), format!("{a}:6:1")], "relations": ["dbo.Loop1", "dbo.Loop2"]}),
        json!({"kind": "replaced_twice", "relation": "[dbo].[vA]", "writes": [format!("{c}:3:1"), format!("{d}:1:1")]}),
    ];
    let skipped_by = [("ALTER TABLE", 1), ("DROP VIEW", 1), ("IF", 1)]
        .map(|(keyword, count)| json!({"keyword": keyword, "count": count}));
    assert_eq!(graph, json!({"writes": writes, "findings": findings, "skipped": 3, "skipped_by": skipped_by}));
}

#[test]
fn a_broken_query_that_no_write_holds_is_skipped() {
    // The Write entry: a statement that is no write is counted under its first words, and one that
    // should be a write and does not parse is told with its place. A query is no write, after a
    // `WITH` as without one; with an `INTO`, or where an `INSERT` holds it, it is one.
    let sql = "select from where;\nwith c as (select a from s) select from where;\n\
               with c as (select a from s) select a into t from from;\n\
               with c as (select a from s) insert into t select from from;\n";
    let path = scratch("broken-queries.sql", sql);
    for dialect in ["snowflake", "postgresql", "tsql"] {
        let output = command(&["lineage", "--dialect", dialect, &path]);
        let found = String::from_utf8_lossy(&output.stdout).into_owned();
        let found: Vec<&str> = found.lines().collect();
        let refused = |at: usize, line: usize| found[at].starts_with(&format!("refused: {path}:{line}:1 "));
        assert!(refused(0, 3) && refused(1, 4), "{found:?}");
        assert_eq!(found[2], "skipped: 2 (SELECT 1, WITH 1)", "{dialect}");
    }
}

/// The scripts whose statements are skipped under each keyword that the protocol names.
const SKIPPED: [&str; 2] = ["tests/scripts/tsql/27-skipped.sql", "tests/scripts/snowflake/10-skipped.sql"];

#[test]
fn graph_counts_skipped_statements_by_their_keywords() {
    // `CREATE OR ALTER PROCEDURE`, SSMS's `CREATE UNIQUE NONCLUSTERED INDEX`, a procedure
    // called by its bracketed name, `-`, and by an unquoted one, its first part; an existence
    // check counted at its `IF` and under its own statement's keyword. The declaration is no
    // statement skipped.
    let keywords = "- 1, ALTER TABLE 1, CREATE INDEX 1, CREATE PROCEDURE 1, DBO 1, DROP TABLE 1, IF 1, PRINT 1, SELECT 1, SET 1, WITH 1";
    assert_eq!(tsql(&[SKIPPED[0]])[0], format!("skipped: 11 ({keywords})"));
    // A parenthesized union is a `SELECT`; `CREATE OR REPLACE FUNCTION`, a `CREATE FUNCTION`.
    let snowflake = |format: &str| lines(&["graph", "--dialect", "snowflake", "--format", format, SKIPPED[1]]);
    let counts =
        [("ALTER TABLE", 1), ("CREATE FUNCTION", 1), ("DROP TABLE", 1), ("GRANT", 1), ("SELECT", 2), ("WITH", 1)];
    let listed = counts.map(|(keyword, count)| format!("{keyword} {count}")).join(", ");
    assert_eq!(snowflake("text")[0], format!("skipped: 7 ({listed})"));
    let by = counts.map(|(keyword, count)| json!({"keyword": keyword, "count": count}));
    let json: Value = serde_json::from_str(&snowflake("json").join("\n")).expect("the output is JSON");
    assert_eq!(json, json!({"findings": [], "skipped": 7, "skipped_by": by, "writes": []}));
    // JSON Lines and CSV: the number, then an item per keyword, in the keywords' order.
    let items = [json!({"skipped": 7})].into_iter().chain(by.map(|item| json!({"skipped_by": item})));
    let jsonl = snowflake("jsonl")
        .iter()
        .map(|line| serde_json::from_str(line).expect("a line of JSON"))
        .collect::<Vec<Value>>();
    assert_eq!(jsonl, items.collect::<Vec<_>>());
    let records = counts.map(|(keyword, count)| format!("skipped_by,,,,,,,,,,{keyword},{count},"));
    assert_eq!(snowflake("csv")[1..], [&["skipped,,,,,,,,,,,,7".to_string()], records.as_slice()].concat());
}

#[test]
fn graph_says_a_query_without_a_target_becomes_a_write() {
    // Q8 of 2026-11-24: after the count, the queries counted under `SELECT` and `WITH`.
    let advice =
        |count: usize| format!("queries without a target: {count}; create view <target> as <query> makes each a write");
    assert_eq!(tsql(&[SKIPPED[0]])[1..], [advice(2)]);
    assert_eq!(printed(&["--dialect", "snowflake", SKIPPED[1]])[1..], [advice(3)]);
    // None where no statement skipped is a query.
    let found = tsql(&["tests/scripts/tsql/02-views.sql"]);
    assert_eq!(found.last().map(String::as_str), Some("skipped: 4 (DROP VIEW 1, IF 1, SET 2)"));
}

#[test]
fn a_declaration_breaking_the_catalogs_rule_is_refused() {
    // A list with no column, and one that holds `Id` twice, as T-SQL compares names.
    let path = "tests/scripts/tsql/17-declarations.sql";
    let found = tsql(&[path]);
    assert!(found[1].starts_with(&format!("refused: {path}:1:1 ")) && found[1].contains("no column"), "{found:?}");
    assert!(found[2].starts_with(&format!("refused: {path}:3:1 ")) && found[2].contains("twice"), "{found:?}");
    // `dbo.Stage`, then `[dbo].[Stage]`: one relation, declared again, with a third column, so
    // that what a `*` over it gives is unknown.
    assert_eq!(found[0], format!("{path}:9:1 dbo.vStage <- [dbo].[Stage]"));
    assert_eq!(found[3..], [format!("declared_twice: {path}:7:1 [dbo].[Stage]"), "skipped: 0".to_string()]);
    // A walk tells both lists that are refused, as `graph` does.
    let gaps = ["unknown_relation", "wildcard"].map(|reason| format!("gap: {path}:9:1 {reason} dbo.Stage -"));
    let told = [&gaps[..], &found[1..3], &["skipped: 0".to_string()]].concat();
    assert_eq!(walked("uses", "tsql", "dbo.Stage.Note", &[path]), told);
}

#[test]
fn tsql_storage_clauses_are_ignored() {
    // SSMS's table with `ROWGUIDCOL`, `FILESTREAM` and `SPARSE` in its columns, and `ON`,
    // `TEXTIMAGE_ON`, `FILESTREAM_ON` and `WITH` after them, and the tables after it: declared,
    // not refused, not skipped.
    let path = "tests/scripts/tsql/18-storage.sql";
    let found = tsql(&[path]);
    // `ON ps_Day([Day])` is read as polyglot reads it; blanked, its `([Day])` would not parse.
    // `ON Date`, a keyword to polyglot, and `ON PRIMARY` are blanked, as at the base.
    lacks(&found, |line| line.starts_with("refused: "));
    assert_eq!(found.last().map(String::as_str), Some("skipped: 0"));
    // A `CREATE TABLE ... AS`'s join's `ON` stays, whether a column list or `WITH` follows its
    // name.
    assert_eq!(
        found[..2],
        [
            format!("{path}:12:1 dbo.Joined <- dbo.Other, dbo.Stage"),
            format!("{path}:14:1 dbo.Spread <- dbo.Other, dbo.Stage")
        ]
    );
}

#[test]
fn graph_spells_reads_as_the_catalog_does() {
    // Q8 of 2026-11-28: a read as its last replace write spells it, else as its declaration
    // does; one that a contribute write alone fills, and one unknown, as the write names it.
    let path = "tests/scripts/tsql/28-spellings.sql";
    let writes = [
        (3, "[dbo].[vBase]", "[dbo].[Entity]"),
        (5, "dbo.Fact", "[dbo].[Entity]"),
        (7, "dbo.vTop", "[dbo].[vBase]"),
        (9, "dbo.vFact", "DBO.FACT"),
        (11, "dbo.vMissing", "dbo.MISSING"),
    ];
    let text = writes.map(|(line, target, read)| format!("{path}:{line}:1 {target} <- {read}"));
    assert_eq!(tsql(&[path]), [text.as_slice(), &["skipped: 0".to_string()]].concat());
    let json =
        writes.map(|(line, target, read)| json!({"id": format!("{path}:{line}:1"), "target": target, "reads": [read]}));
    assert_eq!(printed_json(&["graph", "--dialect", "tsql", "--json", path])["writes"], json!(json));
    // The `INSERT` stands before the replace write of its own target, comes after it, and reads
    // the target as that write spells it.
    let path = "tests/scripts/duckdb/03-before.sql";
    let expected = [format!("{path}:3:1 T <- s"), format!("{path}:2:1 t <- T"), "skipped: 0".to_string()];
    assert_eq!(lines(&["graph", "--dialect", "duckdb", path]), expected);
}

/// What `trace` says of `w.a` in a script in `dialect` whose first line defines `v` with the
/// column `a`, whose second is `broken`, and whose last makes `w` from `v`, the refusals left
/// out, once as it is and once with `broken` in a file before the others.
fn reading_after(dialect: &str, name: &str, broken: &str) -> Vec<String> {
    // In T-SQL, a view would hold the rest of its batch.
    let (define, read) = match dialect {
        "tsql" => ("select a into v from s;", "select a into w from v;"),
        _ => ("create view v as select a from s;", "create view w as select a from v;"),
    };
    let one = scratch(&format!("{name}.sql"), &format!("{define}\n{broken};\n{read}\n"));
    let before = scratch(&format!("{name}-before.sql"), &format!("{broken};\n"));
    let after = scratch(&format!("{name}-after.sql"), &format!("{define}\n\n{read}\n"));
    let told = |paths: &[&str]| {
        let mut found = walked("trace", dialect, "w.a", paths);
        found.retain(|line| !line.starts_with("refused: "));
        found.iter().map(|line| line.replace(&after, &one)).collect::<Vec<_>>()
    };
    let found = told(&[&one]);
    assert_eq!(told(&[&before, &after]), found, "{broken}");
    found.iter().map(|line| line.replace(&one, "-")).collect()
}

#[test]
fn a_broken_definition_in_a_script_makes_its_target_unknown() {
    for (at, (dialect, broken)) in [
        ("snowflake", "create or replace view v as select from from"),
        ("snowflake", "create view if not exists V (a) as select from from"),
        ("snowflake", "create or replace dynamic table v target_lag = '1 day' warehouse = x as select from from"),
        ("snowflake", "create table v as with view as (select 1) select from from"),
        ("duckdb", "create or replace view \"v\" as select from from"),
        ("tsql", "select a into v from from"),
        ("tsql", "with c as (select a from s) select a into [V] from from"),
    ]
    .into_iter()
    .enumerate()
    {
        let found = reading_after(dialect, &format!("broken-definition-{at}"), broken);
        assert_eq!(found, ["gap: -:3:1 unknown_relation v -", "skipped: 0"], "{broken}");
    }
}

#[test]
fn a_broken_statement_that_defines_nothing_leaves_the_catalog() {
    let kept = ["v.a -> w.a copy -:3:1", "gap: -:1:1 unknown_relation s -"].map(str::to_string);
    let kept = |skipped: &str| [&kept[..], &[format!("skipped: {skipped}")]].concat();
    for (at, broken) in [
        "insert into v select from from",
        "with c as (select a from s) insert into v select from from",
        "create or replace view x.v as select from from",
        "create or replace view 'v' as select from from",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(reading_after("snowflake", &format!("broken-other-{at}"), broken), kept("0"), "{broken}");
    }
    let secured = reading_after("snowflake", "altered", "alter view v set secure");
    assert_eq!(secured, kept("1 (ALTER VIEW 1)"));
    // A list of its columns tells them, where the broken definition cannot.
    let listed = "create table v (a int); create or replace view v as select from from";
    assert_eq!(reading_after("snowflake", "broken-listed", listed), kept("0"));
}

/// The scripts of a load and its views: three tables, four loads of `dbo.Fact`, the last
/// refused, and four views, the first of which reads the second.
const LINEAGE: &str = "tests/scripts/tsql/lineage";

/// The id of the write at `line` of the load.
fn load(line: usize) -> String {
    format!("{LINEAGE}/2-load.sql:{line}:1")
}

/// The id of the write at `line` of the views.
fn view(line: usize) -> String {
    format!("{LINEAGE}/3-views.sql:{line}:1")
}

/// An end of a walk's edge, as `docs/protocol.md` gives it.
fn end(relation: &str, column: &str) -> Value {
    json!({"relation": relation, "column": column})
}

/// A walk's edge, as `docs/protocol.md` gives it.
fn edge(parent: Value, child: Value, kind: &str, writes: &[String], depth: usize) -> Value {
    json!({"parent": parent, "child": child, "kind": kind, "writes": writes, "depth": depth})
}

#[test]
fn trace_unites_the_edges_of_several_writes() {
    // Claim: write.Story
    // The first load copies `Amount`, the second derives it: one edge, a copy, of both (R12).
    let found = traced("trace", "tsql", "dbo.Fact.Amount", &[LINEAGE]);
    let copy = edge(end("dbo.Stage", "Amount"), end("dbo.Fact", "[Amount]"), "copy", &[load(1), load(2)], 1);
    assert_eq!(found["edges"][0], copy);
}

#[test]
fn trace_meets_a_declaration_spelled_otherwise() {
    // The view reads `[dbo].[Fact]`, as declared; the loads write `dbo.Fact`: one relation.
    let found = traced("trace", "tsql", "dbo.vBase.Total", &[LINEAGE]);
    assert_eq!(found["edges"][0]["parent"], end("[dbo].[Fact]", "[Amount]"));
    assert_eq!(found["edges"][1]["child"], end("dbo.Fact", "[Amount]"));
    assert_eq!(found["edges"][1]["depth"], 2);
}

#[test]
fn trace_gives_gaps_and_refusals_on_the_way() {
    // `vOther` reads a relation that no script declares, which its gap says, so that it is not
    // taken for a base relation; a load of the table that `vBase` reads is refused.
    let found = walked("trace", "tsql", "dbo.vBoth.Id", &[LINEAGE]);
    let met = [format!("gap: {} unknown_relation dbo.Missing -", view(5)), format!("refused: {} invalid", load(4))];
    assert_eq!(found[found.len() - 3..], [&met[..], &["skipped: 0".to_string()]].concat());
}

#[test]
fn uses_gives_every_gap_of_the_writes_on_the_way() {
    // Claim: lineage.EveryGapOnTheWay
    // Claim: lineage.ItsOwnGapsAlone
    // `v` reads `o`, and a column that `o` lacks: the change to `o.a` may reach `v.m`, and nobody
    // can tell. Upstream, that gap says nothing of `v.a`. From a step, the gap of its own write,
    // which reads the unknown `q`, is given either way.
    let view = "create view v as select a, nope as m from o;";
    let step = "create view t as with c as (select a from o) select c.a, q.b from c, q;";
    let path = scratch("gaps-on-the-way.sql", &format!("create table o (a int);\n{view}\n{step}\n"));
    let (copy, step) = (format!("o.a -> v.a copy {path}:2:1"), format!("{path}:3:1/c.a"));
    let own = [format!("o.a -> t.a copy {path}:3:1"), format!("gap: {path}:3:1 unknown_relation q -")];
    let missing = format!("gap: {path}:2:1 unresolved_reference - m");
    let skipped = "skipped: 0".to_string();
    assert_eq!(
        walked("uses", "duckdb", "o.a", &[&path]),
        [&copy, &own[0], &missing, &own[1], &skipped].map(String::as_str)
    );
    assert_eq!(walked("trace", "duckdb", "v.a", &[&path]), [&copy, &skipped].map(String::as_str));
    for name in ["trace", "uses"] {
        assert_eq!(walked(name, "duckdb", &step, &[&path]), [&own[0], &own[1], &skipped].map(String::as_str), "{name}");
    }
}

#[test]
fn walks_tell_the_relations_on_the_way_that_are_replaced_twice() {
    // `v` has two definitions, and both are followed; `x` has two as well, and is on no way to or
    // from `v`.
    let sql = "create table s (a int); create table u (b int); create table y (a int);\n\
               create view v as select a from s;\n\
               create or replace view v as select b as a from u;\n\
               create view w as select a from v;\n\
               create view x as select a from y;\n\
               create view x as select a + 1 as a from y;\n";
    let path = scratch("replaced-twice.sql", sql);
    let id = |line: usize| format!("{path}:{line}:1");
    let (from_s, from_u) = (format!("s.a -> v.a copy {}", id(2)), format!("u.b -> v.a copy {}", id(3)));
    let (to_w, skipped) = (format!("v.a -> w.a copy {}", id(4)), "skipped: 0".to_string());
    let twice = |name: &str, first: usize| format!("replaced_twice: {name} ({}, {})", id(first), id(first + 1));
    assert_eq!(
        walked("trace", "duckdb", "w.a", &[&path]),
        [to_w.clone(), format!("  {from_s}"), format!("  {from_u}"), twice("v", 2), skipped.clone()]
    );
    assert_eq!(
        walked("uses", "duckdb", "s.a", &[&path]),
        [from_s, format!("  {to_w}"), twice("v", 2), skipped.clone()]
    );
    assert_eq!(walked("trace", "duckdb", "s.a", &[&path]), std::slice::from_ref(&skipped));
    let found = lines(&["lineage", "--dialect", "duckdb", &path]);
    assert_eq!(found[found.len() - 3..], [twice("v", 2), twice("x", 5), skipped]);
    let json = traced("trace", "duckdb", "w.a", &[&path]);
    assert_eq!(json["replaced_twice"], json!([{"relation": "v", "writes": [id(2), id(3)]}]));
}

#[test]
fn uses_goes_on_through_a_write_that_reads_its_own_target() {
    // `t.sql` fills `t` from `s`, and from `t` itself: a column of `s` reaches `t.a`, which
    // reaches itself.
    let path = "tests/scripts/duckdb/incremental";
    let (first, again) = (format!("{path}/t.sql:4:1"), format!("{path}/t.sql:3:1"));
    let walk = [
        format!("s.a -> t.a copy {first}"),
        format!("  t.a -> t.a copy {again}"),
        "cycle: t.a".to_string(),
        "skipped: 0".to_string(),
    ];
    assert_eq!(walked("uses", "duckdb", "s.a", &[path]), walk);
}

#[test]
fn a_walk_goes_through_a_star_over_an_undescribed_table() {
    // R32: the dump lists the columns of `inc`, whose query is a `*` over `stg` alone, of which it
    // says nothing. With lists that differ, somebody describes `stg`, and nothing more is told.
    let sql = "create table inc (id int, amount int);\ncreate or replace table inc as select * from stg;\n\
               create view board as select * from inc;\n";
    let path = scratch("one-table-alone.sql", sql);
    let unknown = ["unknown_relation", "wildcard"].map(|reason| format!("gap: {path}:2:1 {reason} stg -"));
    let walk = [
        &[format!("inc.amount -> board.amount copy {path}:3:1"), format!("  stg.amount -> inc.amount copy {path}:2:1")],
        &unknown[..],
        &["skipped: 0".to_string()],
    ];
    assert_eq!(walked("trace", "snowflake", "board.amount", &[&path]), walk.concat());
    // `stg.id`, which this edge alone names, is a column to start from.
    let found = walked("uses", "snowflake", "stg.id", &[&path]);
    assert_eq!(
        found[..2],
        [format!("stg.id -> inc.id copy {path}:2:1"), format!("  inc.id -> board.id copy {path}:3:1")]
    );
    let differing = format!("create table stg (id int);\ncreate table stg (amount int);\n{sql}");
    let path = scratch("one-table-described-twice.sql", &differing);
    let found = walked("trace", "snowflake", "board.amount", &[&path]);
    assert!(!found.iter().any(|line| line.contains("stg.amount")), "{found:?}");
}

#[test]
fn a_use_of_more_than_a_database_and_a_schema_sets_nothing() {
    // The Write entry: a `USE` completes the names after it. No dialect's names a third part, so
    // `v` is not `a.b.v`, and `w`, which reads that, waits for no write.
    let sql = "use a.b.c;\ncreate view w as select x from a.b.v;\ncreate view v as select x from s;\n";
    let path = scratch("use-of-three-parts.sql", sql);
    let writes = [format!("{path}:2:1 w <- a.b.v"), format!("{path}:3:1 v <- s")];
    let expected = [&writes[..], &["skipped: 1 (USE 1)".to_string()]].concat();
    assert_eq!(lines(&["graph", "--dialect", "snowflake", &path]), expected);
}

#[test]
fn a_word_and_a_number_on_a_line_end_no_batch() {
    // `GO 5` ends a batch, run five times; `TOP 5`, on a line of its own, is a part of its statement.
    let sql = "create view v as select\ntop 5\na from s\ngo 5\ncreate view w as select a from v\n";
    let path = scratch("top-on-its-line.sql", sql);
    let expected = [format!("{path}:1:1 v <- s"), format!("{path}:5:1 w <- v"), "skipped: 0".to_string()];
    assert_eq!(lines(&["graph", "--dialect", "tsql", &path]), expected);
}

#[test]
fn a_statement_that_is_no_write_nor_list_is_skipped() {
    // Two that do not parse, whose first words make them neither, then two `CREATE TABLE` without a
    // list of columns: each is counted, and what `t` and `u` have is unknown.
    let sql = "create function f() from;\nalter table t add add column;\ncreate table t like s;\n\
               create table u clone s;\ncreate view v as select t.a, u.b from t join u;\n";
    let path = scratch("neither-write-nor-list.sql", sql);
    let skipped = "skipped: 4 (ALTER TABLE 1, CREATE FUNCTION 1, CREATE TABLE 2)".to_string();
    let graph = [format!("{path}:5:1 v <- t, u"), skipped.clone()];
    assert_eq!(lines(&["graph", "--dialect", "snowflake", &path]), graph);
    let gaps = ["t", "u"].map(|relation| format!("gap: {path}:5:1 unknown_relation {relation} -"));
    assert_eq!(lines(&["lineage", "--dialect", "snowflake", &path]), [&gaps[..], &[skipped]].concat());
}

#[test]
fn each_form_of_dynamic_sql_is_told_with_its_place() {
    let told = |dialect: &str, sql: &str| {
        let path = scratch(&format!("dynamic-{dialect}.sql"), sql);
        let found = lines(&["graph", "--dialect", dialect, &path]);
        found.into_iter().map(|line| line.replace(&path, "f")).collect::<Vec<_>>()
    };
    let not_read = |count: usize| (1..=count).map(|line| format!("not_read: f:{line}:1 dynamic SQL"));
    // SQL Server's sp_executesql lives in every database, under sys as under dbo; its string may
    // come first, unnamed, and what it returns may be kept; EXEC of a string may run elsewhere.
    let tsql = "EXEC sp_executesql N'INSERT INTO t SELECT a FROM s';\n\
                EXEC @code = sys.sp_executesql @sql, N'@p int', @p = 1;\n\
                EXECUTE [master]..[sp_executesql] @sql;\n\
                EXEC (@sql) AT linked;\n\
                EXEC @procedure 1;\n\
                EXEC dbo.run @sql = N'sp_executesql';\n";
    assert_eq!(told("tsql", tsql), not_read(4).chain(["skipped: 2 (EXEC 2)".to_string()]).collect::<Vec<_>>());
    // The first statement of a batch may leave EXEC out.
    let bare = "sp_executesql N'INSERT INTO t SELECT a FROM s';\n";
    assert_eq!(told("tsql", bare), not_read(1).chain(["skipped: 0".to_string()]).collect::<Vec<_>>());
    // Snowflake's and Databricks's EXECUTE IMMEDIATE; Snowflake's EXECUTE TASK runs no string.
    let immediate = "execute immediate 'insert into t select a from s';\n";
    let skipped = |line: &str| vec![line.to_string()];
    assert_eq!(told("databricks", immediate), [not_read(1).collect(), skipped("skipped: 0")].concat());
    let snowflake = format!("{immediate}execute immediate $$insert into t select a from s$$;\nexecute task t1;\n");
    assert_eq!(told("snowflake", &snowflake), [not_read(2).collect(), skipped("skipped: 1 (EXECUTE 1)")].concat());
}

#[test]
fn a_string_that_runs_in_another_database_is_not_read() {
    // The string runs in the database that the procedure's name gives, so that its `dbo.s` is not
    // the one of the script; under a schema alone, it runs in the script's own.
    let statement = "@statement = N'CREATE VIEW dbo.v AS SELECT a FROM dbo.s'";
    for (procedure, read) in [
        ("sp_executesql", true),
        ("dbo.sp_executesql", true),
        ("sys.sp_executesql", true),
        ("other.sys.sp_executesql", false),
        ("[other]..sp_executesql", false),
        ("linked.other.sys.sp_executesql", false),
    ] {
        let path = scratch("runs-elsewhere.sql", &format!("EXEC {procedure} {statement};\n"));
        let told = if read { "dbo.v <- dbo.s" } else { "dynamic SQL" };
        let line = format!("{}{path}:1:1 {told}", if read { "" } else { "not_read: " });
        assert_eq!(lines(&["graph", "--dialect", "tsql", &path]), [line, "skipped: 0".into()], "{procedure}");
    }
}

#[test]
fn an_existence_check_may_give_its_parameters_first() {
    // The places are in the file, past the `N'` of `@statement`, whatever string stands before it.
    let sql = "IF NOT EXISTS (SELECT 1) EXEC dbo.sp_executesql @params = N'@a int', \
               @statement = N'CREATE VIEW dbo.v AS SELECT Id FROM dbo.s'\n";
    let path = scratch("existence-check-with-parameters.sql", sql);
    let found = walked("outline", "tsql", &format!("{path}:1:26"), &[&path]);
    let at = |word: &str| 1 + sql.find(word).expect("a word of the script");
    let places =
        [("SELECT", "SELECT Id"), ("FROM", "FROM dbo.s")].map(|(name, word)| format!("clause: {name} 1:{}", at(word)));
    assert_eq!(found[found.len() - 2..], places, "{found:?}");
}

#[test]
fn tsql_writes_on_one_line_are_each_read() {
    // T-SQL needs no `;` between two statements, nor a line for each.
    let sql = "insert into t select a from s insert into u select a from t insert into v select a from u;\n\
               insert into w select a from v insert into x select a from w";
    let path = scratch("writes-on-one-line.sql", sql);
    let writes = [(1, 1, "t <- s"), (1, 31, "u <- t"), (1, 61, "v <- u"), (2, 1, "w <- v"), (2, 31, "x <- w")];
    let mut expected = writes.map(|(line, column, write)| format!("{path}:{line}:{column} {write}")).to_vec();
    expected.push("skipped: 0".to_string());
    assert_eq!(lines(&["graph", "--dialect", "tsql", &path]), expected);
}

#[test]
fn walks_count_the_statements_skipped() {
    // Claim: lineage.EmptyIsNotUnused
    // Nothing uses the column, and three statements were not read: any of them may.
    let sql = "create table o (a int);\ndrop table x;\nselect a from o;\ncall load(o);\n";
    let path = scratch("skipped.sql", sql);
    let graph = lines(&["graph", "--dialect", "snowflake", &path]);
    assert_eq!(graph[0], "skipped: 3 (CALL 1, DROP TABLE 1, SELECT 1)");
    assert!(graph[1].starts_with("queries without a target: 1; "), "{graph:?}");
    for name in ["trace", "uses"] {
        assert_eq!(walked(name, "snowflake", "o.a", &[&path]), graph, "{name}");
    }
    assert_eq!(lines(&["lineage", "--dialect", "snowflake", &path]), graph);
    let json = traced("uses", "snowflake", "o.a", &[&path]);
    let by = ["CALL", "DROP TABLE", "SELECT"].map(|keyword| json!({"keyword": keyword, "count": 1}));
    assert_eq!((&json["skipped"], &json["skipped_by"]), (&json!(3), &json!(by)));
}

#[test]
fn walks_tell_a_declaration_that_is_refused() {
    // The Lineage entry: both walks tell all that was not read, the statements that do not parse
    // with their places. The first list does not parse, the second declares `a` twice: `s` has
    // columns that nobody knows, and the walk says why.
    let sql = "create table s (a int,, b int);\ncreate table s (a int, a int);\ncreate view v as select a from s;\n";
    let path = scratch("refused-declarations.sql", sql);
    let refused = |found: &[String]| -> Vec<String> {
        let told = found.iter().filter_map(|line| line.strip_prefix("refused: ")?.split_once(' '));
        told.map(|(place, _)| place.to_string()).collect()
    };
    let places = [format!("{path}:1:1"), format!("{path}:2:1")];
    for name in ["trace", "uses"] {
        assert_eq!(refused(&walked(name, "snowflake", "v.a", &[&path])), places, "{name}");
        let json = traced(name, "snowflake", "v.a", &[&path]);
        let told: Vec<&Value> = all_of(&json["refusals"]).map(|refusal| &refusal["place"]).collect();
        assert_eq!(told, places.each_ref().map(|place| json!(place)).each_ref(), "{name}");
    }
    let output = command(&["lineage", "--dialect", "snowflake", "--fail-on-refusal", &path]);
    let found: Vec<String> = String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect();
    assert_eq!((output.status.code(), refused(&found)), (Some(1), places.to_vec()));
}

#[test]
fn trace_follows_a_write_after_its_dependencies() {
    // `vTop` is read before `vBase`, which it reads; answered after it, it has its edge, and no
    // gap.
    let found = walked("trace", "tsql", "dbo.vTop.Total", &[LINEAGE]);
    let first = format!("dbo.vBase.Total -> dbo.vTop.Total copy {}", view(1));
    assert_eq!(found[..2], [first, format!("  [dbo].[Fact].[Amount] -> dbo.vBase.Total copy {}", view(3))]);
    assert!(!found.iter().any(|line| line.starts_with("gap:")), "{found:?}");
}

#[test]
fn trace_reads_its_argument_under_the_dialect() {
    // T-SQL ignores case, and the command's defaults complete the relation; in Snowflake, `b`
    // means `"B"`, and `"b"` another column.
    let expected = walked("trace", "tsql", "dbo.vBase.Total", &[LINEAGE]);
    assert_eq!(walked("trace", "tsql", "DBO.VBASE.total", &[LINEAGE]), expected);
    assert_eq!(lines(&["trace", "--dialect", "tsql", "--schema", "dbo", "vBase.Total", LINEAGE]), expected);
    let path = DECLARED;
    let quoted = [format!("s.\"B\" -> t.\"B\" copy {path}:2:1"), "skipped: 0".to_string()];
    assert_eq!(walked("trace", "snowflake", "t.\"B\"", &[path]), quoted);
    assert_eq!(walked("trace", "snowflake", "T.b", &[path]), quoted);
    assert_refused(&command(&["trace", "--dialect", "snowflake", "t.\"b\"", path]), "t.\"b\"");
    // Where neither part reads, the relation is refused, then the step.
    assert_refused(&command(&["trace", "--dialect", "snowflake", "a b.c d", path]), "\"a b\"");
    assert_refused(&command(&["trace", "--dialect", "snowflake", &format!("{path}:2:1/a b.c d"), path]), "\"a b\"");
}

/// The script of the scenarios' CTEs, `write.steps-of-ctes`, its view at 2:1.
const STEPS: &str = "tests/scripts/snowflake/05-steps.sql";

#[test]
fn trace_and_uses_start_at_a_step() {
    // D9: the view's edges whose paths have a hop at the step's column, then on from them.
    let view = format!("{STEPS}:2:1");
    let walk = |verb: &str, column: &str| {
        let mut found = walked(verb, "snowflake", &format!("{view}/{column}"), &[STEPS]);
        assert_eq!(found.pop().as_deref(), Some("skipped: 0"));
        found.sort();
        found
    };
    let (flag, id) = (format!("s.flag -> t.id rows {view}"), format!("s.id -> t.id copy {view}"));
    assert_eq!(walk("trace", "b.id"), [flag.clone(), id.clone()]);
    assert_eq!(walk("trace", "a.flag"), [flag]);
    assert_eq!(walk("uses", "A.ID"), [id]);
    let found = traced("trace", "snowflake", &format!("{view}/b.id"), &[STEPS]);
    assert_eq!(found["column"], json!({"write": view, "step": "b", "column": "id"}));
    for (column, named) in [("c.id", "c"), ("a.nope", "nope")] {
        assert_refused(&command(&["trace", "--dialect", "snowflake", &format!("{view}/{column}"), STEPS]), named);
    }
    // Two subqueries, each with its own step `a`: the edges of each are taken.
    let sql = "create view v as select x.id, y.id as other from (with a as (select id from s) select id from a) x, \
               (with a as (select id from u) select id from a) y;\n";
    let twins = scratch("steps-of-one-name.sql", &format!("create table s (id int); create table u (id int);\n{sql}"));
    let edges = ["s.id -> v.id copy", "u.id -> v.other copy"].map(|edge| format!("{edge} {twins}:2:1"));
    assert_eq!(
        walked("trace", "snowflake", &format!("{twins}:2:1/a.id"), &[&twins]),
        [&edges[..], &["skipped: 0".to_string()]].concat()
    );
    // A step over the write's own target: the walk goes on into the target, through each
    // write that fills it, the later one included.
    prints("trace-duckdb-incremental-c-a");
}

/// The script of a view of twelve CTEs whose paths are unknown, at 2:1; a view whose step
/// selects a column that nothing after it reads, at 3:1; and a refused view, at 4:1.
const HOPS: &str = "tests/scripts/snowflake/11-hops.sql";

#[test]
fn trace_from_a_step_says_why_it_finds_nothing() {
    // The first reason that holds: the write refused, no such step, paths unknown, else none
    // through the column, which a step may select with nothing after it reading it.
    let reasons = [
        (4, "k.a", "the write is refused, duplicate_column"),
        (3, "z.a", "the write has no such step"),
        (2, "z.a", "the write has no such step"),
        (2, "c3.a", "the paths of 2 of its edges are unknown"),
        (3, "k.x", "the step lacks the column, or the column reaches no column of the target"),
    ];
    for (line, start, why) in reasons {
        let (id, (step, column)) = (format!("{HOPS}:{line}:1"), start.split_once('.').expect("a step's column"));
        let output = command(&["trace", "--dialect", "snowflake", &format!("{id}/{start}"), HOPS]);
        let message = format!("no path of the write {id} has a hop at the column {column} of a step {step}: {why}");
        assert_says(&output, &message);
    }
}

#[test]
fn a_walk_from_a_step_counts_the_edges_whose_paths_are_unknown() {
    // The key that the join merges leaves unknown the paths of what comes from it, `c.m`, and of
    // the rows that it decides: whether these go through `c.x` cannot be told, and is said.
    let sql = "create table a (k int, x int); create table b (k int);\n\
               create view v as with c as (select k as m, x from a join b using (k)) select m, x from c;\n\
               create view w as with c as (select x from a) select x from c;\n";
    let path = scratch("steps-of-unknown-paths.sql", sql);
    let (view, whole) = (format!("{path}:2:1"), format!("{path}:3:1"));
    let vias = walked("outline", "postgresql", &view, &[&path]);
    let unknown = vias.iter().filter(|line| *line == "via: unknown").count();
    assert!(unknown > 0, "{vias:?}");
    let lines = [format!("a.x -> v.x copy {view}"), format!("paths_unknown: {view} {unknown}"), "skipped: 0".into()];
    for verb in ["trace", "uses"] {
        assert_eq!(walked(verb, "postgresql", &format!("{view}/c.x"), &[&path]), lines);
    }
    let of = |from: &str| traced("trace", "postgresql", from, &[&path])["paths_unknown"].clone();
    assert_eq!(of(&format!("{view}/c.x")), json!([{"write": view, "count": unknown}]));
    assert_eq!(of(&format!("{whole}/c.x")), json!([]));
    assert_eq!(of("v.x"), Value::Null, "a walk from a column reads no path");
}

#[test]
fn a_column_of_a_relation_whose_columns_are_unknown_names_the_writes_that_leave_them_so() {
    let sql = "create view v as select * from r, q;\ncreate table k (a int);\n";
    let path = scratch("columns-left-unknown.sql", sql);
    for verb in ["trace", "uses"] {
        let ask = |column: &str| command(&[verb, "--dialect", "postgresql", column, &path]);
        assert_says(&ask("v.a"), &format!("no script knows the column v.a; the columns of v are unknown: {path}:1:1"));
        assert_says(&ask("k.b"), "no script knows the column k.b");
    }
}

#[test]
fn outline_says_which_paths_are_unknown() {
    // A line `via: unknown` after each edge whose paths are unknown, which is no hop; none
    // where they are known.
    let found = walked("outline", "snowflake", &format!("{HOPS}:2:1"), &[HOPS]);
    let lines: Vec<&str> = found
        .iter()
        .map(String::as_str)
        .filter(|line| line.starts_with("edge: ") || line.starts_with("via: "))
        .collect();
    assert_eq!(lines.iter().map(|line| line.starts_with("edge: ")).collect::<Vec<_>>(), [true, false, true, false]);
    assert_eq!(lines.iter().filter(|line| **line == "via: unknown").count(), 2, "{found:?}");
    lacks(&walked("outline", "snowflake", &format!("{STEPS}:2:1"), &[STEPS]), |line| line == "via: unknown");
}

#[test]
fn outline_gives_steps_and_their_paths() {
    // D10: a line per step after the columns, a line per path after its edge; a step with no
    // name is known by its kind and its place.
    let outline = |line: usize| walked("outline", "snowflake", &format!("{STEPS}:{line}:1"), &[STEPS]);
    let (view, union) = (outline(2), outline(7));
    let after = |found: &[String]| found.iter().position(|line| line.starts_with("columns: ")).map(|at| at + 1);
    let view = &view[after(&view).expect("columns")..];
    let lines = [
        "step: cte a 3:6",
        "step: cte b 4:6",
        "edge: s.flag -> t.id rows",
        "via: a.flag copy, b.id rows",
        "edge: s.id -> t.id copy",
        "via: a.id copy, b.id copy",
    ];
    assert_eq!(view[..6], lines);
    let union = &union[after(&union).expect("columns")..];
    assert_eq!(union[..2], ["step: branch - 7:18", "step: branch - 7:45"]);
    assert_eq!(
        union[2..6],
        ["edge: s.id -> w.id copy", "via: branch@7:18.id copy", "edge: u.id -> w.id copy", "via: branch@7:45.id copy"]
    );
}

#[test]
fn outline_gives_a_write_in_brief() {
    // A replace write and its answer; a contribute write, refused, its detail text for a person.
    prints("outline-lineage-vBase");
    let refused = walked("outline", "tsql", &load(4), &[LINEAGE]);
    let fields = [format!("id: {}", load(4)), "target: dbo.Fact".to_string(), "mode: contribute".to_string()];
    assert_eq!(refused[..3], fields);
    assert_eq!(refused[3..5], ["place: 4:1", "columns: -"]);
    assert!(refused[5].starts_with("refused: invalid "), "{refused:?}");
}

#[test]
fn outline_of_a_refused_statement_prints_its_refusal() {
    // A refused write and a declaration refused by the catalog's rule: that finding as `graph`
    // prints it, the one line of a command that cannot run.
    let declared = "tests/scripts/duckdb/declared";
    let found = lines(&["graph", "--dialect", "duckdb", declared]);
    for place in ["2.sql:2:1", "1.sql:2:1"] {
        let id = format!("{declared}/{place}");
        let finding = found.iter().find(|line| line.starts_with(&format!("refused: {id} "))).expect("graph lists it");
        let output = command(&["outline", "--dialect", "duckdb", &id, declared]);
        assert_says(&output, finding);
    }
    // An id where `graph` lists a finding that is no refusal, `declared_twice`: the message of an
    // id that no write has, as the protocol gives it.
    let id = format!("{declared}/2.sql:1:1");
    let output = command(&["outline", "--dialect", "duckdb", &id, declared]);
    assert_refused(&output, &id);
    assert_eq!(String::from_utf8_lossy(&output.stderr), format!("static-sql-lineage: no script has the write {id}\n"));
}

#[test]
fn outline_gives_clauses_and_expressions() {
    let found = walked("outline", "tsql", &view(7), &[LINEAGE]);
    let expressions = ["expression: Total 7:33 to 7:39", "expression: Id 7:42 to 7:45", "clause: SELECT 7:26"];
    let clauses =
        ["clause: FROM 7:47", "clause: JOIN 7:67", "clause: ON 7:88 to 7:101 reads dbo.vBase.id, dbo.vOther.Id"];
    assert_eq!(found[found.len() - 6..], [expressions.as_slice(), &clauses].concat());
    let json = printed_json(&["outline", "--dialect", "tsql", "--json", &view(7), LINEAGE]);
    assert_eq!(json["answer"]["expressions"], json!([["7:33", "7:39"], ["7:42", "7:45"]]));
    let reads = [end("dbo.vBase", "id"), end("dbo.vOther", "Id")];
    assert_eq!(json["answer"]["clauses"], json!([{"keyword": "ON", "place": "7:88", "end": "7:101", "reads": reads}]));
}

#[test]
fn outline_places_clauses() {
    // Outside parentheses and `CASE`: not `CASE`'s `WHEN`, the function `LEFT`, `WITHIN
    // GROUP (ORDER BY ...)`, nor `FROM` in a string; a join at its first word.
    let path = "tests/scripts/tsql/21-clauses.sql";
    let clauses = |id: &str| -> Vec<String> {
        let found = walked("outline", "tsql", id, &[path]);
        found.into_iter().filter_map(|line| line.strip_prefix("clause: ").map(str::to_string)).collect()
    };
    let view = ["WITH 3:1", "SELECT 3:12", "FROM 3:28", "SELECT 4:1", "FROM 7:1", "LEFT OUTER JOIN 8:1", "ON 8:33"];
    let view = [view.as_slice(), &["CROSS APPLY 9:1"]].concat();
    let view = [view.as_slice(), &["WHERE 10:1", "GROUP BY 11:1", "HAVING 12:1"]].concat();
    assert_eq!(clauses(&format!("{path}:1:1")), view);
    let merge = ["INTO 14:7", "USING 15:1", "ON 15:22", "WHEN 16:1", "SET 16:26", "WHEN 17:1", "VALUES 17:41"];
    assert_eq!(clauses(&format!("{path}:14:1")), merge);
}

#[test]
fn outline_places_clauses_inside_an_existence_check() {
    // The write is at its `EXEC`; its clauses in the file, past the string's start and each
    // doubled quote before them.
    let path = "tests/scripts/tsql/22-existence-quotes.sql";
    let file = read(path);
    let line = file.lines().nth(1).expect("the script's second line");
    let place = |words: &str| format!("clause: {words} 2:{}", line.find(words).expect("the words are on the line") + 1);
    let found = walked("outline", "tsql", &format!("{path}:2:1"), &[path]);
    assert_eq!(found[3], "place: 2:1");
    let clauses = ["SELECT", "FROM", "WHERE", "GROUP BY"].map(place);
    assert_eq!(found[found.len() - 4..], clauses);
}

#[test]
fn commands_give_json_on_request() {
    let json = |arguments: &[&str]| printed_json(&[arguments, &["--json", LINEAGE]].concat());
    let trace = json(&["trace", "--dialect", "tsql", "dbo.vTop.Total"]);
    assert_eq!(trace["column"], end("dbo.vTop", "Total"));
    let first = edge(end("dbo.vBase", "Total"), end("dbo.vTop", "Total"), "copy", &[view(1)], 1);
    assert_eq!(trace["edges"][0], first);
    assert_eq!(trace["edges"].as_array().map(Vec::len), Some(4));
    assert_eq!((&trace["gaps"], &trace["cycles"]), (&json!([]), &json!([])));
    assert_eq!(trace["refusals"], json!([{"write": load(4), "reason": "invalid"}]));
    let uses = json(&["uses", "--dialect", "tsql", "dbo.vOther.Id"]);
    // The join's condition decides the rows of `Total`; `Id` is selected.
    let both = |column: &str, kind: &str| edge(end("dbo.vOther", "Id"), end("dbo.vBoth", column), kind, &[view(7)], 1);
    assert_eq!(uses["edges"], json!([both("Total", "rows"), both("Id", "copy")]));
    let gap = json!({"write": view(5), "reason": "unknown_relation", "relation": "dbo.Missing", "column": null});
    assert_eq!(json(&["trace", "--dialect", "tsql", "dbo.vOther.Id"])["gaps"], json!([gap]));
    let outline = json(&["outline", "--dialect", "tsql", &view(5)]);
    let clauses = json!([{"keyword": "SELECT", "place": "5:27"}, {"keyword": "FROM", "place": "5:37"}]);
    let answer = json!({
        "write": view(5),
        "columns": ["Id"],
        "expressions": [["5:34", "5:35"]],
        "steps": [],
        "edges": [],
        "clauses": [],
        "gaps": [{"reason": "unknown_relation", "relation": "dbo.Missing", "column": null, "detail": "unknown to the catalog"}],
        "refusal": null,
    });
    let expected = json!({"id": view(5), "target": "dbo.vOther", "mode": "replace", "place": "5:1", "clauses": clauses, "answer": answer});
    assert_eq!(outline, expected);
}

/// The items of a command's JSON, as *The commands' formats* of `docs/protocol.md` lists
/// them: each element of each field that holds a list, and the value of each other field
/// that is not `null`, the fields in the order of their names, each as `{"<name>": <value>}`,
/// its name the field's less a final `s`.
fn items(json: &serde_json::Value) -> Vec<serde_json::Value> {
    let mut fields: Vec<_> = json.as_object().expect("a command's JSON is an object").iter().collect();
    fields.sort_by_key(|(name, _)| name.as_str());
    let mut found = Vec::new();
    for (name, field) in fields.into_iter().filter(|(_, field)| !field.is_null()) {
        let name = name.strip_suffix('s').unwrap_or(name);
        let elements = field.as_array().cloned().unwrap_or_else(|| vec![field.clone()]);
        found.extend(elements.into_iter().map(|element| json!({ name: element })));
    }
    found
}

/// The headings of a walk's CSV, as *The commands' formats* gives them.
const WALK_HEADINGS: &str = "item,parent_relation,parent_column,child_relation,child_column,kind,writes,depth,write,step,relation,column,reason,place,detail,keyword,count,value";

/// A script of tables alone: no write, so that `lineage` lists what was skipped, four
/// statements, and nothing else.
const TABLES: &str = "tests/scripts/tsql/01-tables.sql";

#[test]
fn json_is_a_format() {
    let (vtop, id) = (["--dialect", "tsql", "dbo.vTop.Total"], view(5));
    let commands: [&[&str]; 5] = [
        &["graph", "--dialect", "tsql"],
        &[&["trace"], &vtop[..]].concat(),
        &[&["uses"], &vtop[..]].concat(),
        &["outline", "--dialect", "tsql", &id],
        &["lineage", "--dialect", "tsql"],
    ];
    for arguments in commands {
        let given = |format: &[&str]| stdout(&[arguments, format, &[LINEAGE]].concat());
        assert_eq!(given(&["--json"]), given(&["--format", "json"]), "{arguments:?}");
        assert_usage_error(&command(&[arguments, &["--json", "--format", "json", LINEAGE]].concat()), "--format");
    }
}

#[test]
fn json_lines_are_the_items_of_the_json() {
    // The walk's `column` comes first; `graph`'s count skipped, with no finding here, first too.
    let (trace, graph) = (["trace", "--dialect", "tsql", "dbo.vTop.Total"], ["graph", "--dialect", "tsql"]);
    for (arguments, first) in [(&trace[..], "column"), (&graph[..], "skipped")] {
        let given = |format: &str| stdout(&[arguments, &["--format", format, LINEAGE]].concat());
        let json: serde_json::Value = serde_json::from_str(&given("json")).expect("the output is JSON");
        let printed = given("jsonl");
        assert!(printed.ends_with('\n') && !printed.ends_with("\n\n"), "{printed:?}");
        let found: Vec<serde_json::Value> =
            (printed.lines()).map(|line| serde_json::from_str(line).expect("a line of JSON")).collect();
        assert_eq!(found, items(&json), "{arguments:?}");
        assert_eq!(found[0], json!({ first: json[first] }));
    }
    let skipped = [("ALTER TABLE", 1), ("EXEC", 1), ("SET", 2)]
        .map(|(keyword, count)| json!({"skipped_by": {"keyword": keyword, "count": count}}).to_string());
    let expected = [&[json!({"skipped": 4}).to_string()], &skipped[..]].concat();
    assert_eq!(lines(&["lineage", "--dialect", "tsql", "--format", "jsonl", TABLES]), expected);
}

#[test]
fn csv_has_the_protocols_headings() {
    let graph = stdout(&["graph", "--dialect", "tsql", "--format", "csv", LINEAGE]);
    assert_eq!(
        graph.lines().next(),
        Some("item,id,target,reads,kind,place,detail,relation,writes,relations,keyword,count,value")
    );
    // The ids of a write, a JSON list, in quotes, each `"` doubled.
    prints("trace-lineage-vTop-Total-csv");
    let empty = ",".repeat(15);
    let skipped = [("ALTER TABLE", 1), ("EXEC", 1), ("SET", 2)]
        .map(|(keyword, count)| format!("skipped_by{empty}{keyword},{count},"));
    let expected = [&[WALK_HEADINGS.to_string(), format!("skipped{empty},,4")], &skipped[..]].concat();
    assert_eq!(lines(&["lineage", "--dialect", "tsql", "--format", "csv", TABLES]), expected);
    // A refused write's detail, as its text gives it, holds `,`: in quotes, as RFC 4180 says.
    let path = "tests/scripts/tsql/23-refused-reader.sql";
    let text = lines(&["lineage", "--dialect", "tsql", path]);
    let detail = text[0].strip_prefix(&format!("refused: {path}:2:1 ")).expect("the refused write's line");
    let csv = stdout(&["lineage", "--dialect", "tsql", "--format", "csv", path]);
    let record = format!(r#"refusal{}{path}:2:1,"{}",,,"#, ",".repeat(13), detail.replace("\"", "\"\""));
    assert!(detail.contains(',') && csv.lines().any(|line| line == record), "{csv}");
    // A finding and a write of graph-duckdb-declared.txt, by graph's headings.
    let declared = "tests/scripts/duckdb/declared";
    let graph = lines(&["graph", "--dialect", "duckdb", "--format", "csv", declared]);
    let finding = format!("finding,,,,declared_twice,{declared}/2.sql:1:1,,S,,,,,");
    let write = format!(r#"write,{declared}/2.sql:4:1,t,"[""S""]",,,,,,,,,"#);
    assert!(graph.contains(&finding) && graph.contains(&write), "{graph:?}");
}

#[test]
fn outline_prints_text_or_json() {
    for format in ["jsonl", "csv", "mermaid", "dot"] {
        let output = command(&["outline", "--dialect", "tsql", "--format", format, &view(5), LINEAGE]);
        assert_refused(&output, "outline prints text or json");
        assert_eq!(String::from_utf8_lossy(&output.stderr), "static-sql-lineage: outline prints text or json\n");
    }
}

#[test]
fn lineage_says_every_refusal() {
    // R12: the first two loads both give `Amount`, the first a copy, the second a derive.
    prints("lineage-lineage");
    let path = "tests/scripts/tsql/23-refused-reader.sql";
    let found = lines(&["lineage", "--dialect", "tsql", path]);
    assert!(found.iter().any(|line| line.starts_with(&format!("refused: {path}:2:1 "))), "{found:?}");
    // Each statement that is refused is listed, a write or a declaration.
    let declared = "tests/scripts/duckdb/declared";
    let found = lines(&["lineage", "--dialect", "duckdb", declared]);
    let refused = |place: &str| found.iter().any(|line| line.starts_with(&format!("refused: {declared}/{place} ")));
    assert_eq!((refused("2.sql:2:1"), refused("1.sql:2:1"), refused("2.sql:3:1")), (true, true, true), "{found:?}");
}

#[test]
fn lineage_json_is_a_walk_from_every_child() {
    // `t` reads a column that `s` lacks, and `r` names no column: no walk from a column
    // meets either, since no edge reaches `t.nope` or `r`.
    let path = "tests/scripts/snowflake/09-lineage.sql";
    let walk = printed_json(&["lineage", "--dialect", "snowflake", "--json", path]);
    let (t, r) = (format!("{path}:2:1"), format!("{path}:3:1"));
    let copy = edge(end("s", "a"), end("t", "a"), "copy", std::slice::from_ref(&t), 1);
    assert_eq!((&walk["column"], &walk["edges"]), (&json!(null), &json!([copy])));
    assert_eq!(
        walk["gaps"],
        json!([{"write": t, "reason": "unresolved_reference", "relation": null, "column": "nope"}])
    );
    assert_eq!(walk["refusals"], json!([{"write": r, "reason": "unnamed_column"}]));
}

#[test]
fn lineage_fails_on_refusal_on_request() {
    let cases = [
        ("tsql", LINEAGE, 1),
        ("tsql", "tests/scripts/tsql/23-refused-reader.sql", 1),
        ("snowflake", "tests/scripts/snowflake/05-steps.sql", 0),
        // A finding not read, dynamic SQL, is no refusal.
        ("tsql", "tests/scripts/tsql/24-dynamic-writer.sql", 0),
    ];
    for (dialect, path, status) in cases {
        let plain = command(&["lineage", "--dialect", dialect, path]);
        let asked = command(&["lineage", "--dialect", dialect, "--fail-on-refusal", path]);
        assert_eq!((plain.status.code(), asked.status.code()), (Some(0), Some(status)), "{path}");
        assert_eq!((&asked.stdout, &*asked.stderr), (&plain.stdout, &b""[..]), "{path}");
    }
}

#[test]
fn uses_reports_the_scripts_refused_writes() {
    // `dbo.Bad` reads `dbo.O` but does not parse, and takes the views after it with it: no edge
    // is known, and the walk, either way, lists the refused write, which may read the column.
    let path = "tests/scripts/tsql/23-refused-reader.sql";
    for name in ["uses", "trace"] {
        let found = walked(name, "tsql", "dbo.O.Id", &[path]);
        let refused = format!("refused: {path}:2:1 ");
        assert!(matches!(found.as_slice(), [line, _] if line.starts_with(&refused)), "{found:?}");
    }
    let walk = traced("uses", "tsql", "dbo.O.Id", &[path]);
    let refused = &walk["refusals"][0];
    assert_eq!((&walk["edges"], &refused["place"]), (&json!([]), &json!(format!("{path}:2:1"))));
    assert!(refused["detail"].is_string() && refused.get("write").is_none(), "{walk}");
    assert_eq!(walk["refusals"].as_array().map(Vec::len), Some(1));
}

#[test]
fn walks_report_dynamic_sql_not_read() {
    // The `EXEC` of a string may read `dbo.O` or write `dbo.vO`: both walks list it after their
    // edges, and the JSON in `not_read`.
    prints("uses-24-dynamic-writer-O-Id");
    prints("trace-24-dynamic-writer-vO-Id");
    let path = "tests/scripts/tsql/24-dynamic-writer.sql";
    let walk = traced("uses", "tsql", "dbo.O.Id", &[path]);
    assert_eq!(walk["not_read"], json!([{"place": format!("{path}:2:1"), "detail": "dynamic SQL"}]));
    assert_eq!(walk["refusals"], json!([]));
}

#[test]
fn help_ends_with_examples_that_run() {
    // Two or three examples after the line that says where they run, each of which succeeds
    // from the root of the repository and prints a line that is not empty; `graph`'s name
    // `lineage` for every refusal.
    for verb in ["graph", "trace", "uses", "outline", "lineage"] {
        let help = stdout(&["help", verb]);
        let (_, examples) = help.split_once("Examples, from the root of a clone of the repository:\n").expect(verb);
        let commands: Vec<&str> =
            examples.lines().filter_map(|line| line.strip_prefix("  $ static-sql-lineage ")).collect();
        assert!((2..=3).contains(&commands.len()), "{help}");
        for command in commands {
            let printed = stdout(&command.split_whitespace().collect::<Vec<_>>());
            assert!(printed.lines().any(|line| !line.is_empty()), "{command}");
        }
    }
    let graph = stdout(&["help", "graph"]);
    assert!(
        graph.contains("`lineage` gives every refusal") && graph.contains("$ static-sql-lineage lineage "),
        "{graph}"
    );
}

#[test]
fn readme_shows_what_the_binary_prints() {
    // Claim: catalog.Story
    // Each `console` block of the README whose first line runs the binary is followed by what
    // that command prints from the repository's root: on the block's other lines or, after a
    // command alone, in a drawing right after it or in the next `console` block. Every command
    // is shown.
    let readme = read("README.md");
    let blocks: Vec<&str> = readme.split("```console\n").skip(1).collect();
    let console = |at: usize| blocks[at].split("```").next().expect("a console block ends");
    let mut shown = Vec::new();
    let mut drawn = 0;
    for (at, block) in blocks.iter().enumerate() {
        if let Some((command, _, printed)) = drawing(block) {
            assert_eq!(stdout(&command.split_whitespace().collect::<Vec<_>>()), printed, "{command}");
            drawn += 1;
            continue;
        }
        let Some((command, printed)) = transcript(console(at)) else { continue };
        let printed = if printed.is_empty() { console(at + 1) } else { printed };
        let arguments: Vec<&str> = command.split_whitespace().collect();
        assert_eq!(lines(&arguments), printed.lines().collect::<Vec<_>>(), "{command}");
        shown.extend(arguments.first().copied());
    }
    for verb in ["graph", "trace", "uses", "outline", "lineage"] {
        assert!(shown.contains(&verb), "the README shows no {verb}");
    }
    assert_eq!(drawn, readme.matches("```mermaid\n").count());
}

#[test]
fn drawings_as_the_protocol_gives() {
    // D6: each drawing of *The commands' formats* after the command that prints it, two in
    // Mermaid and two in DOT.
    let protocol = read("docs/protocol.md");
    let drawings: Vec<_> = protocol.split("```console\n").skip(1).filter_map(drawing).collect();
    for (command, _, drawn) in &drawings {
        assert_eq!(stdout(&command.split_whitespace().collect::<Vec<_>>()), *drawn, "{command}");
    }
    assert_eq!(
        drawings.iter().map(|(_, language, _)| *language).collect::<Vec<_>>(),
        ["mermaid", "dot", "mermaid", "dot"]
    );
}

#[test]
fn drawings_show_every_line() {
    // D2: each edge of a walk's text, and each relation that a write of `graph` reads, is an
    // arrow; each other line of the text is a note that holds it as the text prints it, in the
    // text's order, a line break in a name included. D4: an edge's arrow is marked by its kind,
    // in Mermaid and in DOT, and `graph`'s is plain, labeled with its write's id.
    let odd = scratch("every-line.sql", ODD);
    let cases: [&[&str]; 8] = [
        &["graph", "--dialect", "duckdb", "examples/tpch"],
        &["trace", "--dialect", "duckdb", "order_revenue.revenue", "examples/tpch"],
        &["uses", "--dialect", "duckdb", "lineitem.l_discount", "examples/tpch"],
        &["lineage", "--dialect", "duckdb", "examples/tpch"],
        &["trace", "--dialect", "tsql", "dbo.vBase.Total", LINEAGE],
        &["graph", "--dialect", "databricks", "tests/scripts/databricks/04-merge.sql"],
        &["graph", "--dialect", "duckdb", &odd],
        &["lineage", "--dialect", "duckdb", &odd],
    ];
    // Mermaid's codes, `#35;` last: every `#` that a label holds is written as a code.
    let codes =
        [("#10;", "\n"), ("#34;", "\""), ("#38;", "&"), ("#60;", "<"), ("#62;", ">"), ("#96;", "`"), ("#35;", "#")];
    let text = |value: &Value| value.as_str().expect("a string").to_string();
    let listed = |list: &Value| all_of(list).map(text).collect::<Vec<_>>().join(", ");
    let end = |end: &Value| format!("{}.{}", text(&end["relation"]), text(&end["column"]));
    // Each kind's arrow in Mermaid and its style in DOT, as D4 gives them.
    let marks = [("copy", "==>", "bold"), ("derive", "-->", "solid"), ("rows", "-.->", "dotted")];
    for arguments in cases {
        let json = printed_json(&[arguments, &["--json"]].concat());
        let drawn = stdout(&[arguments, &["--format", "mermaid"]].concat());
        let notes = drawn.lines().filter_map(|line| line.strip_prefix('m')?.split_once(">\"")?.1.strip_suffix("\"]"));
        let mut notes =
            notes.map(|note| codes.iter().fold(note.to_string(), |note, (code, read)| note.replace(code, read)));
        // The edges and the writes that read relations as the text prints them, from the JSON.
        let edges = all_of(&json["edges"]).map(|edge| {
            let indent = "  ".repeat(edge["depth"].as_u64().expect("a depth") as usize - 1);
            let (parent, child) = (end(&edge["parent"]), end(&edge["child"]));
            Some(format!("{indent}{parent} -> {child} {} {}", text(&edge["kind"]), listed(&edge["writes"])))
        });
        let writes = all_of(&json["writes"]).map(|write| {
            let reads = listed(&write["reads"]);
            (!reads.is_empty()).then(|| format!("{} {} <- {reads}", text(&write["id"]), text(&write["target"])))
        });
        let mut found: Vec<String> =
            edges.chain(writes).map(|line| line.unwrap_or_else(|| notes.next().expect("a note"))).collect();
        found.extend(notes);
        assert_eq!(format!("{}\n", found.join("\n")), stdout(arguments), "{arguments:?}");
        // Each arrow, between its nodes in Mermaid and after them in DOT, in the text's order.
        let kinds = all_of(&json["edges"]).map(|edge| {
            let kind = text(&edge["kind"]);
            let (_, arrow, style) = marks.iter().find(|(name, ..)| *name == kind).expect("a kind");
            (format!("{arrow}|\"{kind}\"|"), format!("label=\"{kind}\", style={style}];"))
        });
        let ids = all_of(&json["writes"]).flat_map(|write| {
            let id = text(&write["id"]);
            all_of(&write["reads"]).map(move |_| (format!("-->|\"{id}\"|"), format!("label=\"{id}\"];")))
        });
        let (mermaid, dot): (Vec<String>, Vec<String>) = kinds.chain(ids).unzip();
        let arrows = drawn.lines().filter(|line| line.contains("|\""));
        let arrows: Vec<&str> = arrows.filter_map(|line| Some(line.split_once(' ')?.1.rsplit_once(' ')?.0)).collect();
        assert_eq!(arrows, mermaid, "{arguments:?}");
        let dotted = stdout(&[arguments, &["--format", "dot"]].concat());
        let arrows: Vec<&str> = dotted
            .lines()
            .filter(|line| line.contains(" -> "))
            .filter_map(|line| Some(line.split_once(" [")?.1))
            .collect();
        assert_eq!(arrows, dot, "{arguments:?}");
    }
}

#[test]
fn drawings_join_spellings() {
    // D2: `dbo.Fact.[Id]`, met first, `dbo.Fact.[Amount]` and `[dbo].[Fact].[Amount]` name
    // columns of one relation in T-SQL, the last two one column: one cluster, one node.
    for (format, node) in [("mermaid", r#"["[Amount]"]"#), ("dot", r#"[label="[Amount]"]"#)] {
        let drawn = stdout(&["lineage", "--dialect", "tsql", "--format", format, LINEAGE]);
        let count = |part: &str| drawn.lines().filter(|line| line.contains(part)).count();
        assert_eq!((count("\"dbo.Fact\""), count("[dbo].[Fact]"), count(node)), (1, 0, 1), "{drawn}");
    }
}

#[test]
fn drawings_keep_names_exact() {
    // D4: a name as its SQL spells it, brackets and backticks included; in a label, a character
    // that Mermaid reads written as its code, and `"` and `\` after a `\` in DOT.
    let odd = scratch("exact.sql", ODD);
    let cases: [(&[&str], &str, &str); 3] = [
        (
            &["trace", "--dialect", "tsql", "dbo.vBase.Total", LINEAGE],
            r#"subgraph c1["[dbo].[Fact]"]"#,
            r#"label="[dbo].[Fact]";"#,
        ),
        (
            &["trace", "--dialect", "databricks", "w.b", "tests/scripts/databricks/01-dollar.sql"],
            r##"n1["#96;B#96;"]"##,
            "n1 [label=\"`B`\"];",
        ),
        (
            &["lineage", "--dialect", "duckdb", &odd],
            r##"subgraph c2["#34;Odd#60;b#62;x#34;"]"##,
            r#"label="\"Odd<b>x\"";"#,
        ),
    ];
    for (arguments, mermaid, dot) in cases {
        let drawn = |format: &str| stdout(&[arguments, &["--format", format]].concat());
        assert!(drawn("mermaid").lines().any(|line| line == mermaid), "{mermaid}");
        assert!(drawn("dot").lines().any(|line| line == dot), "{dot}");
    }
}

#[test]
fn graphviz_reads_the_dot() {
    // D7: `dot`, which the development shell gives, reads the DOT of each command that draws;
    // the test fails, rather than skips, where `dot` cannot run.
    for arguments in
        [&["graph"][..], &["trace", "order_revenue.revenue"], &["uses", "lineitem.l_discount"], &["lineage"]]
    {
        let printed = stdout(&[arguments, &["--dialect", "duckdb", "--format", "dot", "examples/tpch"]].concat());
        let output = fed(std::process::Command::new("dot").arg("-Tsvg"), printed.as_bytes());
        assert!(output.status.success(), "{arguments:?}: {}", String::from_utf8_lossy(&output.stderr));
    }
}
