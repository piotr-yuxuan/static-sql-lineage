// SPDX-License-Identifier: EUPL-1.2
//! The commands `graph`, `trace`, `uses` and `lineage`, run as a caller runs them on the scripts of
//! `tests/scripts/`, as `docs/reference/commands.md` gives them. Expectations from plans 008 and 009,
//! the probe's observations of the scripts of SQL Server's tools, the rulings and the Answer
//! entry; and the examples of the documents.

use std::collections::HashSet;
use std::process::Output;
use std::sync::LazyLock;

use serde_json::{Value, json};

use super::scenarios::DECLARED;
use super::{
    all_of, assert_refused, assert_says, assert_succeeded, assert_usage_error, command, end as ending, finds, lacks,
    lines, printed_json, read, stdout, text, traced, walked,
};

/// Asserts that the command of the transcript `name` of `tests/scripts/expected/`, its arguments
/// split at spaces, finds from the repository's root what the lines that follow it there say.
#[track_caller]
fn prints(name: &str) {
    let file = read(&format!("tests/scripts/expected/{name}.txt"));
    let (command, expected) = transcript(&file).expect("the file is a transcript");
    let expected: Vec<&str> = expected.lines().collect();
    assert_eq!(finds(&command.split_whitespace().collect::<Vec<_>>()), expected, "{command}");
}

/// The answer to the write `id` of the scripts at `paths` in `dialect`, as `trace` from the relation
/// that it fills gives it, a line for each thing: its target, its mode and its columns; each step;
/// each edge, then its paths, a hop's step by its name, or its kind and its place; each gap; its
/// refusal; where each output column's expression starts and ends; and each clause, with its reads.
fn outlined(dialect: &str, id: &str, paths: &[&str]) -> Vec<String> {
    let json = traced("trace", dialect, id, paths);
    let write = all_of(&json["writes"]).find(|write| write["id"] == id).expect("the write fills the relation");
    let answer = &write["answer"];
    let listed = |value: &Value| all_of(value).map(text).collect::<Vec<_>>().join(", ");
    let columns = if answer["columns"].is_null() { "-".to_string() } else { listed(&answer["columns"]) };
    let mut lines = ["target", "mode"].map(|field| format!("{field}: {}", text(&write[field]))).to_vec();
    lines.push(format!("columns: {columns}"));
    let steps: Vec<&Value> = all_of(&answer["steps"]).collect();
    let step = |step: &&Value| format!("step: {}", ["kind", "name", "place"].map(|field| text(&step[field])).join(" "));
    lines.extend(steps.iter().map(step));
    let hop = |hop: &Value| {
        let step = steps[hop["step"].as_u64().expect("a step's index") as usize];
        let named = step["name"].as_str().map(str::to_string);
        let named = named.unwrap_or_else(|| format!("{}@{}", text(&step["kind"]), text(&step["place"])));
        format!("{named}.{} {}", text(&hop["column"]), text(&hop["kind"]))
    };
    for edge in all_of(&answer["edges"]) {
        lines.push(format!("edge: {} -> {} {}", ending(&edge["parent"]), ending(&edge["child"]), text(&edge["kind"])));
        lines.extend(edge["paths"].is_null().then(|| "via: unknown".to_string()));
        let path = |path: &Value| format!("via: {}", all_of(path).map(hop).collect::<Vec<_>>().join(", "));
        lines.extend(all_of(&edge["paths"]).map(path));
    }
    let gap =
        |gap: &Value| format!("gap: {}", ["reason", "relation", "column"].map(|field| text(&gap[field])).join(" "));
    lines.extend(all_of(&answer["gaps"]).map(gap));
    lines.extend(answer["refusal"]["reason"].as_str().map(|reason| format!("refused: {reason}")));
    let places = |pair: &Value| format!("{} to {}", text(&pair[0]), text(&pair[1]));
    let expressions = all_of(&answer["columns"]).zip(all_of(&answer["expressions"]));
    lines.extend(expressions.map(|(column, pair)| format!("expression: {} {}", text(column), places(pair))));
    lines.extend(all_of(&answer["clauses"]).map(|clause| {
        let reads = all_of(&clause["reads"]).map(ending).collect::<Vec<_>>().join(", ");
        format!(
            "clause: {} {} to {} reads {reads}",
            text(&clause["keyword"]),
            text(&clause["place"]),
            text(&clause["end"])
        )
    }));
    lines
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

/// The path of `name` in the tests' scratch directory, written with `sql`, as an answer gives it.
pub(super) fn scratch(name: &str, sql: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, sql).expect("a scratch script");
    path.display().to_string().replace(std::path::MAIN_SEPARATOR, "/")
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
    finds(&[&["graph"], arguments].concat())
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
    // Such an `IF` ends the write before it on its line, which is read, its condition closed or not.
    tsql_a_write_before_an_if_alone_is_read: prints("graph-29-if-after-a-write");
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
    // The answer's columns are known and none for an update that sets only a column that its target
    // lacks.
    an_update_of_no_column_of_its_target_lists_none: {
        let path = "tests/scripts/snowflake/07-update.sql";
        let found = outlined("snowflake", &format!("{path}:3:1"), &[path]);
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
        assert_refused(&command(&["trace", "--dialect", "tsql", &id, LINEAGE]), &id);
        assert_usage_error(&command(&["trace", "--dialect", "tsql", LINEAGE]), "trace");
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

#[test]
fn a_write_of_a_form_that_is_not_read_is_refused_with_its_place() {
    // It fills `t`, or changes it, and no script says so otherwise.
    let sql = "create table s (k int, a int);\ncreate table t (k int, a int);\n\
               insert into t by name select k, a from s;\nupdate t set (k, a) = (select k, a from s);\n\
               insert into t values (1, 2);\n";
    let path = &scratch("unread-forms.sql", sql);
    let refused = |line: usize| format!("refused: {path}:{line}:1 not a write that the tool reads");
    let expected = [refused(3), refused(4), "skipped: 1 (INSERT 1)".to_string()];
    assert_eq!(lines(&["graph", "--dialect", "duckdb", path]), expected);
    let told = lines(&["uses", "--dialect", "duckdb", "s.a", path]);
    let hedged = [
        "no write found that mentions it, but what is told below may hide one",
        "no column found that its value reaches, but what is told below may hide one",
    ];
    assert_eq!(told[1..3], hedged);
}

#[test]
fn a_form_that_the_parser_leaves_as_written_is_refused_where_it_fills_a_table() {
    // The protocol's *How scripts are read*: a write of a form that the tool does not read is refused with its
    // place; any other statement is counted, as what creates a function that returns a table, or a stream on one.
    let refused = [
        ("snowflake", "create or replace secure materialized view m as select a from s"),
        ("snowflake", "create volatile table m as select a from s"),
        ("databricks", "create or refresh streaming table m as select a from s"),
        ("databricks", "create global temporary view m as select a from s"),
        ("postgresql", "create recursive view m (a) as select a from s"),
        ("tsql", "select a into db..m from s"),
    ];
    let counted = [
        ("snowflake", "create stream m on view s", "CREATE STREAM"),
        (
            "snowflake",
            "create aggregate function m(x int) returns table (a int) as 'select a from s'",
            "CREATE AGGREGATE",
        ),
        (
            "tsql",
            "create or alter function m(@a int) returns table with schemabinding as return (select a from s)",
            "CREATE FUNCTION",
        ),
        ("databricks", "create or refresh streaming table m", "CREATE REFRESH"),
        ("duckdb", "create macro m(a) as table select a from s", "CREATE MACRO"),
        ("postgresql", "create publication m for table s", "CREATE PUBLICATION"),
    ];
    for (dialect, sql) in refused {
        let path = &scratch("left-as-written.sql", &format!("{sql};\n"));
        let told = lines(&["graph", "--dialect", dialect, path]);
        assert!(told[0].starts_with(&format!("refused: {path}:1:1 ")), "{sql}: {told:?}");
        assert_eq!(told[1..], ["skipped: 0"], "{sql}");
    }
    for (dialect, sql, keyword) in counted {
        let path = &scratch("left-as-written.sql", &format!("{sql};\n"));
        assert_eq!(lines(&["graph", "--dialect", dialect, path]), [format!("skipped: 1 ({keyword} 1)")], "{sql}");
    }
}

#[test]
fn a_statement_skipped_may_hide_what_a_walk_does_not_find() {
    let sql = "create table s (k int, a int);\ncreate view v as select k, 1 as one from s;\n";
    let hiding = "but what is told below may hide one";
    for (name, more, known) in [("kept", "", true), ("skipped", "call fill();\n", false)] {
        let path = &scratch(&format!("nothing-{name}.sql"), &format!("{sql}{more}"));
        let told = |verb: &str, start: &str| lines(&[verb, "--dialect", "postgresql", start, path]).join("\n");
        for (verb, start) in [("uses", "s.a"), ("uses", "v"), ("trace", "v.one")] {
            assert_eq!(told(verb, start).contains(hiding), !known, "{verb} {start}: {}", told(verb, start));
        }
    }
}

#[test]
fn a_tsql_statement_names_its_target_by_the_alias_of_a_source() {
    // SQL Server's *UPDATE* and *DELETE*: the target is the source that has this alias, wherever it stands; a CTE or a
    // derived table stands for the table behind it, which the tool does not find.
    let sql = "create table fix (id int, new int);\ncreate table stage (id int, zz int); create table old (id int);\ngo\n\
               update x set zz = f.new from fix f join stage x on f.id = x.id;\n\
               delete x from fix f join stage x on f.id = x.id;\n\
               delete o from old o join stage x on o.id = x.id;\ngo\n\
               with c as (select id, zz from stage) update c set zz = 1;\ngo\n\
               with c as (select id, zz from stage) delete from c where zz > 1;\ngo\n\
               with c as (select id, zz from stage) insert into c select id, new from fix;\ngo\n\
               update x set zz = 1 from (select top 3 * from stage order by id) x;\n";
    let path = &scratch("tsql-targets.sql", sql);
    let write = |line: usize, reads: &str| format!("{path}:{line}:1 {reads}");
    let refused = |line: usize, name: &str| {
        format!(
            "refused: {path}:{line}:1 the statement writes through the query {name}, which the tool does not follow"
        )
    };
    let expected = [
        write(4, "stage <- fix, stage"),
        write(5, "stage <- fix, stage"),
        write(6, "old <- old, stage"),
        refused(8, "c"),
        refused(10, "c"),
        refused(12, "c"),
        refused(14, "x"),
        "skipped: 0".to_string(),
    ];
    let mut told = lines(&["graph", "--dialect", "tsql", path]);
    told[..3].sort();
    assert_eq!(told, expected);
}

#[test]
fn a_tsql_name_of_a_step_is_no_target_that_it_writes_through() {
    // SQL Server's *WITH common_table_expression*: the name of a CTE may be that of a table, which it hides in its
    // statement alone. Only an `INSERT`, an `UPDATE`, a `DELETE` and a `MERGE` write through a query, that of their
    // own `WITH` or of their own `FROM`.
    let sql = "create table s (k int, a int);\ncreate table t (k int, a int);\ngo\n\
               create view v as with v as (select a from s) select a from v;\ngo\n\
               select a into w from (select a from s) as w;\ngo\n\
               insert into t select k, a from (select k, a from s) as t;\ngo\n\
               delete from t where k in (select k from (select k from s) as t);\ngo\n\
               update x set a = 1 from (t join (select k from s) x on t.k = x.k);\ngo\n";
    let path = &scratch("tsql-named-alike.sql", sql);
    let id = |line: usize| format!("{path}:{line}:1");
    let through = "the statement writes through the query x, which the tool does not follow";
    let mut expected = vec![
        format!("{} v <- s", id(4)),
        format!("{} w <- s", id(6)),
        format!("{} t <- s", id(8)),
        format!("{} t <- s, t", id(10)),
        format!("refused: {} {through}", id(12)),
        "skipped: 0".to_string(),
    ];
    let mut told = lines(&["graph", "--dialect", "tsql", path]);
    told.sort();
    expected.sort();
    assert_eq!(told, expected);
    assert!(lines(&["uses", "--dialect", "tsql", "s.a", path]).contains(&"1 s -> v: copy a".to_string()));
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
    let snowflake = ["graph", "--dialect", "snowflake", SKIPPED[1]];
    let counts =
        [("ALTER TABLE", 1), ("CREATE FUNCTION", 1), ("DROP TABLE", 1), ("GRANT", 1), ("SELECT", 2), ("WITH", 1)];
    let listed = counts.map(|(keyword, count)| format!("{keyword} {count}")).join(", ");
    assert_eq!(lines(&snowflake)[0], format!("skipped: 7 ({listed})"));
    let by = counts.map(|(keyword, count)| json!({"keyword": keyword, "count": count}));
    let json = printed_json(&[&snowflake[..], &["--json"]].concat());
    assert_eq!(json, json!({"findings": [], "skipped": 7, "skipped_by": by, "writes": []}));
}

#[test]
fn graph_says_a_query_without_a_target_becomes_a_write() {
    // Q8 of 2026-11-24: after the count, the queries counted under `SELECT` and `WITH`, and how to
    // make each a write; the help gives the command for a dbt project.
    let told = |line: &str, count: usize| {
        assert!(line.starts_with(&format!("queries without a target: {count}; ")), "{line}");
        assert!(line.contains("`create view <relation> as <query>;`"), "{line}");
        assert!(line.contains("`static-sql-lineage --help`"), "{line}");
    };
    for (dialect, path, count) in [("tsql", SKIPPED[0], 2), ("snowflake", SKIPPED[1], 3)] {
        let found = lines(&["graph", "--dialect", dialect, path]);
        assert_eq!(found.len(), 2, "{found:?}");
        told(&found[1], count);
        // So says a walk whose argument names nothing, since the name of a file is no relation's.
        let output = command(&["trace", "--dialect", dialect, "10-skipped", path]);
        assert_refused(&output, "10-skipped");
        let said = String::from_utf8_lossy(&output.stderr).to_string();
        told(&said[said.find("queries without").expect("the queries are told")..], count);
    }
    let recipe = stdout(&["--help"]);
    let readme = read("README.md");
    // Each filter of jq is the same in both, but for its spaces.
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let filters = |text: &str| -> Vec<String> {
        text.split("jq -r ").skip(1).map(|rest| words(rest.split('\'').nth(1).expect("jq's filter"))).collect()
    };
    assert_eq!(filters(&recipe), filters(&readme));
    assert_eq!(filters(&recipe).len(), 2);
    // None where no statement skipped is a query.
    let found = lines(&["graph", "--dialect", "tsql", "tests/scripts/tsql/02-views.sql"]);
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
    assert_eq!(finds(&["graph", "--dialect", "duckdb", path]), expected);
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

/// An end of a walk's edge, as `docs/reference/commands.md` gives it.
pub(super) fn end(relation: &str, column: &str) -> Value {
    json!({"relation": relation, "column": column})
}

/// A walk's edge, as `docs/reference/commands.md` gives it.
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
    let found = finds(&["lineage", "--dialect", "duckdb", &path]);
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
    assert_eq!(finds(&["graph", "--dialect", "snowflake", &path]), expected);
}

#[test]
fn a_word_and_a_number_on_a_line_end_no_batch() {
    // `GO 5` ends a batch, run five times; `TOP 5`, on a line of its own, is a part of its statement.
    let sql = "create view v as select\ntop 5\na from s\ngo 5\ncreate view w as select a from v\n";
    let path = scratch("top-on-its-line.sql", sql);
    let expected = [format!("{path}:1:1 v <- s"), format!("{path}:5:1 w <- v"), "skipped: 0".to_string()];
    assert_eq!(finds(&["graph", "--dialect", "tsql", &path]), expected);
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
    assert_eq!(finds(&["graph", "--dialect", "snowflake", &path]), graph);
    let gaps = ["t", "u"].map(|relation| format!("gap: {path}:5:1 unknown_relation {relation} -"));
    assert_eq!(finds(&["lineage", "--dialect", "snowflake", &path]), [&gaps[..], &[skipped]].concat());
}

#[test]
fn each_form_of_dynamic_sql_is_told_with_its_place() {
    let told = |dialect: &str, sql: &str| {
        let path = scratch(&format!("dynamic-{dialect}.sql"), sql);
        let found = finds(&["graph", "--dialect", dialect, &path]);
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
        assert_eq!(finds(&["graph", "--dialect", "tsql", &path]), [line, "skipped: 0".into()], "{procedure}");
    }
}

#[test]
fn an_existence_check_may_give_its_parameters_first() {
    // The places are in the file, past the `N'` of `@statement`, whatever string stands before it.
    let sql = "IF NOT EXISTS (SELECT 1) EXEC dbo.sp_executesql @params = N'@a int', \
               @statement = N'CREATE VIEW dbo.v AS SELECT Id FROM dbo.s'\n";
    let path = scratch("existence-check-with-parameters.sql", sql);
    let found = outlined("tsql", &format!("{path}:1:26"), &[&path]);
    let at = 1 + sql.find("Id FROM").expect("the column of the script's query");
    assert_eq!(found.last(), Some(&format!("expression: Id 1:{at} to 1:{}", at + 1)), "{found:?}");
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
    assert_eq!(finds(&["graph", "--dialect", "tsql", &path]), expected);
}

#[test]
fn walks_count_the_statements_skipped() {
    // Claim: lineage.EmptyIsNotUnused
    // Nothing uses the column, and three statements were not read: any of them may.
    let sql = "create table o (a int);\ndrop table x;\nselect a from o;\ncall load(o);\n";
    let path = scratch("skipped.sql", sql);
    let commands: [&[&str]; 4] = [&["graph"], &["trace", "o.a"], &["uses", "o.a"], &["lineage"]];
    for command in commands {
        let command = [command, &["--dialect", "snowflake", &path]].concat();
        assert_eq!(finds(&command), ["skipped: 3 (CALL 1, DROP TABLE 1, SELECT 1)"], "{command:?}");
        let printed = lines(&command);
        assert!(printed.iter().any(|line| line.starts_with("queries without a target: 1; ")), "{printed:?}");
    }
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
    assert_eq!(refused(&finds(&["lineage", "--dialect", "snowflake", &path])), places);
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
    assert_eq!(finds(&["trace", "--dialect", "tsql", "--schema", "dbo", "vBase.Total", LINEAGE]), expected);
    let path = DECLARED;
    let quoted = [format!("s.\"B\" -> t.\"B\" copy {path}:2:1"), "skipped: 0".to_string()];
    assert_eq!(walked("trace", "snowflake", "t.\"B\"", &[path]), quoted);
    assert_eq!(walked("trace", "snowflake", "T.b", &[path]), quoted);
    assert_refused(&command(&["trace", "--dialect", "snowflake", "t.\"b\"", path]), "t.\"b\"");
    // Where neither part reads, the relation is refused, then the step.
    assert_refused(&command(&["trace", "--dialect", "snowflake", "a b.c d", path]), "a b");
    assert_refused(&command(&["trace", "--dialect", "snowflake", &format!("{path}:2:1/a b.c d"), path]), "a b");
}

/// A script of the walks' texts: a table `raw.o`, filled by an insert, and one of its name in another
/// schema; a view of two CTEs over it; one that joins that view and another; and a report.
const TOLD: &str = "\
create table raw.o (id int, a int, b int, day int);
create table old.o (id int);
create table s (k int, flag int);
insert into raw.o (id, a) select k, k + 1 from s;
create view f as select k, flag from s where flag > 0;
create view v as with paid as (select id, a, b from raw.o where day > 1), big as (select id, a + b as c from paid) \
select id as key, c, 1 as one from big;
create view w as select v.key, v.c * 2 as d, v.c + v.key as e from v join f on f.k = v.key;
create view r as select d, sum(e) as t from w group by d;
";

#[test]
fn a_walk_tells_the_shortest_way_to_a_column() {
    // `q` reads `s` itself and through `v`: what follows it lies two edges away, not three.
    let sql = "create table s (a int);\ncreate view v as select a from s;\n\
               create view q as select s.a + v.a as a from s, v;\ncreate view r as select a from q;\n";
    let path = &scratch("shortest-way.sql", sql);
    let told = |more: &[&str]| lines(&[&["uses", "s.a", "--dialect", "duckdb", path], more].concat());
    let pairs = ["1 s -> v: copy a", "1 s -> q: derive a from a", "2 v -> q: derive a from a", "2 q -> r: copy a"];
    assert_eq!(told(&[])[3..7], pairs);
}

#[test]
fn a_walk_is_told_by_pairs_of_relations() {
    let path = &scratch("told.sql", TOLD);
    let told = |arguments: &[&str]| lines(&[arguments, &["--dialect", "duckdb", path]].concat());
    // What bears the value, the nearest first; once for each relation, what decides its rows; and
    // what only these rows lead to, counted, then in full: `w.d` and `f.k`, and what they come from.
    let values = [
        format!("r.t, filled by {path}:8:1"),
        "1 r <- w: derive t from e".into(),
        "2 w <- v: derive e from c, key".into(),
        "3 v <- raw.o: copy id as key; derive c from a, b".into(),
        "4 raw.o <- s: copy k as id; derive a from k".into(),
        "rows of r by w: d".into(),
        "rows of w by f: k".into(),
        "rows of v by raw.o: day".into(),
    ];
    let counted = ["behind these rows alone, 5 more edges (--all)", "skipped: 0"].map(String::from);
    assert_eq!(told(&["trace", "r.t"]), [&values[..], &counted].concat());
    let behind = [
        "behind these rows alone:",
        "2 w <- v: derive d from c",
        "3 f <- s: copy k",
        "rows of w by v: key",
        "rows of f by s: flag",
        "skipped: 0",
    ];
    assert_eq!(told(&["trace", "--all", "r.t"]), [&values[..], &behind.map(String::from)].concat());
    // The relations that only these edges join are named.
    let from_rows = told(&["uses", "s.flag"]);
    assert!(from_rows.contains(&"rows of f by s: flag".to_string()), "{from_rows:?}");
    // Downstream, the pairs are in the direction of the walk.
    let down = told(&["uses", "v.c"]);
    assert_eq!(down[3..5], ["1 v -> w: derive d, e from c", "2 w -> r: copy d; derive t from e"], "{down:?}");
}

#[test]
fn a_whole_relation_is_told_up_to_an_edge_away() {
    let path = &scratch("told-whole.sql", TOLD);
    let told = |arguments: &[&str]| lines(&[arguments, &["--dialect", "duckdb", path]].concat());
    let near = [
        format!("v, filled by {path}:6:1"),
        "1 v <- raw.o: copy id as key; derive c from a, b".into(),
        "rows of v by raw.o: day".into(),
    ];
    let steps = ["steps: paid 6:23, big 6:75", "from no column, as a constant or a count: v: one", "skipped: 0"]
        .map(String::from);
    let further = |line: &str| [&near[..], &[line.to_string()], &steps].concat();
    assert_eq!(told(&["trace", "v"]), further("further on, 2 more edges (--depth), which bring in s"));
    assert_eq!(told(&["trace", &format!("{path}:6:1")]), told(&["trace", "v"]), "a write's id, for its target");
    let whole = told(&["trace", "v", "--depth", "2"]);
    assert_eq!(whole[2], "2 raw.o <- s: copy k as id; derive a from k");
    assert!(!whole.iter().any(|line| line.starts_with("further on")), "{whole:?}");
    // JSON gives what is further on, for a depth, and the depth alone bounds the edges.
    let json = |depth: &str| printed_json(&["trace", "v", "--json", "--depth", depth, "--dialect", "duckdb", path]);
    let further = |edges: usize, relations: &[&str]| json!({"edges": edges, "hiding": 0, "relations": relations});
    assert_eq!((&json("1")["further"], &json("2")["further"]), (&further(2, &["s"]), &further(0, &[])));
    assert!(all_of(&json("1")["edges"]).all(|edge| edge["depth"] == 1));
}

#[test]
fn the_columns_of_a_whole_relation_that_no_edge_joins_are_told() {
    let path = &scratch("told-apart.sql", TOLD);
    let told = |arguments: &[&str]| lines(&[arguments, &["--dialect", "duckdb", path]].concat());
    // Downstream, the columns that no edge leaves; an insert contributes; a table that nothing reads.
    let uses = told(&["uses", "raw.o"]);
    assert_eq!(uses[0], format!("raw.o, filled by {path}:4:1 (contribute)"));
    assert_eq!(uses[5..], ["further on, 8 more edges (--depth), which bring in w, r", "skipped: 0"]);
    assert!(told(&["uses", "v"]).contains(&"reach no column, and no write mentions them: one".to_string()));
    let unnamed = "reach no column, and no write mentions them: id";
    let unused = ["old.o, which no write fills", "no write reads it", "its value reaches no column", unnamed];
    assert_eq!(told(&["uses", "old.o"])[..4], unused);
    // A gap may hide where a column comes from.
    let gap = &scratch("told-gap.sql", "create view g as select a, x.b, 1 as c from x join y on true;\n");
    let told = lines(&["trace", "g", "--dialect", "duckdb", gap]);
    assert!(told.iter().any(|line| line.starts_with("no column found that gives a value to: g: a")), "{told:?}");
}

#[test]
fn a_constant_is_not_sure_beside_a_statement_that_may_fill_it() {
    let hidden = "but what is told below may hide one";
    // What is not read, what is refused, and what is skipped.
    for beside in ["exec('update t set a = x from s')", "insert into t (a) select from where", "call fill()"] {
        let sql = format!("create table s (a int);\ncreate view t as select 1 as a;\n{beside};\n");
        let path = &scratch("told-unread.sql", &sql);
        let told = |arguments: &[&str]| lines(&[arguments, &["--dialect", "duckdb", path]].concat());
        assert!(told(&["trace", "t"]).contains(&"no column found that gives a value to: t: a".to_string()), "{beside}");
        assert_eq!(told(&["trace", "t.a"])[1], format!("no column found that gives it its value, {hidden}"));
        // Nor is it sure that nothing uses a column, or fills or reads a relation.
        let uses = [
            format!("no write found that reads it, {hidden}"),
            format!("no column found that its value reaches, {hidden}"),
            "no use found of: a".to_string(),
        ];
        assert_eq!(told(&["uses", "t"])[1..4], uses, "{beside}");
        assert!(told(&["unused"])[0].starts_with("no write uses what follows, but what is told at the end may"));
        for start in ["s", "s.a"] {
            let none = format!("{start}: no write found that fills it, but what is told below may");
            assert_eq!([&told(&["trace", start])[0], &told(&["uses", start])[0]], [&none, &none], "{beside}");
        }
        let [filled, either] = ["fills s", "fills or reads s"]
            .map(|does| format!("no write found that {does}, but what is told below may"));
        assert_eq!([&told(&["graph", "--before", "s"])[0], &told(&["graph", "--after", "s"])[0]], [&filled, &either]);
    }
}

#[test]
fn a_constant_is_not_sure_in_a_relation_that_is_replaced_twice() {
    // The definition that holds may be neither of the two, as by a script that is not given.
    let sql = "create view t as select 1 as a;\ncreate view t as select 2 as a;\n";
    let path = &scratch("told-replaced-twice.sql", sql);
    let told = |start: &str| lines(&["trace", "--dialect", "duckdb", start, path])[1].clone();
    assert_eq!(told("t"), "no column found that gives a value to: t: a");
    assert_eq!(told("t.a"), "no column found that gives it its value, but what is told below may hide one");
}

#[test]
fn a_constant_is_not_sure_beside_a_gap_of_its_whole_write() {
    let sql = "create table s (k int);\ngo\ncreate view v as select 1 as a from s cross apply dbo.udf(s.k) as f;\n";
    let path = &scratch("told-whole-gap.sql", sql);
    let told = lines(&["trace", "--dialect", "tsql", "v", path]);
    assert!(told.contains(&"no column found that gives a value to: v: a".to_string()), "{told:?}");
}

#[test]
fn a_value_that_ends_is_told_from_one_that_a_gap_may_hide() {
    // A count and a constant have no column behind them, however far the walk is; a column that no
    // write fills is where a value begins, and is no such end.
    let sql = "create table s (a int);\ncreate view n as select count(*) as n, a from s group by a;\n\
               create view v as select n + a as x from n;\ncreate view w as select x from v;\n";
    let path = &scratch("told-ends.sql", sql);
    let told = |arguments: &[&str]| lines(&[arguments, &["--dialect", "duckdb", path]].concat());
    let constant = "from no column, as a constant or a count: n: n".to_string();
    assert!(told(&["trace", "w.x"]).contains(&constant));
    assert!(!told(&["trace", "w.x", "--depth", "2"]).contains(&constant), "what is past the depth is not told");
    assert_eq!(told(&["trace", "n.n"])[1], "no column gives it its value, as of a constant or a count");
    // Nothing is said of a column that no write fills.
    assert_eq!(told(&["trace", "s.a"]), ["s.a, which no write fills", "skipped: 0"]);
    assert_eq!(told(&["trace", "s"]), ["s, which no write fills", "skipped: 0"]);
    let hidden = "but what is told below may hide one";
    // Where a gap may hide a column that the value reaches, or that gives it, nothing is denied.
    let sql = "create table s (a int);\ncreate table u (a int);\ncreate view v as select a as x from s, u;\n";
    let path = &scratch("told-hidden.sql", sql);
    let told = |arguments: &[&str]| lines(&[arguments, &["--dialect", "duckdb", path]].concat());
    let gap = "gap: unresolved_reference in v (x)";
    assert_eq!(
        told(&["trace", "v.x"])[1..3],
        [format!("no column found that gives it its value, {hidden}"), gap.into()]
    );
    let uses = [
        format!("no write found that mentions it, {hidden}"),
        format!("no column found that its value reaches, {hidden}"),
        gap.into(),
    ];
    assert_eq!(told(&["uses", "s.a"])[1..4], uses);
}

#[test]
fn a_large_graph_is_told_by_layers() {
    // Forty chains of three views over one table: more than a text holds, so its layers, each with all of
    // its relations or their count.
    let mut sql = String::from("create table a_table_with_a_long_name (a int);\n");
    for (at, before) in (1..=3).flat_map(|layer| (0..40).map(move |chain| (layer, chain))).map(|(layer, chain)| {
        let before =
            if layer == 1 { "a_table_with_a_long_name".into() } else { format!("chain_{chain}_{}", layer - 1) };
        (format!("chain_{chain}_{layer}"), before)
    }) {
        sql += &format!("create view {at} as select a from {before};\n");
    }
    let path = &scratch("told-layers.sql", &sql);
    let told = lines(&["graph", "--dialect", "duckdb", path]);
    assert_eq!(told.len(), 5, "{told:?}");
    for (at, line) in told[..3].iter().enumerate() {
        assert!(line.starts_with(&format!("layer {0}, 40 writes: chain_0_{0}, chain_1_{0}, ", at + 1)), "{line}");
    }
    assert_eq!(told[3], "each write with what it reads: --all, --after <relation> or --before <relation>");
    assert_eq!(lines(&["graph", "--dialect", "duckdb", "--all", path]).len(), 121);
}

#[test]
fn a_graph_is_cut_to_what_a_relation_reaches_or_needs() {
    let path = &scratch("told-around.sql", TOLD);
    let filled = |option: &str, relation: &str| {
        let printed = printed_json(&["graph", "--dialect", "duckdb", "--json", option, relation, path]);
        all_of(&printed["writes"])
            .map(|write| write["target"].as_str().expect("a target").to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(filled("--after", "f"), ["f", "w", "r"]);
    assert_eq!(filled("--after", "s"), ["raw.o", "f", "v", "w", "r"], "what no write fills has readers");
    assert_eq!(filled("--before", "v"), ["raw.o", "v"]);
    assert_eq!(filled("--before", "s"), [""; 0]);
    let none = lines(&["graph", "--dialect", "duckdb", "--before", "s", path]);
    assert_eq!(none, ["no write fills s", "skipped: 0"]);
    let both = command(&["graph", "--dialect", "duckdb", "--before", "v", "--after", "v", path]);
    assert_usage_error(&both, "--after");
    let unnamed = command(&["graph", "--dialect", "duckdb", "--after", "raw.oo", path]);
    assert_says(&unnamed, "no script names the relation raw.oo; did you mean raw.o?");
}

#[test]
fn a_write_that_adds_to_a_replaced_relation_runs_again_after_it() {
    // `r` did not change, but its rows of `t` go as `t` is made anew.
    let sql = "create or replace table t as select x from s;\ninsert into t select x from r;\n\
               create view w as select x from t;\ncreate view apart as select x from r;\n";
    let path = &scratch("told-again.sql", sql);
    let told = lines(&["graph", "--dialect", "duckdb", "--after", "s", path]);
    let after =
        [("1:1", "t <- s"), ("2:1", "t <- r"), ("3:1", "w <- t")].map(|(at, told)| format!("{path}:{at} {told}"));
    assert_eq!(told, [&after[..], &["skipped: 0".to_string()]].concat());
    // A change of `r` does not make `t` anew.
    let told = lines(&["graph", "--dialect", "duckdb", "--after", "r", path]);
    assert_eq!(told.len(), 4, "{told:?}");
    assert!(!told[0].contains("t <- s"), "{told:?}");
}

#[test]
fn a_name_that_names_nothing_is_told_with_those_like_it() {
    let path = &scratch(
        "told-like.sql",
        "create table orders (amount int, id int);\ncreate view paid as select amount from orders;\n",
    );
    let ask = |argument: &str| command(&["uses", "--dialect", "duckdb", argument, path]);
    let unnamed = |name: &str| format!("no script names {name}, as a relation or as <relation>.<column>");
    assert_says(&ask("order"), &format!("{}; did you mean orders?", unnamed("order")));
    assert_says(&ask("order.amount"), &format!("{}; did you mean orders?", unnamed("order.amount")));
    assert_says(&ask("orders.amout"), "no script knows the column orders.amout; did you mean amount?");
    assert_says(&ask("nothing"), &unnamed("nothing"));
    // A statement that is refused, not read or skipped may name it: that no script does is not told alone.
    let sql = "create view v as select a from s;\ninsert into t by name select a from u;\ncall fill();\n";
    let path = &scratch("told-unread-name.sql", sql);
    let told = "; statements that were not read, as `graph` tells them, may name it: 2";
    for arguments in [["trace", "u.a"], ["uses", "u"], ["graph --after", "u"], ["graph --before", "u"], ["uses", "s.b"]]
    {
        let [verb, name] = arguments;
        let verb = verb.split(' ').collect::<Vec<_>>();
        assert_refused(&command(&[&verb[..], &[name, "--dialect", "duckdb", path]].concat()), told);
    }
    let unknown = "the columns of s are unknown: no script found that declares it or fills it";
    assert_refused(&command(&["uses", "s.b", "--dialect", "duckdb", path]), unknown);
}

#[test]
fn a_gap_past_the_depth_is_counted() {
    // `a` of the second view is of `v1` or of `u`: no edge tells it, and a gap does, one write away.
    let sql = "create table t (a int);\ncreate table u (a int);\ncreate view v1 as select a from t;\n\
               create view v2 as select a from v1, u;\n";
    let path = &scratch("told-further.sql", sql);
    let told = |arguments: &[&str]| lines(&[arguments, &["--dialect", "duckdb", path]].concat());
    let near = ["t, which no write fills", "fail without it (1): v1", "1 t -> v1: copy a"];
    let counted = "further on, 1 more gaps, refusals or findings (--depth)";
    assert_eq!(told(&["uses", "t"]), [&near[..], &[counted, "skipped: 0"]].concat());
    let whole = [&near[..], &["gap: unresolved_reference in v2 (a)", "skipped: 0"]].concat();
    assert_eq!(told(&["uses", "t", "--depth", "2"]), whole);
    let json = printed_json(&["uses", "t", "--json", "--dialect", "duckdb", path]);
    assert_eq!(json["further"], json!({"edges": 0, "hiding": 1, "relations": []}));
    // A walk goes an edge away at least.
    assert_usage_error(&command(&["uses", "t", "--depth", "0", "--dialect", "duckdb", path]), "--depth");
}

#[test]
fn all_tells_every_edge_and_every_gap() {
    // A subquery decides the rows of one output column alone; two names of each view are unresolved.
    let sql = "create table t1 (k int, b int);\ncreate table t2 (k int, x int);\n\
               create view v as select (select max(x) from t2 where t2.k = t1.k) as a, t1.b from t1;\n\
               create view g as select k, k as j from t1, t2;\ncreate view h as select k, k as j from t2, t1;\n";
    let path = &scratch("told-all.sql", sql);
    let told = |arguments: &[&str]| lines(&[arguments, &["--dialect", "duckdb", path]].concat());
    let rows = "rows of v (a) by t1: k; t2: k";
    let (values, gaps) = (["v <- t2: derive a from x", "v <- t1: copy b"], "gap: unresolved_reference in");
    let trace = told(&["trace", "v"]);
    assert_eq!(trace[1..4], [format!("1 {}", values[0]), format!("1 {}", values[1]), rows.to_string()], "{trace:?}");
    let whole = [values[0], values[1], rows, &format!("{gaps} g (j, k), h (j, k)"), "skipped: 0"].map(String::from);
    assert_eq!(told(&["lineage", "--all"]), whole);
    let counted = ["v <- t1: 1 copy, 1 rows; t2: 1 derive, 1 rows", &format!("{gaps} g (2 columns), h (2 columns)")];
    assert_eq!(told(&["lineage"])[..2], counted.map(String::from));
}

#[test]
fn json_and_a_drawing_tell_the_names_told_apart() {
    // `public.s` has one part more than `s`: the text says that the two may be one, so do the others.
    let sql = "create view s as select 1 as k;\ncreate view w as select k from public.s;\n";
    let path = &scratch("told-apart-json.sql", sql);
    for (asked, one, other) in [
        (["uses", "s.k"], "s", "public.s"),
        (["trace", "s"], "s", "public.s"),
        (["graph", "--after=s"], "s", "public.s"),
        (["uses", "public.s"], "public.s", "s"),
    ] {
        let printed = |format| stdout(&[asked[0], asked[1], format, "--dialect", "postgresql", path]);
        let json: Value = serde_json::from_str(&printed("--json")).expect("JSON");
        assert_eq!(json["told_apart"], json!([other]), "{asked:?}");
        let told = format!("told apart, though {one} may be the same relation: {other}");
        assert!(printed("--mermaid").contains(&told), "{asked:?}");
    }
}

#[test]
fn a_relation_is_named_by_its_last_parts() {
    // Two tables `o`: each keeps its schema, and `o` alone may be either. A step's write may be named
    // by its target.
    let path = &scratch("told-names.sql", TOLD);
    let ask = |argument: &str| command(&["trace", "--dialect", "duckdb", argument, path]);
    assert_says(&ask("o.id"), "o may be any of old.o, raw.o");
    assert_succeeded(&ask("raw.o.id"));
    let step = |write: &str| lines(&["trace", "--dialect", "duckdb", &format!("{write}/big.c"), path]);
    assert_eq!(step("v"), step(&format!("{path}:6:1")));
    assert_eq!(step("v")[1], "1 v <- raw.o: derive c from a, b");
    // Quotes stay where the name reads otherwise without them, and what is printed is read back.
    let sql = "create view \"DB\".\"S\".\"V\" as select \"X y\", \"K\" as \"k\" from \"DB\".\"S\".\"T\";\n\
               create table db.s.t (\"X y\" int, k int);\n";
    let path = &scratch("told-quotes.sql", &sql.replace("\\n", "\n"));
    let told = |argument: &str| lines(&["trace", "--dialect", "snowflake", argument, path]);
    let found = told("V");
    assert_eq!(found[1], "1 V <- t: copy \"X y\", k as \"k\"", "{found:?}");
    assert_eq!(told("v.\"X y\"")[1], "1 V <- t: copy \"X y\"");
    // One of fewer parts is another relation, unless the script's schema says otherwise, which nobody knows.
    // One that no script fills nor lists has no known column.
    let why =
        "no script knows the column public.s.z; the columns of public.s are unknown: no script declares it or fills it";
    let sql = "create view s as select 1 as k;\ncreate view v as select k from s;\n\
               create view w as select k from public.s;\n";
    let path = &scratch("told-parts.sql", sql);
    let apart = "told apart, though s may be the same relation: public.s";
    assert_eq!(lines(&["uses", "s.k", "--dialect", "postgresql", path])[1], apart);
    assert_eq!(lines(&["graph", "--after", "s", "--dialect", "postgresql", path])[2], apart);
    assert_eq!(lines(&["uses", "v.k", "--dialect", "postgresql", path])[1], "no write mentions it");
    assert_says(&command(&["uses", "public.s.z", "--dialect", "postgresql", path]), why);
    // Two databases, one spelling.
    let sql = "use a\ngo\ncreate view dbo.s as select 1 as k\ngo\nuse b\ngo\ncreate view dbo.s as select 1 as k\ngo\n";
    let path = &scratch("told-databases.sql", sql);
    assert_says(&command(&["uses", "dbo.s", "--dialect", "tsql", path]), "dbo.s may be any of a.dbo.s, b.dbo.s");
    // A name that is a relation's, and another's then its column's, is neither: a text gives more of it.
    let sql = "create table x (amount int);\ncreate table s.x.amount (z int);\ncreate table s.y.amount (z int);\n\
               create view v as select z from s.x.amount;\n";
    let path = &scratch("told-both.sql", sql);
    let ask = |argument: &str| command(&["uses", "--dialect", "duckdb", argument, path]);
    assert_says(&ask("x.amount"), "x.amount may be a column of x, or the relation s.x.amount: give more of its name");
    assert_eq!(lines(&["trace", "v", "--dialect", "duckdb", path])[1], "1 v <- s.x.amount: copy z");
    assert_succeeded(&ask("s.x.amount"));
    // An error, which no option prints whole, names ten.
    let many: String = (10..40).map(|at| format!("create table s{at}.t (a int);\n")).collect();
    let path = &scratch("told-many.sql", &many);
    let ten = (10..20).map(|at| format!("s{at}.t")).collect::<Vec<_>>().join(", ");
    let told = format!("t may be any of {ten}, and 20 more");
    assert_says(&command(&["uses", "t", "--dialect", "duckdb", path]), &told);
}

/// What each command prints of sixty views of twenty columns, each of the view before, whose joins
/// decide rows, with a gap in each: the command, its text, and its text with `--all`.
static LONG: LazyLock<Vec<(&str, String, String)>> = LazyLock::new(|| {
    let columns = |of: &str| (0..20).map(|at| format!("{of}long_name_of_column_{at}")).collect::<Vec<_>>();
    let mut sql = format!("create table relation_number_0 ({} int);\n", columns("").join(" int, "));
    for at in 1..60 {
        let (listed, before, key) = (columns("a.").join(", "), at - 1, at % 20);
        sql += &format!(
            "create view relation_number_{at} as select {listed} from relation_number_{before} a \
             join unknown_{at} u on u.k = a.long_name_of_column_{key};\n"
        );
    }
    let path = &scratch("told-long.sql", &sql);
    let last = "relation_number_59";
    let commands: [&[&'static str]; 6] = [
        &["graph"],
        &["lineage"],
        &["trace", last],
        &["uses", "relation_number_0"],
        &["trace", last, "--depth", "90"],
        &["uses", "relation_number_0.long_name_of_column_3"],
    ];
    let printed = commands.map(|command| {
        let given = [command, &["--dialect", "duckdb", path]].concat();
        (command[0], stdout(&given), stdout(&[&given[..], &["--all"]].concat()))
    });
    printed.into_iter().collect()
});

#[test]
fn a_text_holds_4000_characters() {
    for (command, short, all) in &*LONG {
        assert!(short.chars().count() <= 4_000, "{command}: {}", short.chars().count());
        assert!(!all.contains("(--all)"), "{command}");
        if all.chars().count() > 4_000 {
            assert!(short.contains("--all"), "{command}: {short}");
        } else {
            assert_eq!(short, all, "{command}");
        }
    }
}

#[test]
fn a_text_that_is_cut_counts_the_rest() {
    // The lines told and those counted are the lines of all, but for what lies behind rows alone,
    // which the text gives one line, and `--all` one for each pair; and for the gaps, which it gives
    // one line for each reason, and `--all` one for each relation too.
    for (command, short, all) in &*LONG {
        let count = |line: &str| line.strip_prefix('+')?.split(' ').next()?.parse::<usize>().ok();
        let told: usize = short.lines().map(|line| count(line).unwrap_or(1)).sum();
        let behind = all.lines().skip_while(|line| !line.starts_with("behind these rows alone"));
        let behind = behind.take_while(|line| !line.starts_with("gap: ")).count();
        let gaps: Vec<&str> = all.lines().filter_map(|line| line.strip_prefix("gap: ")?.split(' ').next()).collect();
        let folded = gaps.len() - gaps.iter().collect::<HashSet<_>>().len();
        // The whole lineage has a line for each of the 59 views, where `--all` tells their edges; the graph
        // one for each of their layers, then one that says what tells more.
        let lines = match *command {
            "lineage" => 59 + all.lines().skip_while(|line| !line.starts_with("gap: ")).count(),
            "graph" => all.lines().count() + 1,
            _ => all.lines().count(),
        };
        assert_eq!(told, lines - behind.saturating_sub(1) - folded, "{command}: {short}");
    }
}

#[test]
fn a_line_too_long_is_cut_and_never_left_out() {
    // One gap of four hundred columns, whose list alone is longer than its share.
    let columns = (0..400).map(|at| format!("column_{at}")).collect::<Vec<_>>();
    let table = |name: &str| format!("create table {name} ({} int);\n", columns.join(" int, "));
    let sql = format!("create view v as select {} from p, q;\n{}{}", columns.join(", "), table("p"), table("q"));
    let told = stdout(&["trace", "v", "--dialect", "duckdb", &scratch("told-wide.sql", &sql)]);
    assert!(told.chars().count() <= 4_000, "{}", told.chars().count());
    let gap = told.lines().find(|line| line.starts_with("gap: unresolved_reference in v (column_0, "));
    assert!(gap.is_some_and(|gap| gap.ends_with("... (--all)")), "{told}");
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
        (3, "z.a", "the write has no step of that name; those with a name: k"),
        (
            2,
            "z.a",
            "the write has no step of that name; those with a name: c0, c1, c2, c3, c4, c5, c6, c7, c8, c9, and 3 more",
        ),
        (2, "c3.a", "the paths of 2 of its edges are unknown"),
        (3, "k.x", "the step lacks the column, or no edge goes through it, as of a constant or a count"),
    ];
    for (line, start, why) in reasons {
        let (id, (step, column)) = (format!("{HOPS}:{line}:1"), start.split_once('.').expect("a step's column"));
        let output = command(&["trace", "--dialect", "snowflake", &format!("{id}/{start}"), HOPS]);
        let message = format!("no path of the write {id} has a hop at the column {column} of a step {step}: {why}");
        assert_says(&output, &message);
    }
    // A constant has no edge through it; nor has a column that only decides rows one that bears its value.
    let sql = "create table s (k int, a int);\ncreate view v as with c as (select k, 'x' as b, upper(a) as d from s where k > 0) \
               select k, b from c where d = 'X';\ncreate view w as with c as (select k, 'x' as b from s) select k, b from c;\n";
    let path = &scratch("steps-of-constants.sql", sql);
    let nothing = "no edge through it bears a value, as of a constant, or of a column that only decides rows";
    assert_eq!(lines(&["trace", "--dialect", "postgresql", "v/c.d", path])[1..3], [nothing, "rows of v by s: a"]);
    assert_eq!(lines(&["uses", "--dialect", "postgresql", "v/c.b", path])[1], nothing);
    let why = "the step lacks the column, or no edge goes through it, as of a constant or a count";
    let output = command(&["uses", "--dialect", "postgresql", "w/c.b", path]);
    assert_says(&output, &format!("no path of the write {path}:3:1 has a hop at the column b of a step c: {why}"));
    // A subquery has no name.
    let sql = "create view v as select id from s where id in (select id from u);\n";
    let path = &scratch("steps-unnamed.sql", &format!("create table s (id int); create table u (id int);\n{sql}"));
    let id = format!("{path}:2:1");
    let why = "the write has no step of that name; none has a name";
    let output = command(&["trace", "--dialect", "snowflake", &format!("{id}/z.a"), path]);
    assert_says(&output, &format!("no path of the write {id} has a hop at the column a of a step z: {why}"));
}

#[test]
fn a_walk_from_a_step_counts_the_edges_whose_paths_are_unknown() {
    // Past a number of ways the paths of an edge are unknown, as those of `m`, which doubles them step
    // after step: whether these go through `c.x` cannot be told, and is said.
    let doubled = (1..12).map(|at| format!(", d{at} as (select m + n as m, m - n as n from d{})", at - 1));
    let sql = format!(
        "create table a (k int, x int);\n\
         create view v as with c as (select x from a), d0 as (select k as m, x as n from a){} \
         select d11.m, c.x from c cross join d11;\n\
         create view w as with c as (select x from a) select x from c;\n",
        doubled.collect::<String>()
    );
    let path = scratch("steps-of-unknown-paths.sql", &sql);
    let (view, whole) = (format!("{path}:2:1"), format!("{path}:3:1"));
    let vias = outlined("postgresql", &view, &[&path]);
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
fn a_relation_says_which_paths_are_unknown() {
    // A line `via: unknown` after each edge whose paths are unknown, which is no hop; none
    // where they are known.
    let found = outlined("snowflake", &format!("{HOPS}:2:1"), &[HOPS]);
    let lines: Vec<&str> = found
        .iter()
        .map(String::as_str)
        .filter(|line| line.starts_with("edge: ") || line.starts_with("via: "))
        .collect();
    assert_eq!(lines.iter().map(|line| line.starts_with("edge: ")).collect::<Vec<_>>(), [true, false, true, false]);
    assert_eq!(lines.iter().filter(|line| **line == "via: unknown").count(), 2, "{found:?}");
    lacks(&outlined("snowflake", &format!("{STEPS}:2:1"), &[STEPS]), |line| line == "via: unknown");
}

#[test]
fn a_relation_gives_the_steps_and_their_paths() {
    // D10: a line per step after the columns, a line per path after its edge; a step with no
    // name is known by its kind and its place.
    let outline = |line: usize| outlined("snowflake", &format!("{STEPS}:{line}:1"), &[STEPS]);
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
fn a_relation_gives_the_answers_of_its_writes() {
    // A replace write and its answer; a contribute write, refused.
    let base = ["target: dbo.vBase", "mode: replace", "columns: id, Total"];
    let edges = ["edge: [dbo].[Fact].[Id] -> dbo.vBase.id copy", "edge: [dbo].[Fact].[Amount] -> dbo.vBase.Total copy"];
    let expressions = ["expression: id 3:33 to 3:34", "expression: Total 3:37 to 3:42"];
    assert_eq!(outlined("tsql", &view(3), &[LINEAGE]), [&base[..], &edges, &expressions].concat());
    let refused = ["target: dbo.Fact", "mode: contribute", "columns: -", "refused: invalid"];
    assert_eq!(outlined("tsql", &load(4), &[LINEAGE]), refused);
}

#[test]
fn a_relation_gives_the_clauses_and_expressions_of_its_writes() {
    let found = outlined("tsql", &view(7), &[LINEAGE]);
    let expressions = ["expression: Total 7:33 to 7:39", "expression: Id 7:42 to 7:45"];
    let clause = "clause: ON 7:88 to 7:101 reads dbo.vBase.id, dbo.vOther.Id";
    assert_eq!(found[found.len() - 3..], [&expressions[..], &[clause]].concat());
}

#[test]
fn clauses_have_their_places_in_the_file() {
    // Each up to its text's last character: not `CASE`'s `WHEN`, nor `FROM` in a string. In an existence check, the
    // write is at its `EXEC`, and its clauses past the string's start and each doubled quote.
    let declared = scratch(
        "clauses-declared.sql",
        "create table dbo.Customer (Id int, Name int);\ncreate table dbo.Orders (Id int, CustomerId int, Note int, \
         Status int);\ncreate table dbo.Dim (Id int, Name int);\ncreate table dbo.Stage (Id int, Name int);\n",
    );
    let clauses = |path: &str, place: &str| -> Vec<String> {
        let found = outlined("tsql", &format!("{path}:{place}"), &[path, &declared]);
        found.into_iter().filter_map(|line| line.strip_prefix("clause: ").map(str::to_string)).collect()
    };
    let path = "tests/scripts/tsql/21-clauses.sql";
    let view = [
        "ON 8:33 to 8:54 reads dbo.Customer.Id, dbo.Orders.CustomerId",
        "CROSS APPLY 9:1 to 9:32 reads dbo.Orders.Id",
        "WHERE 10:1 to 10:23 reads dbo.Customer.Name",
        "GROUP BY 11:1 to 11:21 reads dbo.Customer.Id, dbo.Customer.Name",
    ];
    assert_eq!(clauses(path, "1:1"), view);
    assert_eq!(clauses(path, "14:1"), ["ON 15:22 to 15:35 reads dbo.Stage.Id"]);
    let path = "tests/scripts/tsql/22-existence-quotes.sql";
    let file = read(path);
    let line = file.lines().nth(1).expect("the script's second line");
    let place = |words: &str| format!("{words} 2:{} ", line.find(words).expect("the words are on the line") + 1);
    let found = clauses(path, "2:1");
    let starts = ["WHERE", "GROUP BY"].map(place);
    assert!(found.len() == 2 && found.iter().zip(&starts).all(|(line, start)| line.starts_with(start)), "{found:?}");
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
    let detail = "2 output columns for 1 columns";
    assert_eq!(trace["refusals"], json!([{"write": load(4), "reason": "invalid", "detail": detail}]));
    let uses = json(&["uses", "--dialect", "tsql", "dbo.vOther.Id"]);
    // The join's condition decides the rows of `Total`; `Id` is selected.
    let both = |column: &str, kind: &str| edge(end("dbo.vOther", "Id"), end("dbo.vBoth", column), kind, &[view(7)], 1);
    assert_eq!(uses["edges"], json!([both("Total", "rows"), both("Id", "copy")]));
    let gap = json!({"write": view(5), "reason": "unknown_relation", "relation": "dbo.Missing", "column": null});
    assert_eq!(json(&["trace", "--dialect", "tsql", "dbo.vOther.Id"])["gaps"], json!([gap]));
    // From a relation, up to an edge away: the writes that fill it, each with its answer.
    let whole = json(&["trace", "--dialect", "tsql", "vOther"]);
    let nothing = json!({"edges": 0, "hiding": 0, "relations": []});
    let answer = json!({
        "write": view(5),
        "columns": ["Id"],
        "expressions": [["5:34", "5:35"]],
        "steps": [],
        "edges": [],
        "clauses": [],
        "mentions": [],
        "gaps": [{"reason": "unknown_relation", "relation": "dbo.Missing", "column": null, "detail": "unknown to the catalog"}],
        "refusal": null,
    });
    assert_eq!((&whole["column"], &whole["further"]), (&json!({"relation": "dbo.vOther"}), &nothing));
    let writes = json!([{"id": view(5), "target": "dbo.vOther", "mode": "replace", "answer": answer}]);
    assert_eq!(whole["writes"], writes);
}

#[test]
fn a_command_prints_json_or_draws() {
    let output = command(&["graph", "--dialect", "tsql", "--json", "--mermaid", LINEAGE]);
    assert_usage_error(&output, "--mermaid");
}

#[test]
fn lineage_says_every_refusal() {
    // R12: the first two loads both give `Amount`, the first a copy, the second a derive.
    prints("lineage-lineage");
    // The text gives the reason in full.
    let told = lines(&["trace", "--dialect", "tsql", "dbo.vBase.Total", LINEAGE]);
    let refused = format!("refused: {} invalid: 2 output columns for 1 columns", load(4));
    assert!(told.contains(&refused), "{told:?}");
    let path = "tests/scripts/tsql/23-refused-reader.sql";
    let found = finds(&["lineage", "--dialect", "tsql", path]);
    assert!(found.iter().any(|line| line.starts_with(&format!("refused: {path}:2:1 "))), "{found:?}");
    // Each statement that is refused is listed, a write or a declaration.
    let declared = "tests/scripts/duckdb/declared";
    let found = finds(&["lineage", "--dialect", "duckdb", declared]);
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
    let refused = &walk["refusals"][0];
    assert_eq!((&refused["write"], &refused["reason"]), (&json!(r), &json!("unnamed_column")));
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
fn help_shows_examples_that_run() {
    // The program's help gives a script and what a command prints of it, line for line; the help of
    // each command, two commands on that script, each of which prints a line that is not empty.
    let help = stdout(&["--help"]);
    let (_, shown) = help.split_once("With this in shop.sql:\n").expect("a script");
    let (script, answer) = shown.split_once('`').expect("a command");
    let (command, printed) = answer.split_once("` prints:\n").expect("an answer");
    let script: String = script.lines().map(|line| format!("{}\n", line.trim_start())).collect();
    let path = &scratch("shop.sql", &script);
    let run = |command: &str| {
        let command = command.strip_prefix("static-sql-lineage ").expect("the program").replace("shop.sql", path);
        lines(&command.split_whitespace().collect::<Vec<_>>())
    };
    let printed = printed.lines().map_while(|line| line.strip_prefix("  ")).map(|line| line.replace("shop.sql", path));
    assert_eq!(run(command), printed.collect::<Vec<_>>());
    for verb in ["graph", "trace", "uses", "unused", "lineage"] {
        let help = stdout(&["help", verb]);
        let commands: Vec<&str> = help.lines().filter_map(|line| line.strip_prefix("  $ ")).collect();
        assert_eq!(commands.len(), 2, "{help}");
        for command in commands {
            assert!(run(command).iter().any(|line| !line.is_empty()), "{command}");
        }
    }
    // Each reason of a gap that the protocol names is explained, and no other; so is each other line that may hide
    // an edge.
    let protocol = read("docs/reference/protocol.md");
    let (_, gaps) = protocol.split_once("\n### Gaps\n").expect("the gaps");
    let (_, reasons) = gaps.split_once("\n| Reason |").expect("the table of the reasons");
    let reasons = reasons.lines().skip(1).take_while(|line| line.starts_with('|'));
    let reasons = reasons.filter_map(|line| line.strip_prefix("| `")?.split('`').next());
    let told = help.lines().filter_map(|line| line.strip_prefix("  gap: ")?.split(' ').next());
    assert_eq!(told.collect::<HashSet<_>>(), reasons.collect::<HashSet<_>>());
    for hiding in ["refused, not_read ", "skipped, other than 0 ", "replaced_twice: "] {
        assert!(help.contains(&format!("\n  {hiding}")), "{hiding}");
    }
}

#[test]
fn all_leaves_json_and_a_drawing_as_they_are() {
    let path = &scratch("told-in-full.sql", "create table s (a int);\ncreate view v as select a from s;\n");
    for format in ["--json", "--mermaid"] {
        for asked in [&["graph"][..], &["lineage"], &["unused"], &["uses", "s"], &["trace", "v.a"]] {
            let printed = |all: &[&str]| stdout(&[asked, all, &[format, "--dialect", "duckdb", path]].concat());
            assert_eq!(printed(&["--all"]), printed(&[]), "{asked:?} {format}");
        }
    }
}

#[test]
fn documents_show_what_the_binary_prints() {
    // Claim: catalog.Story
    // In the README and in each page of `docs/`, a `console` block whose first line runs the
    // binary holds on its other lines what that command prints from the repository's root or,
    // after a command alone, a drawing follows that holds it. No other line shows a command that
    // was not run, every command is shown, and a drawing that is not the binary's says so.
    let mut pages = vec!["README.md".to_string()];
    for folder in ["docs/tutorials", "docs/how-to", "docs/reference", "docs/explanation"] {
        let entries = std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(folder));
        let names = entries.expect("a folder of pages").map(|entry| entry.expect("a page").file_name());
        pages.extend(names.map(|name| format!("{folder}/{}", name.display())));
    }
    let mut shown = HashSet::new();
    for page in &pages {
        let text = read(page);
        let (mut run, mut drawn) = (0, 0);
        for block in text.split("```console\n").skip(1) {
            if let Some((command, _, printed)) = drawing(block) {
                assert_eq!(stdout(&command.split_whitespace().collect::<Vec<_>>()), printed, "{page}: {command}");
                drawn += 1;
            } else if let Some((command, printed)) = transcript(block.split("```").next().expect("a block")) {
                let arguments: Vec<&str> = command.split_whitespace().collect();
                assert_eq!(lines(&arguments), printed.lines().collect::<Vec<_>>(), "{page}: {command}");
                shown.extend(arguments.first().map(ToString::to_string));
                run += 1;
            }
        }
        let by_hand = text.matches("```mermaid\n%% Drawn by hand").count();
        let drawings = text.matches("```mermaid\n").count();
        assert_eq!(drawn + by_hand, drawings, "{page}: a drawing that neither a command prints nor a hand signs");
        assert_eq!(run + drawn, text.matches("$ static-sql-lineage").count(), "{page}: a command that was not run");
    }
    for verb in ["graph", "trace", "uses", "unused", "lineage"] {
        assert!(shown.contains(verb), "no page shows {verb}");
    }
}

#[test]
fn drawings_as_the_reference_gives() {
    // D6: each drawing of *Drawings* after the command that prints it.
    let protocol = read("docs/reference/commands.md");
    let drawings: Vec<_> = protocol.split("```console\n").skip(1).filter_map(drawing).collect();
    for (command, _, drawn) in &drawings {
        assert_eq!(stdout(&command.split_whitespace().collect::<Vec<_>>()), *drawn, "{command}");
    }
    assert_eq!(drawings.iter().map(|(_, language, _)| *language).collect::<Vec<_>>(), ["mermaid", "mermaid"]);
}

#[test]
fn drawings_show_every_line() {
    // D2: each edge of a walk, and each relation that a write of `graph` reads, is an arrow; each
    // line of the text that tells neither is a note that holds it as the text prints it, in the
    // text's order, a line break in a name included. D4: an edge's arrow is marked by its kind,
    // and `graph`'s is plain, labeled with its write's id.
    let odd = scratch("every-line.sql", ODD);
    // `v` names `b`, which reaches none of its columns.
    let named =
        scratch("named-alone.sql", "create table s (a int, b int);\ncreate view v as select a from s order by b;\n");
    let cases: [&[&str]; 10] = [
        &["graph", "--dialect", "duckdb", "examples/tpch"],
        &["trace", "--dialect", "duckdb", "order_revenue.revenue", "examples/tpch"],
        &["uses", "--dialect", "duckdb", "lineitem.l_discount", "examples/tpch"],
        &["uses", "--dialect", "duckdb", "orders.o_orderdate", "examples/tpch", "--depth", "1"],
        &["uses", "--dialect", "duckdb", "s.b", &named],
        &["lineage", "--dialect", "duckdb", "examples/tpch"],
        &["trace", "--dialect", "tsql", "dbo.vBase.Total", LINEAGE],
        &["graph", "--dialect", "databricks", "tests/scripts/databricks/04-merge.sql"],
        &["graph", "--dialect", "duckdb", &odd],
        &["lineage", "--dialect", "duckdb", &odd],
    ];
    // Mermaid's codes, `#35;` last: every `#` that a label holds is written as a code.
    let codes =
        [("#10;", "\n"), ("#34;", "\""), ("#38;", "&"), ("#60;", "<"), ("#62;", ">"), ("#96;", "`"), ("#35;", "#")];
    // Each kind's arrow, as D4 gives them.
    let marks = [("copy", "==>"), ("derive", "-->"), ("rows", "-.->")];
    let telling = ["gap: ", "refused: ", "not_read: ", "declared_twice: ", "replaced_twice: ", "cycle: ", "skipped: "];
    for arguments in cases {
        let json = printed_json(&[arguments, &["--json"]].concat());
        let drawn = stdout(&[arguments, &["--mermaid"]].concat());
        let notes = drawn.lines().filter_map(|line| line.strip_prefix('m')?.split_once(">\"")?.1.strip_suffix("\"]"));
        let notes =
            notes.map(|note| codes.iter().fold(note.to_string(), |note, (code, read)| note.replace(code, read)));
        // The text ends with what may hide an edge, after the writes, or the edges, that it tells.
        let mut text = stdout(&[arguments, &["--all"]].concat());
        let mut held = Vec::new();
        for note in notes {
            let at = text.find(&format!("{note}\n")).unwrap_or_else(|| panic!("{arguments:?}: {note:?} in {text}"));
            text.replace_range(at..at + note.len() + 1, "");
            held.push((at, note));
        }
        assert!(held.is_sorted_by_key(|(at, _)| *at), "{arguments:?}: {held:?}");
        // A name of `ODD` that holds a line break would make two lines of one.
        let text = ["s\nt", "x\ny", "u\nv"].iter().fold(text, |text, name| text.replace(name, "one"));
        // What the arrows tell: a model beside another; the columns that decide its rows; and those behind these alone.
        let drawn_by_arrows = |line: &str| {
            line.contains(" <- ")
                || line.contains(" -> ")
                || line.starts_with("rows of ")
                || line == "behind these rows alone:"
        };
        let left =
            text.lines().find(|line| telling.iter().any(|kind| line.starts_with(kind)) || !drawn_by_arrows(line));
        assert_eq!(left, None, "{arguments:?}: a line with no note");
        // Each arrow, between its nodes, in the order of JSON.
        let kinds = all_of(&json["edges"]).map(|edge| {
            let kind = crate::text(&edge["kind"]);
            let (_, arrow) = marks.iter().find(|(name, _)| *name == kind).expect("a kind");
            format!("{arrow}|\"{kind}\"|")
        });
        let ids = all_of(&json["writes"]).flat_map(|write| {
            let id = crate::text(&write["id"]);
            all_of(&write["reads"]).map(move |_| format!("-->|\"{id}\"|"))
        });
        let arrows = drawn.lines().filter(|line| line.contains("|\""));
        let arrows: Vec<&str> = arrows.filter_map(|line| Some(line.split_once(' ')?.1.rsplit_once(' ')?.0)).collect();
        assert_eq!(arrows, kinds.chain(ids).collect::<Vec<String>>(), "{arguments:?}");
    }
}

#[test]
fn drawings_join_spellings() {
    // D2: `dbo.Fact.[Id]`, met first, `dbo.Fact.[Amount]` and `[dbo].[Fact].[Amount]` name
    // columns of one relation in T-SQL, the last two one column: one cluster, one node.
    let drawn = stdout(&["lineage", "--dialect", "tsql", "--mermaid", LINEAGE]);
    let count = |part: &str| drawn.lines().filter(|line| line.contains(part)).count();
    let node = r#"["[Amount]"]"#;
    assert_eq!((count("\"dbo.Fact\""), count("[dbo].[Fact]"), count(node)), (1, 0, 1), "{drawn}");
}

#[test]
fn drawings_keep_names_exact() {
    // D4: a name as its SQL spells it, brackets and backticks included; in a label, a character
    // that Mermaid reads written as its code.
    let odd = scratch("exact.sql", ODD);
    let cases: [(&[&str], &str); 3] = [
        (&["trace", "--dialect", "tsql", "dbo.vBase.Total", LINEAGE], r#"subgraph c1["[dbo].[Fact]"]"#),
        (
            &["trace", "--dialect", "databricks", "w.b", "tests/scripts/databricks/01-dollar.sql"],
            r##"n1["#96;B#96;"]"##,
        ),
        (&["lineage", "--dialect", "duckdb", &odd], r##"subgraph c2["#34;Odd#60;b#62;x#34;"]"##),
    ];
    for (arguments, mermaid) in cases {
        let drawn = stdout(&[arguments, &["--mermaid"]].concat());
        assert!(drawn.lines().any(|line| line == mermaid), "{mermaid}");
    }
}
