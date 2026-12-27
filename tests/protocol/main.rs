// SPDX-License-Identifier: EUPL-1.2
//! The binary run as a caller runs it, as `docs/reference/commands.md` gives its uses: here
//! help, the version and usage errors, and the helpers of the modules.

#[macro_use]
mod rows;

mod agreement;
mod answers;
mod cases;
mod catalogue;
mod claims;
mod commands;
mod edges;
mod logging;
mod mentions;
mod requests;
mod rules;
mod scenarios;
mod stars;
mod statements;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

/// The command that runs the built binary, deaf to the caller's variables of logging.
fn binary() -> Command {
    let mut binary = Command::new(env!("CARGO_BIN_EXE_static-sql-lineage"));
    binary.env_remove("RUST_LOG").env_remove("STATIC_SQL_LINEAGE_LOG");
    binary
}

/// The binary's output for the command line `arguments`, run from the repository's root.
fn command<S: AsRef<OsStr>>(arguments: &[S]) -> Output {
    binary().current_dir(env!("CARGO_MANIFEST_DIR")).args(arguments).output().expect("the binary runs")
}

/// The text that the command line `arguments` prints, which the binary does not refuse.
#[track_caller]
fn stdout(arguments: &[&str]) -> String {
    let output = command(arguments);
    assert_succeeded(&output);
    String::from_utf8(output.stdout).expect("the output is UTF-8")
}

/// The lines that the command line `arguments` prints, which the binary does not refuse.
fn lines(arguments: &[&str]) -> Vec<String> {
    stdout(arguments).lines().map(str::to_string).collect()
}

/// The JSON that the command line `arguments` prints, as [`lines`] reads it.
fn printed_json(arguments: &[&str]) -> Value {
    serde_json::from_str(&lines(arguments).join("\n")).expect("the output is JSON")
}

/// What the command line `arguments` finds, `graph`, `trace`, `uses` or `lineage`, a line for each
/// thing, from its JSON, whose fields `docs/reference/commands.md` gives: each edge as `<parent> -> <child>
/// <kind> <ids>`, indented by its depth, or each write as `<id> <target> <- <reads>`; then each gap,
/// refusal, finding and cycle, after its kind and a colon; then the statements skipped.
fn finds(arguments: &[&str]) -> Vec<String> {
    let json = printed_json(&[arguments, &["--json"]].concat());
    let listed = |value: &Value| all_of(value).map(text).collect::<Vec<_>>().join(", ");
    let one_line = |value: &Value| text(value).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lines = Vec::new();
    for edge in all_of(&json["edges"]) {
        let indent = "  ".repeat(edge["depth"].as_u64().expect("a depth") as usize - 1);
        let (parent, child, kind) = (end(&edge["parent"]), end(&edge["child"]), text(&edge["kind"]));
        lines.push(format!("{indent}{parent} -> {child} {kind} {}", listed(&edge["writes"])));
    }
    for write in all_of(&json["writes"]) {
        let line = format!("{} {} <- {}", text(&write["id"]), text(&write["target"]), listed(&write["reads"]));
        lines.push(line.trim_end().to_string());
    }
    for gap in all_of(&json["gaps"]) {
        let gap = ["write", "reason", "relation", "column"].map(|field| text(&gap[field]));
        lines.push(format!("gap: {}", gap.join(" ")));
    }
    let refused = |refusal: &Value| format!("refused: {} {}", text(&refusal["place"]), one_line(&refusal["detail"]));
    let (writes, statements): (Vec<&Value>, _) =
        all_of(&json["refusals"]).partition(|refusal| refusal["write"].is_string());
    lines.extend(
        writes.iter().map(|refusal| format!("refused: {} {}", text(&refusal["write"]), text(&refusal["reason"]))),
    );
    lines.extend(
        all_of(&json["paths_unknown"]).map(|told| format!("paths_unknown: {} {}", text(&told["write"]), told["count"])),
    );
    lines.extend(statements.into_iter().map(refused));
    let not_read = |found: &Value| format!("not_read: {} {}", text(&found["place"]), one_line(&found["detail"]));
    let twice = |found: &Value| format!("replaced_twice: {} ({})", text(&found["relation"]), listed(&found["writes"]));
    lines.extend(all_of(&json["not_read"]).map(not_read));
    lines.extend(all_of(&json["replaced_twice"]).map(twice));
    let cycle = |cycle: &Value| format!("cycle: {}", all_of(cycle).map(end).collect::<Vec<_>>().join(", "));
    lines.extend(all_of(&json["cycles"]).map(cycle));
    lines.extend(all_of(&json["findings"]).map(|found| match &*text(&found["kind"]) {
        "refused" => refused(found),
        "not_read" => not_read(found),
        "replaced_twice" => twice(found),
        "declared_twice" => format!("declared_twice: {} {}", text(&found["place"]), text(&found["relation"])),
        _ => format!("cycle: {} ({})", listed(&found["writes"]), listed(&found["relations"])),
    }));
    let by = all_of(&json["skipped_by"]).map(|by| format!("{} {}", text(&by["keyword"]), by["count"]));
    let by = by.collect::<Vec<_>>().join(", ");
    let by = if by.is_empty() { by } else { format!(" ({by})") };
    lines.push(format!("skipped: {}{by}", json["skipped"]));
    lines
}

/// What the command `name` finds for `argument`, a column, in the scripts at `paths` in `dialect`, as
/// [`finds`] gives it.
fn walked(name: &str, dialect: &str, argument: &str, paths: &[&str]) -> Vec<String> {
    finds(&[&[name, "--dialect", dialect, argument], paths].concat())
}

/// What the command `name` gives for `column` in the scripts at `paths` in `dialect`, as
/// JSON.
fn traced(name: &str, dialect: &str, column: &str, paths: &[&str]) -> Value {
    printed_json(&[&[name, "--dialect", dialect, "--json", column], paths].concat())
}

/// The binary's output for `input` on its standard input.
fn answers(input: &[u8]) -> Output {
    fed(&mut binary(), input)
}

/// The output of `command`, run with `input` on its standard input.
fn fed(command: &mut Command, input: &[u8]) -> Output {
    let mut child =
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("the binary runs");
    child.stdin.take().expect("a pipe to the binary").write_all(input).expect("the request is written");
    child.wait_with_output().expect("the binary ends")
}

/// The answers to `request`, which the binary does not refuse.
fn respond(request: &Value) -> Vec<Value> {
    let output = answers(request.to_string().as_bytes());
    assert_succeeded(&output);
    let response: Value = serde_json::from_slice(&output.stdout).expect("the response is JSON");
    response["answers"].as_array().expect("the response has answers").clone()
}

#[test]
fn a_deep_query_is_answered_where_the_system_gives_little_stack() {
    let sql = (0..200).fold("select a from s".to_string(), |query, depth| format!("select a from ({query}) x{depth}"));
    let mut program = binary();
    if cfg!(unix) {
        // In KiB: the 1 MiB that Windows gives the first thread of a program by itself.
        program = Command::new("sh");
        program.args(["-c", "ulimit -s 1024 && exec \"$0\"", env!("CARGO_BIN_EXE_static-sql-lineage")]);
    }
    let output = fed(&mut program, request(&[("s", &["a"])], &[("t", &sql)]).to_string().as_bytes());
    assert_succeeded(&output);
    let response: Value = serde_json::from_slice(&output.stdout).expect("the response is JSON");
    assert_eq!(outline(&response["answers"][0]), ["s.a -> t.a copy"]);
}

/// A request in `dialect` of `catalog`, each relation with its columns, and of
/// `writes`, each a target, which is also its id, and its query.
fn request_in(dialect: &str, catalog: &[(&str, &[&str])], writes: &[(&str, &str)]) -> Value {
    let catalog: Vec<Value> =
        catalog.iter().map(|(relation, columns)| json!({"relation": relation, "columns": columns})).collect();
    let writes: Vec<Value> =
        writes.iter().map(|(target, sql)| json!({"id": target, "target": target, "sql": sql})).collect();
    json!({"protocol": 1, "dialect": dialect, "catalog": catalog, "writes": writes})
}

/// A request in Snowflake, as [`request_in`] builds one.
fn request(catalog: &[(&str, &[&str])], writes: &[(&str, &str)]) -> Value {
    request_in("snowflake", catalog, writes)
}

/// The answer to `sql` against `catalog` in `dialect`, its target `t`.
fn answer_in(dialect: &str, catalog: &[(&str, &[&str])], sql: &str) -> Value {
    respond(&request_in(dialect, catalog, &[("t", sql)])).remove(0)
}

/// `value` as text, `-` for none.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or("-").to_string()
}

/// `end`, a relation's column, as `<relation>.<column>`.
fn end(end: &Value) -> String {
    format!("{}.{}", text(&end["relation"]), text(&end["column"]))
}

/// An answer in short: each edge as `parent -> child kind`, each gap as
/// `gap reason relation column`, `-` for none, and its refusal as `refused reason`.
fn outline(answer: &Value) -> Vec<String> {
    let edges = all_of(&answer["edges"])
        .map(|edge| format!("{} -> {} {}", end(&edge["parent"]), end(&edge["child"]), text(&edge["kind"])));
    let gaps = all_of(&answer["gaps"])
        .map(|gap| format!("gap {} {} {}", text(&gap["reason"]), text(&gap["relation"]), text(&gap["column"])));
    let refusal = answer["refusal"]["reason"].as_str().map(|reason| format!("refused {reason}"));
    // Each clause's reads, by relation then column, each once, each the parent of an edge, and
    // each parent of a `rows` edge among them (the Answer entry's part clauses).
    let parent = |end: &Value| (text(&end["relation"]), text(&end["column"]));
    let reads: Vec<Vec<_>> =
        all_of(&answer["clauses"]).map(|clause| all_of(&clause["reads"]).map(parent).collect()).collect();
    let parents: BTreeSet<_> = all_of(&answer["edges"]).map(|edge| parent(&edge["parent"])).collect();
    let rows = all_of(&answer["edges"]).filter(|edge| edge["kind"] == "rows").map(|edge| parent(&edge["parent"]));
    assert!(reads.iter().all(|reads| reads.windows(2).all(|pair| pair[0] < pair[1])), "{answer}");
    assert!(reads.iter().flatten().all(|read| parents.contains(read)), "{answer}");
    assert!(rows.collect::<BTreeSet<_>>().iter().all(|row| reads.iter().flatten().any(|read| read == row)), "{answer}");
    edges.chain(gaps).chain(refusal).collect()
}

/// The items of `value`, an array, or none.
fn all_of(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Asserts that the answer to `sql` against `catalog` in `dialect`, its target `t`, lists the
/// clauses `expected`, each `<keyword> <place> <end> <reads>`, its reads `<relation>.<column>`
/// with `, ` between two, then where each output column's expression starts and ends,
/// `<place> <end>`, or `-` for none.
#[track_caller]
fn clauses_and_expressions(dialect: &str, catalog: &[(&str, &[&str])], sql: &str, expected: &[&str]) {
    let answer = answer_in(dialect, catalog, sql);
    let clauses = all_of(&answer["clauses"]).map(|clause| {
        let reads = all_of(&clause["reads"]).map(end).collect::<Vec<_>>().join(", ");
        format!("{} {} {} {reads}", text(&clause["keyword"]), text(&clause["place"]), text(&clause["end"]))
    });
    let pairs = all_of(&answer["expressions"]).map(|pair| format!("{} {}", text(&pair[0]), text(&pair[1])));
    let none = answer["expressions"].is_null().then(|| "-".to_string());
    assert_eq!(clauses.chain(pairs).chain(none).collect::<Vec<_>>(), expected, "{sql}");
}

/// The outline of each answer to `request`.
fn outlines(request: &Value) -> Vec<Vec<String>> {
    respond(request).iter().map(outline).collect()
}

/// The outline of the answer to `sql` against `catalog` in `dialect`, its target `t`.
fn trace_in(dialect: &str, catalog: &[(&str, &[&str])], sql: &str) -> Vec<String> {
    outline(&answer_in(dialect, catalog, sql))
}

/// The outline of the answer to `sql` against `catalog` in Snowflake, its target `t`.
fn trace(catalog: &[(&str, &[&str])], sql: &str) -> Vec<String> {
    trace_in("snowflake", catalog, sql)
}

/// Asserts that the outline of the answer to `sql` against `catalog` in `dialect`, its
/// target `t`, is `expected`.
#[track_caller]
fn traces_in(dialect: &str, catalog: &[(&str, &[&str])], sql: &str, expected: &[&str]) {
    assert_eq!(trace_in(dialect, catalog, sql), expected, "{sql}");
}

/// Asserts that the outline of the answer to `sql` against `catalog` in Snowflake, its
/// target `t`, is `expected`.
#[track_caller]
fn traces(catalog: &[(&str, &[&str])], sql: &str, expected: &[&str]) {
    traces_in("snowflake", catalog, sql, expected);
}

/// Asserts that the answer to `sql` against `catalog` in Snowflake, its target `t`, gives
/// the columns `columns` and the outline `expected`.
#[track_caller]
fn answered(catalog: &[(&str, &[&str])], sql: &str, columns: Value, expected: &[&str]) {
    let answer = answer_in("snowflake", catalog, sql);
    assert_eq!(answer["columns"], columns, "{sql}");
    assert_eq!(outline(&answer), expected, "{sql}");
}

/// Asserts that no line of the outline `found` is `unwanted`, as a reject scenario says.
#[track_caller]
fn lacks(found: &[String], unwanted: impl Fn(&str) -> bool) {
    assert!(!found.iter().any(|line| unwanted(line)), "{found:?}");
}

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).expect("a file of the repository reads")
}

/// The first JSON example after `section`, a heading of `docs/reference/protocol.md`.
fn example(section: &str) -> Value {
    let document = read("docs/reference/protocol.md");
    let text = document.split(section).nth(1).and_then(|rest| rest.split("```json").nth(1)?.split("```").next());
    serde_json::from_str(text.expect("an example")).expect("the example is JSON")
}

/// A use that succeeds: status 0, and nothing on standard error.
#[track_caller]
fn assert_succeeded(output: &Output) {
    assert_eq!((output.status.code(), &*String::from_utf8_lossy(&output.stderr)), (Some(0), ""));
}

/// A refusal: status 2, nothing on standard output, one line on standard error that
/// contains `naming`.
#[track_caller]
fn assert_refused(output: &Output, naming: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "stderr: {stderr}");
    assert!(output.stdout.is_empty(), "stdout: {}", String::from_utf8_lossy(&output.stdout));
    assert_eq!(stderr.lines().count(), 1, "stderr: {stderr}");
    assert!(stderr.contains(naming), "stderr does not name {naming}: {stderr}");
}

/// A command's refusal, whose one line on standard error says `message` alone.
#[track_caller]
fn assert_says(output: &Output, message: &str) {
    assert_refused(output, message);
    assert_eq!(String::from_utf8_lossy(&output.stderr), format!("static-sql-lineage: {message}\n"));
}

/// Whether the binary refuses `request` as a whole, naming `naming`.
#[track_caller]
fn refused(request: &Value, naming: &str) {
    assert_refused(&answers(request.to_string().as_bytes()), naming);
}

/// A usage error, in clap's form: status 2, nothing on standard output, and on standard
/// error a first line `error: `, then more, that name `naming`.
#[track_caller]
fn assert_usage_error(output: &Output, naming: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "stderr: {stderr}");
    assert!(output.stdout.is_empty(), "stdout: {}", String::from_utf8_lossy(&output.stdout));
    assert!(stderr.starts_with("error: ") && stderr.lines().count() > 1, "stderr: {stderr}");
    assert!(stderr.contains(naming), "stderr does not name {naming}: {stderr}");
}

cases! {
    refuses_an_unknown_option: assert_usage_error(&command(&["--explain"]), "--explain");
    #[cfg(unix)]
    refuses_an_argument_that_is_not_unicode: {
        use std::os::unix::ffi::OsStrExt;
        assert_usage_error(&command(&[OsStr::from_bytes(b"\xff")]), "'\u{FFFD}'");
    };
    help_prints_a_usage: for arguments in [&["--help"][..], &["-h"], &["help", "trace"]] {
        assert!(stdout(arguments).contains("Usage: static-sql-lineage"), "{arguments:?}");
    };
    dash_reads_a_request_as_no_argument_does: {
        let request = request(&[("s", &["a"])], &[("t", "select a from s")]).to_string();
        let output = fed(binary().arg("-"), request.as_bytes());
        assert_succeeded(&output);
        assert_eq!(output.stdout, answers(request.as_bytes()).stdout);
    };
    refuses_dash_with_another_argument: assert_usage_error(&command(&["-", "--explain"]), "--explain");
    version_names_the_tool: for flag in ["--version", "-V"] {
        assert_eq!(stdout(&[flag]), format!("static-sql-lineage {}\n", env!("CARGO_PKG_VERSION")));
    };
}
